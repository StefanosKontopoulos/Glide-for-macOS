//! Whether you can be heard: the microphone's switch in macOS, and the mute button of the app you are calling with. The
//! microphone is never listened to, and nothing else in that app is looked at or kept.

use crate::settings;
use crate::sys::{CFRelease, Ref};
use objc2::rc::Retained;
use objc2_app_kit::NSRunningApplication;
use objc2_foundation::{NSArray, NSNumber, NSString, ns_string};
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, Ordering::Relaxed};
use std::sync::mpsc::{Sender, channel};
use std::time::{Duration, Instant};

pub const MUTED: u8 = 1;
/// An app is using the microphone and it is not muted.
pub const LIVE: u8 = 2;

static STATE: AtomicU8 = AtomicU8::new(0);
static WAKE: OnceLock<Sender<bool>> = OnceLock::new();

pub fn state() -> u8 {
    STATE.load(Relaxed)
}

pub fn flip() {
    wake(true);
}

/// Look again, because a setting changed.
pub fn look() {
    wake(false);
}

fn wake(flip: bool) {
    if let Some(to) = WAKE.get() {
        _ = to.send(flip);
    }
}

/// Mutes, unmutes and watches the microphone. macOS says when somebody starts or stops using it, so until then this
/// sleeps, and only during a call it looks at the mute button twice a second.
pub fn watch() {
    let (to, from) = channel();
    if WAKE.set(to).is_err() {
        return;
    }
    std::thread::spawn(move || {
        let (mut before, mut news, mut heard) = (None, false, 0);
        let mut button = Button::default();
        listen(SYSTEM, DEFAULT_INPUT, GLOBAL);
        loop {
            // this thread has nobody to tidy up after it, and a call can last for hours
            let flip = objc2::rc::autoreleasepool(|_| {
                // asked for afresh each time, because people plug in headsets
                let mic = default_mic();
                if mic != heard {
                    heard = mic;
                    listen(mic, IN_USE, GLOBAL);
                    listen(mic, SILENCED, INPUT);
                }
                let now = muted(mic);
                // a microphone that has been muted all along is not news
                if now != before {
                    news = now == Some(true) && before == Some(false);
                    before = now;
                }
                let wanted = settings::is(settings::MIC);
                let busy = wanted && get::<u32>(mic, IN_USE, GLOBAL).is_some_and(|n| n != 0);
                let users = if busy { users() } else { vec![] };
                if users.is_empty() {
                    button = Button::default();
                }
                let silent = busy && now == Some(true);
                let quiet = news || silent || users.iter().find_map(|u| button.pressed(u)) == Some(true);
                let state = if quiet { MUTED } else { !users.is_empty() as u8 * LIVE };
                if STATE.swap(state, Relaxed) != state {
                    crate::stir_later();
                }
                let pause = Duration::from_millis(if users.is_empty() { 3_600_000 } else { 500 });
                from.recv_timeout(pause) == Ok(true)
            });
            if flip {
                switch(default_mic());
            }
            while let Ok(flip) = from.try_recv() {
                if flip {
                    switch(default_mic());
                }
            }
        }
    });
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Address {
    what: u32,
    scope: u32,
    element: u32,
}

type Heard = unsafe extern "C" fn(u32, u32, *const Address, *mut c_void) -> i32;

unsafe extern "C" {
    fn AudioObjectGetPropertyDataSize(id: u32, at: *const Address, more: u32, with: Ref, size: *mut u32) -> i32;
    fn AudioObjectGetPropertyData(id: u32, at: *const Address, more: u32, with: Ref, size: *mut u32, out: *mut c_void) -> i32;
    fn AudioObjectSetPropertyData(id: u32, at: *const Address, more: u32, with: Ref, size: u32, value: Ref) -> i32;
    fn AudioObjectIsPropertySettable(id: u32, at: *const Address, out: *mut u8) -> i32;
    fn AudioObjectHasProperty(id: u32, at: *const Address) -> u8;
    fn AudioObjectAddPropertyListener(id: u32, at: *const Address, heard: Heard, with: *mut c_void) -> i32;
}

const fn name(text: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*text)
}
const SYSTEM: u32 = 1;
const GLOBAL: u32 = name(b"glob");
const INPUT: u32 = name(b"inpt");
const DEFAULT_INPUT: u32 = name(b"dIn ");
const IN_USE: u32 = name(b"gone");
const SILENCED: u32 = name(b"mute");
const VOLUME: u32 = name(b"volm");
const PROGRAMS: u32 = name(b"prs#");
const PROGRAM_ID: u32 = name(b"ppid");
const PROGRAM_LISTENS: u32 = name(b"piri");

