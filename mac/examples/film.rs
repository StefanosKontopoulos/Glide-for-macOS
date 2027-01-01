//! The film for the README. Nothing is recorded: every picture is worked out by the same code that draws the cursor on your
//! screen, so it is as smooth as the real one. Sixty pictures a second go to ffmpeg:
//!   cargo run --release --example film -- <folder with panel-glass.png and panel-clay.png> out.mp4
//! With a number of seconds as a third word it writes just that picture, out.png.
//!
//! The moving picture in the README is made from that. It needs a whole new picture every half second (-kmax), or the blocks
//! that webp leaves out of a slow fade pile up and show:
//!   ffmpeg -i out.mp4 -vf fps=30,scale=1280:-1:flags=lanczos frames/%04d.png
//!   img2webp -loop 0 -kmin 9 -kmax 15 -lossy -q 80 -m 4 -d 33 frames/*.png -o docs/glide-for-macos.webp
#![allow(dead_code)]

#[path = "../../src/fx.rs"]
mod fx;
#[path = "../../src/glide.rs"]
mod glide;
#[path = "../src/lens.rs"]
mod lens;
#[path = "../../src/shape.rs"]
mod shape;
#[path = "../../src/text.rs"]
mod text;

use fx::{Effects, Part, Scene, Tag, TagInput};
use glide::{Glide, Input, Shake, Spring, feel};
use shape::*;
use std::io::Write;
use std::process::{Command, Stdio};
use tiny_skia::*;
use ttf_parser::{Face, GlyphId, OutlineBuilder};

/// Everything below is measured on a picture of 960 by 540, and drawn twice as large.
const K: f32 = 2.0;
const W: u32 = 1920;
const H: u32 = 1080;
/// Pixels per design pixel, for badges and effects.
const U: f32 = 3.3;

fn hex(c: u32, a: f32) -> Color {
    rgba((c >> 16) as u8, (c >> 8) as u8, c as u8, a)
}

/// Starts quickly and arrives softly.
fn out_ease(u: f64) -> f64 {
    1.0 - (1.0 - u.clamp(0.0, 1.0)).powi(4)
}

/// 0 before `from`, 1 after `from` plus `time`.
fn ramp(t: f64, from: f64, time: f64) -> f64 {
    ((t - from) / time).clamp(0.0, 1.0)
}

struct Pen(PathBuilder, f32, f32, f32);

impl OutlineBuilder for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to(self.1 + x * self.3, self.2 - y * self.3);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.line_to(self.1 + x * self.3, self.2 - y * self.3);
    }
    fn quad_to(&mut self, a: f32, b: f32, x: f32, y: f32) {
        self.0.quad_to(self.1 + a * self.3, self.2 - b * self.3, self.1 + x * self.3, self.2 - y * self.3);
    }
    fn curve_to(&mut self, a: f32, b: f32, c: f32, d: f32, x: f32, y: f32) {
        let (s, k) = ((self.1, self.2), self.3);
        self.0.cubic_to(s.0 + a * k, s.1 - b * k, s.0 + c * k, s.1 - d * k, s.0 + x * k, s.1 - y * k);
    }
    fn close(&mut self) {
        self.0.close();
    }
}

/// One way of writing: how bold, how large, and how close together.
struct Type {
    face: Face<'static>,
    size: f32,
    tight: f32,
}

impl Type {
    fn new(weight: f32, size: f32, tight: f32) -> Self {
        let mut face = Face::parse(include_bytes!("../../assets/Onest.ttf"), 0).unwrap();
        face.set_variation(ttf_parser::Tag::from_bytes(b"wght"), weight);
        Type { face, size, tight }
    }

    fn glyphs<'a>(&'a self, text: &'a str) -> impl Iterator<Item = (GlyphId, f32)> + 'a {
        let k = self.size / self.face.units_per_em() as f32;
        let wide = move |g| self.face.glyph_hor_advance(g).unwrap_or(0) as f32 * k + self.tight * self.size;
        text.chars().filter_map(|c| self.face.glyph_index(c)).map(move |g| (g, wide(g)))
    }

