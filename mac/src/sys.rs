//! The parts of macOS that have no Rust names yet. Anything Apple does not document is looked up while running, so that a
//! macOS without it costs one feature and not the whole app.
#![allow(non_upper_case_globals, dead_code)] // the settings window uses very little of it

use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use std::ffi::{CString, c_char, c_void};
use std::sync::OnceLock;

pub type Ref = *const c_void;

unsafe extern "C" {
    fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
    pub fn CFRelease(what: Ref);
    fn CGEventCreate(source: Ref) -> Ref;
    fn CGEventGetLocation(event: Ref) -> CGPoint;
    fn CGEventSourceSecondsSinceLastEventType(state: i32, kind: u32) -> f64;
    fn CGEventSourceCounterForEventType(state: i32, kind: u32) -> u32;
    fn CGDisplayHideCursor(display: u32) -> i32;
    fn CGDisplayShowCursor(display: u32) -> i32;
    fn CGMainDisplayID() -> u32;
    pub fn CACurrentMediaTime() -> f64;
    fn CFDataCreate(allocator: Ref, bytes: *const u8, len: isize) -> Ref;
    fn CGDataProviderCreateWithCFData(data: Ref) -> Ref;
    fn CGColorSpaceCreateWithName(name: Ref) -> Ref;
    static kCGColorSpaceSRGB: Ref;
    #[allow(clippy::too_many_arguments)]
    fn CGImageCreate(
        w: usize,
        h: usize,
        bits: usize,
        bits_px: usize,
        row: usize,
        space: Ref,
        info: u32,
        provider: Ref,
        decode: *const f64,
        smooth: bool,
        intent: i32,
    ) -> Ref;
    fn CGBitmapContextCreate(data: *mut u8, w: usize, h: usize, bits: usize, row: usize, space: Ref, info: u32) -> Ref;
    fn CGContextDrawImage(context: Ref, rect: CGRect, image: Ref);
    fn CGContextSetInterpolationQuality(context: Ref, quality: i32);
    fn CGImageCreateWithImageInRect(image: Ref, rect: CGRect) -> Ref;
    fn CGImageGetWidth(image: Ref) -> usize;
    fn CGImageGetHeight(image: Ref) -> usize;
    fn IOPMCopyAssertionsStatus(out: *mut Ref) -> i32;
    fn CGSessionCopyCurrentDictionary() -> Ref;
    fn CGEventSourceFlagsState(state: i32) -> u64;
    fn CGDisplayIsAsleep(display: u32) -> i32;
}

/// The address of a function that may not be there.
fn find(name: &str) -> usize {
    let name = CString::new(name).unwrap_or_default();
    unsafe { dlsym(-2isize as *mut c_void, name.as_ptr()) as usize }
}

macro_rules! private {
    ($rust:ident = $name:ident($($a:ident: $t:ty),*) -> $r:ty, or $other:expr) => {
        pub fn $rust($($a: $t),*) -> $r {
            static AT: OnceLock<usize> = OnceLock::new();
            match *AT.get_or_init(|| find(stringify!($name))) {
                0 => $other,
                // SAFETY: the signature is the one the system library has
                at => unsafe { std::mem::transmute::<usize, unsafe extern "C" fn($($t),*) -> $r>(at)($($a),*) },
            }
        }
    };
}

private!(connection = CGSMainConnectionID() -> i32, or 0);
private!(set_property = CGSSetConnectionProperty(a: i32, b: i32, key: Ref, value: Ref) -> i32, or -1);
private!(cursor_seed = CGSCurrentCursorSeed() -> i32, or 0);
private!(really_visible = CGCursorIsVisible() -> i32, or 1);
pub fn cursor_visible() -> i32 {
    #[cfg(feature = "demo")]
    if crate::demo::on() {
        return 1;
    }
    really_visible()
}

