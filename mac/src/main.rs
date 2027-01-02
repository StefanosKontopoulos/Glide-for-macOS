//! Glide for macOS: the cursor itself and the icon in the menu bar. The settings window is a program of its own, which only
//! runs while it is open (panel.rs).
//!
//! It costs nothing while nothing moves. macOS tells us when the mouse does, and only then a picture is drawn for each
//! refresh of the screen, until everything has come to rest again.

mod cursor;
#[cfg(feature = "demo")]
mod demo;
#[allow(dead_code)] // the Windows version uses the rest
#[path = "../../src/fx.rs"]
mod fx;
#[path = "../../src/glide.rs"]
mod glide;
mod lens;
mod menu;
mod mic;
mod overlay;
mod post;
mod sense;
#[allow(dead_code)] // the Windows version uses the rest
#[path = "../../src/settings.rs"]
mod settings;
#[allow(dead_code)] // the Windows version uses the rest
#[path = "../../src/shape.rs"]
mod shape;
mod sys;
#[path = "../../src/text.rs"]
mod text;
mod update;

use block2::RcBlock;
use fx::{Effects, Part, Scene, Tag, TagInput};
use glide::{Glide, Input, Shake, breath, feel};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{MainThreadMarker, msg_send, sel};
use objc2_app_kit::*;
use objc2_foundation::{NSDistributedNotificationCenter, NSNotificationCenter, NSRunLoop, NSRunLoopCommonModes, NSString, ns_string};
use objc2_quartz_core::CADisplayLink;
use overlay::{CURSOR, DOT, FX, Overlay, Place, TAG, at_once};
use settings::{get, is};
use shape::*;
use std::cell::RefCell;
use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use sys::Ref;
use tiny_skia::Pixmap;

/// The guard is a thread of its own that only reads three numbers, so that everything else can sleep while nothing moves.
static GUARDING: AtomicBool = AtomicBool::new(false);
/// Until when it hurries, as the bits of a time.
static WATCH_UNTIL: AtomicU64 = AtomicU64::new(0);
static GUARD: OnceLock<std::thread::Thread> = OnceLock::new();

fn watching(now: f64) -> bool {
    now < f64::from_bits(WATCH_UNTIL.load(Relaxed))
}

fn watch_for(now: f64, seconds: f64) {
    // the bits of a later time are the larger number
    WATCH_UNTIL.fetch_max((now + seconds).to_bits(), Relaxed);
    wake_guard();
}

fn wake_guard() {
    if let Some(guard) = GUARD.get() {
        guard.unpark();
    }
}

fn start_guard() {
    unsafe extern "C" {
        static _dispatch_main_q: u8;
        fn dispatch_async_f(queue: *const u8, with: *mut c_void, what: unsafe extern "C" fn(*mut c_void));
    }
    static TOLD: AtomicBool = AtomicBool::new(false);
    unsafe extern "C" fn slipped(_: *mut c_void) {
        TOLD.store(false, Relaxed);
        with(|app| {
            app.keep_hidden();
            app.wake();
        });
    }
    let guard = std::thread::spawn(|| {
        let mut swipes = sys::swipes();
        loop {
            if !GUARDING.load(Relaxed) {
                std::thread::park();
                swipes = sys::swipes();
                continue;
            }
            let now = sys::now();
            // Command and Control are held for nearly everything that brings another app or desktop to the front, and
            // fingers that swipe there are counted by macOS
            let new = sys::swipes();
            if std::mem::replace(&mut swipes, new) != new || sys::switching_keys() {
                WATCH_UNTIL.fetch_max((now + 0.8).to_bits(), Relaxed);
            }
            if cursor::slipped() && !TOLD.swap(true, Relaxed) {
                unsafe { dispatch_async_f(&raw const _dispatch_main_q, std::ptr::null_mut(), slipped) };
            }
            std::thread::park_timeout(std::time::Duration::from_secs_f64(if watching(now) { SPRINT } else { REST }));
        }
    });
    _ = GUARD.set(guard.thread().clone());
}

/// How often, in seconds, the guard looks at rest whether macOS brought the normal cursor back.
const REST: f64 = 0.05;
/// And how often while another app or desktop is about to come to the front.
const SPRINT: f64 = 0.001;

/// Glass that bends looks at nothing itself: this only says that it is wanted.
static THROUGH: Behind = Behind { x: 0, y: 0, w: 0, h: 0, px: vec![] };

/// Everything that has to be the same for a picture to be the same.
type State = ([u64; 2], usize, bool, [u64; 2], [u32; 2], bool, u32, Vec<Part>, bool);

