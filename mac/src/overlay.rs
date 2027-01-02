//! One see-through window on every screen, which the mouse never notices, with four pictures in it. Behind two things the
//! system bends the screen (see lens.rs), and it says how light it is there. We never get to see the screen ourselves.

use crate::lens::{MIDDLE, Map};
use crate::sys::{self, Image, Ref, srgb};
use objc2::Message;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, NSObject};
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::*;
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::{NSArray, NSNumber, NSString, NSValue, ns_string};
use objc2_quartz_core::{CALayer, CATransaction};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use tiny_skia::{Color, PixmapMut};

pub const FX: usize = 0;
pub const TAG: usize = 1;
pub const CURSOR: usize = 2;
pub const DOT: usize = 3;

/// How light it is under the cursor, 0 to 255.
static LIGHT: AtomicU32 = AtomicU32::new(255);
/// How many points around the tip count for that.
const PATCH: f64 = 28.0;

pub fn light() -> u32 {
    LIGHT.load(Relaxed)
}

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "GlideLight"]
    #[thread_kind = MainThreadOnly]
    struct Listener;

    impl Listener {
        #[unsafe(method(backdropLayer:didChangeLuma:))]
        fn changed(&self, _layer: &CALayer, luma: f64) {
            LIGHT.store((luma.clamp(0.0, 1.0) * 255.0) as u32, Relaxed);
            // over a video this changes all the time, but it only matters when dark turns to light
            crate::with(|app| app.light_changed());
        }
    }
);

/// The layer that shows what is behind its window, with what is needed to bend it. None on a macOS that cannot do that.
struct Lens {
    layer: Retained<CALayer>,
    map: Retained<CALayer>,
    /// What the filters are set up for, in points.
    most: f64,
}

fn backdrop() -> Option<Retained<CALayer>> {
    let class = AnyClass::get(c"CABackdropLayer")?;
    let layer: Option<Retained<CALayer>> = unsafe { msg_send![class, layer] };
    let layer = layer?;
    unsafe {
        let _: () = msg_send![&layer, setValue: &*NSNumber::new_bool(true), forKey: ns_string!("windowServerAware")];
    }
    Some(layer)
}

fn filter(kind: &str, amount: f64) -> Option<Retained<AnyObject>> {
    let class = AnyClass::get(c"CAFilter")?;
    unsafe {
        let filter: Option<Retained<AnyObject>> = msg_send![class, filterWithType: &*NSString::from_str(kind)];
        let filter = filter?;
        let set = |value: &AnyObject, key: &NSString| {
            let _: () = msg_send![&filter, setValue: value, forKey: key];
        };
        set(ns_string!("map"), ns_string!("inputSourceSublayerName"));
        set(&NSNumber::new_f64(amount), ns_string!("inputAmount"));
        let middle = CGPoint { x: MIDDLE as f64, y: MIDDLE as f64 };
        set(&NSValue::valueWithPoint(middle), ns_string!("inputOffset"));
        Some(filter)
    }
}

/// An older macOS may have these under other names, and then the glass stays a clear one.
fn can_bend() -> bool {
    use std::sync::OnceLock;
    static CAN: OnceLock<bool> = OnceLock::new();
    *CAN.get_or_init(|| {
        let Some(class) = AnyClass::get(c"CAFilter") else { return false };
        let all: Option<Retained<NSArray<NSString>>> = unsafe { msg_send![class, filterTypes] };
        all.is_some_and(|all| all.iter().any(|t| t.to_string() == "displacementMap")) && backdrop().is_some()
    })
}

impl Lens {
    fn new() -> Option<Self> {
        let layer = backdrop()?;
        let map = CALayer::new();
        map.setName(Some(ns_string!("map")));
        layer.addSublayer(&map);
        Some(Lens { layer, map, most: 0.0 })
    }

    fn tune(&mut self, most: f64) {
        if (self.most - most).abs() < 0.01 {
            return;
        }
        self.most = most;
        // red bends a little less and blue a little more, which gives the faint colour split of thick glass
        let all: Vec<_> =
            [filter("displacementMap", 2.0 * most), filter("chromaticAberrationMap", 0.1 * most)].into_iter().flatten().collect();
        unsafe {
            let _: () = msg_send![&self.layer, setFilters: &*NSArray::from_retained_slice(&all)];
        }
    }
}