/// Whether the cursor is there after it was shown again. It takes macOS about a tenth of a millisecond to say so, and when
/// it has not after one, somebody else is hiding it as well.
pub fn comes_back() -> bool {
    let start = std::time::Instant::now();
    while cursor_visible() == 0 {
        if start.elapsed().as_micros() > 1000 {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_micros(15));
    }
    true
}

/// Whether the cursor is gone after it was hidden, see `comes_back`.
pub fn goes() -> bool {
    let start = std::time::Instant::now();
    while cursor_visible() != 0 {
        if start.elapsed().as_micros() > 1000 {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_micros(15));
    }
    true
}

/// Whether the mouse is over the Dock, or something else that belongs to it, such as Mission Control.
pub fn over_the_dock() -> bool {
    use objc2_foundation::{NSArray, NSDictionary, NSString, ns_string};
    thread_local!(static LAST: std::cell::Cell<(isize, bool)> = const { std::cell::Cell::new((0, false)) });
    unsafe extern "C" {
        fn CGWindowListCopyWindowInfo(option: u32, relative: u32) -> *mut NSArray<NSDictionary<NSString, NSString>>;
    }
    const ONLY_THIS_ONE: u32 = 8;
    let Some(mtm) = objc2::MainThreadMarker::new() else { return false };
    let at = objc2_app_kit::NSEvent::mouseLocation();
    let window = objc2_app_kit::NSWindow::windowNumberAtPoint_belowWindowWithWindowNumber(at, 0, mtm);
    let (known, was) = LAST.get();
    if window == known {
        return was;
    }
    let all = unsafe { objc2::rc::Retained::from_raw(CGWindowListCopyWindowInfo(ONLY_THIS_ONE, window as u32)) };
    let owner = all.and_then(|a| a.firstObject()).and_then(|w| w.objectForKey(ns_string!("kCGWindowOwnerName")));
    let is = owner.is_some_and(|n| n.to_string() == "Dock");
    LAST.set((window, is));
    is
}

/// Whether macOS really has this window on the screen now, whatever the window itself believes.
pub fn on_screen(window: isize) -> bool {
    use objc2_foundation::{NSArray, NSDictionary, NSNumber, NSString, ns_string};
    unsafe extern "C" {
        fn CGWindowListCopyWindowInfo(option: u32, relative: u32) -> *mut NSArray<NSDictionary<NSString, NSString>>;
    }
    const ONLY_THIS_ONE: u32 = 8;
    let all = unsafe { objc2::rc::Retained::from_raw(CGWindowListCopyWindowInfo(ONLY_THIS_ONE, window as u32)) };
    let on = all.and_then(|a| a.firstObject()).and_then(|w| w.objectForKey(ns_string!("kCGWindowIsOnscreen")));
    // SAFETY: this one is a number and not a text
    on.is_some_and(|n| unsafe { objc2::rc::Retained::cast_unchecked::<NSNumber>(n) }.boolValue())
}

/// Writes down that something went wrong and was put right, in ~/Library/Logs/Glide.log. It is rare, and says nothing
/// about what anybody was doing.
pub fn note(what: &str) {
    use std::io::Write;
    let Some(home) = std::env::var_os("HOME") else { return };
    let file = std::path::Path::new(&home).join("Library/Logs/Glide.log");
    let full = std::fs::metadata(&file).is_ok_and(|m| m.len() > 64 * 1024);
    let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |t| t.as_secs());
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).write(true).append(!full).truncate(full).open(file) {
        _ = writeln!(file, "{at} {what}");
    }
}

/// Which buttons are down, one bit for each.
pub fn buttons() -> usize {
    #[cfg(feature = "demo")]
    if crate::demo::on() {
        return crate::demo::now().buttons;
    }
    objc2_app_kit::NSEvent::pressedMouseButtons()
}

private!(dock_override = SLSSetDockCursorOverride(a: i32, on: bool) -> i32, or -1);
private!(cursor_scale = CGSGetCursorScale(a: i32, out: *mut f32) -> i32, or -1);
private!(registered_cursor = CGSCopyRegisteredCursorImages(
    a: i32, name: *const c_char, size: *mut CGSize, hot: *mut CGPoint, frames: *mut usize, time: *mut f64, images: *mut Ref) -> i32, or -1);