pub struct App {
    mtm: MainThreadMarker,
    hand: Retained<menu::Hand>,
    overlay: Overlay,
    cursor: cursor::System,
    artist: Artist,
    g: Glide,
    tag: Tag,
    effects: Effects,
    shake: Shake,
    news: sense::News,
    parts: Vec<Part>,
    snip: sense::Snip,
    kept: sense::Kept,
    grip: sense::Grip,
    /// Calls us for every refresh of the screen, while it is not paused.
    link: Option<Retained<CADisplayLink>>,
    running: bool,
    screen: [f64; 4],
    timer: Ref,
    ears: Vec<Retained<AnyObject>>,
    /// We are drawing.
    active: bool,
    /// The screen is locked or asleep.
    away: bool,
    last: f64,
    looked: f64,
    asked: f64,
    calm: bool,
    dark: bool,
    video: bool,
    hanging: bool,
    waiting: Option<f64>,
    tick_until: f64,
    dragged: (f64, f64),
    scrolled: f64,
    wheel: f64,
    seen: Option<State>,
    /// When the mouse last did something, how far the cursor has swollen, and how visible it is.
    stirred: (f64, (f64, f64)),
    swell: f64,
    swell_shown: f64,
    /// Where the cursor and the badge were when they were drawn last, and whether the last picture was a new one.
    drawn: [(f64, f64); 2],
    fresh: bool,
    fade: f64,
    clicks: u32,
    keys: u32,
    /// When focus time ends, 0 when it is off, and how long it is in total.
    focus: (f64, f64),
    /// What our picture on the real cursor shows, while that is wanted.
    costume: Option<(usize, usize, [u32; 2], u64, bool)>,
    /// How often the mouse said it moved while the cursor stayed where it was.
    stuck: (u32, (f64, f64)),
    ask_at: f64,
    /// How often in a row the window was not on the screen, when that was looked up last, and until when we leave the
    /// normal cursor alone because of it.
    lost: (u32, f64, f64),
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    static NEWER: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Nothing happens when it is busy already, which is when macOS calls us in the middle of something.
pub fn with<R>(what: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|app| app.try_borrow_mut().ok().and_then(|mut app| app.as_mut().map(what)))
}

/// Something may look different now.
pub fn stir() {
    with(App::wake);
}

/// The same, from any thread.
pub fn stir_later() {
    unsafe extern "C" {
        static _dispatch_main_q: u8;
        fn dispatch_async_f(queue: *const u8, with: *mut c_void, what: unsafe extern "C" fn(*mut c_void));
    }
    unsafe extern "C" fn now(_: *mut c_void) {
        stir();
    }
    unsafe { dispatch_async_f(&raw const _dispatch_main_q, std::ptr::null_mut(), now) };
}

pub fn change(key: usize, value: u32) {
    settings::set(key, value);
    changed();
}

pub fn toggle() {
    change(settings::ON, !is(settings::ON) as u32);
}

/// After any setting was changed, here or in the settings window.
fn changed() {
    menu::shortcuts();
    mic::look();
    with(|app| {
        menu::refresh(app.mtm);
        app.listen(is(settings::ON));
        app.seen = None;
        app.wake();
    });
}

pub fn quit() {
    with(App::rest);
    post::say(post::PANEL, "quit");
    if let Some(mtm) = MainThreadMarker::new() {
        NSApplication::sharedApplication(mtm).terminate(None);
    }
}

pub fn newer() -> Option<String> {
    NEWER.with_borrow(Clone::clone)
}

/// Opens the small panel under the icon ("open") or the app window ("window").
pub fn panel(what: &str) {
    let at = MainThreadMarker::new().and_then(menu::place).unwrap_or((-1.0, 0.0));
    let what = format!("{what} {} {}", at.0, at.1);
    if post::say(post::PANEL, &what).is_some() {
        return;
    }
    let Ok(me) = std::env::current_exe() else { return };
    let inside = me.parent().and_then(|p| p.parent()).map(|p| p.join("Helpers/GlidePanel.app/Contents/MacOS/GlidePanel"));
    // beside this one while it is being worked on
    let Some(exe) = inside.filter(|p| p.exists()).or_else(|| Some(me.with_file_name("GlidePanel"))) else { return };
    if let Ok(mut child) = std::process::Command::new(exe).args(what.split(' ')).spawn() {
        std::thread::spawn(move || child.wait());
    }
}

/// Answers the settings window.
fn answer(words: &str) -> String {
    let (what, rest) = words.split_once(' ').unwrap_or((words, ""));
    match what {
        "reload" => {
            settings::load();
            changed();
        }
        "focus" => _ = with(|app| app.start_focus(rest.parse::<f64>().unwrap_or(0.0).clamp(0.0, 180.0 * 60.0))),
        "startup" => login(Some(rest == "1")),
        "access" => mic::ask_for_access(),
        "window" | "open" => panel(what),
        "quit" => quit_soon(),
        #[cfg(feature = "demo")]
        "menu" => return menu::words(),
        #[cfg(feature = "demo")]
        "lose" => _ = with(|app| app.overlay.lose()),
        #[cfg(feature = "demo")]
        "screens" => _ = with(App::screens_changed),
        _ => {}
    }
    let left = with(|app| (app.focus.0 - sys::now()).max(0.0) * 1000.0).unwrap_or(0.0);
    format!("{} {} {}", left as u64, starts_at_login() as u8, mic::may_read_buttons() as u8)
}

/// After the answer has gone out.
fn quit_soon() {
    unsafe extern "C" {
        static _dispatch_main_q: u8;
        fn dispatch_async_f(queue: *const u8, with: *mut c_void, what: unsafe extern "C" fn(*mut c_void));
    }
    unsafe extern "C" fn now(_: *mut c_void) {
        quit();
    }
    unsafe { dispatch_async_f(&raw const _dispatch_main_q, std::ptr::null_mut(), now) };
}

fn login_item() -> Option<Retained<AnyObject>> {
    let class = objc2::runtime::AnyClass::get(c"SMAppService")?;
    unsafe { msg_send![class, mainAppService] }
}

/// "Open at Login", the same switch as in System Settings.
fn login(on: Option<bool>) {
    let (Some(item), Some(on)) = (login_item(), on) else { return };
    let none = std::ptr::null_mut::<*mut AnyObject>();
    let _: bool =
        unsafe { if on { msg_send![&item, registerAndReturnError: none] } else { msg_send![&item, unregisterAndReturnError: none] } };
}

