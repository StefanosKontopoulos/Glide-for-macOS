//! The cursor of macOS: hiding it, knowing which one an app asked for, and putting a picture of ours on it.
//! It can only be hidden for as long as we run, so whatever happens to Glide, the normal one comes back.

use crate::shape::*;
use crate::sys::{self, Image, Ref};
use objc2::AnyThread;
use objc2::rc::Retained;
use objc2_app_kit::{NSCursor, NSImage};
use objc2_core_foundation::{CGPoint, CGSize};
use objc2_foundation::{NSArray, NSNumber, NSString};
use std::ffi::CString;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use tiny_skia::Pixmap;

/// The cursors of macOS and which of ours stands for them. None: it says something ours cannot, such as the plus of a copy
/// that is being dragged, so the normal one stays.
const KNOWN: [(&str, Option<usize>); 38] = [
    ("coregraphics.Arrow", Some(ARROW)),
    ("coregraphics.ArrowS", Some(ARROW)),
    ("coregraphics.IBeam", Some(TEXT)),
    ("coregraphics.IBeamS", Some(TEXT)),
    ("coregraphics.Wait", Some(LOADER)),
    ("cursor.2", Some(ALIAS)),
    ("cursor.3", Some(NO)),
    ("cursor.4", Some(LOADER)),
    ("cursor.5", None), // copy
    ("cursor.9", None), // the camera of screenshots
    ("cursor.11", Some(GRAB)),
    ("cursor.12", Some(OPEN)),
    ("cursor.13", Some(HAND)),
    ("cursor.17", Some(RESIZE_WE)),
    ("cursor.18", Some(RESIZE_WE)),
    ("cursor.19", Some(COLUMN)),
    ("cursor.20", Some(CROSS)),
    ("cursor.21", Some(RESIZE_NS)),
    ("cursor.22", Some(RESIZE_NS)),
    ("cursor.23", Some(ROW)),
    ("cursor.24", None), // context menu
    ("cursor.25", None), // disappearing item
    ("cursor.26", None), // text that runs downwards
    ("cursor.27", Some(RESIZE_WE)),
    ("cursor.28", Some(RESIZE_WE)),
    ("cursor.29", Some(RESIZE_NESW)),
    ("cursor.30", Some(RESIZE_NESW)),
    ("cursor.31", Some(RESIZE_NS)),
    ("cursor.32", Some(RESIZE_NS)),
    ("cursor.33", Some(RESIZE_NWSE)),
    ("cursor.34", Some(RESIZE_NWSE)),
    ("cursor.35", Some(RESIZE_NWSE)),
    ("cursor.36", Some(RESIZE_NS)),
    ("cursor.37", Some(RESIZE_NESW)),
    ("cursor.38", Some(RESIZE_WE)),
    ("cursor.40", Some(HELP)),
    ("cursor.42", Some(ZOOM_IN)),
    ("cursor.43", Some(ZOOM_OUT)),
];
/// These two are only there once an app has used them.
const LATE: [(&str, Option<usize>); 2] = [("cursor.39", Some(MOVE)), ("cursor.41", Some(CELL))];

/// What a cursor looks like, small enough to compare quickly.
struct Print {
    px: Vec<u8>,
    size: CGSize,
    shape: Option<usize>,
}

const SIDE: usize = 24;

/// The size of the cursor with nothing on it: a shape that nobody else has, so that it is known when it is seen again.
const CLEAR: (u32, u32) = (7, 5);

/// Whether this is the cursor with nothing on it that we put there ourselves. Apps have see-through ones of their own.
fn is_clear(px: &[u8], size: CGSize) -> bool {
    (size.width / size.height - CLEAR.0 as f64 / CLEAR.1 as f64).abs() < 0.05 && px.iter().all(|p| *p == 0)
}

