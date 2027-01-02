//! Whether there is a newer version. Getting it is in install.rs, and only ever happens after somebody pressed Update.

use std::process::Command;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const RELEASES: &str = "https://github.com/StefanosKontopoulos/Glide-for-macOS/releases";

fn numbers(version: &str) -> Option<[u32; 3]> {
    let parts: Option<Vec<u32>> = version.split('.').map(|p| p.parse().ok()).collect();
    parts?.try_into().ok()
}

/// latest.txt has the version on its first line. None when it says something else, and nothing in it when it is no news.
fn read(text: &str) -> Option<Option<String>> {
    let [a, b, c] = numbers(text.lines().next()?.trim())?;
    Some(([a, b, c] > numbers(VERSION)?).then(|| format!("{a}.{b}.{c}")))
}

/// What is at this address, from GitHub and only over a safe connection.
pub fn fetch(path: &str, most: &str, seconds: &str) -> Option<Vec<u8>> {
    let safe = ["-q", "-fsSL", "--proto", "=https", "--proto-redir", "=https", "--max-filesize", most, "--max-time", seconds];
    // a copy that is being tried out may get its versions from a folder
    #[cfg(feature = "demo")]
    if let Some(from) = std::env::var_os("GLIDE_RELEASES") {
        return std::fs::read(std::path::Path::new(&from).join(path)).ok();
    }
    let out = Command::new("/usr/bin/curl").args(safe).arg(format!("{RELEASES}/{path}")).output().ok()?;
    out.status.success().then_some(out.stdout)
}

/// A newer version, if there is one, or None when GitHub could not be asked. Takes a moment.
pub fn look() -> Option<Option<String>> {
    read(&String::from_utf8(fetch("latest/download/latest.txt", "100000", "20")?).ok()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_newer_versions_are_news() {
        assert_eq!(read("99.8.7\nRUQ"), Some(Some("99.8.7".into())));
        for old in [VERSION, "0.0.1\nx"] {
            assert_eq!(read(old), Some(None), "{old}");
        }
        for bad in ["", "9.8", "<!doctype html>\n<html>", "9.8.7.6\nx"] {
            assert_eq!(read(bad), None, "{bad}");
        }
        assert!(numbers("1.10.0") > numbers("1.9.9"));
    }
}
