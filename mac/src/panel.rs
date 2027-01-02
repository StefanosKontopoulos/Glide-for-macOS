//! The small panel under the icon in the menu bar, and the app window. The cursor runs in its own small program; this one starts
//! when one of them is opened, stays ready for half a minute so that it opens at once the next time, and then leaves. So
//! nothing of it uses any memory while you work.

#[cfg(feature = "demo")]
#[allow(dead_code)]
mod demo;
mod install;
mod page;
mod post;
#[allow(dead_code)] // the cursor uses the rest
#[path = "../../src/settings.rs"]
mod settings;
mod sys;
mod update;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2::{MainThreadMarker, MainThreadOnly, msg_send, sel};
use objc2_app_kit::*;
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::{NSString, NSURL, ns_string};
use settings::{KEYS, get, is};
use std::borrow::Cow;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy, EventLoopWindowTarget};
use tao::platform::macos::{ActivationPolicy, EventLoopExtMacOS, WindowBuilderExtMacOS, WindowExtMacOS};
use tao::window::{Window, WindowBuilder};
use wry::http::Response;
use wry::{NewWindowResponse, WebContext, WebView, WebViewBuilder};

/// The panel, with room around it for its shadow.
const PANEL: f64 = 364.0;
const SIDE: f64 = 14.0;
const TOP: f64 = 6.0;
/// How long it waits, hidden, before leaving.
const STAY: Duration = Duration::from_secs(30);

/// A newer version is being put in place, so this is no time to leave.
static UPDATING: AtomicBool = AtomicBool::new(false);

static MAIL: OnceLock<Mutex<EventLoopProxy<String>>> = OnceLock::new();

fn mail(what: &str) {
    if let Some(Ok(to)) = MAIL.get().map(|m| m.lock()) {
        _ = to.send_event(what.into());
    }
}

/// The running cursor's answer: how much focus time is left, whether it opens at login, whether it may read buttons.
fn engine() -> Option<[u64; 3]> {
    let words = post::say(post::CURSOR, "state")?;
    let all: Vec<u64> = words.split(' ').map_while(|n| n.parse().ok()).collect();
    all.try_into().ok()
}

fn tell(what: &str) {
    _ = post::say(post::CURSOR, what);
}

fn start_engine() {
    let Ok(me) = std::env::current_exe() else { return };
    // Glide.app/Contents/Helpers/GlidePanel.app/Contents/MacOS/GlidePanel
    let app = me.ancestors().nth(6).filter(|a| a.extension().is_some_and(|e| e == "app"));
    _ = match app {
        Some(app) => std::process::Command::new("/usr/bin/open").arg("-g").arg(app).args(["--args", "--quiet"]).spawn(),
        None => std::process::Command::new(me.with_file_name("Glide")).arg("--quiet").spawn(),
    };
}

/// What the page shows, as JSON. Every value is a number, except the version.
fn state() -> String {
    settings::load();
    let engine = engine();
    let [left, startup, access] = engine.unwrap_or_default();
    let mut out = format!("{{\"running\":{},\"startup\":{startup},\"access\":{access},\"left\":{left}", engine.is_some() as u8);
    for (i, key) in KEYS.iter().enumerate() {
        out += &format!(",\"{}\":{}", key.0, get(i));
    }
    out + &format!(",\"dark\":{},\"version\":\"{}\"}}", dark() as u8, update::VERSION)
}

/// Commands from the page: "set name value", "focus seconds", "startup 0 or 1".
fn obey(command: &str) {
    let words: Vec<&str> = command.split(' ').collect();
    let number = |n: usize| words.get(n).and_then(|v| v.parse::<u32>().ok());
    match (words[0], number(1), number(2)) {
        ("set", _, Some(value)) => {
            let Some(key) = KEYS.iter().position(|k| Some(&k.0) == words.get(1)) else { return };
            settings::set(key, value);
            if key == settings::ON && is(settings::ON) && engine().is_none() {
                start_engine();
            }
            tell("reload");
        }
        ("focus", Some(_), _) | ("startup", Some(_), _) => tell(command),
        _ => {}
    }
}

