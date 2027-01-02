# How the Mac app is made

[The main README](../README.md) is for people who use Glide. This one is for people who change it.

```sh
sh mac/build.sh            # builds mac/build/Glide.app
sh mac/build.sh install    # also puts it into Applications and starts it
sh mac/build.sh release    # for both kinds of Mac, as a .dmg and a .zip
```

## Different from Windows

- macOS brings the normal cursor back by itself when a program ends, so there is no second process to guard it.
- macOS also brings the normal cursor back whenever another app or desktop comes to the front. A small guard thread notices
  and hides it again, within a thousandth of a second while Command or Control is held or fingers swipe.
- Over the Dock macOS only listens to the Dock about the cursor. Glide takes that right over while the mouse is there.
- "One window" puts a still picture of Glide on the real cursor, and that one does not glide.
- The small panel is solid instead of glass, so that it reads well over any app.
- The plus of a copy, the context menu arrow and cursors that apps draw themselves stay as they are.
- The cursors for scrolling with the wheel pressed are not recognised.
- **Update** replaces the app with the newest release of this repository, after comparing it with the published checksum. If
  the new one does not start, the old one comes back.

To take in a new version of the original:

```sh
git remote add upstream https://github.com/fr4gout/glide.git
git fetch --no-tags upstream
git merge upstream/master
```

## What is in each file

| File | |
|:--|:--|
| `../src/glide.rs`, `shape.rs`, `fx.rs`, `text.rs`, `settings.rs`, `../ui/panel.html` | shared with Windows |
| `src/main.rs` | the cursor: when to draw and what |
| `src/overlay.rs`, `src/lens.rs` | the see-through windows, and the glass |
| `src/cursor.rs` | the real cursor: hiding it and knowing its shape |
| `src/menu.rs` | icon, menu, shortcuts |
| `src/sense.rs`, `src/mic.rs` | what the badges report |
| `src/panel.rs`, `src/page.rs` | the panel and the settings window |
| `src/sys.rs`, `src/post.rs`, `src/update.rs`, `src/install.rs` | calls to macOS, the two programs talking, updates |
| `src/demo.rs` | a pretend mouse for testing (`--features demo`) |
| `examples/film.rs` | draws the film in the README |
