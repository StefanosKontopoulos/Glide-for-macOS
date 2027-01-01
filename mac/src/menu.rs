//! The icon in the menu bar, its menu, and the keyboard shortcuts.

use crate::{App, is, settings, sys, with};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::*;
use objc2_foundation::{NSNotification, NSObjectProtocol, NSString, NSURL, ns_string};
use settings::get;
use std::cell::{Cell, OnceCell};
use std::ffi::c_void;
use tiny_skia::{FillRule, Path, PathBuilder, Pixmap, Stroke, Transform};

const TOGGLE: isize = 1;
const QUIT: isize = 2;
const SETTINGS: isize = 3;
const FOCUS: isize = 4;
const CONTRAST: isize = 5;
const NEWER: isize = 6;
const FEEL: isize = 10;
const MATERIAL: isize = 20;
/// Menu numbers for sizes are this plus the percentage.
const PERCENT: isize = 1000;
const SIZES: [u32; 5] = [75, 100, 150, 200, 300];

thread_local! {
    static ITEM: OnceCell<(Retained<NSStatusItem>, Retained<Hand>)> = const { OnceCell::new() };
    /// The menu is open, and while it is macOS tells us nothing about the mouse.
    static OPEN: Cell<bool> = const { Cell::new(false) };
}

pub fn is_open() -> bool {
    OPEN.get()
}

define_class!(
    /// Everything that macOS calls us for.
    #[unsafe(super(NSObject))]
    #[name = "GlideHand"]
    #[thread_kind = MainThreadOnly]
    pub struct Hand;

    unsafe impl NSObjectProtocol for Hand {}

    unsafe impl NSApplicationDelegate for Hand {
        #[unsafe(method(applicationShouldHandleReopen:hasVisibleWindows:))]
        fn opened_again(&self, _app: &NSApplication, _windows: bool) -> bool {
            crate::panel("window"); // they are looking for the window
            false
        }
        #[unsafe(method(applicationWillTerminate:))]
        fn leaving(&self, _: &NSNotification) {
            with(|app| app.rest());
        }
    }

    impl Hand {
        #[unsafe(method(clicked:))]
        fn clicked(&self, _: Option<&AnyObject>) {
            clicked(MainThreadMarker::from(self));
        }
        #[unsafe(method(picked:))]
        fn picked(&self, item: &NSMenuItem) {
            picked(item.tag());
        }
        #[unsafe(method(frame:))]
        fn frame(&self, link: &AnyObject) {
            let at: f64 = unsafe { msg_send![link, targetTimestamp] };
            with(|app| app.frame(at));
        }
        #[unsafe(method(screens:))]
        fn screens(&self, _: Option<&AnyObject>) {
            with(|app| app.screens_changed());
        }
        /// The lock screen, another user, or a screen that sleeps: nothing of us may be in the way there.
        #[unsafe(method(away:))]
        fn away(&self, _: Option<&AnyObject>) {
            with(|app| app.away(true));
        }
        #[unsafe(method(back:))]
        fn back(&self, _: Option<&AnyObject>) {
            with(|app| app.away(false));
        }
        /// Another app came to the front, or another desktop: that is when macOS brings the normal cursor back.
        #[unsafe(method(switched:))]
        fn switched(&self, _: Option<&AnyObject>) {
            with(|app| app.watch(1.2));
        }
        #[unsafe(method(language:))]
        fn language(&self, _: Option<&AnyObject>) {
            crate::sense::read_language();
            crate::stir();
        }
    }
);

impl Hand {
    pub fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(());
        unsafe { msg_send![super(this), init] }
    }
}

fn path(points: &str) -> Option<Path> {
    let mut pb = PathBuilder::new();
    let mut t = points.split_whitespace();
    while let Some(cmd) = t.next() {
        let mut n = || t.next().and_then(|n| n.parse::<f32>().ok()).unwrap_or_default();
        match cmd {
            "M" => pb.move_to(n(), n()),
            "L" => pb.line_to(n(), n()),
            "Q" => pb.quad_to(n(), n(), n(), n()),
            _ => pb.close(),
        }
    }
    pb.finish()
}