/// The page asks for its files under these names; nothing else exists.
fn file(path: &str) -> Option<(&'static str, &'static [u8])> {
    Some(match path {
        "/Onest.ttf" => ("font/ttf", include_bytes!("../../assets/Onest.ttf")),
        "/icon.png" => ("image/png", include_bytes!("../../ui/icon.png")),
        "/big-glass.png" => ("image/png", include_bytes!("../../ui/big-glass.png")),
        "/big-metal.png" => ("image/png", include_bytes!("../../ui/big-metal.png")),
        "/big-ink.png" => ("image/png", include_bytes!("../../ui/big-ink.png")),
        "/big-clay.png" => ("image/png", include_bytes!("../../ui/big-clay.png")),
        "/big-contrast.svg" => ("image/svg+xml", include_bytes!("../../ui/big-contrast.svg")),
        _ => return None,
    })
}

/// Dark or light: what was chosen, or else what macOS uses.
fn dark() -> bool {
    match get(settings::LOOK) {
        1 => false,
        2 => true,
        _ => MainThreadMarker::new().is_some_and(|mtm| {
            let look = NSApplication::sharedApplication(mtm).effectiveAppearance();
            look.name().to_string().contains("Dark")
        }),
    }
}

/// The colour a window has before its page is there.
fn ground() -> (u8, u8, u8, u8) {
    if dark() { (0x22, 0x26, 0x2F, 255) } else { (0xEC, 0xEF, 0xF3, 255) }
}

fn page(window: &Window, big: bool, context: &mut WebContext) -> wry::Result<WebView> {
    let builder = WebViewBuilder::new_with_web_context(context)
        .with_custom_protocol("glide".into(), move |_, request| {
            let path = request.uri().path();
            let (kind, body) = match file(path) {
                Some((kind, bytes)) => (kind, Cow::Borrowed(bytes)),
                None if path == "/" || path == "/window" => ("text/html; charset=utf-8", Cow::Owned(page::html(dark()).into_bytes())),
                None => return Response::builder().status(404).body(Cow::Borrowed(&[][..])).unwrap_or_default(),
            };
            Response::builder().header("Content-Type", kind).header("Cache-Control", "no-store").body(body).unwrap_or_default()
        })
        .with_ipc_handler(move |request| mail(request.body()))
        // the page never leaves home and opens nothing
        .with_navigation_handler(|url| url.starts_with("glide:"))
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_accept_first_mouse(true)
        .with_hotkeys_zoom(false);
    if big {
        builder.with_background_color(ground()).with_url("glide://localhost/window").build(window)
    } else {
        builder.with_transparent(true).with_url("glide://localhost/").build(window)
    }
}

fn real(window: &Window) -> &NSWindow {
    // SAFETY: tao hands out the NSWindow that it owns for as long as the window is there
    unsafe { &*(window.ns_window() as *const NSWindow) }
}

/// The app window: like any other window, but its page goes all the way up.
fn big_window(target: &EventLoopWindowTarget<String>) -> Option<Window> {
    let window = WindowBuilder::new()
        .with_title("Glide")
        .with_titlebar_transparent(true)
        .with_title_hidden(true)
        .with_fullsize_content_view(true)
        .with_background_color(ground())
        .with_inner_size(LogicalSize::new(980.0, 640.0))
        .with_min_inner_size(LogicalSize::new(480.0, 500.0))
        .with_visible(false)
        .build(target)
        .ok()?;
    // an empty toolbar makes the title bar as tall as the one of the page, with the three buttons in its middle
    if let Some(mtm) = MainThreadMarker::new() {
        real(&window).setToolbar(Some(&NSToolbar::new(mtm)));
        real(&window).setToolbarStyle(NSWindowToolbarStyle::Unified);
        real(&window).setTitlebarSeparatorStyle(NSTitlebarSeparatorStyle::None);
    }
    real(&window).center();
    // where you are, and not where it was open the last time
    real(&window).setCollectionBehavior(NSWindowCollectionBehavior::MoveToActiveSpace | NSWindowCollectionBehavior::FullScreenPrimary);
    Some(window)
}

fn small_window(target: &EventLoopWindowTarget<String>) -> Option<Window> {
    let window = WindowBuilder::new()
        .with_title("Glide panel")
        .with_decorations(false)
        .with_transparent(true)
        .with_has_shadow(false)
        .with_resizable(false)
        .with_always_on_top(true)
        .with_inner_size(LogicalSize::new(PANEL + 2.0 * SIDE, 420.0))
        .with_visible(false)
        .build(target)
        .ok()?;
    if behind() {
        return Some(window);
    }
    let real = real(&window);
    real.setLevel(NSPopUpMenuWindowLevel);
    real.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::FullScreenAuxiliary
            | NSWindowCollectionBehavior::IgnoresCycle,
    );
    real.setAnimationBehavior(NSWindowAnimationBehavior::None);
    Some(window)
}