fn starts_at_login() -> bool {
    const ENABLED: isize = 1;
    login_item().is_some_and(|item| ENABLED == unsafe { msg_send![&item, status] })
}

unsafe extern "C" {
    fn CFRunLoopTimerCreate(
        allocator: Ref,
        at: f64,
        every: f64,
        flags: usize,
        order: isize,
        what: unsafe extern "C" fn(Ref, *mut c_void),
        context: Ref,
    ) -> Ref;
    fn CFRunLoopTimerSetNextFireDate(timer: Ref, at: f64);
    fn CFRunLoopTimerSetTolerance(timer: Ref, seconds: f64);
    fn CFRunLoopAddTimer(run_loop: Ref, timer: Ref, mode: Ref);
    fn CFRunLoopGetMain() -> Ref;
    fn CFAbsoluteTimeGetCurrent() -> f64;
    static kCFRunLoopCommonModes: Ref;
}

fn main() {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let quiet = std::env::args().any(|a| a == "--quiet");
    if !post::listen(post::CURSOR, answer) {
        return panel("window"); // opened a second time: they are looking for the window
    }
    let first_time = !settings::load();
    settings::set(settings::ON, 1);

    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    let hand = menu::Hand::new(mtm);
    app.setDelegate(Some(ProtocolObject::from_ref(&*hand)));
    app.finishLaunching();
    watch_the_system(&hand);
    sense::read_language();
    let mut new = App::new(hand.clone(), mtm);
    new.away = sys::locked();
    APP.set(Some(new));
    menu::start(hand, mtm);
    mic::watch();
    start_guard();
    changed();
    if first_time && !quiet {
        panel("window");
    }
    if std::env::args().any(|a| a == "--updated") {
        // the window was open before the update, and the old one leaves in a moment
        std::thread::spawn(|| {
            let wait = std::time::Duration::from_millis(200);
            (0..50).take_while(|_| post::say(post::PANEL, "ping").is_some()).for_each(|_| std::thread::sleep(wait));
            panel("window");
        });
    }
    app.run();
}

fn watch_the_system(hand: &menu::Hand) {
    let on = |center: &NSNotificationCenter, name: &NSString, what: objc2::runtime::Sel| unsafe {
        center.addObserver_selector_name_object(hand, what, Some(name), None);
    };
    on(&NSNotificationCenter::defaultCenter(), ns_string!("NSApplicationDidChangeScreenParametersNotification"), sel!(screens:));
    let workspace = NSWorkspace::sharedWorkspace().notificationCenter();
    on(&workspace, ns_string!("NSWorkspaceSessionDidResignActiveNotification"), sel!(away:));
    on(&workspace, ns_string!("NSWorkspaceSessionDidBecomeActiveNotification"), sel!(back:));
    on(&workspace, ns_string!("NSWorkspaceScreensDidSleepNotification"), sel!(away:));
    on(&workspace, ns_string!("NSWorkspaceScreensDidWakeNotification"), sel!(back:));
    for name in
        ["DidActivateApplication", "DidDeactivateApplication", "DidTerminateApplication", "DidHideApplication", "ActiveSpaceDidChange"]
    {
        on(&workspace, &NSString::from_str(&format!("NSWorkspace{name}Notification")), sel!(switched:));
    }
    let everyone = NSDistributedNotificationCenter::defaultCenter();
    on(&everyone, ns_string!("com.apple.screenIsLocked"), sel!(away:));
    on(&everyone, ns_string!("com.apple.screenIsUnlocked"), sel!(back:));
    // a screen saver hides the normal cursor, and ours would stay on top of it
    on(&everyone, ns_string!("com.apple.screensaver.didstart"), sel!(away:));
    on(&everyone, ns_string!("com.apple.screensaver.didstop"), sel!(back:));
    on(&everyone, ns_string!("com.apple.Carbon.TISNotifySelectedKeyboardInputSourceChanged"), sel!(language:));
}

/// The mouse did something. Called for every single movement, so it has to be quick.
fn heard(event: &NSEvent) {
    let kind = event.r#type();
    with(|app| {
        // fingers that swipe to another desktop or to Mission Control
        if kind == NSEventType::Gesture {
            return app.keep_hidden(); // comes for every small move of a finger, so it only reads one number
        }
        if matches!(kind, NSEventType::BeginGesture | NSEventType::EndGesture | NSEventType::Swipe) {
            return app.watch(0.6);
        }
        if kind == NSEventType::ScrollWheel {
            // a notch of a wheel is a line, and a trackpad counts points
            let notch = if event.hasPreciseScrollingDeltas() { 40.0 } else { 1.0 };
            app.wheel += event.scrollingDeltaY() / notch;
        } else if matches!(
            kind,
            NSEventType::MouseMoved | NSEventType::LeftMouseDragged | NSEventType::RightMouseDragged | NSEventType::OtherMouseDragged
        ) {
            // a game holds the cursor in place and only wants to know how far the mouse went
            let at = sys::mouse();
            let moved = event.deltaX().abs() + event.deltaY().abs() > 1.0;
            let same = (at.x, at.y) == app.stuck.1;
            app.stuck = (if moved && same { app.stuck.0 + 1 } else { 0 }, (at.x, at.y));
            if app.stuck.0 == 6 {
                app.cursor.ask_now();
            }
        }
        if app.active || app.cursor.changed() {
            app.cursor.ask_soon(2.5);
            app.wake();
        }
    });
}