/// Our arrow with the curve it glides along: filled while Glide is on, and only its outline while it is off.
fn icon(on: bool) -> Option<Retained<NSImage>> {
    const POINTS: f32 = 18.0;
    const K: f32 = 4.0;
    let arrow = path(
        "M 3 0 Q 4.6 0 6 1.3 L 22 16.2 Q 25.6 20.2 20.6 20.7 L 14.2 21.2 Q 11.8 21.4 10.2 23.2 L 6 27.8 Q 2.2 31 1.6 26 L 0 3.4 Q -.2 0 3 0 Z",
    )?;
    let trail = path("M 36 36 Q 35 25.5 19 27.5")?;
    let mut pic = Pixmap::new((POINTS * K) as u32, (POINTS * K) as u32)?;
    let paint = crate::shape::solid(crate::shape::rgba(0, 0, 0, 1.0));
    let fit = Transform::from_scale(K * 0.43, K * 0.43).pre_translate(2.6, 2.4);
    let line =
        |width: f32| Stroke { width, line_cap: tiny_skia::LineCap::Round, line_join: tiny_skia::LineJoin::Round, ..Stroke::default() };
    if on {
        pic.fill_path(&arrow, &paint, FillRule::Winding, fit, None);
        pic.stroke_path(&arrow, &paint, &line(1.2), fit, None);
        pic.stroke_path(&trail, &paint, &line(3.2), fit, None);
    } else {
        pic.stroke_path(&arrow, &paint, &line(2.6), fit, None);
    }
    let image = crate::cursor::picture(&pic, K as f64)?;
    image.setTemplate(true); // light or dark, whatever the menu bar needs
    Some(image)
}

/// Puts the icon into the menu bar.
pub fn start(hand: Retained<Hand>, mtm: MainThreadMarker) {
    let item = NSStatusBar::systemStatusBar().statusItemWithLength(NSSquareStatusItemLength);
    if let Some(button) = item.button(mtm) {
        unsafe {
            button.setTarget(Some(&hand));
            button.setAction(Some(sel!(clicked:)));
        }
        button.sendActionOn(NSEventMask::LeftMouseUp | NSEventMask::RightMouseUp);
    }
    item.setAutosaveName(Some(ns_string!("Glide")));
    ITEM.with(|i| _ = i.set((item, hand)));
    refresh(mtm);
}

/// Shows whether Glide is on.
pub fn refresh(mtm: MainThreadMarker) {
    ITEM.with(|i| {
        if let Some(button) = i.get().and_then(|i| i.0.button(mtm)) {
            let on = is(settings::ON);
            button.setImage(icon(on).as_deref());
            button.setToolTip(Some(if on {
                ns_string!("Glide is on. Right-click for the menu, Option-click to switch it off")
            } else {
                ns_string!("Glide is off. Option-click to switch it on")
            }));
        }
    });
}

/// The middle of the icon and the lower edge of the menu bar, in points from the top left corner of the main screen.
pub fn place(mtm: MainThreadMarker) -> Option<(f64, f64)> {
    let window = ITEM.with(|i| i.get().and_then(|i| i.0.button(mtm)).and_then(|b| b.window()))?;
    let screens = NSScreen::screens(mtm);
    let tall = screens.iter().next()?.frame().size.height;
    let at = window.frame();
    let x = at.origin.x + at.size.width / 2.0;
    // while the menu bar is hidden, or too full, the icon is somewhere off the screen
    let in_a_bar = |f: objc2_core_foundation::CGRect| {
        x > f.origin.x && x < f.origin.x + f.size.width && (f.origin.y + f.size.height - at.origin.y - at.size.height).abs() < 12.0
    };
    screens.iter().any(|s| in_a_bar(s.frame())).then_some((x, tall - at.origin.y))
}