/// Hangs the panel from the menu bar, its middle under the icon at `at`, on that screen.
fn place(window: &Window, at: (f64, f64), tall: f64) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let screens = NSScreen::screens(mtm);
    let Some(main) = screens.iter().next().map(|s| s.frame()) else { return };
    let (w, h) = (PANEL + 2.0 * SIDE, tall + TOP + 2.0 * SIDE);
    // without an icon, as in a full menu bar: the upper right corner
    let (x, y) = if at.0 < 0.0 { (main.size.width - 40.0, 32.0) } else { at };
    let holds = |f: &CGRect| x >= f.origin.x && x < f.origin.x + f.size.width;
    let area = screens.iter().map(|s| s.frame()).find(holds).unwrap_or(main);
    let left = (x - w / 2.0).clamp(area.origin.x, (area.origin.x + area.size.width - w).max(area.origin.x));
    let frame = CGRect { origin: CGPoint { x: left, y: main.size.height - y - h }, size: CGSize { width: w, height: h } };
    real(window).setFrame_display(frame, true);
}

/// For a look at the windows while somebody is using the Mac: they stay behind and leave the keyboard alone.
fn behind() -> bool {
    cfg!(feature = "demo") && std::env::var_os("GLIDE_BEHIND").is_some()
}

fn focus(window: &Window) {
    if !behind() {
        window.set_focus();
    }
}

/// Light or dark, as the page.
fn dress(window: &Window) {
    let name = if dark() { ns_string!("NSAppearanceNameDarkAqua") } else { ns_string!("NSAppearanceNameAqua") };
    real(window).setAppearance(NSAppearance::appearanceNamed(name).as_deref());
}

/// It is there at once, like a menu, and only leaves softly.
fn fade_out(window: &Window) {
    let window: Retained<NSWindow> = objc2::Message::retain(real(window));
    NSAnimationContext::runAnimationGroup(&RcBlock::new(move |context: std::ptr::NonNull<NSAnimationContext>| {
        unsafe { context.as_ref() }.setDuration(0.12);
        unsafe {
            let soft: Retained<AnyObject> = msg_send![&window, animator];
            let _: () = msg_send![&soft, setAlphaValue: 0.0f64];
        }
    }));
}

/// The keys everybody expects, which macOS only knows from a menu.
fn menu(mtm: MainThreadMarker) {
    let bar = NSMenu::new(mtm);
    let add = |title: &str, items: &[(&str, Sel, &str)]| {
        let menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str(title));
        for (name, what, key) in items {
            let (name, key) = (NSString::from_str(name), NSString::from_str(key));
            let item = unsafe { NSMenuItem::initWithTitle_action_keyEquivalent(NSMenuItem::alloc(mtm), &name, Some(*what), &key) };
            menu.addItem(&item);
        }
        let holder = NSMenuItem::new(mtm);
        holder.setSubmenu(Some(&menu));
        bar.addItem(&holder);
    };
    add("Glide", &[("Hide Glide", sel!(hide:), "h"), ("Close Settings", sel!(terminate:), "q")]);
    add(
        "Edit",
        &[
            ("Undo", sel!(undo:), "z"),
            ("Cut", sel!(cut:), "x"),
            ("Copy", sel!(copy:), "c"),
            ("Paste", sel!(paste:), "v"),
            ("Select All", sel!(selectAll:), "a"),
        ],
    );
    add("Window", &[("Close", sel!(performClose:), "w"), ("Minimise", sel!(performMiniaturize:), "m"), ("Zoom", sel!(performZoom:), "")]);
    NSApplication::sharedApplication(mtm).setMainMenu(Some(&bar));
}