fn show(layer: &CALayer, image: Option<&Image>) {
    unsafe { layer.setContents(image.map(|i| &*(i.0 as *const AnyObject))) };
}

/// One of the pictures, on one screen.
struct Pane {
    /// Holds the others, so that they move and breathe as one.
    both: Retained<CALayer>,
    art: Retained<CALayer>,
    lens: Option<Lens>,
    visible: bool,
}

impl Pane {
    fn new(root: &CALayer, bends: bool) -> Self {
        let (both, art) = (CALayer::new(), CALayer::new());
        both.setHidden(true);
        both.addSublayer(&art);
        root.addSublayer(&both);
        let lens = if bends && can_bend() { Lens::new() } else { None };
        if let Some(lens) = &lens {
            lens.layer.setHidden(true);
            both.insertSublayer_atIndex(&lens.layer, 0);
        }
        Pane { both, art, lens, visible: false }
    }

    fn hide(&mut self) {
        if std::mem::take(&mut self.visible) {
            self.both.setHidden(true);
        }
    }
}

struct Stage {
    screen: Retained<NSScreen>,
    window: Retained<NSWindow>,
    /// In points from the top left corner of the main screen.
    frame: CGRect,
    panes: [Pane; 4],
    light: Option<Retained<CALayer>>,
    visible: bool,
}

unsafe extern "C" {
    fn CGWindowLevelForKey(key: i32) -> i32;
}
const CURSOR_LEVEL: i32 = 19;

impl Stage {
    fn new(screen: &NSScreen, tall: f64, listener: &Listener, mtm: MainThreadMarker) -> Self {
        let at = screen.frame();
        let style = NSWindowStyleMask::Borderless;
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(NSWindow::alloc(mtm), at, style, NSBackingStoreType::Buffered, false)
        };
        unsafe { window.setReleasedWhenClosed(false) };
        window.setOpaque(false);
        window.setBackgroundColor(Some(&NSColor::clearColor()));
        window.setHasShadow(false);
        window.setIgnoresMouseEvents(true);
        window.setCanHide(false);
        window.setHidesOnDeactivate(false);
        window.setExcludedFromWindowsMenu(true);
        window.setAnimationBehavior(NSWindowAnimationBehavior::None);
        // or the map would be read as colours of another screen, and bend the wrong way
        window.setColorSpace(Some(&NSColorSpace::sRGBColorSpace()));
        window.setLevel(unsafe { CGWindowLevelForKey(CURSOR_LEVEL) } as isize - 1);
        window.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::Stationary
                | NSWindowCollectionBehavior::IgnoresCycle
                | NSWindowCollectionBehavior::FullScreenAuxiliary,
        );
        let view = NSView::initWithFrame(NSView::alloc(mtm), CGRect { origin: CGPoint { x: 0.0, y: 0.0 }, size: at.size });
        let root = CALayer::new();
        view.setLayer(Some(&root));
        view.setWantsLayer(true);
        window.setContentView(Some(&view));
        window.setFrame_display(at, false);

        let light = backdrop().inspect(|light| unsafe {
            let on = NSNumber::new_bool(true);
            let _: () = msg_send![light, setValue: &*on, forKey: ns_string!("captureOnly")];
            let _: () = msg_send![light, setValue: &*on, forKey: ns_string!("tracksLuma")];
            // not how often, whatever its name says, but how many seconds apart
            let _: () = msg_send![light, setValue: &*NSNumber::new_f64(0.1), forKey: ns_string!("lumaUpdateRate")];
            let _: () = msg_send![light, setDelegate: listener];
            light.setBounds(CGRect { origin: CGPoint { x: 0.0, y: 0.0 }, size: CGSize { width: PATCH, height: PATCH } });
            root.addSublayer(light);
        });
        let panes = [true, true, true, false].map(|bends| Pane::new(&root, bends));
        let frame = CGRect { origin: CGPoint { x: at.origin.x, y: tall - at.origin.y - at.size.height }, size: at.size };
        Stage { screen: screen.retain(), window, frame, panes, light, visible: false }
    }

    /// From points on the screen with y downwards to this window's own, where y goes up.
    fn inside(&self, x: f64, y: f64) -> CGPoint {
        CGPoint { x: x - self.frame.origin.x, y: self.frame.size.height - (y - self.frame.origin.y) }
    }

    fn touches(&self, x: f64, y: f64, w: f64, h: f64) -> bool {
        let (o, s) = (self.frame.origin, self.frame.size);
        x < o.x + s.width && x + w > o.x && y < o.y + s.height && y + h > o.y
    }
}