impl App {
    fn new(hand: Retained<menu::Hand>, mtm: MainThreadMarker) -> Self {
        unsafe extern "C" fn tick(timer: Ref, _: *mut c_void) {
            if with(App::tick).is_none() {
                // in the middle of something: without this it would never come again
                unsafe { CFRunLoopTimerSetNextFireDate(timer, CFAbsoluteTimeGetCurrent() + 0.05) };
            }
        }
        let timer = unsafe {
            let timer = CFRunLoopTimerCreate(std::ptr::null(), CFAbsoluteTimeGetCurrent() + 0.1, 1e9, 0, 0, tick, std::ptr::null());
            CFRunLoopAddTimer(CFRunLoopGetMain(), timer, kCFRunLoopCommonModes);
            timer
        };
        let now = sys::now();
        App {
            mtm,
            hand,
            overlay: Overlay::new(mtm),
            cursor: cursor::System::new(),
            artist: Artist::new(),
            g: Glide::new(0.0, 0.0),
            tag: Tag::new(0.0, 0.0),
            effects: Effects::default(),
            shake: Shake::default(),
            news: sense::News::new(),
            parts: vec![],
            snip: Default::default(),
            kept: Default::default(),
            grip: Default::default(),
            link: None,
            running: false,
            screen: [0.0; 4],
            timer,
            ears: vec![],
            active: false,
            away: false,
            last: now,
            looked: 0.0,
            asked: 0.0,
            calm: false,
            dark: false,
            video: false,
            hanging: false,
            waiting: None,
            tick_until: 0.0,
            dragged: (0.0, 0.0),
            scrolled: -1.0,
            wheel: 0.0,
            seen: None,
            stirred: (now, (0.0, 0.0)),
            swell: 0.0,
            swell_shown: 0.0,
            drawn: [(0.0, 0.0); 2],
            fresh: false,
            fade: 1.0,
            clicks: sys::clicks(),
            keys: sys::keys(),
            focus: (0.0, 1.0),
            costume: None,
            stuck: (0, (0.0, 0.0)),
            ask_at: now + 60.0,
            lost: (0, now, 0.0),
        }
    }

