# Security

Please do not open a public issue for something that could harm people who use Glide. Use
[Report a vulnerability](https://github.com/StefanosKontopoulos/Glide-for-macOS/security/advisories/new) instead: only the maintainer sees it.

Only the [latest release](https://github.com/StefanosKontopoulos/Glide-for-macOS/releases/latest) gets fixes.

## What Glide may and may not do

- It runs as you, without administrator rights, and needs no permission. Accessibility is optional.
- It never reads the screen, which keys you press, or what you copy.
- It only ever talks to `github.com`: for the number of the newest version, and for that version after you pressed **Update**.
  It installs nothing that differs from the checksum published with the release.
- Every release is built by GitHub from the code in this repository, with a signed record of that
  (`gh attestation verify Glide-*.dmg --repo StefanosKontopoulos/Glide-for-macOS`).

Anything that breaks one of these is worth a report.