/// What was drawn last, to notice when nothing changed.
#[derive(Default)]
struct Sheet {
    fresh: Vec<u8>,
    shown: Vec<u8>,
    map: Vec<u8>,
    map_shown: Vec<u8>,
    size: (usize, usize),
    /// Where its corner was, in pixels.
    at: (i32, i32),
}

/// What to paint and where, in pixels.
pub struct Place {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    /// The point that stays put when it breathes, seen from the corner.
    pub hot: (f32, f32),
    /// How far the glass in it throws the picture, if there is any.
    pub bend: Option<f32>,
    pub opacity: f32,
}

pub struct Overlay {
    stages: Vec<Stage>,
    sheets: [Sheet; 4],
    listener: Retained<Listener>,
    /// Pixels to a point, on the screen the mouse is on, and its colours.
    pub scale: f64,
    colors: Option<Retained<AnyObject>>,
    left_out: bool,
    /// The point it was opened for last.
    opened: (f64, f64),
    /// When a window was last put on the screen.
    since: f64,
}

impl Overlay {
    pub fn new(mtm: MainThreadMarker) -> Self {
        let listener = Listener::alloc(mtm).set_ivars(());
        let listener: Retained<Listener> = unsafe { msg_send![super(listener), init] };
        let mut new = Overlay {
            stages: vec![],
            sheets: Default::default(),
            listener,
            scale: 1.0,
            colors: None,
            left_out: false,
            opened: (-1.0, -1.0),
            since: 0.0,
        };
        new.find_screens(mtm);
        new
    }

    /// Again when a screen comes or goes.
    pub fn find_screens(&mut self, mtm: MainThreadMarker) {
        self.stages.iter().for_each(|s| s.window.orderOut(None));
        let screens = NSScreen::screens(mtm);
        // the first one has the origin, and y goes up from its lower edge
        let tall = screens.iter().next().map_or(0.0, |s| s.frame().size.height);
        self.stages = screens.iter().map(|s| Stage::new(&s, tall, &self.listener, mtm)).collect();
        (self.sheets, self.opened) = (Default::default(), (-1.0, -1.0));
        let out = self.left_out;
        self.left_out = !out;
        self.leave_out_of_captures(out);
    }

    /// Makes sure the window on the screen with this point is there. The others only are while something is on them.
    pub fn open(&mut self, x: f64, y: f64) {
        // telling macOS the same thing again is work for it, too
        let quiet = self.stages.iter().all(|s| s.visible == s.touches(x, y, 0.1, 0.1));
        if std::mem::replace(&mut self.opened, (x, y)) == (x, y) && quiet {
            return;
        }
        for s in &mut self.stages {
            let wanted = s.touches(x, y, 0.1, 0.1) || s.panes.iter().any(|p| p.visible);
            if wanted != s.visible {
                s.visible = wanted;
                if wanted {
                    s.window.orderFrontRegardless();
                    self.since = sys::now();
                } else {
                    s.window.orderOut(None);
                }
            }
            if let Some(light) = s.light.as_ref().filter(|_| wanted) {
                light.setPosition(s.inside(x + PATCH * 0.3, y + PATCH * 0.4));
            }
        }
    }

    /// Long enough ago for macOS to have done it. It takes about one picture, and a busy Mac a few more.
    pub fn settled(&self, now: f64) -> bool {
        now - self.since > 0.25
    }

