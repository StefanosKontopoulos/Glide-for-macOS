# Contributing

Thank you for wanting to make Glide better. Bug reports, ideas and pull requests are all welcome.

## Something is wrong

[Open an issue](https://github.com/StefanosKontopoulos/Glide-for-macOS/issues/new/choose) and say which Mac and macOS you have, and what
you did just before. For anything that touches security, see [SECURITY.md](SECURITY.md) instead.

## Changing the code

1. Fork the repository and make a branch for your change.
2. Build it and try it: `sh mac/build.sh install`.
3. Run what GitHub will run:

   ```sh
   cd mac
   cargo fmt --check
   cargo clippy --bins -- -D warnings
   cargo test --bins
   ```

4. Open a pull request and say what changes for the person who uses Glide. A short film or a picture helps.

For something large, please open an issue first, so that nobody works for nothing.

## Where things are

- `mac/` is the Mac app. [`mac/README.md`](mac/README.md) says what is in each file.
- `src/`, `ui/` and `assets/` come from [the original](https://github.com/fr4gout/glide). The Mac app uses `glide.rs`, `shape.rs`, `fx.rs`,
  `text.rs`, `settings.rs` and `panel.html` from there. Change them as little as you can, and behind
  `#[cfg(target_os = "macos")]`: that keeps new versions of the original easy to take in. A change that is good for Windows too
  belongs [there](https://github.com/fr4gout/glide).

## What matters here

- **It must cost nothing at rest.** Nothing may run while nothing moves. If you add something that looks again and again, measure it
  and say so in the pull request.
- **The normal cursor must always come back,** whatever happens.
- **No new permissions,** and nothing that reads the screen, the keys or the clipboard.
- **Undocumented parts of macOS** are looked up while Glide runs (see `private!` in `mac/src/sys.rs`), and their absence may only cost one
  feature.

## Trying things out without your own mouse

`cargo run --release --features demo --bin Glide` with `GLIDE_DEMO=file` follows a pretend mouse from a file, and leaves the real one
alone. `mac/src/demo.rs` says what goes into the file.

## The film in the README

It is drawn and not recorded: `mac/examples/film.rs` runs the cursor through a list of places and hands the pictures to ffmpeg.
The pictures of the app come from `design/snap.swift` and `design/mac.html`.

## A new release

1. Change the version in `mac/Cargo.toml` and write into `CHANGELOG.md` what is new.
2. Push a tag such as `v1.0.1`. GitHub builds the app for both kinds of Mac and publishes it.
