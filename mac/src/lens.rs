//! How glass bends what is behind it. On macOS the system itself bends the screen, on the graphics chip and without us ever
//! seeing it: all it wants is a map that says, for every pixel, where to look instead. So no permission to record the
//! screen is needed, nothing is ever read, and the picture in the glass is never late.

use crate::shape::{BEVEL, THROW};
use std::cell::RefCell;
use tiny_skia::{Mask, PixmapMut, PremultipliedColorU8};

/// Red says how far to the right to look and green how far up, both around `MIDDLE`. Blue is how much of it is glass.
pub struct Map {
    /// Where its top left corner is on the screen, and its size in pixels.
    pub corner: (i32, i32),
    pub size: (usize, usize),
    /// The furthest it can look, in pixels.
    pub most: f32,
    pub px: Vec<u8>,
}

pub const MIDDLE: f32 = 128.0 / 255.0;

thread_local!(static MAP: RefCell<Option<Map>> = const { RefCell::new(None) });

impl Map {
    /// Everything that is drawn while `draw` runs leaves its bending in here.
    pub fn record(mut self, draw: impl FnOnce()) -> Map {
        self.px.clear();
        self.px.resize(self.size.0 * self.size.1 * 4, 0);
        self.px.as_chunks_mut::<4>().0.fill([128, 128, 0, 255]);
        MAP.set(Some(self));
        draw();
        MAP.take().expect("nothing else takes it")
    }
}

/// Sides of an outline, eight at a time, which is how many the processor works on at once.
struct Sides {
    x: [f32; 8],
    y: [f32; 8],
    ex: [f32; 8],
    ey: [f32; 8],
    /// One divided by the square of its length.
    short: [f32; 8],
}

fn sides(edge: &[(f32, f32)]) -> Vec<Sides> {
    let n = edge.len();
    (0..n.div_ceil(8))
        .map(|k| {
            let side = |i: usize| {
                let i = (k * 8 + i).min(n - 1); // the last one again, to fill up
                let (a, b) = (edge[(i + n - 1) % n], edge[i]);
                (a, (b.0 - a.0, b.1 - a.1))
            };
            let all: [_; 8] = std::array::from_fn(side);
            Sides {
                x: all.map(|s| s.0.0),
                y: all.map(|s| s.0.1),
                ex: all.map(|s| s.1.0),
                ey: all.map(|s| s.1.1),
                short: all.map(|s| 1.0 / (s.1.0 * s.1.0 + s.1.1 * s.1.1).max(1e-6)),
            }
        })
        .collect()
}

/// The way to the nearest point of the outline.
fn nearest(x: f32, y: f32, sides: &[Sides]) -> (f32, f32) {
    let (mut best, mut to) = ([f32::MAX; 8], ([0.0f32; 8], [0.0f32; 8]));
    for s in sides {
        for i in 0..8 {
            let (px, py) = (x - s.x[i], y - s.y[i]);
            let u = ((px * s.ex[i] + py * s.ey[i]) * s.short[i]).clamp(0.0, 1.0);
            let (dx, dy) = (s.ex[i] * u - px, s.ey[i] * u - py);
            let q = dx * dx + dy * dy;
            let closer = q < best[i];
            best[i] = if closer { q } else { best[i] };
            to.0[i] = if closer { dx } else { to.0[i] };
            to.1[i] = if closer { dy } else { to.1[i] };
        }
    }
    let i = (1..8).fold(0, |m, i| if best[i] < best[m] { i } else { m });
    (to.0[i], to.1[i])
}