    /// Whether the cursor can really be seen: macOS has its window on the screen, and the picture is in it.
    pub fn there(&self) -> bool {
        self.stages.iter().any(|s| s.visible && s.panes[CURSOR].visible && sys::on_screen(s.window.windowNumber()))
    }

    /// What macOS does when it forgets a window: it is gone, and nobody says so.
    #[cfg(feature = "demo")]
    pub fn lose(&self) {
        self.stages.iter().for_each(|s| s.window.orderOut(None));
    }

    /// Takes the windows away and puts them there again, on the desktop that is in front now.
    pub fn open_again(&mut self) {
        self.since = sys::now();
        for s in self.stages.iter().filter(|s| s.visible) {
            s.window.orderOut(None);
            s.window.orderFrontRegardless();
        }
    }

    pub fn close(&mut self) {
        (0..4).for_each(|n| self.hide(n));
        for s in self.stages.iter_mut().filter(|s| s.visible) {
            s.visible = false;
            s.window.orderOut(None);
        }
    }

    pub fn hide(&mut self, which: usize) {
        self.stages.iter_mut().for_each(|s| s.panes[which].hide());
    }

    /// Lets `draw` fill a clear picture, then shows it.
    pub fn paint(&mut self, which: usize, at: Place, draw: impl FnOnce(&mut PixmapMut)) {
        if at.w < 1 || at.h < 1 {
            return;
        }
        let (w, h) = (at.w as usize, at.h as usize);
        let sheet = &mut self.sheets[which];
        sheet.fresh.resize(w * h * 4, 0);
        let Some(mut pic) = PixmapMut::from_bytes(&mut sheet.fresh, w as u32, h as u32) else { return };
        pic.fill(Color::TRANSPARENT);
        if let Some(most) = at.bend {
            let map = Map { corner: (at.x, at.y), size: (w, h), most, px: std::mem::take(&mut sheet.map) };
            sheet.map = map.record(|| draw(&mut pic)).px;
        } else {
            draw(&mut pic);
        }
        let same_size = sheet.size == (w, h);
        // a map is no picture: its numbers have to arrive as they are, so they are given as the screen's own colours
        let map = |px: &[u8]| Image::with(px, w, h, self.colors.as_ref().map_or(srgb(), |c| Retained::as_ptr(c) as Ref));
        let image = if same_size && sheet.fresh == sheet.shown { None } else { Image::new(&sheet.fresh, w, h) };
        let bent = if at.bend.is_none() || same_size && sheet.map == sheet.map_shown { None } else { map(&sheet.map) };
        if image.is_some() {
            std::mem::swap(&mut sheet.fresh, &mut sheet.shown);
        }
        if bent.is_some() {
            sheet.map_shown.clone_from(&sheet.map);
        }
        (sheet.size, sheet.at) = ((w, h), (at.x, at.y));

        let k = self.scale;
        let (x, y, wide, tall) = (at.x as f64 / k, at.y as f64 / k, at.w as f64 / k, at.h as f64 / k);
        for s in &mut self.stages {
            if !s.touches(x, y, wide, tall) {
                s.panes[which].hide();
                continue;
            }
            let corner = s.inside(x, y + tall);
            let pane = &mut s.panes[which];
            // another screen may have missed the last few pictures
            let new = !std::mem::replace(&mut pane.visible, true);
            let whole = CGRect { origin: CGPoint { x: 0.0, y: 0.0 }, size: CGSize { width: wide, height: tall } };
            let hot = CGPoint { x: at.hot.0 as f64 / at.w as f64, y: 1.0 - at.hot.1 as f64 / at.h as f64 };
            if new || !same_size {
                pane.both.setBounds(whole);
                pane.art.setFrame(whole);
            }
            pane.both.setAnchorPoint(hot);
            pane.both.setPosition(CGPoint { x: corner.x + hot.x * wide, y: corner.y + hot.y * tall });
            match &image {
                Some(image) => show(&pane.art, Some(image)),
                None if new => show(&pane.art, Image::new(&sheet.shown, w, h).as_ref()),
                None => {}
            }
            if let Some(lens) = &mut pane.lens {
                if let Some(most) = at.bend {
                    lens.tune(most as f64 / k);
                    if new || !same_size {
                        lens.layer.setFrame(whole);
                        lens.map.setFrame(whole);
                    }
                    match &bent {
                        Some(image) => show(&lens.map, Some(image)),
                        None if new => show(&lens.map, map(&sheet.map_shown).as_ref()),
                        None => {}
                    }
                }
                lens.layer.setHidden(at.bend.is_none());
            }
            pane.both.setOpacity(at.opacity);
            pane.both.setAffineTransform(objc2_core_foundation::CGAffineTransform { a: 1.0, b: 0.0, c: 0.0, d: 1.0, tx: 0.0, ty: 0.0 });
            if new {
                pane.both.setHidden(false);
            }
        }
    }