fn get<T: Default>(id: u32, what: u32, scope: u32) -> Option<T> {
    let (at, mut out, mut size) = (Address { what, scope, element: 0 }, T::default(), size_of::<T>() as u32);
    let failed = unsafe { AudioObjectGetPropertyData(id, &at, 0, null(), &mut size, &mut out as *mut T as _) } != 0;
    (!failed && size as usize == size_of::<T>()).then_some(out)
}

fn put<T>(id: u32, what: u32, value: T) -> bool {
    let (at, mut can) = (Address { what, scope: INPUT, element: 0 }, 0);
    unsafe {
        AudioObjectHasProperty(id, &at) != 0
            && AudioObjectIsPropertySettable(id, &at, &mut can) == 0
            && can != 0
            && AudioObjectSetPropertyData(id, &at, 0, null(), size_of::<T>() as u32, &value as *const T as _) == 0
    }
}

fn listen(id: u32, what: u32, scope: u32) {
    unsafe extern "C" fn heard(_: u32, _: u32, _: *const Address, _: *mut c_void) -> i32 {
        look();
        0
    }
    unsafe { AudioObjectAddPropertyListener(id, &Address { what, scope, element: 0 }, heard, null_mut()) };
}

fn default_mic() -> u32 {
    get(SYSTEM, DEFAULT_INPUT, GLOBAL).unwrap_or(0)
}

/// Microphones without a mute switch are turned all the way down instead.
fn muted(mic: u32) -> Option<bool> {
    get::<u32>(mic, SILENCED, INPUT).map(|m| m != 0).or_else(|| get::<f32>(mic, VOLUME, INPUT).map(|v| v == 0.0))
}

/// macOS' own switch on the microphone that calls use.
fn switch(mic: u32) {
    static LOUD: AtomicU8 = AtomicU8::new(75);
    let Some(now) = muted(mic) else { return };
    if !put(mic, SILENCED, !now as u32) {
        if let Some(v) = get::<f32>(mic, VOLUME, INPUT).filter(|v| *v > 0.0) {
            LOUD.store((v * 100.0) as u8, Relaxed);
        }
        put(mic, VOLUME, if now { LOUD.load(Relaxed) as f32 / 100.0 } else { 0.0f32 });
    }
}

/// A program that is using a microphone.
#[derive(Clone, PartialEq)]
struct User {
    pid: i32,
    browser: bool,
}

const BROWSERS: [&str; 10] = [
    "com.google.Chrome",
    "com.apple.Safari",
    "com.apple.WebKit",
    "org.mozilla.firefox",
    "com.microsoft.edgemac",
    "com.brave.Browser",
    "com.operasoftware.Opera",
    "com.vivaldi.Vivaldi",
    "company.thebrowser",
    "org.chromium.Chromium",
];

fn users() -> Vec<User> {
    let (at, mut size) = (Address { what: PROGRAMS, scope: GLOBAL, element: 0 }, 0);
    let mut all = vec![];
    unsafe {
        if AudioObjectGetPropertyDataSize(SYSTEM, &at, 0, null(), &mut size) != 0 {
            return all;
        }
        let mut ids = vec![0u32; size as usize / 4];
        if AudioObjectGetPropertyData(SYSTEM, &at, 0, null(), &mut size, ids.as_mut_ptr() as _) != 0 {
            return all;
        }
        for id in ids {
            if get::<u32>(id, PROGRAM_LISTENS, GLOBAL).is_some_and(|n| n != 0)
                && let Some(user) = get::<i32>(id, PROGRAM_ID, GLOBAL).and_then(app_of)
                && !all.contains(&user)
            {
                all.push(user);
            }
        }
    }
    all
}

/// The app with the windows. Browsers and the like leave the microphone to a helper, a program inside the app.
fn app_of(pid: i32) -> Option<User> {
    let path = path_of(pid);
    let helper = path.split_once(".app/").map(|p| format!("{}.app/", p.0));
    let all = objc2_app_kit::NSWorkspace::sharedWorkspace().runningApplications();
    let is_it = |app: &NSRunningApplication| {
        let home = app.bundleURL().and_then(|u| u.path()).map(|p| format!("{p}/"));
        app.processIdentifier() == pid || home.is_some() && home == helper
    };
    // Safari's helper belongs to macOS and not to Safari
    let safari = path.contains("com.apple.WebKit");
    let name = |app: &NSRunningApplication| app.bundleIdentifier().map(|b| b.to_string()).unwrap_or_default();
    let app = all.iter().find(|a| if safari { name(a) == "com.apple.Safari" } else { is_it(a) })?;
    let browser = BROWSERS.iter().any(|b| name(&app).starts_with(b));
    Some(User { pid: app.processIdentifier(), browser })
}

