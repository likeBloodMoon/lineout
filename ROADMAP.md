# Roadmap

Lineout aims to be the one small app that replaces the handful of audio utilities people
install on Windows: a per-app mixer, a device switcher, an app router and an equalizer front
end. This file says what exists, what comes next and what will never be added.

## 0.1 (this release)

- Flyout from the tray: every output device, every app playing on it, the microphones.
- Per-app and per-device volume and mute, with live level meters.
- Send any app to another output device, or back to the default.
- Make any device the default in one click, from the flyout or the tray menu.
- Global hotkeys (off until you set them): open the flyout, next/previous output, mute the
  microphone, volume up/down/mute for whichever app is in the foreground.
- Mouse wheel on any slider, full keyboard control, dark and light themes, per-monitor DPI.
- Optional "Start with Windows".

## 0.2: sound shaping and memory

- **Equalizer front end.** If Equalizer APO is installed, a 10-band equalizer with presets
  and AutoEq headphone profiles (import `ParametricEQ.txt`), per device. Lineout writes one
  include file and never edits your existing configuration beyond a single `Include:` line,
  with a backup. No audio driver of its own, ever.
- **Real app icons** next to each app instead of letter tiles.
- **Remember apps.** Pin an app so its volume and device are applied when it starts.
- **Device priority.** "Use the headset when it is connected, otherwise the speakers."
- **Settings window** for hotkeys and options, so nobody has to edit a file.
- **On-screen indicator** when a hotkey switches device or mutes the microphone.
- Hide devices you never use; rename devices.

## 0.3: profiles and packaging

- **Profiles**: one hotkey or click to apply a whole setup (default device, per-app volumes
  and routes) such as "Meeting" or "Gaming".
- Separate control of the communications device.
- winget, Scoop and Microsoft Store packages; signed builds.
- Portable mode (settings beside the executable).

## 0.4: reach

- Screen-reader support through UI Automation, high-contrast theme.
- Translations.
- Command-line control for scripts and Stream Deck (`lineout set "Spotify" 40`).

## 1.0

Everything above has been in use for three months without a crash report that is still
open, and the test suite covers each feature against a real Windows audio stack.

## Not planned

- A kernel or virtual audio driver. Anything that needs one (mixing two devices into one,
  boosting above 100%) is out of scope.
- Telemetry, accounts, update pings, ads.
- Admin rights. If a feature needs elevation, it does not ship.
