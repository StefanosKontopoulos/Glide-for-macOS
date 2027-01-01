//! A pretend mouse for trying Glide out while somebody is using the Mac: nothing here moves, hides or reads the real one.
//! Only in builds with `--features demo`. GLIDE_DEMO names a file with one line for each moment:
//! seconds, x, y, buttons, shape, wheel. In between it moves evenly.

use objc2_core_foundation::CGPoint;
use std::sync::OnceLock;

#[derive(Clone, Copy, Default)]
pub struct Moment {
    at: f64,
    x: f64,
    y: f64,
    pub buttons: usize,
    pub shape: usize,
    pub wheel: f64,
}

fn script() -> &'static (f64, Vec<Moment>) {
    static SCRIPT: OnceLock<(f64, Vec<Moment>)> = OnceLock::new();
    SCRIPT.get_or_init(|| {
        let text = std::env::var("GLIDE_DEMO").ok().and_then(|f| std::fs::read_to_string(f).ok()).unwrap_or_default();
        let line = |l: &str| {
            let n: Vec<f64> = l.split_whitespace().map_while(|n| n.parse().ok()).collect();
            let [at, x, y, buttons, shape, wheel] = n[..] else { return None };
            Some(Moment { at, x, y, buttons: buttons as usize, shape: shape as usize, wheel })
        };
        (crate::sys::now(), text.lines().filter_map(line).collect())
    })
}

pub fn on() -> bool {
    !script().1.is_empty()
}

pub fn now() -> Moment {
    let (start, all) = script();
    let t = crate::sys::now() - start;
    let n = all.iter().rposition(|m| m.at <= t).unwrap_or(0);
    let (a, b) = (all[n], all[(n + 1).min(all.len() - 1)]);
    let u = if b.at > a.at { ((t - a.at) / (b.at - a.at)).clamp(0.0, 1.0) } else { 0.0 };
    Moment { x: a.x + (b.x - a.x) * u, y: a.y + (b.y - a.y) * u, ..a }
}

pub fn mouse() -> CGPoint {
    let m = now();
    CGPoint { x: m.x, y: m.y }
}

/// How often a button went down so far.
pub fn clicks() -> u32 {
    let (start, all) = script();
    let t = crate::sys::now() - start;
    all.windows(2).filter(|w| w[1].at <= t && w[1].buttons > w[0].buttons).count() as u32
}

/// Seconds since the pretend mouse last moved.
pub fn since_mouse() -> f64 {
    let (start, all) = script();
    let t = crate::sys::now() - start;
    let moves = |w: &&[Moment]| w[0].at <= t && (w[0].x, w[0].y) != (w[1].x, w[1].y);
    all.windows(2).rfind(moves).map_or(t, |w| (t - w[1].at).max(0.0))
}

/// Says what the real cursor is and what we make of it, whenever that changes.
pub fn log(hidden: bool, real: Option<usize>, ours: Option<usize>, light: u32) {
    static LAST: std::sync::Mutex<Option<(bool, Option<usize>, Option<usize>)>> = std::sync::Mutex::new(None);
    let now = (hidden, real, ours);
    if let Ok(mut last) = LAST.lock()
        && *last != Some(now)
    {
        *last = Some(now);
        eprintln!("{:.1}: hidden by its app {hidden}, real {real:?}, ours {ours:?}, light {light}", crate::sys::now() % 1000.0);
    }
}
