<p align="center">
  <img src="assets/logo.png" width="88" alt="Lineout icon: a jack socket with an arrow leaving it">
</p>

<h1 align="center">Lineout</h1>

<p align="center">
  A tiny audio control centre for Windows.<br>
  Per-app volume, per-app output device and one-click device switching, from the tray.
</p>

<p align="center">
  <a href="https://github.com/likeBloodMoon/lineout/releases/latest"><img src="https://img.shields.io/github/v/release/likeBloodMoon/lineout?color=F0703A&label=download" alt="Latest release"></a>
  <a href="https://github.com/likeBloodMoon/lineout/actions/workflows/ci.yml"><img src="https://github.com/likeBloodMoon/lineout/actions/workflows/ci.yml/badge.svg" alt="CI status"></a>
  <img src="https://img.shields.io/badge/Windows-10%20%7C%2011-1C1A19" alt="Windows 10 and 11">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-1C1A19" alt="MIT licence"></a>
</p>

<p align="center">
  <img src="docs/demo.gif" width="520" alt="Lineout's flyout: dragging one app's volume, muting an app, sending a game to the headphones, and making the headphones the default device">
</p>

<p align="center"><sub>Recorded from Lineout's own drawing and input code, running on sample devices.</sub></p>

<p align="center">
  <img src="docs/themes.png" width="720" alt="The Lineout panel in dark and in light theme">
</p>

## What it does

Click the tray icon and you get every output device, every app playing on it, and your
microphones in one small panel.

- **Each app has its own volume and mute**, with a live level meter so you can see which
  one is making the noise.
- **Send an app to another device.** Game on the speakers, voice chat in the headset: click
  the arrows beside the app and pick where it goes. Windows remembers the choice.
- **Switch the default device in one click**, in the panel or in the tray menu.
- **Hotkeys for the things you do most**: next output device, mute the microphone, turn the
  app you are looking at up or down. They are off until you choose the keys.
- **Mouse wheel on any slider, arrow keys for everything**, dark and light themes that
  follow Windows.

It is one executable of about 0.5 MB. No installer, no driver, no account, no network access.

## Install

1. Download `lineout-…-windows-x64.zip` from the [latest release](https://github.com/likeBloodMoon/lineout/releases/latest).
2. Unzip it anywhere and run `lineout.exe`. The icon appears in the tray (it may start in
   the overflow area behind the `^` arrow; drag it out to keep it visible).
3. To keep it after a restart, right-click the icon and tick **Start with Windows**.

Windows SmartScreen may warn the first time, because the build is not code-signed yet:
choose **More info**, then **Run anyway**. If you would rather not, [build it from source](#build-from-source).

Built for Windows 10 and 11. This is the first release: the automated tests run on Windows
Server 2022 and on Windows Server 2025, which is the same Windows build as Windows 11 24H2,
but few people have used it yet. If something is off on your machine, please
[open an issue](https://github.com/likeBloodMoon/lineout/issues).

## Using it

| To | Do this |
| --- | --- |
| Open or close the panel | Click the tray icon |
| Change a volume | Drag the slider, click anywhere on it, or roll the mouse wheel over it |
| Mute an app | Click its coloured tile |
| Mute a device or microphone | Click its speaker or microphone icon |
| Send an app to another device | Click the ⇄ arrows on its row |
| Change the default device | Click **Make default**, or right-click the tray icon |
| Use the keyboard | ↑ ↓ choose a slider, ← → change it, `M` mutes, `Esc` closes |

### Hotkeys

Right-click the tray icon and choose **Open settings file**. Hotkeys are empty until you
fill them in:

```toml
[hotkeys]
toggle_flyout   = "Win+Shift+V"
next_output     = "Ctrl+Shift+F11"
mute_microphone = "Ctrl+Shift+F12"
focused_app_up   = "Ctrl+Shift+Up"
focused_app_down = "Ctrl+Shift+Down"
focused_app_mute = ""
```

Save, then choose **Reload settings**. If a combination is taken by another program,
Lineout tells you at the top of its menu instead of failing silently.

## How small is it

Measured on every push by [`scripts/smoke.ps1`](scripts/smoke.ps1) on GitHub's Windows
Server 2022 and 2025 machines (release build, virtual sound card). Private memory is what
the process alone is responsible for; the working set is what it occupies in RAM right now.

| State | Private memory | Working set |
| --- | --- | --- |
| Started, panel never opened | 1.7 – 1.9 MB | 9 – 12 MB |
| Panel open | 6.9 – 7.8 MB | 15 – 28 MB |
| Panel closed again | 5.3 – 6.0 MB | 1.2 – 1.3 MB |
| After opening and closing it 60 more times | 5.0 – 5.3 MB | 1.3 MB |

While the panel is closed Lineout runs no timers and holds no audio interfaces, so it uses
no CPU. Your numbers will differ a little with your drivers and Windows version; run the
script to measure your own.

## Is it safe to run

Lineout changes sound settings only when you move a slider, click a button or press a
hotkey you set. It needs no administrator rights and installs nothing into Windows.
[docs/SAFETY.md](docs/SAFETY.md) lists every API it calls, every file and registry value it
writes, and how to remove it completely.

Every push is tested on real Windows machines: unit tests of the layout and input code,
tests against a live audio stack (each one restores what it changed), and a run of the
actual program in which its window is clicked and typed into while a second process checks
that the sound card really followed.

<p align="center">
  <img src="docs/live-window.png" width="372" alt="The Lineout window on a test machine, listing a virtual sound card's devices">
  <br><sub>The window as captured on the test machine during that run, showing its virtual sound card.</sub>
</p>

## What is coming

An equalizer front end for Equalizer APO with headphone presets, real app icons, remembered
per-app volumes, device priority ("headset when connected, otherwise speakers"), a settings
window and profiles. See [ROADMAP.md](ROADMAP.md) for the order and for what will never be
added (drivers, telemetry, anything needing admin rights).

## Build from source

```
git clone https://github.com/likeBloodMoon/lineout
cd lineout
cargo build --release
```

The executable is `target\release\lineout.exe`. [CONTRIBUTING.md](CONTRIBUTING.md) explains
the tests, and [docs/DESIGN.md](docs/DESIGN.md) explains how the code is laid out.

## Licence

[MIT](LICENSE). Lineout is not affiliated with Microsoft.
