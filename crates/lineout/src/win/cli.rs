//! Entry point: decides between the tray app and the one-shot commands.

use super::app::{self, WM_APP_QUIT, WM_APP_TOGGLE};
use super::audio::WasapiBackend;
use super::render::Renderer;
use super::settings;
use lineout_core::backend::{AudioBackend, FakeBackend};
use lineout_core::cli::{self, Command};
use lineout_core::model::{percent, Flow, Snapshot};
use lineout_core::theme::Theme;
use lineout_core::ui::{self, UiState, View};
use std::fmt::Write as _;
use std::path::Path;
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

pub fn main() -> i32 {
    std::panic::set_hook(Box::new(|info| {
        // Leave a trace, take the icon out of the tray, and let the process end.
        settings::log(&format!("crash: {info}"));
        app::remove_tray_icon();
    }));
    let command = match cli::parse(std::env::args().skip(1)) {
        Ok(command) => command,
        Err(e) => {
            say(&format!("lineout: {e}\n\n{}", cli::HELP));
            return 2;
        }
    };
    match command {
        Command::Run => app::run(),
        Command::Toggle => signal(WM_APP_TOGGLE),
        Command::Quit => signal(WM_APP_QUIT),
        Command::Version => {
            say(concat!("lineout ", env!("CARGO_PKG_VERSION")));
            0
        }
        Command::Help => {
            say(cli::HELP);
            0
        }
        Command::SelfTest { report } => with_com(|| self_test(&report)),
        Command::Screenshot { file, light, scale } => with_com(|| screenshot(&file, light, scale)),
        Command::DemoFrames {
            dir,
            light,
            scale,
            fps,
        } => with_com(|| demo_frames(&dir, light, scale, fps)),
    }
}

/// Print to the terminal that started us, if there is one. A windowed program has no
/// console of its own.
fn say(text: &str) {
    // SAFETY: attaching to the parent's console is harmless when there is none.
    unsafe {
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
    }
    println!("{text}");
}

fn signal(message: u32) -> i32 {
    match app::running_instance() {
        // SAFETY: posting a private message to our own other instance.
        Some(window) => {
            match unsafe { PostMessageW(Some(window), message, WPARAM(0), LPARAM(0)) } {
                Ok(()) => 0,
                Err(_) => 1,
            }
        }
        None => 3,
    }
}

fn with_com(run: impl FnOnce() -> Result<(), String>) -> i32 {
    // SAFETY: COM is initialised and uninitialised on this thread around `run`.
    unsafe {
        if CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_err() {
            return 1;
        }
    }
    let result = run();
    // SAFETY: every COM object created by `run` has been dropped.
    unsafe { CoUninitialize() };
    match result {
        Ok(()) => 0,
        Err(e) => {
            say(&format!("lineout: {e}"));
            settings::log(&e);
            1
        }
    }
}

fn describe(snapshot: &Snapshot) -> String {
    let mut out = format!("lineout {} selftest\n", env!("CARGO_PKG_VERSION"));
    for (title, flow) in [("outputs", Flow::Output), ("inputs", Flow::Input)] {
        let devices = snapshot.devices(flow);
        let _ = writeln!(out, "{title}: {}", devices.len());
        for d in devices {
            let default = if d.is_default { " [default]" } else { "" };
            let muted = if d.muted { ", muted" } else { "" };
            let _ = writeln!(
                out,
                "  {}{default}: {}%{muted}, {} apps",
                d.name,
                percent(d.volume),
                d.apps.len()
            );
            for a in &d.apps {
                let muted = if a.muted { ", muted" } else { "" };
                let icon = if a.has_icon { ", icon" } else { "" };
                let _ = writeln!(out, "    {}: {}%{muted}{icon}", a.name, percent(a.volume));
            }
        }
    }
    let _ = writeln!(
        out,
        "routing: {}",
        if snapshot.routing_available {
            "available"
        } else {
            "unavailable"
        }
    );
    out.push_str("result: ok\n");
    out
}

fn self_test(report: &Path) -> Result<(), String> {
    let mut backend = WasapiBackend::new().map_err(|e| e.to_string())?;
    backend.icon_size = 32;
    let mut snapshot = backend.snapshot().map_err(|e| e.to_string())?;
    backend.refresh_peaks(&mut snapshot);
    std::fs::write(report, describe(&snapshot))
        .map_err(|e| format!("could not write {}: {e}", report.display()))
}

fn theme(light: bool) -> Theme {
    if light {
        Theme::light()
    } else {
        Theme::dark()
    }
}

fn screenshot(file: &Path, light: bool, scale: f32) -> Result<(), String> {
    let mut backend = FakeBackend::sample();
    backend.clock = 1.3;
    let snapshot = backend.snapshot().map_err(|e| e.to_string())?;
    let theme = theme(light);
    let view = View {
        theme: &theme,
        scale,
        max_height: 4000.0,
        show_inputs: true,
        corner_radius: 9.0,
    };
    let frame = ui::build(&snapshot, &UiState::default(), &view);
    let mut renderer = Renderer::new().map_err(|e| e.message())?;
    renderer
        .png(&frame, file)
        .map_err(|e| format!("could not write {}: {}", file.display(), e.message()))
}

fn demo_frames(dir: &Path, light: bool, scale: f32, fps: u32) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("could not create {}: {e}", dir.display()))?;
    let mut renderer = Renderer::new().map_err(|e| e.message())?;
    for (i, frame) in lineout_core::demo::frames(&theme(light), scale, fps)
        .iter()
        .enumerate()
    {
        let file = dir.join(format!("frame_{i:04}.png"));
        renderer
            .png(frame, &file)
            .map_err(|e| format!("could not write {}: {}", file.display(), e.message()))?;
    }
    Ok(())
}
