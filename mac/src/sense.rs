//! What the badges report, and the click sounds.

use crate::fx::Part;
use crate::shape::{GRAB, HAND, HOLD, OPEN};
use crate::{mic, settings, sys};
use objc2::AnyThread;
use objc2::rc::Retained;
use objc2_app_kit::{NSEvent, NSEventModifierFlags, NSPasteboard, NSSound};
use objc2_foundation::{NSArray, NSData, NSString};
use std::cell::RefCell;

/// When something was last typed and when the mouse was last used, in seconds ago. Which key it was is never known here.
#[derive(Clone, Copy)]
pub struct Hands {
    pub key: f64,
    pub mouse: f64,
    /// How many key presses there were.
    pub keys: u32,
}

impl Hands {
    pub fn now() -> Self {
        Hands { key: sys::since_key(), mouse: sys::since_mouse(), keys: sys::keys() }
    }

    /// The last thing that happened was a key.
    fn typing(&self) -> bool {
        self.key < self.mouse
    }

    /// As long as the Typing badge would stay after the last key, and a little more so that it goes first.
    pub fn typed_lately(&self) -> bool {
        self.typing() && self.key < 1.4
    }
}

/// Typing is a few keys in a row, not one shortcut.
#[derive(Default)]
struct Typing {
    seen: u32,
    strokes: u32,
    last: f64,
}

impl Typing {
    fn step(&mut self, hands: &Hands, shortcut: bool, now: f64) -> bool {
        if now - self.last > 1.2 {
            self.strokes = 0;
        }
        let new = hands.keys.wrapping_sub(self.seen);
        if new != 0 {
            self.seen = hands.keys;
            if hands.key < 1.2 && !shortcut {
                (self.strokes, self.last) = (self.strokes + new.min(3), now);
            }
        }
        self.strokes >= 3
    }
}

/// Apps hide the mouse cursor while you type, which would take the badges away just then. This remembers the cursor until
/// the mouse moves. Games hide it while the mouse is in use, so they are left alone.
#[derive(Default)]
pub struct Kept {
    was: Option<usize>,
    shape: Option<usize>,
}

impl Kept {
    pub fn step(&mut self, shape: Option<usize>, gone: bool, hands: &Hands) -> Option<usize> {
        if !gone {
            *self = Kept { was: shape, shape: None };
            return shape;
        }
        if let Some(was) = self.was.take()
            && hands.typing()
        {
            self.shape = Some(was);
        }
        // the app shows its cursor again as soon as the mouse moves; if it does not, let go
        if !hands.typing() {
            self.shape = None;
        }
        self.shape
    }
}

#[derive(Default)]
pub struct Grip(Option<usize>);

impl Grip {
    pub fn step(&mut self, shape: Option<usize>, held: bool) -> Option<usize> {
        let shape = if held && shape == Some(HAND) { Some(HOLD) } else { shape };
        self.0 = match shape {
            _ if !held => None,
            Some(HOLD) => Some(HOLD),
            Some(OPEN | GRAB) => Some(GRAB),
            _ => self.0,
        };
        shape.or(self.0)
    }
}

fn held(keys: NSEventModifierFlags) -> bool {
    NSEvent::modifierFlags_class().contains(keys)
}

/// Notices that a screenshot is about to be taken, so that the cursor can stay out of it.
#[derive(Default)]
pub struct Snip {
    until: f64,
    look_until: f64,
    looked: f64,
}

impl Snip {
    /// Command and Shift are held before the 3, 4, 5 or 6, which is time enough.
    pub fn step(&mut self, now: f64) -> bool {
        if held(NSEventModifierFlags::Command | NSEventModifierFlags::Shift) {
            (self.until, self.look_until) = (now + 2.0, now + 120.0);
        }
        // choosing what to photograph can take a while, and macOS shows its own windows for that
        if now < self.look_until && now >= self.until - 0.3 && now - self.looked > 0.25 {
            self.looked = now;
            if choosing() {
                self.until = now + 1.0;
            } else {
                self.look_until = now.min(self.look_until);
            }
        }
        now < self.until
    }

    pub fn busy(&self, now: f64) -> bool {
        now < self.until.max(self.look_until)
    }
}

