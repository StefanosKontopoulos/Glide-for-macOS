//! Whether there is a newer version. Nothing is ever downloaded and run: the button only opens the page that has it.

use std::process::Command;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const RELEASES: &str = "https://github.com/StefanosKontopoulos/Glide-for-macOS/releases/latest";

fn numbers(version: &str) -> Option<[u32; 3]> {
    let parts: Option<Vec<u32>> = version.split('.').map(|p| p.parse().ok()).collect();
    parts?.try_into().ok()
}

/// latest.txt has the version on its first line.
fn read(text: &str) -> Option<String> {
    let [a, b, c] = numbers(text.lines().next()?.trim())?;
    ([a, b, c] > numbers(VERSION)?).then(|| format!("{a}.{b}.{c}"))
}

/// A newer version, if there is one. Takes a moment.
pub fn check() -> Option<String> {
    let safe = ["-q", "-fsSL", "--proto", "=https", "--proto-redir", "=https", "--max-filesize", "100000", "--max-time", "20"];
    let out = Command::new("/usr/bin/curl").args(safe).arg(format!("{RELEASES}/download/latest.txt")).output().ok()?;
    read(&String::from_utf8(out.stdout).ok().filter(|_| out.status.success())?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_newer_versions_are_news() {
        assert_eq!(read("99.8.7\nRUQ").as_deref(), Some("99.8.7"));
        for bad in [VERSION, "", "9.8", "0.0.1\nx", "<!doctype html>\n<html>", "9.8.7.6\nx"] {
            assert!(read(bad).is_none(), "{bad}");
        }
        assert!(numbers("1.10.0") > numbers("1.9.9"));
    }
}
