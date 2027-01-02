//! How the two programs talk to each other: a few words each way, over a port that only they know by name.

use crate::sys::{CFRelease, Ref};
use objc2::rc::Retained;
use objc2_foundation::NSString;
use std::ffi::c_void;
use std::ptr::{null, null_mut};

/// The cursor's port and the settings window's.
pub const CURSOR: &str = "app.glide.mac.cursor";
pub const PANEL: &str = "app.glide.mac.panel";

type Heard = unsafe extern "C" fn(Ref, i32, Ref, *mut c_void) -> Ref;

unsafe extern "C" {
    fn CFMessagePortCreateLocal(allocator: Ref, name: Ref, heard: Heard, context: Ref, free: *mut u8) -> Ref;
    fn CFMessagePortCreateRemote(allocator: Ref, name: Ref) -> Ref;
    fn CFMessagePortCreateRunLoopSource(allocator: Ref, port: Ref, order: isize) -> Ref;
    fn CFMessagePortSendRequest(port: Ref, id: i32, data: Ref, send: f64, receive: f64, mode: Ref, reply: *mut Ref) -> i32;
    fn CFRunLoopGetMain() -> Ref;
    fn CFRunLoopAddSource(run_loop: Ref, source: Ref, mode: Ref);
    fn CFDataCreate(allocator: Ref, bytes: *const u8, len: isize) -> Ref;
    fn CFDataGetBytePtr(data: Ref) -> *const u8;
    fn CFDataGetLength(data: Ref) -> isize;
    static kCFRunLoopCommonModes: Ref;
    static kCFRunLoopDefaultMode: Ref;
}

static mut ANSWER: Option<fn(&str) -> String> = None;

unsafe fn text(data: Ref) -> String {
    // an empty one has no address at all
    if data.is_null() || unsafe { CFDataGetLength(data) } < 1 {
        return String::new();
    }
    let bytes = unsafe { std::slice::from_raw_parts(CFDataGetBytePtr(data), CFDataGetLength(data).max(0) as usize) };
    String::from_utf8_lossy(bytes).into_owned()
}

unsafe extern "C" fn heard(_: Ref, _: i32, data: Ref, _: *mut c_void) -> Ref {
    unsafe {
        let Some(answer) = ANSWER else { return null() };
        let out = answer(&text(data));
        CFDataCreate(null(), out.as_ptr(), out.len() as isize) // the system releases it
    }
}

/// The name of a port. A copy that is being tried out has ports of its own, so that it never talks to the real one.
fn port(name: &str) -> Retained<NSString> {
    let test = if cfg!(feature = "demo") { std::env::var("GLIDE_TEST").unwrap_or_default() } else { String::new() };
    NSString::from_str(&format!("{name}{test}"))
}

/// Opens a port and answers on it. False when another copy of this program already has it. To be called once, from `main`.
pub fn listen(name: &str, answer: fn(&str) -> String) -> bool {
    let name = port(name);
    unsafe {
        ANSWER = Some(answer);
        let port = CFMessagePortCreateLocal(null(), Retained::as_ptr(&name) as Ref, heard, null(), null_mut());
        if port.is_null() {
            return false;
        }
        let source = CFMessagePortCreateRunLoopSource(null(), port, 0);
        CFRunLoopAddSource(CFRunLoopGetMain(), source, kCFRunLoopCommonModes);
    }
    true
}

/// Says something to the other program and returns what it answers. None when it is not running.
pub fn say(name: &str, what: &str) -> Option<String> {
    let name = port(name);
    unsafe {
        let port = CFMessagePortCreateRemote(null(), Retained::as_ptr(&name) as Ref);
        if port.is_null() {
            return None;
        }
        let data = CFDataCreate(null(), what.as_ptr(), what.len() as isize);
        let mut reply = null();
        let done = CFMessagePortSendRequest(port, 1, data, 1.0, 1.0, kCFRunLoopDefaultMode, &mut reply);
        CFRelease(data);
        CFRelease(port);
        let out = (done == 0).then(|| text(reply));
        if !reply.is_null() {
            CFRelease(reply);
        }
        out
    }
}
