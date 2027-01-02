//! Puts a newer version in the place of this one, after somebody pressed Update. It comes from the same page as a download
//! by hand, and has to be exactly the file that page names. Until the new one runs the old one is kept, and comes back if
//! anything goes wrong.

use crate::{post, update};
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

type Done<T> = Result<T, &'static str>;

fn sha256(bytes: &[u8]) -> String {
    unsafe extern "C" {
        fn CC_SHA256(data: *const c_void, len: u32, out: *mut u8) -> *mut u8;
    }
    let mut out = [0u8; 32];
    unsafe { CC_SHA256(bytes.as_ptr().cast(), bytes.len() as u32, out.as_mut_ptr()) };
    out.iter().map(|b| format!("{b:02x}")).collect()
}

/// The sum that SHA256SUMS.txt has for a file.
fn sum<'a>(all: &'a str, file: &str) -> Option<&'a str> {
    all.lines().filter_map(|l| l.split_once("  ")).find(|l| l.1 == file).map(|l| l.0).filter(|s| s.len() == 64)
}

fn run(program: &str, args: &[&str], path: &Path) -> Option<String> {
    let out = Command::new(program).args(args).arg(path).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// Glide.app, when this program is inside one.
fn home() -> Option<PathBuf> {
    // Glide.app/Contents/Helpers/GlidePanel.app/Contents/MacOS/GlidePanel
    let me = std::env::current_exe().ok()?;
    me.ancestors().nth(6).filter(|a| a.extension().is_some_and(|e| e == "app")).map(Into::into)
}

/// Downloads the new version into `folder` and makes sure that it is whole and what it says it is.
fn get(version: &str, folder: &Path) -> Done<PathBuf> {
    let name = format!("Glide-{version}.zip");
    let sums = update::fetch(&format!("download/v{version}/SHA256SUMS.txt"), "100000", "20").ok_or("no list of sums")?;
    let sums = String::from_utf8(sums).map_err(|_| "the list of sums is no text")?;
    let wanted = sum(&sums, &name).ok_or("the list has no sum for it")?;
    let zip = update::fetch(&format!("download/v{version}/{name}"), "100000000", "600").ok_or("the download failed")?;
    if sha256(&zip) != wanted {
        return Err("the download is not the file that was published");
    }
    let file = folder.join(name);
    std::fs::write(&file, zip).map_err(|_| "no room for the download")?;
    let new = folder.join("new");
    let to = new.to_string_lossy();
    let out = Command::new("/usr/bin/ditto").args(["-x", "-k"]).arg(&file).arg(&*to).status();
    out.ok().filter(|s| s.success()).ok_or("it could not be unpacked")?;
    let app = new.join("Glide.app");
    let plain = std::fs::symlink_metadata(&app).is_ok_and(|m| m.is_dir());
    if !plain || run("/usr/bin/codesign", &["--verify", "--strict", "--deep"], &app).is_none() {
        return Err("the app in it is damaged");
    }
    let plist = app.join("Contents/Info.plist");
    let says = |key: &str| run("/usr/libexec/PlistBuddy", &["-c", &format!("Print {key}")], &plist);
    if says("CFBundleIdentifier").as_deref() != Some("app.glide.mac") || says("CFBundleShortVersionString").as_deref() != Some(version) {
        return Err("the app in it is another one");
    }
    Ok(app)
}

/// Puts `new` where `app` is and the old one at `old`. Either both happen or nothing does.
fn swap(app: &Path, new: &Path, old: &Path) -> Done<()> {
    std::fs::rename(app, old).map_err(|_| "macOS does not let Glide replace itself here")?;
    std::fs::rename(new, app).map_err(|_| {
        _ = std::fs::rename(old, app);
        "the new version could not be put in place"
    })
}

fn until(seconds: u64, done: impl Fn() -> bool) -> bool {
    let start = Instant::now();
    while !done() {
        if start.elapsed().as_secs() >= seconds {
            return false;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    true
}

fn running() -> bool {
    post::say(post::CURSOR, "state").is_some()
}

fn open(app: &Path, args: &[&str]) -> bool {
    let mut open = Command::new("/usr/bin/open");
    #[cfg(feature = "demo")]
    for name in ["GLIDE_TEST", "GLIDE_SETTINGS", "GLIDE_DEMO", "GLIDE_BEHIND", "GLIDE_RELEASES"] {
        if let Ok(value) = std::env::var(name) {
            open.arg("--env").arg(format!("{name}={value}"));
        }
    }
    // a new one in any case: macOS may still count the one that has just left
    open.args(["-g", "-n"]).arg(app).arg("--args").args(args).status().is_ok_and(|s| s.success())
}

/// Closes the cursor that runs and opens the one in `app`.
fn restart(app: &Path, args: &[&str]) -> bool {
    _ = post::say(post::CURSOR, "quit");
    until(5, || !running()) && open(app, args) && until(15, running)
}

/// The whole update, which takes a few seconds. `window`: open the app window again afterwards.
pub fn install(window: bool) -> Done<()> {
    let app = home().ok_or("this is no app")?;
    let version = update::look().ok_or("GitHub could not be asked")?.ok_or("there is nothing newer")?;
    let folder = std::env::temp_dir().join(format!("glide-update-{}", std::process::id()));
    std::fs::create_dir(&folder).map_err(|_| "no place for the download")?;
    let done = (|| {
        let (new, old) = (get(&version, &folder)?, folder.join("old.app"));
        swap(&app, &new, &old)?;
        if restart(&app, if window { &["--quiet", "--updated"] } else { &["--quiet"] }) {
            return Ok(());
        }
        let back = std::fs::rename(&app, folder.join("bad.app")).and_then(|_| std::fs::rename(&old, &app));
        restart(&app, &["--quiet"]);
        Err(if back.is_ok() { "the new version did not start, so the old one is back" } else { "the new version did not start" })
    })();
    _ = std::fs::remove_dir_all(&folder);
    done
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_published_file_has_the_right_sum() {
        let hello = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";
        assert_eq!(sha256(b"hello"), hello);
        let all = format!("{}  Glide-9.8.7.dmg\n{hello}  Glide-9.8.7.zip\nshort  Glide-1.zip\n", "0".repeat(64));
        assert_eq!(sum(&all, "Glide-9.8.7.zip"), Some(hello));
        for bad in ["Glide-9.8.8.zip", "Glide-1.zip", "9.8.7.zip", ""] {
            assert_eq!(sum(&all, bad), None, "{bad}");
        }
    }

    #[test]
    fn a_failed_swap_leaves_the_old_one_where_it_was() {
        let at = std::env::temp_dir().join(format!("glide-swap-{}", std::process::id()));
        let (app, new, old) = (at.join("Glide.app"), at.join("new.app"), at.join("old.app"));
        std::fs::create_dir_all(app.join("one")).unwrap();
        assert!(swap(&app, &new, &old).is_err(), "there is no new one");
        assert!(app.join("one").exists() && !old.exists());
        std::fs::create_dir_all(new.join("two")).unwrap();
        assert!(swap(&app, &new, &old).is_ok());
        assert!(app.join("two").exists() && old.join("one").exists() && !new.exists());
        std::fs::remove_dir_all(&at).unwrap();
    }
}