    fn width(&self, text: &str) -> f32 {
        self.glyphs(text).map(|g| g.1).sum()
    }

    /// `x`, `y` is the left end of the line it stands on.
    fn write(&self, out: &mut PixmapMut, text: &str, (x, y): (f32, f32), paint: &Paint) {
        let mut pen = Pen(PathBuilder::new(), x * K, y * K, self.size * K / self.face.units_per_em() as f32);
        for (g, wide) in self.glyphs(text) {
            self.face.outline_glyph(g, &mut pen);
            pen.1 += wide * K;
        }
        if let Some(p) = pen.0.finish() {
            out.fill_path(&p, paint, FillRule::Winding, Transform::identity(), None);
        }
    }
}

fn blob(out: &mut PixmapMut, at: (f32, f32), r: f32, c: Color) {
    let mut none = c;
    none.set_alpha(0.0);
    let mut half = c;
    half.set_alpha(c.alpha() * 0.42);
    let stops = vec![GradientStop::new(0.0, c), GradientStop::new(0.45, half), GradientStop::new(1.0, none)];
    let at = Point::from_xy(at.0 * K, at.1 * K);
    let shader = RadialGradient::new(at, 0.0, at, r * K, stops, SpreadMode::Pad, Transform::identity()).unwrap();
    out.fill_rect(
        Rect::from_xywh(0.0, 0.0, W as f32, H as f32).unwrap(),
        &Paint { shader, ..Paint::default() },
        Transform::identity(),
        None,
    );
}

/// A little grain, always the same, or the soft shades would show steps.
fn grain(p: &mut Pixmap) {
    let mut seed = 9u32;
    for c in p.pixels_mut() {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        let n = (seed >> 24) as i32 % 3 - 1;
        let v = |v: u8| (v as i32 + n).clamp(0, 255) as u8;
        *c = PremultipliedColorU8::from_rgba(v(c.red()), v(c.green()), v(c.blue()), 255).unwrap();
    }
}

fn graphite(dots: bool) -> Pixmap {
    let mut p = Pixmap::new(W, H).unwrap();
    p.fill(hex(0x0E1014, 1.0));
    let out = &mut p.as_mut();
    blob(out, (720.0, -60.0), 760.0, hex(0x58647B, 0.95));
    blob(out, (240.0, 620.0), 620.0, hex(0x2A3342, 0.7));
    if dots {
        // something for the glass to bend, and quiet enough to forget
        blob(out, (600.0, 400.0), 330.0, hex(0x3D5BFF, 0.42));
        blob(out, (900.0, 170.0), 330.0, hex(0xFF5E8A, 0.4));
        blob(out, (840.0, 470.0), 300.0, hex(0xFF9A4D, 0.3));
        blob(out, (620.0, 90.0), 260.0, hex(0x17C3B2, 0.24));
        for (i, j) in (0..49).flat_map(|i| (0..28).map(move |j| (i, j))) {
            let (x, y) = (i as f32 * 20.0 + 0.0, j as f32 * 20.0);
            let near = 1.0 - ((x - 690.0) / 420.0).hypot((y - 260.0) / 300.0).min(1.0);
            if near > 0.02 {
                let dot = PathBuilder::from_circle(x * K, y * K, 1.25 * K).unwrap();
                out.fill_path(&dot, &solid(hex(0xF2F6FF, 0.75 * near)), FillRule::Winding, Transform::identity(), None);
            }
        }
    }
    grain(&mut p);
    p
}