/// What macOS shows now, small enough to compare, and its real size.
fn current() -> Option<(Vec<u8>, CGSize)> {
    #[allow(deprecated)]
    let image = NSCursor::currentSystemCursor()?.image();
    let size = image.size();
    let picture = unsafe { image.CGImageForProposedRect_context_hints(std::ptr::null_mut(), None, None) }?;
    let picture = std::mem::ManuallyDrop::new(Image(&*picture as *const _ as Ref));
    Some((picture.small(SIDE), size))
}

fn clear_is_on() -> bool {
    current().is_some_and(|(px, size)| is_clear(&px, size))
}

/// How different two are: 0 is the same, and above 9 it is something else. macOS 27 shows some of its cursors white that
/// it has in its books as black, and people can choose colours of their own, so a cursor that only differs in those counts
/// as nearly the same.
fn differs(a: &[u8], b: &[u8]) -> u32 {
    let (mut same, mut turned, mut outline) = (0, 0, 0);
    for (a, b) in a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0) {
        let solid = a[3].abs_diff(b[3]) as u32;
        outline += solid;
        for n in 0..3 {
            same += a[n].abs_diff(b[n]) as u32;
            // colours are dimmed by how see-through they are, so white is as much as there can be
            turned += a[n].abs_diff(b[3].saturating_sub(b[n])) as u32;
        }
    }
    let pixels = (a.len() / 4).max(1) as u32;
    ((same.min(turned) + outline) / 4 / pixels).min(outline * 2 / pixels + 5)
}

/// All pictures of one of the system's cursors.
fn registered(name: &str, shape: Option<usize>) -> Vec<Print> {
    let Ok(name) = CString::new(format!("com.apple.{name}")) else { return vec![] };
    let (mut size, mut hot) = (CGSize { width: 0.0, height: 0.0 }, CGPoint { x: 0.0, y: 0.0 });
    let (mut frames, mut time, mut images): (usize, f64, Ref) = (0, 0.0, std::ptr::null());
    let failed = sys::registered_cursor(sys::connection(), name.as_ptr(), &mut size, &mut hot, &mut frames, &mut time, &mut images) != 0;
    // the tiny ones are empty places that nothing was ever put in
    if failed || images.is_null() || size.width < 12.0 {
        return vec![];
    }
    let all = unsafe { Retained::from_raw(images as *mut NSArray) };
    let Some(all) = all else { return vec![] };
    // the one for Retina screens, or else the only one
    let n = all.count().min(2);
    if n == 0 {
        return vec![];
    }
    let image = std::mem::ManuallyDrop::new(Image(Retained::as_ptr(&all.objectAtIndex(n - 1)) as Ref));
    (0..frames.clamp(1, 60)).filter_map(|f| image.frame(f, frames.max(1))).map(|f| Print { px: f.small(SIDE), size, shape }).collect()
}

/// We are hiding the normal cursor, for the guard to know.
static HIDING: AtomicBool = AtomicBool::new(false);

/// macOS brought the normal cursor back by itself, as it does whenever another app comes to the front. From any thread.
pub fn slipped() -> bool {
    HIDING.load(Relaxed) && sys::cursor_visible() != 0
}

pub struct System {
    prints: Vec<Print>,
    /// The number of the cursor that was looked at last, and what it was.
    seed: i32,
    shape: Option<usize>,
    /// The number of our own picture, while that is the real cursor.
    ours: Option<i32>,
    hidden: bool,
    /// Over the Dock macOS shows the Dock's cursor and nobody else can hide it, unless they take that right over.
    dock: bool,
    /// The app in front hides the cursor itself, as games and videos do.
    absent: bool,
    asked: f64,
    ask_at: f64,
    /// It was shown to find out whether it is there, and macOS has not said so yet.
    doubt: Option<f64>,
    /// What there was to see when we last let go of the mouse.
    left: (i32, i32),
    /// A cursor with nothing on it.
    clear: Option<Retained<NSCursor>>,
    /// The cursor an app asked for, while the clear one is in its place: its number, and the number of the clear one.
    saved: Option<(Retained<NSCursor>, i32, i32)>,
}

