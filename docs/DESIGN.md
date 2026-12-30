# Design

## What it is for

People who juggle speakers, a headset and several noisy apps end up with EarTrumpet for
per-app volume, SoundSwitch for changing device, the Settings app for routing and Peace for
the equalizer. Lineout puts those jobs behind one tray icon, in one small executable that
costs almost nothing while it waits.

Goals: correct, safe to leave running for months, a few megabytes of memory, opens at once.
Non-goals: audio processing of its own, drivers, anything needing administrator rights.
It would count as a failure, even if it worked, to crash Explorer's tray, to change a
volume nobody asked for, or to need a 100 MB runtime.

## Approaches considered

1. **egui/eframe window.** Fastest to build and already familiar, but an idle egui process
   holds tens of megabytes for the GPU context. That breaks the memory goal for an app whose
   whole point is to sit in the tray.
2. **Two processes: a tiny tray daemon that launches an egui flyout on demand.** Idle memory
   is fine, but every click pays a process start, and two processes must agree on state.
3. **One process, native window, Direct2D drawing (chosen).** The flyout is drawn with
   Direct2D and DirectWrite, which ship with Windows. The window, the drawing resources and
   the audio interfaces exist only while the flyout is open. It costs more code than egui,
   and that cost is paid once.

## Shape of the code

```
crates/lineout-core   no Windows types; builds and tests anywhere
  model     Snapshot -> Device -> App
  backend   AudioBackend trait, FakeBackend, perform(), apply_to_snapshot()
  ui        build(snapshot) -> Frame of draw commands + hit regions; handle(event) -> Actions
  config, hotkey, placement, routing, names, theme, cli, demo
crates/lineout        Windows only
  audio     WasapiBackend: Core Audio behind the trait
  policy    default device and per-app routing (undocumented interfaces, guarded by IID)
  render    Frame -> Direct2D, into a window or a PNG
  flyout    the window: turns Win32 messages into ui::Event, runs Actions
  app       hidden window: tray icon, hotkeys, menus, single instance
  settings  config file, log, autostart value
  cli       argument dispatch
```

The UI is data. `ui::build` returns rectangles, text runs and hit regions; `ui::handle`
returns actions. Neither touches Windows, so layout, hit-testing, dragging, scrolling and
keyboard behaviour are unit-tested on Linux in milliseconds. The Windows layer is a thin
executor, and the same `render` code draws the live flyout, the test PNGs and the README
demo.

## Rules the code follows

- **No held state while idle.** Closing the flyout drops the backend and the renderer.
- **Polling, not callbacks.** While open, meters refresh every 33 ms and the device list
  every 660 ms. No COM callback objects means no cross-thread re-entry to get wrong.
- **One UI thread.** App state lives in a thread-local `RefCell`. Window procedures use
  `with_app`, which declines instead of panicking if a nested message arrives while state
  is borrowed. Menus, which run their own message loop, are always opened with the state
  released.
- **A vanished device is not an error.** Devices and sessions can disappear between two
  calls; enumeration skips whatever fails and the next refresh shows the truth.
- **`unsafe` stays in `crates/lineout/src/win`**, each block with a `SAFETY` note.
  `unwrap`, `expect` and `panic!` are denied by lint outside tests.
- **Undocumented interfaces are requested by exact IID**, so a layout change in Windows
  turns the feature off instead of calling a wrong slot.

## Testing

See [SAFETY.md](SAFETY.md#how-it-is-tested).