    /// Starts or stops hearing about the mouse. While Glide is off it does not want to know.
    fn listen(&mut self, on: bool) {
        if on != self.ears.is_empty() {
            return;
        }
        for ear in self.ears.drain(..) {
            unsafe { NSEvent::removeMonitor(&ear) };
        }
        #[cfg(feature = "demo")]
        let on = on && !demo::on();
        if on {
            let all = NSEventMask::MouseMoved
                | NSEventMask::LeftMouseDragged
                | NSEventMask::RightMouseDragged
                | NSEventMask::OtherMouseDragged
                | NSEventMask::LeftMouseDown
                | NSEventMask::RightMouseDown
                | NSEventMask::OtherMouseDown
                | NSEventMask::LeftMouseUp
                | NSEventMask::RightMouseUp
                | NSEventMask::OtherMouseUp
                | NSEventMask::ScrollWheel
                | NSEventMask::Gesture
                | NSEventMask::BeginGesture
                | NSEventMask::EndGesture
                | NSEventMask::Swipe;
            let others = RcBlock::new(|event: NonNull<NSEvent>| heard(unsafe { event.as_ref() }));
            let ours = RcBlock::new(|event: NonNull<NSEvent>| {
                heard(unsafe { event.as_ref() });
                event.as_ptr()
            });
            self.ears.extend(NSEvent::addGlobalMonitorForEventsMatchingMask_handler(all, &others));
            self.ears.extend(unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(all, &ours) });
        }
    }

    fn start_focus(&mut self, seconds: f64) {
        self.focus = (if seconds > 0.0 { sys::now() + seconds } else { 0.0 }, seconds.max(1.0));
        self.wake();
    }

    pub fn flip_focus(&mut self) {
        let minutes = if self.focus.0 == 0.0 { get(settings::FOCUS) } else { 0 };
        self.start_focus(minutes as f64 * 60.0);
    }

    /// Seconds left of focus time.
    pub fn focus_left(&self) -> Option<u32> {
        (self.focus.0 > 0.0).then(|| (self.focus.0 - sys::now()).max(0.0).ceil() as u32)
    }

    pub fn screens_changed(&mut self) {
        self.rest();
        self.overlay.find_screens(self.mtm);
        self.unlink();
        self.screen = [0.0; 4];
        self.wake();
    }

    pub fn away(&mut self, away: bool) {
        self.away = away;
        self.rest();
        self.wake();
    }

    /// macOS may bring the normal cursor back in the next moments, as it does when another app or desktop comes to the
    /// front. Until then the guard looks a thousand times a second, so that it is hidden again before it was ever drawn.
    pub fn watch(&mut self, seconds: f64) {
        watch_for(sys::now(), seconds);
        self.keep_hidden();
        self.wake(); // the app that comes has a cursor of its own
    }

    /// Hides the normal cursor again when macOS brought it back by itself.
    fn keep_hidden(&mut self) {
        if self.active && self.cursor.slipped() {
            self.cursor.hide();
            watch_for(sys::now(), 0.5);
        }
    }

    /// The normal cursor may only be hidden while ours can be seen. Now and then this asks macOS whether that is so, and if
    /// not it opens the window again, then makes a new one, and then gives the normal cursor back for a while.
    fn check(&mut self, now: f64) -> bool {
        if now - self.lost.1 < 0.3 || !self.overlay.settled(now) {
            return true;
        }
        self.lost.1 = now;
        if self.overlay.there() {
            self.lost.0 = 0;
            return true;
        }
        self.lost.0 += 1;
        sys::note(&format!("the window was not on the screen, time {}", self.lost.0));
        match self.lost.0 {
            1 => self.overlay.open_again(),
            2 => self.screens_changed(),
            _ => {
                self.lost = (0, now, now + 2.0);
                self.rest();
            }
        }
        false
    }

    /// Another app or desktop came to the front, so the next look is due soon.
    pub fn switched(&mut self) {
        self.watch(1.2);
        self.lost.1 = self.lost.1.min(sys::now() - 0.2);
    }

    fn guarded(&mut self, on: bool) {
        if GUARDING.swap(on, Relaxed) != on && on {
            wake_guard();
        }
    }

    /// Draws from the next refresh of the screen on.
    pub fn wake(&mut self) {
        if self.away || !is(settings::ON) {
            self.rest();
            return self.schedule(sys::now());
        }
        if !self.running {
            self.running = true;
            // not since the last picture, which may be minutes ago
            self.last = sys::now() - 0.008;
            if self.link.is_none() {
                let at = sys::mouse();
                self.follow(at.x, at.y);
            }
            if let Some(link) = &self.link {
                link.setPaused(false);
            }
        }
    }

    fn pause(&mut self) {
        if std::mem::take(&mut self.running)
            && let Some(link) = &self.link
        {
            link.setPaused(true);
        }
    }

    /// Hands the mouse back to macOS.
    pub fn rest(&mut self) {
        self.pause();
        if std::mem::take(&mut self.active) {
            at_once(|| self.overlay.close());
            self.effects.clear();
        }
        self.guarded(false);
        self.cursor.undress();
        self.cursor.show();
        (self.seen, self.costume, self.waiting, self.wheel) = (None, None, None, 0.0);
    }

    /// A few times a second while nothing moves, for everything that macOS does not tell us by itself.
    fn tick(&mut self) {
        let now = sys::now();
        if self.focus.0 > 0.0 && now >= self.focus.0 {
            self.focus_done(now);
        }
        if now > self.ask_at {
            self.ask_at = now + 24.0 * 3600.0;
            if is(settings::UPDATES) {
                ask_for_news();
            }
        }
        if !self.away && is(settings::ON) {
            if !self.running {
                self.last = now - 0.008;
                self.frame(now);
            } else if now - self.last > 0.5 {
                // the screen stopped calling, as it does when it is unplugged
                self.unlink();
                self.running = false;
                self.wake();
            }
        }
        self.schedule(now);
    }

    fn focus_done(&mut self, now: f64) {
        self.focus = (0.0, 1.0);
        if let Some(sound) = NSSound::soundNamed(ns_string!("Glass")) {
            sound.play();
        }
        self.news.done_until = now + 5.0;
        self.looked = 0.0;
        if self.active && !self.calm {
            let u = self.overlay.scale as f32;
            self.effects.burst(self.tag.orb_at(u, u * self.g.size.x as f32), now);
        }
        self.wake();
    }

    /// The next look around. The quieter it is, the longer that can wait.
    fn schedule(&mut self, now: f64) {
        let still = now - self.stirred.0;
        let wait = if self.away || !is(settings::ON) {
            if self.focus.0 > 0.0 { (self.focus.0 - now).max(0.05) } else { 600.0 }
        } else if self.running {
            0.6
        } else if self.cursor.in_doubt() {
            0.015
        } else if watching(now) {
            0.03 // another app has just come to the front, and its cursor may change a few times
        } else if self.active && self.swell > 0.0 {
            0.066 // a breath is so slow that fifteen steps a second are smooth
        } else if still < 3.0 || !self.parts.is_empty() || sys::since_key() < 3.0 || self.snip.busy(now) || self.kept_waiting() {
            0.1
        } else if still < 90.0 {
            0.25
        } else {
            0.5
        };
        unsafe {
            CFRunLoopTimerSetTolerance(self.timer, if wait < 0.06 { 0.0 } else { wait * 0.2 });
            CFRunLoopTimerSetNextFireDate(self.timer, CFAbsoluteTimeGetCurrent() + wait);
        }
    }

    /// The app in front has its cursor hidden, which may end at any moment.
    fn kept_waiting(&self) -> bool {
        !self.active && sys::cursor_visible() == 0
    }

    /// Lets go of a screen. Without saying so it would go on calling us for ever.
    fn unlink(&mut self) {
        if let Some(old) = self.link.take() {
            old.invalidate();
        }
    }

    /// Moves to the screen with this point.
    fn follow(&mut self, x: f64, y: f64) {
        let (screen, scale) = self.overlay.screen(x, y);
        if screen != self.screen || self.link.is_none() {
            self.screen = screen;
            if self.overlay.scale != scale {
                // everything is counted in pixels, and those just changed
                (self.overlay.scale, self.active) = (scale, false);
                at_once(|| self.overlay.close());
            }
            self.unlink();
            // the screen's and not our window's, which would stand still for as long as that is closed
            if let Some(screen) = self.overlay.take_screen(x, y) {
                let link = unsafe { screen.displayLinkWithTarget_selector(&self.hand, sel!(frame:)) };
                unsafe { link.addToRunLoop_forMode(&NSRunLoop::mainRunLoop(), NSRunLoopCommonModes) };
                link.setPaused(!self.running);
                self.link = Some(link);
            }
        }
    }

    /// Whether it is dark under the cursor. It takes a little more to change that than to keep it.
    fn is_dark(&self) -> bool {
        overlay::light() < if self.dark { 140 } else { 115 }
    }

    pub fn light_changed(&mut self) {
        if self.active && self.is_dark() != self.dark {
            self.wake();
        }
    }

    fn look_around(&mut self, now: f64) {
        if now - self.looked < 0.095 {
            return;
        }
        self.looked = now;
        self.parts = self.news.parts(now);
        // these ask another part of macOS and have to wait for the answer, so they are asked less often
        // and after a while without the mouse there is even less of a hurry
        let patience = if now - self.stirred.0 > 5.0 { 1.5 } else { 0.45 };
        if now - self.asked > patience {
            self.asked = now;
            self.calm = NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion();
            self.video = is(settings::VIDEO) && now - self.stirred.0 > 2.0 && sys::video_playing();
            self.hanging = cursor::hanging();
        }
        let keys = sys::keys();
        if std::mem::replace(&mut self.keys, keys) != keys {
            self.cursor.ask_soon(1.0); // many apps hide the cursor while you type
        }
    }

    /// One picture, or none when it would be the same as the last one.
    pub fn frame(&mut self, now: f64) {
        if self.away || !is(settings::ON) {
            return self.rest();
        }
        if !self.running && self.focus.0 > 0.0 && now >= self.focus.0 {
            return self.focus_done(now);
        }
        if now < self.lost.2 {
            self.pause();
            return self.schedule(now);
        }
        self.look_around(now);
        let mouse = sys::mouse();
        self.follow(mouse.x, mouse.y);
        let scale = self.overlay.scale as f32; // pixels per design pixel, for badges and effects
        let at = (mouse.x * scale as f64, mouse.y * scale as f64);

        let material = if is(settings::CONTRAST) { shape::CONTRAST } else { get(settings::MATERIAL) as usize };
        let tint = get(settings::COLOR);
        let bend = material == GLASS && is(settings::BEND);
        let sharing = is(settings::SHARE);
        // recordings see us, screenshots do not
        let out = self.snip.step(now) || sharing;
        self.overlay.leave_out_of_captures(out);

        let buttons = sys::buttons();
        #[cfg(feature = "demo")]
        if demo::on() {
            self.wheel = demo::now().wheel;
        }
        let clicks = sys::clicks();
        let clicked = std::mem::replace(&mut self.clicks, clicks) != clicks;
        if (mouse.x, mouse.y) != self.stirred.1 || buttons != 0 || clicked || self.wheel != 0.0 {
            self.stirred = (now, (mouse.x, mouse.y));
        }
        let still = now - self.stirred.0;

        // Anything we cannot draw faithfully keeps the normal cursor: the ones that apps made themselves, hidden ones in
        // games and videos, and when Glide is off.
        self.cursor.leave_the_dock();
        let gone = self.cursor.absent(now, still);
        let shape = if self.hanging { Some(LOADER) } else { self.cursor.shape() };
        let shape = if gone { shape } else { self.grip.step(shape, buttons & 1 != 0) };
        // hidden because of typing: stay as long as there is a badge to show, or one may come with the next key
        let hands = sense::Hands::now();
        let badge = !self.parts.is_empty() || is(settings::TYPING) && hands.typed_lately();
        let shape = self.kept.step(shape, gone, &hands).filter(|_| !gone || badge);
        #[cfg(feature = "demo")]
        demo::log(gone, self.cursor.shape(), shape, overlay::light());
        let Some(shape) = shape else {
            self.rest();
            self.cursor.noticed();
            return self.schedule(now);
        };
        // a finished wait earns a tick
        if shape == LOADER {
            self.waiting.get_or_insert(now);
        } else if self.waiting.take().is_some_and(|t| now - t > 0.4) {
            self.tick_until = now + 0.7;
        }
        let shape = if shape != LOADER && now < self.tick_until { TICK } else { shape };

        let chosen = get(settings::SIZE) as f64 / 100.0;
        self.dark = self.is_dark();
        if !self.active {
            self.active = true;
            self.seen = None; // nothing of us is on the screen yet, so draw even if the mouse is still
            self.g = Glide::new(at.0, at.1);
            self.g.size.x = chosen;
            self.g.wear(shape);
            self.g.tone.x = self.dark as u8 as f64;
            self.tag.jump(at.0, at.1);
            self.last = now - 0.008;
            (self.stirred.0, self.swell, self.fade) = (now, 0.0, 1.0);
        }
        let held = buttons != 0;
        let shaking = self.shake.step(at.0, self.g.speed, held, now) && is(settings::SHAKE) && !self.calm;
        let size = if shaking { (chosen * 3.1).min(4.0) } else { chosen };

        let wheel = (std::mem::take(&mut self.wheel) * 120.0).round() as i32;
        // a badge or the focus drop would float around alone, so they keep the cursor visible
        let gone = self.video && still > 2.5 && !self.tag.visible() && shape != LOADER;
        let breath = if is(settings::BREATHE) && !self.calm && !gone { breath(still) } else { 0.0 };
        if wheel != 0 {
            self.scrolled = now;
        }
        let left = if self.focus.0 > 0.0 { (self.focus.0 - now).max(0.0) } else { 0.0 };
        let secs = left.ceil() as u32;
        let state = Some((
            [at.0.to_bits(), at.1.to_bits()],
            shape,
            held,
            [size.to_bits(), self.overlay.scale.to_bits()],
            [material as u32, tint],
            self.dark,
            secs,
            self.parts.clone(),
            bend,
        ));
        let scrolling = now - self.scrolled < 0.1;
        let fading = self.fade != !gone as u8 as f64;
        let calm_now = self.g.at_rest() && self.tag.at_rest(self.g.x.x, self.g.y.x) && !self.effects.active();
        // the last picture has to be a real one, exactly where the mouse is
        let busy = scrolling || fading || clicked || state != self.seen || !calm_now || !self.fresh;
        let moving = busy && !(gone && self.fade == 0.0) || menu::is_open();
        at_once(|| self.overlay.open(mouse.x, mouse.y));
        if !sharing {
            self.keep_hidden();
        }
        self.guarded(!sharing);
        // not before the first picture, and not while it is faded out on purpose
        if !sharing && self.seen.is_some() && self.fade == 1.0 && !self.check(now) {
            return self.schedule(now);
        }

        if !moving {
            // at rest: a slow breath now and then, and no picture is drawn for it
            self.pause();
            self.swell = breath;
            let shown = (breath * 500.0).round() / 500.0;
            if shown != self.swell_shown {
                self.swell_shown = shown;
                at_once(|| self.overlay.swell(shown));
            }
            (self.last, self.seen) = (now, state);
            return self.schedule(now);
        }
        self.seen = state;
        if !self.running {
            self.wake();
        }

        let strength = get(settings::STRENGTH) as f64 / 100.0;
        // with a picture on the real cursor there is nothing that could lag behind
        let exact = sharing || is(settings::INSTANT) || self.calm || strength == 0.0;
        let feel = feel(get(settings::FEEL) as usize, material, is(settings::STRETCH), strength);
        let (calm, dark) = (self.calm, self.dark);
        let input = Input { x: at.0, y: at.1, clicked, held, shape, scale: scale as f64, calm, exact, size, dark };
        let dt = (now - self.last).max(0.0);
        self.last = now;
        self.g.step(&input, &feel, dt);
        // it lets go of its breath as soon as you move
        self.swell = if still > 0.0 { breath } else { self.swell * 0.8 };
        if self.swell < 0.0005 {
            self.swell = 0.0;
        }
        self.swell_shown = 0.0;
        self.fade = if gone { (self.fade - dt * 2.0).max(0.0) } else { (self.fade + dt * 9.0).min(1.0) };
        let g = &self.g;
        let c = scale * g.size.x as f32; // pixels per design pixel, for the cursor
        if clicked {
            if is(settings::CLICKS) && !calm {
                self.effects.click(at.0, at.1, now);
            }
            if is(settings::SOUND) {
                sense::click(material);
            }
        }
        let here = (g.x.x + 4.0 * c as f64, g.y.x + 6.0 * c as f64);
        if held && is(settings::TAIL) && !calm && (here.0 - self.dragged.0).hypot(here.1 - self.dragged.1) > 0.5 {
            self.effects.drag(here.0, here.1, now);
        }
        self.dragged = here;
        if is(settings::DROPS) && !calm && !gone {
            let from = (g.x.x + 9.0 * c as f64, g.y.x + 13.0 * c as f64);
            self.effects.shed(from, (g.x.v, g.y.v), c.min(2.0 * scale), scale, now);
        }
        if wheel != 0 && is(settings::SCROLL) && !calm {
            self.effects.scroll(wheel);
            self.g.scrolled(&feel);
        }
        let g = &self.g;
        self.effects.step(now, dt, (g.x.x + (20.0 * c + 13.0 * scale) as f64, g.y.x + (9.0 * c) as f64));
        let reach = self.tag.reach() * scale + 18.0 * c;
        let input = TagInput {
            x: g.x.x,
            y: g.y.x,
            vx: g.x.v / scale as f64,
            parts: &self.parts,
            focus: (secs > 0).then_some(((left / self.focus.1) as f32, secs)),
            side: g.x.x as f32 + reach > self.screen[2] as f32 * scale,
            up: g.y.x as f32 + 20.0 * c + 50.0 * scale > self.screen[3] as f32 * scale,
            calm,
        };
        self.tag.step(&input, dt);

        // A window is shown one refresh later than the real cursor would be. Without any delay that is made up for by
        // drawing it where the mouse is about to be.
        let ahead = if exact && !calm && !held { dt.clamp(0.004, 0.017) } else { 0.0 };
        let tip = (g.x.x + g.x.v * ahead, g.y.x + g.y.v * ahead);
        // On a fast screen every other picture is the last one in a new place. It still moves with every refresh, and nobody
        // can see that its shape only changes sixty times a second, but it is half the work.
        let quick = dt < 0.0105 && !clicked && !sharing && self.fade == 1.0;
        if quick && std::mem::take(&mut self.fresh) {
            let now_at = [tip, self.tag.at()];
            let moved = [0, 1].map(|n| (now_at[n].0 - self.drawn[n].0, now_at[n].1 - self.drawn[n].1));
            self.drawn = now_at;
            return at_once(|| {
                for (pane, by) in [(CURSOR, moved[0]), (TAG, moved[1])] {
                    let at = self.overlay.corner(pane);
                    self.overlay.slide(pane, at.0 + by.0.round() as i32, at.1 + by.1.round() as i32);
                }
            });
        }
        (self.fresh, self.drawn) = (true, [tip, self.tag.at()]);

        let behind = bend.then_some(&THROUGH);
        let tone = g.tone.x as f32;
        let scene = |r: &fx::Rect| Scene { material, tint, tone, u: scale, c, behind, corner: (r.x, r.y) };
        let spot = |r: &fx::Rect, most: f32| Place {
            x: r.x as i32,
            y: r.y as i32,
            w: r.w as i32,
            h: r.h as i32,
            hot: (0.0, 0.0),
            bend: bend.then_some(THROW * most),
            opacity: 1.0,
        };
        let (overlay, effects, tag, artist) = (&mut self.overlay, &self.effects, &self.tag, &mut self.artist);
        at_once(|| {
            match effects.bounds(scale, now) {
                // drops are lenses too, and the largest of them throw further than a badge
                Some(r) => overlay.paint(FX, spot(&r, scale.max(1.3 * c.min(2.0 * scale))), |p| effects.draw(p, &scene(&r), now)),
                None => overlay.hide(FX),
            }
            match tag.bounds(scale, c) {
                Some(r) => overlay.paint(TAG, spot(&r, scale), |p| tag.draw(p, &scene(&r))),
                None => overlay.hide(TAG),
            }
            if sharing {
                overlay.hide(CURSOR);
            } else {
                let whole = (tip.0.floor(), tip.1.floor());
                let over = ((tip.0 - whole.0) as f32, (tip.1 - whole.1) as f32);
                let c = c * (1.0 + self.swell as f32);
                let look = Look { material, tint, scale: c, time: (now % 1000.0) as f32, behind, corner: (0.0, 0.0), shadow: true };
                let [x, y, x1, y1] = artist.reach(g, &look);
                let corner = (whole.0 as i32 + x, whole.1 as i32 + y);
                let (w, h) = (x1 - x + 1, y1 - y + 1);
                let hot = (over.0 - x as f32, over.1 - y as f32);
                let place = Place { x: corner.0, y: corner.1, w, h, hot, bend: bend.then_some(THROW * c), opacity: self.fade as f32 };
                let look = Look { corner: (corner.0 as f32, corner.1 as f32), ..look };
                overlay.paint(CURSOR, place, |p| artist.draw(p, g, hot, &look));
            }
            // where a click lands, while the cursor is still on its way there
            let behind = (at.0 - g.x.x).hypot(at.1 - g.y.x) as f32 / scale;
            let strength = if is(settings::DOT) && !sharing { fx::dot_strength(behind) } else { 0.0 };
            if strength > 0.0 {
                let r = 4.0 * scale * (g.size.x as f32).max(0.5).sqrt();
                let half = r.ceil() as i32 + 2;
                let side = 2 * half + 1;
                let (x, y) = (at.0 as i32 - half, at.1 as i32 - half);
                let place = Place { x, y, w: side, h: side, hot: (0.0, 0.0), bend: None, opacity: strength };
                // the middle of the pixel the mouse points at
                let middle = half as f32 + 0.5;
                overlay.paint(DOT, place, |p| fx::dot(p, middle, middle, r));
            } else {
                overlay.hide(DOT);
            }
        });
        if sharing {
            self.dress(shape, material, tint, chosen, dark);
        } else {
            self.cursor.undress();
            self.costume = None;
            self.cursor.hide();
        }
    }

    /// Puts a still picture of Glide on the real cursor: the only one that is seen when a single window is shared.
    fn dress(&mut self, shape: usize, material: usize, tint: u32, chosen: f64, dark: bool) {
        self.cursor.show();
        let scale = self.overlay.scale;
        let wanted = Some((shape, material, [tint, 0], chosen.to_bits(), dark));
        if self.costume != wanted || self.cursor.taken_over() {
            self.costume = wanted;
            if let Some((pic, hot)) = portrait(&mut self.artist, shape, material, tint, (chosen * scale) as f32, dark) {
                self.cursor.wear(&pic, hot, scale);
            }
        }
    }
}

