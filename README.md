<div align="center">

<img src="docs/mac-hero.png" width="100%" alt="Glide. A liquid glass mouse cursor for macOS that glides.">

[![Latest version](https://img.shields.io/github/v/release/StefanosKontopoulos/Glide-for-macOS?style=flat-square&label=version&labelColor=1b1f28&color=56617a)](https://github.com/StefanosKontopoulos/Glide-for-macOS/releases/latest)
[![Checks](https://img.shields.io/github/actions/workflow/status/StefanosKontopoulos/Glide-for-macOS/ci.yml?branch=main&style=flat-square&label=checks&labelColor=1b1f28)](https://github.com/StefanosKontopoulos/Glide-for-macOS/actions/workflows/ci.yml)
![macOS 14 or later](https://img.shields.io/badge/macOS-14%20or%20later-56617a?style=flat-square&labelColor=1b1f28)
![Made with Rust](https://img.shields.io/badge/made%20with-Rust-56617a?style=flat-square&labelColor=1b1f28)
[![MIT licence](https://img.shields.io/badge/licence-MIT-56617a?style=flat-square&labelColor=1b1f28)](LICENSE)

Your normal cursor jumps. Glide flows, with a soft, springy motion,<br>and your clicks still land exactly where you point.

<a href="https://github.com/StefanosKontopoulos/Glide-for-macOS/releases/latest"><img src="docs/mac-download.png" width="240" alt="Download Glide for macOS"></a>

[Features](#features) · [Install](#install) · [Use](#use) · [Privacy](#privacy) · [Build it yourself](#build-it-yourself) · [Contribute](CONTRIBUTING.md)

<a href="docs/mac-film.mp4"><img src="docs/glide-for-macos.webp" width="100%" alt="The cursor gliding through everything it can do: glass that bends large letters, six materials, every cursor shape, clicks, a tail, a scroll bead, drops, badges, the focus timer, and the panel in the menu bar"></a>

<sub><a href="docs/mac-film.mp4">Watch it in full size, at 60 pictures a second</a></sub>

</div>

This is the Mac version of [**Glide** by fr4gout](https://github.com/fr4gout/glide), which is for Windows. The motion, the
shapes and the materials are the same code. Everything that talks to the system was written again for macOS.

## Features

### Four materials, and your own colour

Glass bends what is behind it, for real. Badges, click effects and the focus timer always match the material you pick.
**Custom** is clay in any colour you like: pick one from the screen, or type its code.

<img src="docs/cards.png" width="100%" alt="The cursor in glass, metal, ink and clay">

### Every cursor glides

Not only the arrow. The hand, text, loading, zoom, grab, move and resize cursors are all redrawn.

<img src="docs/cursors.png" width="100%" alt="Arrow, hand, text, loading, done, zoom in and out, open and grabbing hand, move, resize, not allowed, crosshair, help and up arrow in glass">

### Easy to see

**High contrast** is a black and white cursor with a thick edge that shows on anything. It turns around by itself over dark
things. **Real mouse position** puts a small dot on the exact spot while the cursor catches up.

<img src="docs/contrast.png" width="100%" alt="High contrast cursors on something light and something dark">

### And the small things

| Feature | What it does |
|:--|:--|
| **No delay** | The cursor is where your mouse is, while its shape stays liquid |
| **Three feels** | Crisp, Smooth or Liquid, with a slider for how much it glides |
| **Any size** | From 50% to 300% |
| **Badges** | Typing, Caps Lock, copied, keyboard language and your mic |
| **Focus timer** | A drop of water next to the cursor that slowly empties |
| **Scroll bead** | The cursor stretches and a small bead rolls beside it |
| **Drops** | Small drops fall off the cursor while it moves. Off at first, turn it on under Motion |
| **Shake to find** | Lost the cursor? Shake the mouse |
| **Breath** | At rest it swells by 4% and back, every four seconds. After a minute it stops |
| **Videos** | It fades away while a video plays |

### At home in the menu bar

A small panel under the icon, and one window with every option. Both follow the look of your Mac, or the one you choose.

<img src="docs/mac-panel.png" width="100%" alt="The app window in dark and light, and the small panel from the menu bar">

### Light on your Mac

| | One processor core |
|:--|:--|
| Switched off | 0% |
| At rest | 0.1% |
| While it breathes, the first minute of rest | 0.3% |
| While the mouse never stops | 8% |

About 20 MB of memory. Measured on an M6 at 120 Hz.

## Install

1. Download `Glide-….dmg` from the [latest release](https://github.com/StefanosKontopoulos/Glide-for-macOS/releases/latest), open it
   and drag **Glide** into **Applications**.
2. Open Glide. macOS will say that it could not check the app. Click **Done**.
3. Open **System Settings → Privacy & Security**, scroll down and click **Open Anyway**. You only do this once.

> [!NOTE]
> macOS says this because the app is not notarised, which needs a paid Apple developer account. Everything it does is in this
> repository, every download is [built by GitHub](.github/workflows/release.yml) from this code, and you can
> [check that yourself](#is-my-download-the-real-one) or [build your own](#build-it-yourself).

**You need** macOS 14 or later, on Apple silicon or Intel. It was made and tested on macOS 27 with Apple silicon. Reports from
other Macs are very welcome.

**To update,** press **Update** in the panel when there is a new version, or **Check now** in the app window under App. Your
settings stay. If you allowed Accessibility, macOS may ask for it again. Versions up to 1.0.2 have to be replaced by hand once.

**To remove it,** quit Glide and delete it from Applications, and `~/Library/Application Support/Glide` with your settings.

## Use

| Menu bar icon | |
|:--|:--|
| Click | the small panel |
| Right-click | the menu |
| <kbd>⌥</kbd> click | Glide on or off at once |

The arrow is filled while Glide is on, and only an outline while it is off.

| Shortcut | |
|:--|:--|
| <kbd>⌃</kbd> <kbd>⌥</kbd> <kbd>G</kbd> | Glide on or off |
| <kbd>⌃</kbd> <kbd>⌥</kbd> <kbd>+</kbd> or <kbd>−</kbd> | Bigger or smaller |
| <kbd>⌃</kbd> <kbd>⌥</kbd> <kbd>F</kbd> | Start or stop the focus timer |
| <kbd>⌃</kbd> <kbd>⌥</kbd> <kbd>M</kbd> | Mute or unmute the microphone |

You can switch off each of them in the app window under **App**.

## Privacy

Nothing about you leaves your Mac, and Glide needs no permission.

- **Screen:** Glide never sees it. macOS itself bends what is behind the glass, on the graphics chip.
- **Keyboard:** the typing badge only knows that keys are being pressed, not which ones. Glide never reads what you copy.
- **Microphone:** Glide never listens to it. It only asks macOS whether it is in use, and whether it is muted.
- **Accessibility** is optional, and only for the "Muted" badge to find the mute button of call apps.
- **Internet:** once a day, and when you open the panel, Glide asks GitHub if there is a newer version. You can turn this off
  under App. It only downloads one after you press **Update**, and only from this page.
- **Log:** if Glide ever had to bring a lost cursor back, a line with the time and the reason is in `~/Library/Logs/Glide.log`. It
  stays on your Mac.

## Good to know

<details>
<summary><b>When do I see my normal cursor?</b></summary>
<br>

Over cursors that apps made themselves, and where the normal one says something that Glide has no picture for, such as the plus
while you drag a copy. In games and on the lock screen Glide stays away.

</details>

<details>
<summary><b>Does it show in screenshots, recordings and screen sharing?</b></summary>
<br>

It shows in recordings and screen sharing, and stays out of screenshots taken with <kbd>⌘</kbd> <kbd>⇧</kbd> <kbd>3</kbd>,
<kbd>4</kbd> or <kbd>5</kbd>. If you share just one window, choose **One window** in the app window under App. Then your real cursor
looks like Glide, but it does not glide.

</details>

<details>
<summary><b>What if Glide crashes?</b></summary>
<br>

Your normal cursor comes back. macOS only lets an app hide it for as long as the app runs.

</details>

<details>
<summary id="is-my-download-the-real-one"><b>Is my download the real one?</b></summary>
<br>

With the [GitHub command line](https://cli.github.com), this says which code and which build it came from:

```sh
gh attestation verify Glide-*.dmg --repo StefanosKontopoulos/Glide-for-macOS
```

Or compare `shasum -a 256 Glide-*.dmg` with `SHA256SUMS.txt` on the release page.

</details>

<details>
<summary><b>What is not there, or not tried yet</b></summary>
<br>

- The cursors for scrolling with the wheel pressed are not recognised, so the normal ones stay.
- More than one screen, Intel Macs and macOS 14 to 26 have not been tried by us.
- Glide uses a few parts of macOS that Apple does not document. A new macOS can take one of them away. Then that feature goes, and
  not the whole app.

</details>

## Build it yourself

You need [Rust](https://rustup.rs) and Apple's command line tools (`xcode-select --install`).

```sh
git clone https://github.com/StefanosKontopoulos/Glide-for-macOS.git
cd Glide-for-macOS
sh mac/build.sh install
```

This builds Glide, puts it into Applications and starts it. An app that you built yourself opens without the question above.
[`mac/README.md`](mac/README.md) says what is in each file, and [CONTRIBUTING.md](CONTRIBUTING.md) how to change it.

## Thanks

To [fr4gout](https://github.com/fr4gout), who made [Glide](https://github.com/fr4gout/glide) and gave it away. If you like it, leave a
star there too. The code for Windows is still in this repository, with [its own README](docs/README-windows.md), so that new versions
of the original are easy to take in.

[MIT licence](LICENSE). The font is Onest, under the [SIL Open Font License](assets/Onest-OFL.txt).