/// Waves in the colours of an evening, with large letters on them: the glass has something to show here.
fn evening(big: &Type, small: &Type) -> Pixmap {
    let mut p = Pixmap::new(W, H).unwrap();
    p.fill(hex(0x1B1440, 1.0));
    let out = &mut p.as_mut();
    blob(out, (150.0, 40.0), 560.0, hex(0x3D5BFF, 0.95));
    blob(out, (860.0, 90.0), 560.0, hex(0xFF5E8A, 0.95));
    blob(out, (560.0, 560.0), 520.0, hex(0xFF9A4D, 0.95));
    blob(out, (60.0, 540.0), 460.0, hex(0x17C3B2, 0.85));
    for n in 0..5 {
        let y = 250.0 + n as f32 * 62.0;
        let mut b = PathBuilder::new();
        b.move_to(-20.0 * K, y * K);
        b.cubic_to(260.0 * K, (y - 150.0) * K, 520.0 * K, (y + 170.0) * K, 990.0 * K, (y - 90.0) * K);
        let line = Stroke { width: 1.6 * K, ..Stroke::default() };
        out.stroke_path(&b.finish().unwrap(), &solid(hex(0xFFFFFF, 0.26)), &line, Transform::identity(), None);
    }
    let white = |a| solid(hex(0xFFFFFF, a));
    let (one, two) = ("Real glass", "bends what is behind it");
    big.write(out, one, (480.0 - big.width(one) / 2.0, 286.0), &white(1.0));
    small.write(out, two, (480.0 - small.width(two) / 2.0, 354.0), &white(0.92));
    grain(&mut p);
    p
}

fn seen(p: &Pixmap) -> Behind {
    let px = p.pixels().iter().map(|c| (c.red() as u32) << 16 | (c.green() as u32) << 8 | c.blue() as u32).collect();
    Behind { x: 0, y: 0, w: W as i32, h: H as i32, px }
}

/// A way the hand goes: when it sets off, how long it takes, and where it arrives.
struct Way(f64, f64, f64, f64);

/// Hands set off and arrive softly, and never go quite straight.
fn hand(ways: &[Way], t: f64) -> (f64, f64) {
    let (mut at, mut last) = ((1010.0, 600.0), (1010.0, 600.0));
    for w in ways {
        if t < w.0 {
            break;
        }
        let u = ((t - w.0) / w.1).min(1.0);
        let s = u * u * u * (u * (u * 6.0 - 15.0) + 10.0);
        let far = (w.2 - last.0).hypot(w.3 - last.1);
        let bow = (u * std::f64::consts::PI).sin().powi(2) * (far * 0.09).min(34.0);
        at = (last.0 + (w.2 - last.0) * s, last.1 + (w.3 - last.1) * s - bow);
        if u >= 1.0 {
            last = (w.2, w.3);
        }
    }
    at
}

/// A large word on the left with a line below it.
struct Word(f64, f64, &'static str, &'static str);

const TITLE: f64 = 0.0;
const GLASSY: f64 = 3.3;
const MATERIALS: f64 = 7.5;
const CURSORS: f64 = 13.3;
const EFFECTS: f64 = 19.0;
const BADGES: f64 = 26.0;
const TIMER: f64 = 30.2;
const LIQUID: f64 = 33.0;
const SHAKE: f64 = 36.2;
const PANEL: f64 = 39.0;
const END: f64 = 44.2;
const OVER: f64 = 48.4;

const MATERIAL: [(usize, &str); 6] =
    [(GLASS, "Glass"), (METAL, "Metal"), (INK, "Ink"), (CLAY, "Clay"), (CUSTOM, "Any colour"), (CONTRAST, "High contrast")];
const TINT: u32 = 0xB49CFF;
const HOP: f64 = 0.86;
/// Every shape, for how long, and what it is for.
const SHAPE: [(usize, &str); 11] = [
    (HAND, "Link"),
    (TEXT, "Text"),
    (LOADER, "Loading"),
    (TICK, "Done"),
    (ZOOM_IN, "Zoom"),
    (OPEN, "Grab"),
    (GRAB, "Hold"),
    (MOVE, "Move"),
    (RESIZE_NWSE, "Resize"),
    (NO, "Not allowed"),
    (HELP, "Help"),
];
const EACH: f64 = (EFFECTS - CURSORS) / SHAPE.len() as f64;