private!(front_process = GetFrontProcess(psn: *mut u64) -> i32, or -1);
private!(unresponsive = CGSEventIsAppUnresponsive(a: i32, psn: *const u64) -> bool, or false);

/// The pointer size chosen in System Settings, 1 when it is normal.
pub fn pointer_scale() -> f32 {
    let mut scale = 1.0;
    if cursor_scale(connection(), &mut scale) == 0 { scale.clamp(0.5, 4.0) } else { 1.0 }
}

/// Where the mouse is, in points from the top left corner of the main screen.
pub fn mouse() -> CGPoint {
    #[cfg(feature = "demo")]
    if crate::demo::on() {
        return crate::demo::mouse();
    }
    unsafe {
        let event = CGEventCreate(std::ptr::null());
        if event.is_null() {
            return CGPoint { x: 0.0, y: 0.0 };
        }
        let at = CGEventGetLocation(event);
        CFRelease(event);
        at
    }
}

const SESSION: i32 = 0;
const KEY_DOWN: u32 = 10;
/// Seconds since a key was last pressed. Which one it was is never known here.
pub fn since_key() -> f64 {
    unsafe { CGEventSourceSecondsSinceLastEventType(SESSION, KEY_DOWN) }
}

/// How many key presses there were. Only goes up.
pub fn keys() -> u32 {
    unsafe { CGEventSourceCounterForEventType(SESSION, KEY_DOWN) }
}

/// Seconds since the mouse last moved, clicked or scrolled.
pub fn since_mouse() -> f64 {
    #[cfg(feature = "demo")]
    if crate::demo::on() {
        return crate::demo::since_mouse();
    }
    // moved, left right and other dragged, down and up, wheel
    let all = [5, 6, 7, 27, 1, 2, 3, 4, 25, 26, 22];
    all.iter().map(|&kind| unsafe { CGEventSourceSecondsSinceLastEventType(SESSION, kind) }).fold(f64::MAX, f64::min)
}

/// How many presses of any mouse button there were. Only goes up.
pub fn clicks() -> u32 {
    #[cfg(feature = "demo")]
    if crate::demo::on() {
        return crate::demo::clicks();
    }
    [1, 3, 25].iter().map(|&kind| unsafe { CGEventSourceCounterForEventType(SESSION, kind) }).fold(0, u32::wrapping_add)
}

/// How often fingers swiped to another desktop or to Mission Control. Only goes up.
pub fn swipes() -> u32 {
    const DOCK_SWIPE: u32 = 30;
    unsafe { CGEventSourceCounterForEventType(SESSION, DOCK_SWIPE) }
}

/// Command or Control is held, as for nearly everything that brings another app or desktop to the front.
pub fn switching_keys() -> bool {
    const COMMAND_OR_CONTROL: u64 = 0x10_0000 | 0x4_0000;
    unsafe { CGEventSourceFlagsState(SESSION) & COMMAND_OR_CONTROL != 0 }
}

pub fn hide_cursor() {
    #[cfg(feature = "demo")]
    if crate::demo::on() {
        return ();
    }
    unsafe { CGDisplayHideCursor(CGMainDisplayID()) };
}

pub fn show_cursor() {
    #[cfg(feature = "demo")]
    if crate::demo::on() {
        return ();
    }
    unsafe { CGDisplayShowCursor(CGMainDisplayID()) };
}

/// Seconds since the Mac started, for everything that is drawn.
pub fn now() -> f64 {
    unsafe { CACurrentMediaTime() }
}