/// Whether the screenshot tools of macOS are on the screen.
fn choosing() -> bool {
    use objc2_foundation::{NSDictionary, ns_string};
    unsafe extern "C" {
        fn CGWindowListCopyWindowInfo(option: u32, relative: u32) -> *mut NSArray<NSDictionary<NSString, NSString>>;
    }
    const ON_SCREEN: u32 = 1;
    let all = unsafe { Retained::from_raw(CGWindowListCopyWindowInfo(ON_SCREEN, 0)) };
    let tools = ["screencaptureui", "Screenshot", "Shottr", "CleanShot X", "Snagit"];
    let Some(all) = all else { return false };
    all.iter().any(|w| {
        let owner = w.objectForKey(ns_string!("kCGWindowOwnerName")).map(|n| n.to_string());
        owner.is_some_and(|n| tools.contains(&n.as_str()))
    })
}

/// Things worth a badge, collected a few times a second.
#[derive(Default)]
pub struct News {
    clipboard: isize,
    language: String,
    copied_until: f64,
    language_until: f64,
    typing: Typing,
    pub done_until: f64,
}

impl News {
    pub fn new() -> Self {
        let typing = Typing { seen: sys::keys(), ..Typing::default() };
        News { clipboard: NSPasteboard::generalPasteboard().changeCount(), typing, ..News::default() }
    }

    pub fn parts(&mut self, now: f64) -> Vec<Part> {
        // only the counter that goes up on every copy; what was copied is never read
        let clipboard = NSPasteboard::generalPasteboard().changeCount();
        if clipboard != self.clipboard {
            (self.clipboard, self.copied_until) = (clipboard, now + 1.5);
        }
        let language = LANGUAGE.with_borrow(Clone::clone);
        if language != self.language && !language.is_empty() {
            if !self.language.is_empty() {
                self.language_until = now + 1.6;
            }
            self.language = language;
        }
        let keys = NSEvent::modifierFlags_class();
        let shortcut = keys.intersects(NSEventModifierFlags::Command | NSEventModifierFlags::Control);
        let typing = self.typing.step(&Hands::now(), shortcut, now);
        let caps = keys.contains(NSEventModifierFlags::CapsLock);
        // 0 off, 1 only when muted, 2 always while something uses it
        let mic = match mic::state() {
            mic::MUTED if settings::is(settings::MIC) => Some(true),
            mic::LIVE if settings::get(settings::MIC) == 2 => Some(false),
            _ => None,
        };
        let all = [
            (now < self.done_until, None, "Focus done"),
            (now < self.copied_until && settings::is(settings::COPIED), None, "Copied"),
            (mic.is_some(), mic, if mic == Some(true) { "Muted" } else { "Live" }),
            (typing && settings::is(settings::TYPING), None, "Typing"),
            (caps && settings::is(settings::CAPS), None, "Caps"),
            (now < self.language_until && settings::is(settings::LANG), None, &self.language),
        ];
        all.into_iter().filter(|p| p.0).map(|p| (p.1, p.2.to_string())).collect()
    }
}

thread_local!(static LANGUAGE: RefCell<String> = const { RefCell::new(String::new()) });

/// Looks up the keyboard language, such as "EN". macOS says when it changes, so nobody has to keep asking.
pub fn read_language() {
    use sys::Ref;
    unsafe extern "C" {
        fn TISCopyCurrentKeyboardInputSource() -> Ref;
        fn TISGetInputSourceProperty(source: Ref, key: Ref) -> Ref;
        static kTISPropertyInputSourceLanguages: Ref;
    }
    let found = unsafe {
        let source = TISCopyCurrentKeyboardInputSource();
        if source.is_null() {
            return;
        }
        let all = TISGetInputSourceProperty(source, kTISPropertyInputSourceLanguages) as *const NSArray<NSString>;
        let first = all.as_ref().and_then(|a| a.firstObject()).map(|l| l.to_string());
        sys::CFRelease(source);
        first
    };
    // "zh-Hans" and the like are still one language
    let short = found.unwrap_or_default().split('-').next().unwrap_or_default().to_uppercase();
    LANGUAGE.set(short);
}