impl System {
    pub fn new() -> Self {
        let me = sys::connection();
        // an app in the background may only touch the cursor after saying this
        let yes = NSNumber::new_bool(true);
        sys::set_property(me, me, Retained::as_ptr(&NSString::from_str("SetsCursorInBackground")) as Ref, Retained::as_ptr(&yes) as Ref);
        let prints = KNOWN.iter().flat_map(|k| registered(k.0, k.1)).collect();
        let nothing = Pixmap::new(CLEAR.0, CLEAR.1).and_then(|p| picture(&p, 1.0));
        let clear = nothing.map(|i| NSCursor::initWithImage_hotSpot(NSCursor::alloc(), &i, CGPoint { x: 0.0, y: 0.0 }));
        System {
            prints,
            seed: -1,
            shape: None,
            ours: None,
            hidden: false,
            dock: false,
            absent: false,
            asked: 0.0,
            ask_at: 0.0,
            doubt: None,
            left: (-1, 1),
            clear,
            saved: None,
        }
    }

    /// Which of our shapes stands for the cursor an app asked for. None when none of them does.
    pub fn shape(&mut self) -> Option<usize> {
        #[cfg(feature = "demo")]
        if crate::demo::on() {
            return Some(crate::demo::now().shape);
        }
        if self.dock {
            return Some(ARROW);
        }
        let seed = sys::cursor_seed();
        // while the clear one is there for a moment, the last answer still holds
        if seed != self.seed && Some(seed) != self.ours && self.saved.is_none() {
            self.ours = None;
            (self.seed, self.shape) = (seed, self.recognise());
        }
        self.shape
    }

    /// Whether an app asked for another cursor since ours was put on.
    pub fn taken_over(&self) -> bool {
        self.ours.is_some_and(|s| s != sys::cursor_seed())
    }

    /// Remembers what we let go of the mouse for, so that the same cursor is not looked at again with every movement.
    pub fn noticed(&mut self) {
        self.left = (sys::cursor_seed(), sys::cursor_visible());
    }

    pub fn changed(&self) -> bool {
        self.left != (sys::cursor_seed(), sys::cursor_visible())
    }

    fn recognise(&mut self) -> Option<usize> {
        let (px, size) = current()?;
        if is_clear(&px, size) {
            // ours was left behind, and until an app asks for another one there would be nothing to see at all
            sys::note("the clear cursor was left behind");
            NSCursor::arrowCursor().set();
            return Some(ARROW);
        }
        if let Some(found) = self.closest(&px, size) {
            return found;
        }
        let late: Vec<_> = LATE.iter().flat_map(|k| registered(k.0, k.1)).collect();
        self.prints.retain(|p| !matches!(p.shape, Some(MOVE | CELL)));
        self.prints.extend(late);
        self.closest(&px, size).flatten()
    }

    fn closest(&self, px: &[u8], size: CGSize) -> Option<Option<usize>> {
        let like = |p: &&Print| (p.size.width / p.size.height - size.width / size.height).abs() < 0.12;
        let all = self.prints.iter().filter(like).map(|p| (differs(px, &p.px), p.shape));
        all.min_by_key(|p| p.0).filter(|p| p.0 <= 9).map(|p| p.1)
    }

    pub fn hide(&mut self) {
        #[cfg(feature = "demo")]
        if crate::demo::on() {
            return;
        }
        if self.doubt.is_some() {
            return;
        }
        // some parts of macOS, such as the app switcher, bring it back
        if self.hidden && sys::cursor_visible() == 0 {
            return;
        }
        let slipped = self.hidden;
        if slipped {
            sys::show_cursor();
        }
        sys::hide_cursor();
        self.hidden = true;
        // it can look hidden for a moment before the Dock brings it back, so once it has slipped there is no need to look
        if (slipped || !sys::goes()) && !self.dock && sys::over_the_dock() {
            sys::show_cursor();
            sys::dock_override(sys::connection(), true);
            self.dock = true;
            sys::hide_cursor();
        }
        self.publish();
    }