fn clicked(mtm: MainThreadMarker) {
    let event = NSApplication::sharedApplication(mtm).currentEvent();
    let keys = NSEvent::modifierFlags_class();
    let right = event.is_some_and(|e| e.r#type() == NSEventType::RightMouseUp) || keys.contains(NSEventModifierFlags::Control);
    if keys.contains(NSEventModifierFlags::Option) {
        crate::toggle();
    } else if right {
        open(mtm);
    } else {
        crate::panel("open");
    }
}

fn open(mtm: MainThreadMarker) {
    let Some((item, hand)) = ITEM.with(|i| i.get().cloned()) else { return };
    let menu = build(&hand, mtm);
    item.setMenu(Some(&menu));
    OPEN.set(true);
    crate::stir();
    if let Some(button) = item.button(mtm) {
        unsafe { button.performClick(None) }; // returns when the menu is closed
    }
    OPEN.set(false);
    item.setMenu(None);
}

fn build(hand: &Hand, mtm: MainThreadMarker) -> Retained<NSMenu> {
    let menu = NSMenu::new(mtm);
    menu.setAutoenablesItems(false);
    let add = |to: &NSMenu, name: &str, tag: isize, ticked: bool, key: &str| {
        let item = unsafe {
            let (name, key) = (NSString::from_str(name), NSString::from_str(key));
            NSMenuItem::initWithTitle_action_keyEquivalent(NSMenuItem::alloc(mtm), &name, Some(sel!(picked:)), &key)
        };
        item.setKeyEquivalentModifierMask(NSEventModifierFlags::Control | NSEventModifierFlags::Option);
        item.setTag(tag);
        item.setState(if ticked { NSControlStateValueOn } else { NSControlStateValueOff });
        unsafe { item.setTarget(Some(hand)) };
        to.addItem(&item);
        item
    };
    let line = || menu.addItem(&NSMenuItem::separatorItem(mtm));
    // names the shortcut only when it works
    let key = |switch: usize, key: &'static str| if is(settings::SHORTCUTS) && is(switch) { key } else { "" };
    if let Some(version) = crate::newer() {
        add(&menu, &format!("Glide {version} is out…"), NEWER, false, "");
        line();
    }
    add(&menu, "Glide cursor", TOGGLE, is(settings::ON), key(settings::KEY_GLIDE, "g"));
    let left = with(|app| app.focus_left()).flatten();
    let focus = match left {
        Some(s) => format!("Stop focus time ({}:{:02} left)", s / 60, s % 60),
        None => "Start focus time".into(),
    };
    add(&menu, &focus, FOCUS, false, key(settings::KEY_FOCUS, "f"));
    line();
    for (i, name) in ["Glass", "Metal", "Ink", "Clay", "Custom"].into_iter().enumerate() {
        add(&menu, name, MATERIAL + i as isize, !is(settings::CONTRAST) && get(settings::MATERIAL) as usize == i, "");
    }
    add(&menu, "High contrast", CONTRAST, is(settings::CONTRAST), "");
    line();
    for (i, name) in ["Crisp", "Smooth", "Liquid"].into_iter().enumerate() {
        add(&menu, name, FEEL + i as isize, get(settings::FEEL) as usize == i, "");
    }
    line();
    let sizes = NSMenu::new(mtm);
    sizes.setAutoenablesItems(false);
    for percent in SIZES {
        add(&sizes, &format!("{percent}%"), PERCENT + percent as isize, get(settings::SIZE) == percent, "");
    }
    add(&menu, "Size", 0, false, "").setSubmenu(Some(&sizes));
    line();
    let settings = add(&menu, "Settings…", SETTINGS, false, ",");
    settings.setKeyEquivalentModifierMask(NSEventModifierFlags::Command);
    let quit = add(&menu, "Quit Glide", QUIT, false, "q");
    quit.setKeyEquivalentModifierMask(NSEventModifierFlags::Command);
    menu
}

fn picked(what: isize) {
    match what {
        SETTINGS => crate::panel("window"),
        TOGGLE => crate::toggle(),
        FOCUS => _ = with(App::flip_focus),
        CONTRAST => crate::change(settings::CONTRAST, !is(settings::CONTRAST) as u32),
        NEWER => open_page(crate::RELEASES),
        QUIT => crate::quit(),
        p if p >= PERCENT => crate::change(settings::SIZE, (p - PERCENT) as u32),
        p if p >= MATERIAL => crate::change(settings::MATERIAL, (p - MATERIAL) as u32),
        p if p >= FEEL => crate::change(settings::FEEL, (p - FEEL) as u32),
        _ => {}
    }
}

fn open_page(url: &str) {
    if let Some(url) = NSURL::URLWithString(&NSString::from_str(url)) {
        NSWorkspace::sharedWorkspace().openURL(&url);
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct KeyId {
    signature: u32,
    id: u32,
}
#[repr(C)]
struct EventKind {
    class: u32,
    kind: u32,
}
type Pressed = unsafe extern "C" fn(sys::Ref, sys::Ref, *mut c_void) -> i32;
unsafe extern "C" {
    fn GetApplicationEventTarget() -> sys::Ref;
    fn InstallEventHandler(target: sys::Ref, heard: Pressed, n: u32, kinds: *const EventKind, with: *mut c_void, out: *mut sys::Ref)
    -> i32;
    fn RegisterEventHotKey(key: u32, modifiers: u32, id: KeyId, target: sys::Ref, options: u32, out: *mut sys::Ref) -> i32;
    fn UnregisterEventHotKey(key: sys::Ref) -> i32;
    fn GetEventParameter(
        event: sys::Ref,
        name: u32,
        kind: u32,
        actual: *mut u32,
        size: u32,
        actual_size: *mut u32,
        out: *mut c_void,
    ) -> i32;
}

const KEYBOARD: u32 = u32::from_be_bytes(*b"keyb");
const PRESSED: u32 = 5;
const DIRECT_OBJECT: u32 = u32::from_be_bytes(*b"----");
const HOT_KEY_ID: u32 = u32::from_be_bytes(*b"hkid");
const CONTROL_OPTION: u32 = 0x1000 | 0x0800;

/// What the keys are called on a US keyboard; their place is what counts.
const KEYS: [(u32, usize); 5] = [
    (5, settings::KEY_GLIDE), // G
    (24, settings::KEY_SIZE), // =, which has the plus
    (27, settings::KEY_SIZE), // -
    (3, settings::KEY_FOCUS), // F
    (46, settings::KEY_MIC),  // M
];

unsafe extern "C" fn pressed(_: sys::Ref, event: sys::Ref, _: *mut c_void) -> i32 {
    let mut key = KeyId::default();
    let size = size_of::<KeyId>() as u32;
    let out = &mut key as *mut KeyId as *mut c_void;
    if unsafe { GetEventParameter(event, DIRECT_OBJECT, HOT_KEY_ID, std::ptr::null_mut(), size, std::ptr::null_mut(), out) } == 0 {
        match key.id {
            1 => crate::change(settings::SIZE, get(settings::SIZE) + 25),
            2 => crate::change(settings::SIZE, get(settings::SIZE).saturating_sub(25)),
            3 => _ = with(App::flip_focus),
            4 => crate::mic::flip(),
            _ => crate::toggle(),
        }
    }
    0
}

/// Takes the shortcuts that are switched on, and gives back the others.
pub fn shortcuts() {
    thread_local!(static TAKEN: Cell<[usize; 5]> = const { Cell::new([0; 5]) });
    thread_local!(static READY: Cell<bool> = const { Cell::new(false) });
    unsafe {
        let target = GetApplicationEventTarget();
        if !READY.replace(true) {
            let kind = EventKind { class: KEYBOARD, kind: PRESSED };
            InstallEventHandler(target, pressed, 1, &kind, std::ptr::null_mut(), std::ptr::null_mut());
        }
        let mut taken = TAKEN.get();
        for (id, ((key, switch), had)) in KEYS.iter().zip(&mut taken).enumerate() {
            let wanted = is(settings::SHORTCUTS) && is(*switch);
            if wanted && *had == 0 {
                let mut new = std::ptr::null();
                let name = KeyId { signature: u32::from_be_bytes(*b"Glid"), id: id as u32 };
                if RegisterEventHotKey(*key, CONTROL_OPTION, name, target, 0, &mut new) == 0 {
                    *had = new as usize;
                }
            } else if !wanted && *had != 0 {
                UnregisterEventHotKey(std::mem::take(had) as sys::Ref);
            }
        }
        #[cfg(feature = "demo")]
        eprintln!("shortcuts taken: {}", taken.iter().filter(|t| **t != 0).count());
        TAKEN.set(taken);
    }
}

/// What the menu would say right now, and which of it is ticked.
#[cfg(feature = "demo")]
pub fn words() -> String {
    let (Some(mtm), Some((item, hand))) = (MainThreadMarker::new(), ITEM.with(|i| i.get().cloned())) else { return String::new() };
    let menu = build(&hand, mtm);
    let items = menu.itemArray();
    let all = items.iter().map(|i| {
        let key = i.keyEquivalent().to_string();
        format!("{}{} {key}", if i.state() == NSControlStateValueOn { "✓" } else { "" }, i.title())
    });
    for (on, name) in [(true, "on"), (false, "off")] {
        if let Some(data) = icon(on).and_then(|i| i.TIFFRepresentation()) {
            _ = std::fs::write(std::env::temp_dir().join(format!("glide-icon-{name}.tiff")), data.to_vec());
        }
    }
    let icon = item.button(mtm).and_then(|b| b.image()).map(|i| i.size());
    format!("{} | icon {icon:?}", all.collect::<Vec<_>>().join("; "))
}