fn path_of(pid: i32) -> String {
    unsafe extern "C" {
        fn proc_pidpath(pid: i32, buffer: *mut u8, size: u32) -> i32;
    }
    let mut path = vec![0u8; 4096];
    let n = unsafe { proc_pidpath(pid, path.as_mut_ptr(), path.len() as u32) };
    String::from_utf8_lossy(&path[..n.max(0) as usize]).into_owned()
}

/// What mute buttons are called: pressing it mutes you.
// ponytail: whole phrases, so a language or a wording that is missing shows no badge; add it here
const MUTE: &[&str] = &[
    "mute", // English
    "stummschalten",
    "stumm schalten",
    "stumm",
    "mikrofon stummschalten", // German
    "rendre muet",
    "couper le micro",
    "désactiver le son",
    "muet", // French
    "silenciar",
    "silenciar micrófono",
    "silenciar el micrófono", // Spanish
    "silenciar microfone",
    "mutar",
    "ativar mudo",
    "desativar som", // Portuguese
    "silenzia",
    "silenzia microfono",
    "disattiva audio", // Italian
    "dempen",
    "microfoon dempen", // Dutch
    "wycisz",
    "wycisz mikrofon", // Polish
    "откл. микрофон",
    "отключить микрофон",
    "отключить звук",
    "заглушить", // Russian
    "вимкнути звук",
    "заглушити", // Ukrainian
    "sustur",
    "sesi kapat", // Turkish
    "ミュート",
    "음소거",
    "마이크 음소거",
    "静音",
    "靜音", // Japanese, Korean, Chinese
    "म्यूट करें",
    "মিউট করুন", // Hindi, Bengali
    "σίγαση",   // Greek
];
/// Pressing it lets people hear you again, so you are muted now.
const UNMUTE: &[&str] = &[
    "unmute",
    "turn on mic",
    "turn on microphone",
    "stummschaltung aufheben",
    "mikrofon aktivieren",
    "mikrofon einschalten",
    "réactiver le micro",
    "réactiver le son",
    "activer le micro",
    "activer le microphone",
    "ne plus rendre muet",
    "activar micrófono",
    "activar el micrófono",
    "reactivar audio",
    "activar audio",
    "dejar de silenciar",
    "desactivar silencio",
    "ativar microfone",
    "ativar o microfone",
    "ligar microfone",
    "ligar o microfone",
    "ativar som",
    "desativar mudo",
    "desmutar",
    "attiva microfono",
    "attiva il microfono",
    "riattiva audio",
    "attiva audio",
    "microfoon aanzetten",
    "microfoon inschakelen",
    "dempen opheffen",
    "włącz mikrofon",
    "wyłącz wyciszenie",
    "anuluj wyciszenie",
    "включить микрофон",
    "вкл. микрофон",
    "включить звук",
    "увімкнути мікрофон",
    "ввімкнути мікрофон",
    "увімкнути звук",
    "mikrofonu aç",
    "sesi aç",
    "susturmayı kaldır",
    "マイクをオンにする",
    "ミュートを解除",
    "ミュート解除",
    "마이크 켜기",
    "음소거 해제",
    "마이크 음소거 해제",
    "取消静音",
    "取消靜音",
    "解除静音",
    "打开麦克风",
    "開啟麥克風",
    "माइक्रोफ़ोन चालू करें",
    "अनम्यूट करें",
    "মাইক্রোফোন চালু করুন",
    "আনমিউট করুন",
    "aktifkan mikrofon",
    "κατάργηση σίγασης",
    "ενεργοποίηση μικροφώνου",
    "άνοιγμα μικροφώνου",
];
/// Pressing it switches the microphone off, so you can be heard now.
const MIC_OFF: &[&str] = &[
    "turn off mic",
    "turn off microphone",
    "mikrofon deaktivieren",
    "mikrofon ausschalten",
    "désactiver le micro",
    "désactiver le microphone",
    "desactivar micrófono",
    "desactivar el micrófono",
    "desativar microfone",
    "desativar o microfone",
    "desligar microfone",
    "desligar o microfone",
    "disattiva microfono",
    "disattiva il microfono",
    "microfoon uitzetten",
    "microfoon uitschakelen",
    "wyłącz mikrofon",
    "выключить микрофон",
    "вимкнути мікрофон",
    "mikrofonu kapat",
    "マイクをオフにする",
    "마이크 끄기",
    "关闭麦克风",
    "關閉麥克風",
    "माइक्रोफ़ोन बंद करें",
    "মাইক্রোফোন বন্ধ করুন",
    "nonaktifkan mikrofon",
    "matikan mikrofon",
    "απενεργοποίηση μικροφώνου",
    "κλείσιμο μικροφώνου",
];
/// How the word microphone looks in those languages.
const MIC: &[&str] = &["mic", "mikro", "микро", "мікро", "マイク", "마이크", "麦克风", "麥克風", "माइक", "মাইক", "microfoon", "μικρ"];