    /// Moves a picture to another corner as it is, which costs next to nothing.
    pub fn slide(&mut self, which: usize, x: i32, y: i32) {
        let sheet = &mut self.sheets[which];
        let (dx, dy) = ((x - sheet.at.0) as f64 / self.scale, (y - sheet.at.1) as f64 / self.scale);
        sheet.at = (x, y);
        for pane in self.stages.iter_mut().map(|s| &s.panes[which]).filter(|p| p.visible) {
            let at = pane.both.position();
            pane.both.setPosition(CGPoint { x: at.x + dx, y: at.y - dy });
        }
    }

    /// Where the corner of a picture is, in pixels.
    pub fn corner(&self, which: usize) -> (i32, i32) {
        self.sheets[which].at
    }

    /// Swells the cursor around its tip without drawing it again.
    pub fn swell(&mut self, by: f64) {
        let k = 1.0 + by;
        let t = objc2_core_foundation::CGAffineTransform { a: k, b: 0.0, c: 0.0, d: k, tx: 0.0, ty: 0.0 };
        self.stages.iter().map(|s| &s.panes[CURSOR]).filter(|p| p.visible).for_each(|p| p.both.setAffineTransform(t));
    }

    /// Keeps Glide out of everything that reads the screen: screenshots and recordings.
    pub fn leave_out_of_captures(&mut self, out: bool) {
        if std::mem::replace(&mut self.left_out, out) != out {
            let kind = if out { NSWindowSharingType::None } else { NSWindowSharingType::ReadOnly };
            self.stages.iter().for_each(|s| s.window.setSharingType(kind));
        }
    }

    /// The screen around a point: left, top, right, bottom in points. And how many pixels a point has there.
    pub fn screen(&self, x: f64, y: f64) -> ([f64; 4], f64) {
        let near = |s: &&Stage| {
            let (o, z) = (s.frame.origin, s.frame.size);
            let out = |v: f64, lo: f64, hi: f64| (lo - v).max(v - hi).max(0.0);
            (out(x, o.x, o.x + z.width) + out(y, o.y, o.y + z.height)) as i64
        };
        let Some(s) = self.stages.iter().min_by_key(near) else { return ([0.0, 0.0, 1.0, 1.0], 1.0) };
        let (o, z) = (s.frame.origin, s.frame.size);
        ([o.x, o.y, o.x + z.width, o.y + z.height], s.window.backingScaleFactor())
    }

    /// The screen with this point, as macOS knows it. From now on the glass is made for that one.
    pub fn take_screen(&mut self, x: f64, y: f64) -> Option<Retained<NSScreen>> {
        let screen = self.stages.iter().find(|s| s.touches(x, y, 0.1, 0.1)).or(self.stages.first())?.screen.clone();
        // as a plain object, which a CGColorSpace is as well
        let space = screen.colorSpace()?;
        self.colors = unsafe {
            let space: *mut AnyObject = msg_send![&space, CGColorSpace];
            Retained::retain(space)
        };
        Some(screen)
    }
}

/// Changes layers without the soft fades that macOS would add to every one of them.
pub fn at_once(change: impl FnOnce()) {
    CATransaction::begin();
    CATransaction::setDisableActions(true);
    change();
    CATransaction::commit();
}