    /// Gives the Dock its cursor back once the mouse has left it, or every other app would be stuck with it.
    pub fn leave_the_dock(&mut self) {
        if self.dock && !sys::over_the_dock() {
            self.let_go_of_the_dock();
        }
    }

    fn let_go_of_the_dock(&mut self) {
        if std::mem::take(&mut self.dock) {
            sys::dock_override(sys::connection(), false);
        }
    }

    pub fn slipped(&self) -> bool {
        self.hidden && self.doubt.is_none() && sys::cursor_visible() != 0
    }

    fn publish(&self) {
        HIDING.store(self.hidden && self.doubt.is_none(), Relaxed);
    }

    pub fn show(&mut self) {
        self.doubt = None;
        self.let_go_of_the_dock();
        self.put_back();
        if std::mem::take(&mut self.hidden) {
            sys::show_cursor();
        }
        self.publish();
    }

    /// Whether the app in front hides the cursor itself. While we hide it too nobody can tell, so now and then ours is
    /// taken back for a moment. For that moment the cursor has nothing on it, so there is never anything to see. `still` is
    /// for how long the mouse has not moved.
    pub fn absent(&mut self, now: f64, still: f64) -> bool {
        if self.dock {
            self.absent = false;
            return false;
        }
        if let Some(since) = self.doubt {
            // a busy Mac can take longer to answer, and only after a whole picture without the cursor it is surely gone
            if sys::cursor_visible() != 0 {
                (self.doubt, self.absent, self.hidden) = (None, false, true);
                sys::hide_cursor();
                self.put_back();
            } else if now - since > 0.012 {
                (self.doubt, self.absent) = (None, true);
                self.put_back();
            }
        } else if !self.hidden {
            self.absent = sys::cursor_visible() == 0;
        } else if sys::cursor_visible() != 0 {
            self.absent = false; // macOS brought it back, so it is there
        } else if now >= self.ask_at || self.absent && still == 0.0 && now - self.asked > 0.05 {
            if self.see_through() {
                sys::show_cursor();
                if sys::comes_back() {
                    self.absent = false;
                    sys::hide_cursor();
                    self.put_back();
                } else {
                    (self.hidden, self.doubt) = (false, Some(now));
                }
            }
            // the longer nothing happens, the less often
            let wait = if self.absent || self.doubt.is_some() { 0.25 } else { (still * 0.7).clamp(2.0, 30.0) };
            (self.asked, self.ask_at) = (now, now + wait);
        }
        self.publish();
        self.absent
    }

    /// Puts a cursor with nothing on it in the place of the one an app asked for. False when that cannot be done.
    fn see_through(&mut self) -> bool {
        #[allow(deprecated)]
        let (Some(clear), Some(theirs)) = (&self.clear, NSCursor::currentSystemCursor()) else { return false };
        let before = sys::cursor_seed();
        // never remember our own as the one to give back
        let theirs = if clear_is_on() { NSCursor::arrowCursor() } else { theirs };
        clear.set();
        self.saved = Some((theirs, before, sys::cursor_seed()));
        true
    }

    /// Gives the app its cursor back, unless it has asked for another one since.
    fn put_back(&mut self) {
        let Some((theirs, before, clear)) = self.saved.take() else { return };
        // macOS does not always count, and a clear one that stays is a cursor nobody can find, so the last word has a look
        let same = sys::cursor_seed() == clear;
        if same || clear_is_on() {
            if !same {
                sys::note("the number moved on, but the clear cursor was still there");
            }
            theirs.set();
            // the same one as before, so there is nothing new to look at
            if self.seed == before {
                self.seed = sys::cursor_seed();
            }
        }
    }

    pub fn in_doubt(&self) -> bool {
        self.doubt.is_some()
    }

    /// Something happened that could have hidden it: look again when the last look is this many seconds old.
    pub fn ask_soon(&mut self, after: f64) {
        self.ask_at = self.ask_at.min(self.asked + after);
    }