/// What a button says about being muted, going by its name and whether it is switched on.
fn verdict(name: &str, on: Option<bool>, browser: bool) -> Option<bool> {
    let name = name.to_lowercase();
    let starts = |word: &&str| name.strip_prefix(*word).is_some_and(|rest| !rest.starts_with(char::is_alphanumeric));
    // in a browser, "Mute" alone usually belongs to a video
    if browser && !MIC.iter().any(|m| name.contains(m)) {
        None
    } else if UNMUTE.iter().any(starts) {
        Some(true) // first, because in some languages it begins with the word for mute
    } else if MUTE.iter().any(starts) {
        Some(on.unwrap_or(false))
    } else {
        MIC_OFF.iter().any(starts).then_some(false)
    }
}

unsafe extern "C" {
    fn AXUIElementCreateApplication(pid: i32) -> Ref;
    fn AXUIElementCopyAttributeValue(of: Ref, name: Ref, out: *mut Ref) -> i32;
    fn AXUIElementSetAttributeValue(of: Ref, name: Ref, value: Ref) -> i32;
    fn AXUIElementSetMessagingTimeout(of: Ref, seconds: f32) -> i32;
    fn AXIsProcessTrusted() -> u8;
    fn CFRetain(what: Ref) -> Ref;
    fn CFGetTypeID(what: Ref) -> usize;
    fn CFStringGetTypeID() -> usize;
    fn CFNumberGetTypeID() -> usize;
    fn CFBooleanGetTypeID() -> usize;
}

/// Reading the buttons of other apps needs "Accessibility" in System Settings. Without it only macOS' own switch counts.
pub fn may_read_buttons() -> bool {
    unsafe { AXIsProcessTrusted() != 0 }
}

/// Has macOS ask for it, and say where the switch is. It is this program that needs it, not the settings window.
pub fn ask_for_access() {
    use objc2_foundation::NSDictionary;
    unsafe extern "C" {
        fn AXIsProcessTrustedWithOptions(options: Ref) -> u8;
    }
    let yes = NSNumber::new_bool(true);
    let options = NSDictionary::from_slices(&[ns_string!("AXTrustedCheckOptionPrompt")], &[&*yes]);
    unsafe { AXIsProcessTrustedWithOptions(Retained::as_ptr(&options) as Ref) };
}

/// Something on the screen, the way screen readers see it.
struct Element(Ref);

impl Drop for Element {
    fn drop(&mut self) {
        unsafe { CFRelease(self.0) };
    }
}

impl Element {
    fn get(&self, name: &NSString) -> Option<Element> {
        let mut out = null();
        let failed = unsafe { AXUIElementCopyAttributeValue(self.0, name as *const NSString as Ref, &mut out) } != 0;
        (!failed && !out.is_null()).then_some(Element(out))
    }

    fn text(&self, name: &NSString) -> Option<String> {
        let found = self.get(name)?;
        unsafe { (CFGetTypeID(found.0) == CFStringGetTypeID()).then(|| (*(found.0 as *const NSString)).to_string()) }
    }

    fn on(&self, name: &NSString) -> Option<bool> {
        let found = self.get(name)?;
        unsafe {
            let kind = CFGetTypeID(found.0);
            (kind == CFNumberGetTypeID() || kind == CFBooleanGetTypeID()).then(|| (*(found.0 as *const NSNumber)).boolValue())
        }
    }

    fn all(&self, name: &NSString) -> Vec<Element> {
        let Some(list) = self.get(name) else { return vec![] };
        let list = unsafe { &*(list.0 as *const NSArray) };
        list.iter().map(|e| Element(unsafe { CFRetain(Retained::as_ptr(&e) as Ref) })).collect()
    }
}

/// The mute button of a call app, found the way screen readers find it.
#[derive(Default)]
struct Button {
    found: Option<(i32, Element)>,
    searched: Option<Instant>,
}