/// A short tick with the character of the material, as a WAV file in memory.
fn tick(material: usize) -> Vec<u8> {
    const RATE: u32 = 44100;
    let (pitch, len) = [(900.0, 0.06), (1700.0, 0.12), (520.0, 0.06), (260.0, 0.06f32), (260.0, 0.06), (900.0, 0.06)][material];
    let mut turn = 0.0f32;
    let samples: Vec<u8> = (0..(len * 1.2 * RATE as f32) as u32)
        .flat_map(|i| {
            let t = i as f32 / RATE as f32;
            turn += pitch * 0.55f32.powf((t / 0.05).min(1.0)) / RATE as f32;
            let wave = (turn * std::f32::consts::TAU).sin();
            let start = (t / 0.001).min(1.0); // no pop at the beginning
            ((wave * start * (-t * 7.0 / len).exp() * 0.12 * 32767.0) as i16).to_le_bytes()
        })
        .collect();
    let mut wav = Vec::with_capacity(44 + samples.len());
    wav.extend(b"RIFF");
    wav.extend((36 + samples.len() as u32).to_le_bytes());
    wav.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    wav.extend(RATE.to_le_bytes());
    wav.extend((RATE * 2).to_le_bytes());
    wav.extend(b"\x02\0\x10\0data");
    wav.extend((samples.len() as u32).to_le_bytes());
    wav.extend(samples);
    wav
}

pub fn click(material: usize) {
    thread_local!(static SOUNDS: RefCell<[Option<Retained<NSSound>>; 6]> = const { RefCell::new([const { None }; 6]) });
    SOUNDS.with_borrow_mut(|sounds| {
        let sound = &mut sounds[material];
        if sound.is_none() {
            *sound = NSSound::initWithData(NSSound::alloc(), &NSData::with_bytes(&tick(material)));
        }
        if let Some(sound) = sound {
            sound.stop();
            sound.play();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing_is_told_from_shortcuts_and_the_mouse() {
        let hands = |keys| Hands { key: 0.01, mouse: 3.0, keys };
        let run = |shortcut| {
            let mut t = Typing::default();
            (1..=6).map(|i| t.step(&hands(i), shortcut, i as f64 * 0.15)).collect::<Vec<_>>()
        };
        assert_eq!(run(false), [false, false, true, true, true, true]);
        assert!(!run(true).contains(&true)); // Command held down
        let mut t = Typing { seen: 9, strokes: 5, last: 1.0 };
        assert!(t.step(&hands(9), false, 2.0));
        assert!(!t.step(&hands(9), false, 2.3)); // stopped
    }

    #[test]
    fn badges_stay_when_typing_hides_the_cursor_but_not_in_games() {
        let mut k = Kept::default();
        let h = |key, mouse| Hands { key, mouse, keys: 0 };
        assert_eq!(k.step(Some(2), false, &h(0.1, 1.0)), Some(2));
        assert_eq!(k.step(None, true, &h(0.1, 1.1)), Some(2)); // hidden by a key
        assert!(h(0.1, 1.0).typed_lately() && !h(0.1, 0.0).typed_lately());
        assert!(!h(1.5, 2.0).typed_lately()); // typing stopped, so the app may hide it
        assert_eq!(k.step(None, true, &h(0.5, 9.0)), Some(2));
        assert_eq!(k.step(None, true, &h(0.5, 0.0)), None); // the mouse moves and it stays hidden
        assert_eq!(k.step(Some(1), false, &h(0.5, 0.0)), Some(1));
        assert_eq!(k.step(None, true, &h(0.5, 0.0)), None); // hidden while the mouse is in use
    }

    #[test]
    fn the_hand_stays_closed_through_a_whole_drag() {
        let mut g = Grip::default();
        assert_eq!(g.step(Some(HAND), false), Some(HAND));
        assert_eq!(g.step(Some(HAND), true), Some(HOLD));
        assert!((0..1000).all(|_| g.step(None, true) == Some(HOLD)));
        assert_eq!(g.step(None, false), None);
        assert_eq!(g.step(None, true), None);
        assert_eq!((g.step(Some(OPEN), true), g.step(None, true)), (Some(OPEN), Some(GRAB)));
        assert_eq!((g.step(Some(0), true), g.step(None, true)), (Some(0), Some(GRAB)));
        assert_eq!((g.step(Some(0), false), g.step(None, true)), (Some(0), None));
    }

    #[test]
    fn the_sounds_are_valid_and_quiet() {
        for m in 0..6 {
            let wav = tick(m);
            assert_eq!(wav.len(), 44 + u32::from_le_bytes(wav[40..44].try_into().unwrap()) as usize);
            let loudest = wav[44..].as_chunks::<2>().0.iter().map(|s| i16::from_le_bytes(*s).unsigned_abs()).max().unwrap();
            assert!((500..5000).contains(&loudest), "{loudest}");
        }
    }
}