fn column(n: usize) -> f64 {
    112.0 + n as f64 * 147.0
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (folder, file) = (&args[0], &args[1]);
    let only: Option<f64> = args.get(2).and_then(|s| s.parse().ok());
    let picture = |name: &str| Pixmap::load_png(format!("{folder}/{name}.png")).unwrap();
    let panels = [picture("panel-glass"), picture("panel-clay")];

    let (huge, large, title) = (Type::new(700.0, 132.0, -0.045), Type::new(700.0, 128.0, -0.045), Type::new(680.0, 64.0, -0.035));
    let (line, label, medium) = (Type::new(450.0, 20.0, -0.005), Type::new(600.0, 18.0, -0.01), Type::new(560.0, 34.0, -0.02));
    let (plain, dotted, colors) = (graphite(false), graphite(true), evening(&large, &medium));

    let mut ways = vec![
        Way(0.25, 1.5, 640.0, 196.0),
        Way(2.6, 1.0, 236.0, 222.0),
        Way(3.9, 2.2, 726.0, 236.0),
        Way(6.2, 1.0, 420.0, 300.0),
        Way(MATERIALS - 0.3, 0.8, column(0), 236.0),
    ];
    ways.extend((1..6).map(|n| Way(MATERIALS + 0.35 + n as f64 * HOP - 0.35, 0.55, column(n), 236.0)));
    ways.push(Way(CURSORS - 0.25, 0.8, 690.0, 220.0));
    ways.extend((1..SHAPE.len()).map(|n| {
        let a = n as f64 * 2.1;
        Way(CURSORS + n as f64 * EACH - 0.1, 0.42, 690.0 + a.cos() * 46.0, 226.0 + a.sin() * 30.0)
    }));
    // clicks, a drag, a page that scrolls, and a round for the drops
    ways.extend([Way(EFFECTS - 0.1, 0.6, 700.0, 230.0), Way(EFFECTS + 1.75, 0.45, 560.0, 300.0)]);
    ways.extend([Way(EFFECTS + 2.25, 0.5, 820.0, 180.0), Way(EFFECTS + 2.72, 0.5, 640.0, 330.0), Way(EFFECTS + 3.4, 0.5, 690.0, 220.0)]);
    ways.extend([Way(EFFECTS + 5.1, 0.55, 850.0, 140.0), Way(EFFECTS + 5.65, 0.6, 540.0, 200.0), Way(EFFECTS + 6.25, 0.6, 640.0, 210.0)]);
    ways.extend([Way(BADGES + 0.9, 0.5, 660.0, 190.0), Way(BADGES + 2.4, 0.5, 620.0, 220.0), Way(TIMER, 0.6, 660.0, 190.0)]);
    ways.extend([Way(TIMER + 1.2, 0.5, 700.0, 220.0), Way(LIQUID - 0.1, 0.4, 560.0, 170.0), Way(LIQUID + 0.6, 0.34, 850.0, 210.0)]);
    ways.extend([Way(LIQUID + 1.25, 0.34, 590.0, 350.0), Way(LIQUID + 1.9, 0.34, 830.0, 160.0), Way(LIQUID + 2.6, 0.5, 700.0, 230.0)]);
    // the panel: to Clay, to Glass, and away
    let (px, py) = (530.0, 58.0);
    ways.extend([Way(PANEL + 0.7, 0.8, px + 262.0, py + 122.0), Way(PANEL + 2.7, 0.7, px + 66.0, py + 124.0)]);
    ways.extend([Way(END - 0.2, 1.1, 690.0, 196.0), Way(OVER - 0.9, 0.9, 1010.0, 600.0)]);

    let words = [
        Word(CURSORS, EFFECTS, "", "Every cursor glides, not only the arrow"),
        Word(EFFECTS, EFFECTS + 1.7, "Click", "Every material has its own"),
        Word(EFFECTS + 1.7, EFFECTS + 3.4, "Drag", "It leaves a tail"),
        Word(EFFECTS + 3.4, EFFECTS + 5.0, "Scroll", "A bead rolls along"),
        Word(EFFECTS + 5.0, BADGES, "Drops", "Glass that falls off as it moves"),
        Word(BADGES, TIMER, "Badges", "Typing, copied, language, Caps Lock, mic"),
        Word(TIMER, LIQUID, "Focus", "A drop that slowly empties"),
        Word(LIQUID, SHAKE, "Liquid", "The dot is where your mouse really is"),
        Word(SHAKE, PANEL, "Lost it?", "Shake the mouse"),
        Word(PANEL, END, "One click", "Everything from the menu bar"),
    ];
    let clicks = [3.75, EFFECTS + 0.55, EFFECTS + 1.05, EFFECTS + 2.2, PANEL + 1.7, PANEL + 3.6];
    let held = |t: f64| {
        let all =
            [(3.75, 0.12), (EFFECTS + 0.55, 0.12), (EFFECTS + 1.05, 0.12), (EFFECTS + 2.2, 1.05), (PANEL + 1.7, 0.12), (PANEL + 3.6, 0.12)];
        all.iter().any(|h| t >= h.0 && t < h.0 + h.1)
    };
    let material = |t: f64| match t {
        _ if t < MATERIALS => GLASS,
        _ if t < CURSORS - 0.1 => MATERIAL[(((t - MATERIALS - 0.28) / HOP).max(0.0) as usize).min(5)].0,
        _ if t >= EFFECTS + 1.72 && t < EFFECTS + 3.4 => INK,
        _ if t >= EFFECTS + 3.4 && t < EFFECTS + 5.0 => METAL,
        _ if t >= BADGES && t < TIMER => CLAY,
        _ if t >= SHAKE && t < PANEL => CUSTOM,
        _ if t >= PANEL + 1.7 && t < PANEL + 3.6 => CLAY,
        _ => GLASS,
    };

    let mut ffmpeg = only.is_none().then(|| {
        let size = format!("{W}x{H}");
        let from = ["-y", "-v", "error", "-f", "rawvideo", "-pix_fmt", "rgba", "-s", &size, "-r", "60", "-i", "-"];
        let to = ["-c:v", "libx264", "-preset", "slow", "-crf", "17", "-pix_fmt", "yuv420p", "-movflags", "+faststart", file];
        Command::new("ffmpeg").args(from).args(to).stdin(Stdio::piped()).spawn().expect("ffmpeg")
    });

    let (mut artist, mut g, mut tag) = (Artist::new(), Glide::new(1010.0 * 2.0, 600.0 * 2.0), Tag::new(2020.0, 1200.0));
    let (mut effects, mut shake, mut dark) = (Effects::default(), Shake::default(), true);
    g.size.x = 2.6;
    let mut canvas = Pixmap::new(W, H).unwrap();
    let (dt, mut t) = (1.0 / 60.0, 0.0f64);
    let mut dragged = (0.0, 0.0);
    while t < OVER {
        let first = |at: f64| t >= at && t - dt < at;
        let mut at = hand(&ways, t);
        // three notches of the wheel, and a good shake
        let wheel = [0.45, 0.6, 0.75, 1.15, 1.3].iter().position(|s| first(EFFECTS + 3.4 + s)).map(|n| if n < 3 { -120 } else { 120 });
        let s = t - SHAKE - 0.35;
        if (0.0..1.15).contains(&s) {
            at.0 += (s * 30.0).sin() * 92.0 * (s / 0.15).min(1.0) * ((1.15 - s) / 0.25).min(1.0);
        }
        let (x, y) = (at.0 * K as f64, at.1 * K as f64);
        let clicked = clicks.iter().any(|c| first(*c));
        let (material, held) = (material(t), held(t));
        let shape = match t {
            _ if (CURSORS..EFFECTS - 0.05).contains(&t) => SHAPE[((t - CURSORS) / EACH) as usize].0,
            _ if (BADGES..BADGES + 0.95).contains(&t) => TEXT,
            _ if (PANEL + 1.2..END - 0.1).contains(&t) => {
                if held {
                    HOLD
                } else {
                    HAND
                }
            }
            _ => ARROW,
        };
        let size = match t {
            _ if t < 3.0 => 2.7,
            _ if t < MATERIALS => 2.5,
            _ if t < CURSORS => 1.45,
            _ if t < EFFECTS => 2.5,
            _ if t < PANEL => 1.7,
            _ if t < END => 1.05,
            _ => 2.5,
        };
        let size = if shake.step(x, g.speed, held, t) && t > SHAKE { size * 2.5 } else { size };
        let liquid = (LIQUID - 0.15..SHAKE - 0.1).contains(&t);
        let feel = feel(if liquid { 2 } else { 1 }, material, true, if liquid { 1.15 } else { 1.0 });

        // the background first, for the glass to bend
        let fade = |from: f64| ramp(t, from - 0.2, 0.45) as f32;
        canvas.data_mut().copy_from_slice(plain.data());
        let mut lay = |p: &Pixmap, a: f32| {
            if a >= 1.0 {
                canvas.data_mut().copy_from_slice(p.data());
            } else if a > 0.0 {
                let paint = PixmapPaint { opacity: a, ..PixmapPaint::default() };
                canvas.draw_pixmap(0, 0, p.as_ref(), &paint, Transform::identity(), None);
            }
        };
        if t < CURSORS {
            lay(&colors, fade(GLASSY));
            lay(&plain, fade(MATERIALS));
        } else {
            lay(&dotted, fade(CURSORS).max(ramp(t, CURSORS, 0.4) as f32));
            lay(&plain, fade(PANEL));
        }
        let out = &mut canvas.as_mut();
        let shown = |from: f64, to: f64| (out_ease(ramp(t, from, 0.5)) * (1.0 - ramp(t, to - 0.2, 0.2))) as f32;
        let rise = |from: f64| 14.0 * (1.0 - out_ease(ramp(t, from, 0.6))) as f32;
        let silver =
            |y: f32, tall: f32, a: f32| gradient((0.0, (y - tall) * K), (0.0, y * K), &[(0.15, hex(0xFFFFFF, a)), (1.0, hex(0xA9B3C1, a))]);
        // the name, at both ends
        for (from, to, first_line, second) in [
            (TITLE + 0.15, GLASSY, "for macOS", "A liquid glass cursor that glides"),
            (END + 0.1, OVER + 0.2, "for macOS", "Free and open source"),
        ] {
            let a = shown(from, to);
            if a > 0.0 {
                let y = 262.0 + rise(from);
                huge.write(out, "Glide", (84.0, y), &silver(y, 96.0, a));
                medium.write(out, first_line, (92.0, y + 50.0), &solid(hex(0xE8EDF4, a * shown(from + 0.12, to))));
                line.write(out, second, (93.0, y + 86.0), &solid(hex(0xB4BECC, a * shown(from + 0.22, to))));
            }
        }
        for w in &words {
            let a = shown(w.0, w.1);
            if a > 0.0 {
                let y = 258.0 + rise(w.0);
                title.write(out, w.2, (72.0, y), &silver(y, 48.0, a));
                line.write(out, w.3, (76.0, y + 38.0), &solid(hex(0xB4BECC, a * shown(w.0 + 0.08, w.1))));
            }
        }
        if (CURSORS..EFFECTS).contains(&t) {
            let n = ((t - CURSORS) / EACH) as usize;
            let (from, to) = (CURSORS + n as f64 * EACH, CURSORS + (n + 1) as f64 * EACH);
            let a = (ramp(t, from, 0.14) * (1.0 - ramp(t, to - 0.09, 0.09))) as f32;
            title.write(out, SHAPE[n].1, (72.0, 258.0), &silver(258.0, 48.0, a));
        }
        // a cursor of each material stays where it was tried
        if (MATERIALS..CURSORS + 0.3).contains(&t) {
            let a = shown(MATERIALS + 0.1, CURSORS + 0.1);
            let heading = "Four materials, and your own colour";
            medium.write(out, heading, (480.0 - medium.width(heading) / 2.0, 150.0 + rise(MATERIALS + 0.1)), &solid(hex(0xF2F5F9, a)));
            let here = Behind::default();
            for (n, (m, name)) in MATERIAL.iter().enumerate() {
                let came = MATERIALS + 0.2 + n as f64 * HOP;
                let b = (out_ease(ramp(t, came, 0.4)) * (1.0 - ramp(t, CURSORS - 0.1, 0.2))) as f32;
                let (cx, mid) = (column(n) as f32, column(n) as f32 + 20.0);
                if b > 0.0 {
                    label.write(out, name, (mid - label.width(name) / 2.0, 356.0 + 8.0 * (1.0 - b)), &solid(hex(0xDCE2EA, b)));
                }
                let left = came + HOP - 0.12;
                let stay = (ramp(t, left, 0.25) * (1.0 - ramp(t, CURSORS - 0.1, 0.2))) as f32;
                if n < 5 && stay > 0.0 {
                    let mut still = Glide::new(0.0, 0.0);
                    still.tone.x = 1.0;
                    let mut small = Pixmap::new(400, 400).unwrap();
                    let c = U * 1.45;
                    let look = Look { material: *m, tint: TINT, scale: c, time: 0.0, behind: None, corner: (0.0, 0.0), shadow: true };
                    _ = &here;
                    artist.draw(&mut small.as_mut(), &still, (120.0, 120.0), &look);
                    let paint = PixmapPaint { opacity: stay, ..PixmapPaint::default() };
                    out.draw_pixmap((cx * K) as i32 - 120, 236 * 2 - 120, small.as_ref(), &paint, Transform::identity(), None);
                }
            }
        }
        // the panel hangs from the menu bar
        let a = shown(PANEL + 0.15, END);
        if a > 0.0 {
            let bar = Rect::from_xywh(0.0, 0.0, W as f32, 30.0 * K).unwrap();
            out.fill_rect(bar, &solid(hex(0xFFFFFF, 0.09 * a)), Transform::identity(), None);
            let mut icon = Pen(PathBuilder::new(), 0.0, 0.0, 1.0);
            let (ix, iy, k) = ((px as f32 + 190.0) * K, 6.5 * K, 0.5 * K);
            let arrow = [(0.0, 0.0), (24.0, 18.5), (12.0, 21.5), (3.0, 30.0)];
            arrow.iter().enumerate().for_each(|(n, p)| {
                if n == 0 { icon.0.move_to(ix + p.0 * k, iy + p.1 * k) } else { icon.0.line_to(ix + p.0 * k, iy + p.1 * k) }
            });
            icon.0.close();
            let icon = icon.0.finish().unwrap();
            out.fill_path(&icon, &solid(hex(0xFFFFFF, a)), FillRule::Winding, Transform::identity(), None);
            let round = Stroke { width: 1.4 * K, line_join: LineJoin::Round, ..Stroke::default() };
            out.stroke_path(&icon, &solid(hex(0xFFFFFF, a)), &round, Transform::identity(), None);
            let clock = "Fri 1 Jan  5:10 PM";
            let small = Type::new(560.0, 13.5, 0.0);
            small.write(out, clock, (944.0 - small.width(clock), 19.8), &solid(hex(0xFFFFFF, a)));
            let clay = (t >= PANEL + 1.72 && t < PANEL + 3.62) as usize;
            let open = out_ease(ramp(t, PANEL + 0.3, 0.3)) as f32;
            let b = (ramp(t, PANEL + 0.3, 0.16) * (1.0 - ramp(t, END - 0.2, 0.2))) as f32;
            let paint = PixmapPaint { opacity: b, quality: FilterQuality::Bilinear, ..PixmapPaint::default() };
            let s = 0.97 + 0.03 * open;
            let (ox, oy) = ((px as f32 + 196.0) * K, 32.0 * K);
            let t = Transform::from_row(s, 0.0, 0.0, s, ox - 196.0 * K * s, oy + (py as f32 - 32.0) * K * s - 24.0 * K);
            out.draw_pixmap(0, 0, panels[clay].as_ref(), &paint, t, None);
        }

        let behind = seen(&canvas);
        if let Some(v) = behind.brightness(g.x.x as i32, g.y.x as i32, 90) {
            dark = v < if dark { 140 } else { 115 };
        }
        let scale = U as f64;
        g.step(&Input { x, y, clicked, held, shape, scale, calm: false, exact: false, size, dark }, &feel, dt);
        let c = U * g.size.x as f32;
        if clicked {
            effects.click(x, y, t);
        }
        let here = (g.x.x + 4.0 * c as f64, g.y.x + 6.0 * c as f64);
        if held && (here.0 - dragged.0).hypot(here.1 - dragged.1) > 0.5 {
            effects.drag(here.0, here.1, t);
        }
        dragged = here;
        if (EFFECTS + 5.05..BADGES - 0.1).contains(&t) {
            effects.shed((g.x.x + 9.0 * c as f64, g.y.x + 13.0 * c as f64), (g.x.v, g.y.v), c, U, t);
        }
        if let Some(w) = wheel {
            effects.scroll(w);
            g.scrolled(&feel);
        }
        effects.step(t, dt, (g.x.x + (20.0 * c + 13.0 * U) as f64, g.y.x + (9.0 * c) as f64));
        let b = t - BADGES;
        let word = |w: &str, mic| vec![(mic, w.to_string())];
        let parts: Vec<Part> = match b {
            _ if (0.15..0.95).contains(&b) => word("Typing", None),
            _ if (0.95..1.7).contains(&b) => word("Copied", None),
            _ if (1.7..2.4).contains(&b) => word("EL", None),
            _ if (2.4..3.1).contains(&b) => word("Caps", None),
            _ if (3.1..3.95).contains(&b) => word("Muted", Some(true)),
            _ => vec![],
        };
        let left = 1.0 - 0.9 * ramp(t, TIMER + 0.3, LIQUID - TIMER - 0.8) as f32;
        let focus = (TIMER..LIQUID - 0.3).contains(&t).then_some((left, (25.0 * 60.0 * left) as u32));
        tag.step(&TagInput { x: g.x.x, y: g.y.x, vx: g.x.v / scale, parts: &parts, focus, side: false, up: false, calm: false }, dt);
        if only.is_some_and(|o| t < o) {
            t += dt;
            continue;
        }

        let scene =
            |r: &fx::Rect| Scene { material, tint: TINT, tone: g.tone.x as f32, u: U, c, behind: Some(&behind), corner: (r.x, r.y) };
        let none = PixmapPaint::default();
        let mut piece = |r: fx::Rect, draw: &mut dyn FnMut(&mut PixmapMut, &fx::Rect)| {
            let Some(mut p) = Pixmap::new(r.w as u32 + 1, r.h as u32 + 1) else { return };
            draw(&mut p.as_mut(), &r);
            canvas.draw_pixmap(r.x as i32, r.y as i32, p.as_ref(), &none, Transform::identity(), None);
        };
        if let Some(r) = effects.bounds(U, t) {
            piece(r, &mut |p, r| effects.draw(p, &scene(r), t));
        }
        if let Some(r) = tag.bounds(U, c) {
            piece(r, &mut |p, r| tag.draw(p, &scene(r)));
        }
        let look = Look { material, tint: TINT, scale: c, time: t as f32, behind: Some(&behind), corner: (0.0, 0.0), shadow: true };
        let [x0, y0, x1, y1] = artist.reach(&g, &look);
        let corner = (g.x.x.floor() as f32 + x0 as f32, g.y.x.floor() as f32 + y0 as f32);
        piece(fx::Rect { x: corner.0, y: corner.1, w: (x1 - x0 + 1) as f32, h: (y1 - y0 + 1) as f32 }, &mut |p, _| {
            artist.draw(p, &g, (g.x.x as f32 - corner.0, g.y.x as f32 - corner.1), &Look { corner, ..look });
        });
        let strength = if liquid { fx::dot_strength(((x - g.x.x).hypot(y - g.y.x)) as f32 / U) } else { 0.0 };
        if strength > 0.0 {
            let mut p = Pixmap::new(60, 60).unwrap();
            fx::dot(&mut p.as_mut(), 30.0, 30.0, 16.0);
            let paint = PixmapPaint { opacity: strength, ..PixmapPaint::default() };
            canvas.draw_pixmap(x as i32 - 30, y as i32 - 30, p.as_ref(), &paint, Transform::identity(), None);
        }
        match &mut ffmpeg {
            Some(f) => f.stdin.as_mut().unwrap().write_all(canvas.data()).unwrap(),
            None => return canvas.save_png(file).unwrap(),
        }
        t += dt;
    }
    if let Some(mut f) = ffmpeg {
        drop(f.stdin.take());
        assert!(f.wait().unwrap().success());
    }
    _ = Spring::default();
}