impl Button {
    /// None when the app has no such button, or it cannot be seen right now.
    fn pressed(&mut self, app: &User) -> Option<bool> {
        if !may_read_buttons() {
            return None;
        }
        if let Some((of, button)) = &self.found
            && *of == app.pid
            && let Some((muted, _)) = read(button, app.browser)
        {
            return Some(muted);
        }
        self.found = None;
        // going through a whole window takes a moment, so not too often
        if self.searched.is_some_and(|t| t.elapsed() < Duration::from_secs(3)) {
            return None;
        }
        self.searched = Some(Instant::now());
        let button = search(app)?;
        let muted = read(&button, app.browser)?.0;
        self.found = Some((app.pid, button));
        Some(muted)
    }
}

fn search(app: &User) -> Option<Element> {
    let top = Element(unsafe { AXUIElementCreateApplication(app.pid) });
    unsafe {
        AXUIElementSetMessagingTimeout(top.0, 0.25);
        // apps made with Electron, such as Discord, only describe their windows when asked to
        let yes = NSNumber::new_bool(true);
        AXUIElementSetAttributeValue(top.0, ns_string!("AXManualAccessibility") as *const _ as Ref, Retained::as_ptr(&yes) as Ref);
    }
    let start = Instant::now();
    let mut queue: std::collections::VecDeque<_> = top.all(ns_string!("AXWindows")).into();
    let mut second = None;
    while let Some(next) = queue.pop_front() {
        if start.elapsed() > Duration::from_millis(900) {
            break;
        }
        match read(&next, app.browser) {
            // a real switch knows best; a plain button may be about something else
            Some((_, true)) => return Some(next),
            Some(_) if second.is_none() => second = Some(next),
            Some(_) => {}
            None => queue.extend(next.all(ns_string!("AXChildren"))),
        }
    }
    second
}

/// Muted or not, and whether the button is a switch.
fn read(button: &Element, browser: bool) -> Option<(bool, bool)> {
    let role = button.text(ns_string!("AXRole"))?;
    if !["AXButton", "AXCheckBox", "AXMenuButton", "AXPopUpButton"].contains(&role.as_str()) {
        return None;
    }
    let names = [ns_string!("AXTitle"), ns_string!("AXDescription"), ns_string!("AXHelp")];
    let name = names.iter().filter_map(|n| button.text(n)).find(|n| verdict(n, None, browser).is_some())?;
    let on = if role == "AXCheckBox" { button.on(ns_string!("AXValue")) } else { None };
    Some((verdict(&name, on, browser)?, on.is_some()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mute_buttons_are_understood() {
        // Discord: a switch that is always called Mute
        assert_eq!(verdict("Mute", Some(true), false), Some(true));
        assert_eq!(verdict("Mute", Some(false), false), Some(false));
        // Zoom, Teams and Meet: the name says what pressing it would do
        assert_eq!(verdict("Unmute my audio", None, false), Some(true));
        assert_eq!(verdict("Mute mic (Ctrl+Shift+M)", None, false), Some(false));
        assert_eq!(verdict("Turn on microphone (ctrl + d)", None, true), Some(true));
        assert_eq!(verdict("Turn off microphone (ctrl + d)", None, true), Some(false));
        // other languages
        assert_eq!(verdict("Stummschalten", Some(true), false), Some(true));
        assert_eq!(verdict("Rendre muet", Some(false), false), Some(false));
        assert_eq!(verdict("Désactiver le micro (Ctrl+D)", None, true), Some(false));
        assert_eq!(verdict("Включить микрофон (Ctrl+D)", None, true), Some(true));
        assert_eq!(verdict("음소거 해제", None, false), Some(true)); // begins with the word for mute
        assert_eq!(verdict("ミュートを解除", None, false), Some(true));
        assert_eq!(verdict("静音", Some(true), false), Some(true));
        assert_eq!(verdict("Ενεργοποίηση μικροφώνου (⌘D)", None, true), Some(true));
        assert_eq!(verdict("Απενεργοποίηση μικροφώνου (⌘D)", None, true), Some(false));
        assert_eq!(verdict("Silenciar", None, true), None); // a video in a browser
        // and these are about something else
        assert_eq!(verdict("Unmute (m)", None, true), None);
        assert_eq!(verdict("Deafen", Some(true), false), None);
        assert_eq!(verdict("Muted Words", None, false), None);
    }

    /// Prints what Glide would show right now: cargo test mute_state -- --ignored --nocapture
    #[test]
    #[ignore = "depends on the call you are in"]
    fn mute_state_right_now() {
        let mic = default_mic();
        println!("muted in macOS {:?}, in use {:?}", muted(mic), get::<u32>(mic, IN_USE, GLOBAL));
        println!("may read buttons: {}", may_read_buttons());
        for user in users() {
            println!("{}: muted in the app {:?}", path_of(user.pid), Button::default().pressed(&user));
        }
    }
}