/// The colour picker of macOS, which can see the whole screen. Tells the page "#rrggbb", or nothing when it was cancelled.
fn pick_a_color() {
    let sampler = NSColorSampler::new();
    let done = RcBlock::new(|color: *mut NSColor| {
        let color = unsafe { color.as_ref() }.and_then(|c| c.colorUsingColorSpace(&NSColorSpace::sRGBColorSpace()));
        let hex = color.map(|c| {
            let [r, g, b] = [c.redComponent(), c.greenComponent(), c.blueComponent()].map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
            format!("#{r:02x}{g:02x}{b:02x}")
        });
        mail(&format!("dropped {}", hex.unwrap_or_default()));
    });
    unsafe { sampler.showSamplerWithSelectionHandler(&done) };
}

fn open(url: &str) {
    if let Some(url) = NSURL::URLWithString(&NSString::from_str(url)) {
        NSWorkspace::sharedWorkspace().openURL(&url);
    }
}

/// What to do for "open x y" and "window x y", from the icon or from our own start.
fn answer(words: &str) -> String {
    mail(words);
    String::new()
}

fn main() {
    let words: Vec<String> = std::env::args().skip(1).collect();
    // "window" opens the app window, "open" the panel under the icon
    let first = if words.is_empty() { "window -1 0".to_string() } else { words.join(" ") };
    if !post::listen(post::PANEL, answer) {
        post::say(post::PANEL, &first);
        return;
    }
    settings::load();
    if engine().is_none() {
        start_engine();
    }

    let mut events = EventLoopBuilder::<String>::with_user_event().build();
    events.set_activation_policy(ActivationPolicy::Accessory);
    _ = MAIL.set(Mutex::new(events.create_proxy()));
    mail(&first);

    let mut context = WebContext::new(None);
    // a view must go before its window, and fields of a tuple leave from left to right
    let (mut small, mut big) = (None::<(WebView, Window)>, None::<(WebView, Window)>);
    let (mut at, mut tall) = ((-1.0, 0.0), 372.0);
    let (mut open_now, mut ready, mut count, mut failed) = (false, false, 0, false);
    let (mut changed, mut looked, mut told) = (Instant::now(), Instant::now(), String::new());
    events.run(move |event, target, flow| {
        let (mut close, mut fresh) = (false, false);
        match event {
            Event::NewEvents(tao::event::StartCause::Init) => {
                if let Some(mtm) = MainThreadMarker::new() {
                    menu(mtm);
                }
            }
            Event::WindowEvent { event: WindowEvent::CloseRequested, window_id, .. } => {
                close = small.as_ref().is_some_and(|s| s.1.id() == window_id);
                if let (false, Some((_, window))) = (close, &big) {
                    if !UPDATING.load(Relaxed) {
                        *flow = ControlFlow::Exit;
                        return;
                    }
                    window.set_visible(false);
                }
            }
            // clicked somewhere else
            Event::WindowEvent { event: WindowEvent::Focused(false), window_id, .. } => {
                close = small.as_ref().is_some_and(|s| s.1.id() == window_id);
            }
            Event::UserEvent(command) => {
                let (what, rest) = command.split_once(' ').unwrap_or((&command, ""));
                match what {
                    "window" => {
                        if big.is_none() {
                            big = big_window(target).and_then(|w| Some((page(&w, true, &mut context).ok()?, w)));
                        }
                        if let (Some((view, window)), Some(mtm)) = (&big, MainThreadMarker::new()) {
                            // an app like any other for as long as its window is there, with its icon in the Dock
                            NSApplication::sharedApplication(mtm).setActivationPolicy(NSApplicationActivationPolicy::Regular);
                            dress(window);
                            window.set_visible(true);
                            window.set_minimized(false);
                            focus(window);
                            _ = view.focus();
                        }
                        (close, fresh) = (true, true);
                    }
                    "ready" | "open" => {
                        ready |= what == "ready";
                        if let [x, y] = rest.split(' ').filter_map(|n| n.parse().ok()).collect::<Vec<f64>>()[..] {
                            at = (x, y);
                        }
                        if small.is_none() {
                            let made = small_window(target);
                            small = made.and_then(|w| Some((page(&w, false, &mut context).ok()?, w)));
                        }
                        // clicking the icon while the panel is open has just closed it, so leave it closed
                        if let Some((view, window)) = &small
                            && ready
                            && !open_now
                            && (count == 0 || changed.elapsed() > Duration::from_millis(350))
                        {
                            count += 1;
                            dress(window);
                            place(window, at, tall);
                            _ = view.evaluate_script(&format!("update({});show({count})", state()));
                            real(window).setAlphaValue(1.0);
                            window.set_visible(true);
                            focus(window);
                            _ = view.focus();
                            (open_now, changed) = (true, Instant::now());
                        }
                    }
                    "tall" => {
                        tall = rest.parse().unwrap_or(tall).clamp(200.0, 900.0);
                        if let Some((_, window)) = &small {
                            place(window, at, tall);
                        }
                    }
                    "close" => close = true,
                    "check" => {
                        _ = std::thread::spawn(|| {
                            let news = update::look().map_or("offline".into(), |n| n.unwrap_or("none".into()));
                            mail(&format!("news {news}"));
                        })
                    }
                    "news" => {
                        // a version number or one word, nothing that could end the string
                        let news: String = rest.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '.').collect();
                        failed = news == "failed";
                        for (view, _) in small.iter().chain(&big) {
                            _ = view.evaluate_script(&format!("news('{news}')"));
                        }
                    }
                    // it did not work the last time, so by hand
                    "update" if failed => open(&format!("{}/latest", update::RELEASES)),
                    "update" if !UPDATING.swap(true, Relaxed) => {
                        let window = big.is_some();
                        _ = std::thread::spawn(move || {
                            let done = install::install(window);
                            UPDATING.store(false, Relaxed);
                            match done {
                                Ok(()) => mail("leave"),
                                Err(why) => {
                                    sys::note(&format!("the update did not work: {why}"));
                                    mail("news failed");
                                }
                            }
                        })
                    }
                    "leave" => {
                        *flow = ControlFlow::Exit;
                        return;
                    }
                    "drop" => pick_a_color(),
                    "dropped" => {
                        let color: String = rest.chars().filter(|c| c.is_ascii_hexdigit() || *c == '#').collect();
                        if let Some((view, _)) = &big {
                            _ = view.evaluate_script(&format!("window.dropped?.('{color}')"));
                        }
                    }
                    "access" => tell("access"),
                    "win" => match (rest, &big) {
                        ("ready", _) => fresh = true,
                        ("drag", Some((_, window))) => _ = window.drag_window(),
                        ("close", _) if !UPDATING.load(Relaxed) => {
                            *flow = ControlFlow::Exit;
                            return;
                        }
                        ("max", Some((_, window))) => real(window).performZoom(None),
                        _ => {}
                    },
                    // the cursor says this as well when it leaves, and during an update it is about to come back
                    "quit" if UPDATING.load(Relaxed) => {}
                    "quit" => {
                        tell("quit");
                        *flow = ControlFlow::Exit;
                        return;
                    }
                    _ => {
                        obey(&command);
                        fresh = true;
                    }
                }
            }
            _ => {}
        }
        let big_shown = big.as_ref().is_some_and(|b| b.1.is_visible() && !b.1.is_minimized());
        // shortcuts and the menu change things too; pages only hear about it when something is different
        if (open_now || big_shown) && (fresh || looked.elapsed() > Duration::from_millis(400)) {
            looked = Instant::now();
            let now = state();
            let but_the_clock =
                now.split(',').filter(|p| !p.starts_with("\"left\":")).chain([if now.contains("\"left\":0,") { "" } else { "on" }]);
            let but_the_clock: String = but_the_clock.collect();
            if fresh || but_the_clock != told {
                told = but_the_clock;
                for (view, window) in small.iter().chain(&big) {
                    dress(window);
                    _ = view.evaluate_script(&format!("update({now})"));
                }
            }
        }
        if let Some((_, window)) = &small {
            if open_now && close {
                (open_now, changed) = (false, Instant::now());
                fade_out(window);
            } else if !open_now && window.is_visible() && changed.elapsed() > Duration::from_millis(140) {
                window.set_visible(false);
            }
        }
        let small_shown = small.as_ref().is_some_and(|s| s.1.is_visible());
        if big.as_ref().is_some_and(|b| b.1.is_visible() || b.1.is_minimized()) {
            changed = changed.max(looked);
        } else if !small_shown && changed.elapsed() > STAY && !UPDATING.load(Relaxed) {
            *flow = ControlFlow::Exit;
            return;
        }
        let nap = match (small_shown, open_now || big_shown) {
            (true, false) => 50,
            (_, true) => 400,
            _ => 5000,
        };
        *flow = ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(nap));
    });
}