/// The glass of one outline. False when nobody asked for it, and then the glass is a clear one.
/// The bending is that of `surface` in shape.rs, worked out the same way but for a map instead of a picture.
pub fn glass(out: &mut PixmapMut, edge: &[(f32, f32)], inside: &Mask, corner: (f32, f32), scale: f32) -> bool {
    MAP.with_borrow_mut(|map| {
        let Some(map) = map else { return false };
        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for p in edge {
            (x0, y0, x1, y1) = (x0.min(p.0), y0.min(p.1), x1.max(p.0), y1.max(p.1));
        }
        let (wide, tall) = (out.width() as usize, out.height() as usize);
        let (left, top) = (x0.max(0.0), y0.max(0.0));
        let (x0, y0) = (left as usize, top as usize);
        let (x1, y1) = ((x1.ceil().max(0.0) as usize).min(wide - 1), (y1.ceil().max(0.0) as usize).min(tall - 1));
        if x1 < x0 || y1 < y0 {
            return true;
        }
        let cover = inside.data();
        // the way the glass slopes, on a coarser grid that starts exactly at the outline
        let q = (scale / 1.4).ceil().max(1.0) as usize;
        let (gw, gh) = ((x1 - x0) / q + 2, (y1 - y0) / q + 2);
        let (sides, bevel) = (sides(edge), BEVEL * scale);
        // how far it is to the outline, which the shading needs
        let mut far_in = vec![0.0f32; gw * gh];
        let mut slope = |n: usize| {
            let (x, y) = (left + (n % gw * q) as f32, top + (n / gw * q) as f32);
            let to = nearest(x, y, &sides);
            let d = (to.0 * to.0 + to.1 * to.1).sqrt();
            let within = cover[(y as usize).min(tall - 1) * wide + (x as usize).min(wide - 1)] > 127;
            far_in[n] = if within { d } else { -d };
            let k = (1.0 - (d / bevel).min(1.0)).powi(2) / d.max(0.35) * if within { 1.0 } else { -1.0 };
            (to.0 * k, to.1 * k)
        };
        let mut grid: Vec<(f32, f32)> = (0..gw * gh).map(&mut slope).collect();
        // narrow parts slope both ways at once, and the middle must not flip from one pixel to the next
        let mut old = grid.clone();
        for _ in 0..4 {
            old.copy_from_slice(&grid);
            for y in 1..gh - 1 {
                let (up, here, down) = (&old[(y - 1) * gw..y * gw], &old[y * gw..(y + 1) * gw], &old[(y + 1) * gw..(y + 2) * gw]);
                let row = &mut grid[y * gw..(y + 1) * gw];
                for x in 1..gw - 1 {
                    let sum =
                        |v: fn(&(f32, f32)) -> f32| (2.0 * v(&here[x]) + v(&here[x - 1]) + v(&here[x + 1]) + v(&up[x]) + v(&down[x])) / 6.0;
                    row[x] = (sum(|p| p.0), sum(|p| p.1));
                }
            }
        }
        let (dx, dy) = (corner.0.round() as i32 - map.corner.0, corner.1.round() as i32 - map.corner.1);
        let (w, h) = (map.size.0 as i32, map.size.1 as i32);
        let far = THROW * scale / map.most * 0.5;
        // Glass is darker towards its edge. The Windows version draws four lines on top of each other for that, 9, 7, 5 and 3
        // wide and each with 0.035 of black; here the distance says how many of them reach a pixel.
        let shade = |d: f32| [4.5, 3.5, 2.5, 1.5].iter().map(|half| (half * scale - d + 0.5).clamp(0.0, 1.0)).sum::<f32>() * 0.0335;
        let px = out.pixels_mut();
        for y in y0..=y1 {
            let j = y as i32 + dy;
            if !(0..h).contains(&j) {
                continue;
            }
            let v = ((y as f32 + 0.5 - top) / q as f32).max(0.0);
            let (gy, v) = (v as usize, v.fract());
            for x in x0..=x1 {
                let (cover, i) = (cover[y * wide + x], x as i32 + dx);
                if cover == 0 || !(0..w).contains(&i) {
                    continue;
                }
                let u = ((x as f32 + 0.5 - left) / q as f32).max(0.0);
                let (gx, u) = (u as usize, u.fract());
                let at = gy * gw + gx;
                let (a, b, c, d) = (grid[at], grid[at + 1], grid[at + gw], grid[at + gw + 1]);
                let mix = |a: f32, b: f32, c: f32, d: f32| (a * (1.0 - u) + b * u) * (1.0 - v) + (c * (1.0 - u) + d * u) * v;
                let (bx, by) = (mix(a.0, b.0, c.0, d.0), mix(a.1, b.1, c.1, d.1));
                let dark = shade(mix(far_in[at], far_in[at + 1], far_in[at + gw], far_in[at + gw + 1])) * cover as f32;
                let under = &mut px[y * wide + x];
                if dark > 0.5 && under.alpha() == 0 {
                    *under = PremultipliedColorU8::from_rgba(0, 0, 0, (dark + 0.5) as u8).unwrap_or(*under);
                }
                let at = ((j * w + i) * 4) as usize;
                let to = &mut map.px[at..at + 4];
                // where two bodies meet, the one that covers more of the pixel has the say
                if cover >= to[2] {
                    let look = |v: f32| ((MIDDLE + v) * 255.0 + 0.5) as u8;
                    to.copy_from_slice(&[look(-bx * far), look(by * far), cover, 255]);
                }
            }
        }
        true
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shape::{Artist, Behind, GLASS, Look};

    #[test]
    fn the_map_bends_inward_at_the_edge_and_nowhere_else() {
        let (mut artist, g) = (Artist::new(), crate::glide::Glide::new(0.0, 0.0));
        let behind = Behind::default();
        let look = Look { material: GLASS, tint: 0, scale: 4.0, time: 0.0, behind: Some(&behind), corner: (500.0, 300.0), shadow: false };
        let mut pic = tiny_skia::Pixmap::new(260, 260).unwrap();
        let map = Map { corner: (500, 300), size: (260, 260), most: THROW * 4.0, px: vec![] };
        let map = map.record(|| artist.draw(&mut pic.as_mut(), &g, (60.0, 60.0), &look));
        let at = |x: usize, y: usize| <[u8; 4]>::try_from(&map.px[(y * 260 + x) * 4..][..4]).unwrap();
        assert_eq!(at(5, 5), [128, 128, 0, 255], "outside nothing happens");
        let inside: Vec<_> = map.px.as_chunks::<4>().0.iter().filter(|p| p[2] == 255).collect();
        assert!(inside.len() > 3000);
        let most = |n: usize| inside.iter().map(|p| p[n].abs_diff(128)).max().unwrap();
        assert!(most(0) > 60 && most(1) > 60, "it bends both ways");
        // at the left edge it looks to the right, where the glass is
        let row = (0..260).find(|&x| at(x, 120)[2] == 255).unwrap();
        assert!(at(row + 1, 120)[0] > 140, "{:?}", at(row + 1, 120));
        assert!(MAP.with_borrow(Option::is_none), "nothing is left behind for the next drawing");
    }

    /// Draws the glass the way the Windows version does, on a picture of the screen, to hold beside what macOS made of it:
    /// GLIDE_STAGE=screen.png cargo test the_original -- --ignored   writes target/original.png
    #[test]
    #[ignore = "needs a picture of the screen"]
    fn the_original_to_compare_with() {
        let mut stage = tiny_skia::Pixmap::load_png(std::env::var("GLIDE_STAGE").unwrap()).unwrap();
        let (w, h) = (stage.width(), stage.height());
        let px = stage.pixels().iter().map(|p| (p.red() as u32) << 16 | (p.green() as u32) << 8 | p.blue() as u32).collect();
        let behind = Behind { x: 0, y: 0, w: w as i32, h: h as i32, px };
        let (mut artist, mut pic) = (Artist::new(), tiny_skia::Pixmap::new(w, h).unwrap());
        for (x, y, shape, tone) in [(160.0, 156.0, 0, 0.0), (640.0, 156.0, 0, 1.0), (640.0, 316.0, 1, 1.0)] {
            let mut g = crate::glide::Glide::new(0.0, 0.0);
            g.wear(shape);
            g.tone.x = tone;
            let look = Look { material: GLASS, tint: 0, scale: 3.0, time: 0.0, behind: Some(&behind), corner: (0.0, 0.0), shadow: true };
            artist.draw(&mut pic.as_mut(), &g, (x, y), &look);
        }
        stage.draw_pixmap(0, 0, pic.as_ref(), &Default::default(), Default::default(), None);
        stage.save_png(concat!(env!("CARGO_MANIFEST_DIR"), "/target/original.png")).unwrap();
    }
}