    pub fn ask_now(&mut self) {
        self.ask_at = 0.0;
    }

    /// Makes this picture the real cursor, until an app asks for another one.
    pub fn wear(&mut self, pic: &Pixmap, hot: (u32, u32), scale: f64) {
        let Some(image) = picture(pic, scale) else { return };
        let hot = CGPoint { x: hot.0 as f64 / scale, y: hot.1 as f64 / scale };
        NSCursor::initWithImage_hotSpot(NSCursor::alloc(), &image, hot).set();
        self.ours = Some(sys::cursor_seed());
        self.seed = -1;
    }

    /// The normal arrow, until an app asks for something else.
    pub fn undress(&mut self) {
        if self.ours.take().is_some() {
            NSCursor::arrowCursor().set();
        }
    }
}

/// A drawing as a picture for macOS, `scale` pixels to a point.
pub fn picture(pic: &Pixmap, scale: f64) -> Option<Retained<NSImage>> {
    let (w, h) = (pic.width(), pic.height());
    let image = Image::new(pic.data(), w as usize, h as usize)?;
    let size = CGSize { width: w as f64 / scale, height: h as f64 / scale };
    // SAFETY: an Image always holds a CGImage
    Some(NSImage::initWithCGImage_size(NSImage::alloc(), unsafe { &*(image.0 as *const _) }, size))
}

/// Whether the app in front has stopped answering, which is when macOS shows its spinning wheel.
pub fn hanging() -> bool {
    let mut psn = 0;
    sys::front_process(&mut psn) == 0 && sys::unresponsive(sys::connection(), &psn)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn our_clear_cursor_is_known_again() {
        let size = |width, height| CGSize { width, height };
        let (nothing, something) = (vec![0; SIDE * SIDE * 4], vec![9; SIDE * SIDE * 4]);
        assert!(is_clear(&nothing, size(7.0, 5.0)) && is_clear(&nothing, size(14.0, 10.0)));
        assert!(!is_clear(&nothing, size(16.0, 16.0)) && !is_clear(&nothing, size(1.0, 1.0)), "an app hides it on purpose");
        assert!(!is_clear(&something, size(7.0, 5.0)));
    }

    /// Touches the real cursor for less than a thousandth of a second: cargo test clear_cursor -- --ignored
    #[test]
    #[ignore]
    fn a_clear_cursor_never_stays() {
        unsafe extern "C" {
            fn NSApplicationLoad() -> bool;
        }
        unsafe { NSApplicationLoad() }; // there is no arrow before this
        NSCursor::arrowCursor();
        let mut system = System::new();
        assert!(system.see_through());
        let was_clear = clear_is_on();
        if let Some(saved) = &mut system.saved {
            saved.2 -= 1; // as if macOS had counted on by itself
        }
        system.put_back();
        let back = !clear_is_on();
        // and left behind by a Glide that was killed in that very moment
        if let Some(clear) = &system.clear {
            clear.set();
        }
        let left = clear_is_on();
        system.seed = -1;
        let shape = system.shape();
        let found = !clear_is_on();
        NSCursor::arrowCursor().set();
        assert!(was_clear && back, "{was_clear} {back}");
        assert!(left && found && shape == Some(ARROW), "{left} {found} {shape:?}");
    }

    #[test]
    fn the_cursors_of_macos_are_told_apart() {
        let prints: Vec<_> = KNOWN.iter().flat_map(|k| registered(k.0, k.1)).collect();
        assert!(prints.len() > 30, "{}", prints.len());
        let system = System { prints, ..System::new() };
        for p in &system.prints {
            assert_eq!(system.closest(&p.px, p.size), Some(p.shape));
        }
        let square = vec![255; SIDE * SIDE * 4];
        assert_eq!(system.closest(&square, CGSize { width: 32.0, height: 32.0 }), None, "an app's own cursor is left alone");
    }
}