/// The cursor standing still in one shape, cut to size, and where in the picture its tip is.
fn portrait(artist: &mut Artist, shape: usize, material: usize, tint: u32, c: f32, dark: bool) -> Option<(Pixmap, (u32, u32))> {
    let mut g = Glide::new(0.0, 0.0);
    g.wear(shape);
    g.tone.x = dark as u8 as f64;
    let look = Look { material, tint, scale: c, time: 1.2, behind: None, corner: (0.0, 0.0), shadow: true };
    let [x, y, x1, y1] = artist.reach(&g, &look);
    let mut pic = Pixmap::new((x1 - x) as u32, (y1 - y) as u32)?;
    artist.draw(&mut pic.as_mut(), &g, (-x as f32, -y as f32), &look);
    Some((pic, (-x as u32, -y as u32)))
}

/// Asks GitHub for a newer version, beside everything else.
fn ask_for_news() {
    std::thread::spawn(|| {
        static FOUND: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
        unsafe extern "C" {
            static _dispatch_main_q: u8;
            fn dispatch_async_f(queue: *const u8, with: *mut c_void, what: unsafe extern "C" fn(*mut c_void));
        }
        unsafe extern "C" fn found(_: *mut c_void) {
            NEWER.set(FOUND.lock().ok().and_then(|f| f.clone()));
        }
        let news = update::look().flatten();
        if let Ok(mut found) = FOUND.lock() {
            *found = news;
        }
        unsafe { dispatch_async_f(&raw const _dispatch_main_q, std::ptr::null_mut(), found) };
    });
}