/// Something keeps the screen awake, which is what playing a video does.
pub fn video_playing() -> bool {
    use objc2_foundation::{NSDictionary, NSNumber, NSString, ns_string};
    unsafe {
        let mut all: Ref = std::ptr::null();
        if IOPMCopyAssertionsStatus(&mut all) != 0 || all.is_null() {
            return false;
        }
        let found = {
            let all = &*(all as *const NSDictionary<NSString, NSNumber>);
            let on = |name: &NSString| all.objectForKey(name).is_some_and(|n| n.intValue() > 0);
            on(ns_string!("PreventUserIdleDisplaySleep")) || on(ns_string!("NoDisplaySleepAssertion"))
        };
        CFRelease(all);
        found
    }
}

/// The lock screen is up, or the screen is asleep. macOS says when that changes, and this is for the moment we start.
pub fn locked() -> bool {
    use objc2_foundation::{NSDictionary, NSNumber, NSString, ns_string};
    unsafe {
        let session = CGSessionCopyCurrentDictionary();
        if session.is_null() {
            return false;
        }
        let locked = {
            let session = &*(session as *const NSDictionary<NSString, NSNumber>);
            session.objectForKey(ns_string!("CGSSessionScreenIsLocked")).is_some_and(|n| n.boolValue())
        };
        CFRelease(session);
        locked || CGDisplayIsAsleep(CGMainDisplayID()) != 0
    }
}

pub fn srgb() -> Ref {
    static SPACE: OnceLock<usize> = OnceLock::new();
    *SPACE.get_or_init(|| unsafe { CGColorSpaceCreateWithName(kCGColorSpaceSRGB) as usize }) as Ref
}

const PREMULTIPLIED_LAST: u32 = 1;

/// A CGImage that is released when it goes.
pub struct Image(pub Ref);

impl Drop for Image {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { CFRelease(self.0) };
        }
    }
}

impl Image {
    /// From RGBA pixels, already dimmed by their transparency.
    pub fn new(px: &[u8], w: usize, h: usize) -> Option<Self> {
        Self::with(px, w, h, srgb())
    }

    /// The same with colours that are meant for one screen.
    pub fn with(px: &[u8], w: usize, h: usize, space: Ref) -> Option<Self> {
        if w == 0 || h == 0 || px.len() < w * h * 4 {
            return None;
        }
        unsafe {
            let data = CFDataCreate(std::ptr::null(), px.as_ptr(), (w * h * 4) as isize);
            let provider = CGDataProviderCreateWithCFData(data);
            CFRelease(data);
            let image = CGImageCreate(w, h, 8, 32, w * 4, space, PREMULTIPLIED_LAST, provider, std::ptr::null(), false, 0);
            CFRelease(provider);
            (!image.is_null()).then_some(Image(image))
        }
    }

    pub fn size(&self) -> (usize, usize) {
        unsafe { (CGImageGetWidth(self.0), CGImageGetHeight(self.0)) }
    }

    /// One of `of` pictures that lie below each other.
    pub fn frame(&self, n: usize, of: usize) -> Option<Self> {
        let (w, h) = self.size();
        let tall = h / of.max(1);
        let rect = CGRect { origin: CGPoint { x: 0.0, y: (n * tall) as f64 }, size: CGSize { width: w as f64, height: tall as f64 } };
        let image = unsafe { CGImageCreateWithImageInRect(self.0, rect) };
        (!image.is_null()).then_some(Image(image))
    }

    /// Squeezed into `side` by `side` RGBA pixels.
    pub fn small(&self, side: usize) -> Vec<u8> {
        let mut px = vec![0u8; side * side * 4];
        unsafe {
            let context = CGBitmapContextCreate(px.as_mut_ptr(), side, side, 8, side * 4, srgb(), PREMULTIPLIED_LAST);
            if !context.is_null() {
                CGContextSetInterpolationQuality(context, 3);
                let size = CGSize { width: side as f64, height: side as f64 };
                CGContextDrawImage(context, CGRect { origin: CGPoint { x: 0.0, y: 0.0 }, size }, self.0);
                CFRelease(context);
            }
        }
        px
    }
}
