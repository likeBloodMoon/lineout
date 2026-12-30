//! The flyout window. It exists only while it is open: opening creates the window, the
//! Direct2D resources and the audio backend; closing destroys all three.

use super::app::{self, with_app, App, FLYOUT_CLASS};
use super::com::wide;
use super::render::{self, Renderer};
use super::settings;
use lineout_core::backend::{apply_to_snapshot, perform, AudioBackend};
use lineout_core::config::ThemeChoice;
use lineout_core::model::Snapshot;
use lineout_core::placement::{place, Px};
use lineout_core::theme::Theme;
use lineout_core::ui::{self, Action, Event, Frame, Key, Rect, UiState, View};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Direct2D::ID2D1HwndRenderTarget;
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
};
use windows::Win32::Graphics::Gdi::{
    ClientToScreen, GetMonitorInfoW, InvalidateRect, MonitorFromPoint, ScreenToClient,
    ValidateRect, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_DOWN, VK_ESCAPE,
    VK_LEFT, VK_RIGHT, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
    GetCursorPos, KillTimer, LoadCursorW, PostMessageW, SetForegroundWindow, SetTimer,
    SetWindowPos, ShowWindow, TrackPopupMenu, HCURSOR, HMENU, IDC_ARROW, MF_CHECKED, MF_SEPARATOR,
    MF_STRING, SWP_NOACTIVATE, SWP_NOZORDER, SW_SHOWNORMAL, TPM_NONOTIFY, TPM_RETURNCMD,
    WA_INACTIVE, WM_ACTIVATE, WM_APP, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT, WM_TIMER, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_POPUP,
};

const WM_MOUSELEAVE: u32 = 0x02A3;
const WM_APP_DISMISS: u32 = WM_APP + 10;
const TIMER: usize = 1;
/// Peak meters update every tick; devices and apps are re-read every `REFRESH_EVERY` ticks.
const TICK_MS: u32 = 33;
const REFRESH_EVERY: u32 = 20;
const MARGIN: f32 = 12.0;

pub struct Flyout {
    pub hwnd: HWND,
    renderer: Renderer,
    target: Option<ID2D1HwndRenderTarget>,
    snapshot: Snapshot,
    state: UiState,
    frame: Frame,
    theme: Theme,
    scale: f32,
    max_height: f32,
    anchor: Option<Px>,
    work: Px,
    ticks: u32,
    tracking_mouse: bool,
}

/// Menus must run without the app borrowed, so input handling hands them back to the caller.
enum Deferred {
    MainMenu(Rect),
    RouteMenu {
        pid: u32,
        current_device: String,
        anchor: Rect,
        devices: Vec<(String, String)>,
        pinned: Option<String>,
    },
}

impl Flyout {
    fn rebuild(&mut self, show_inputs: bool) {
        let build = |state: &UiState| {
            let view = View {
                theme: &self.theme,
                scale: self.scale,
                max_height: self.max_height,
                show_inputs,
                corner_radius: 0.0,
            };
            ui::build(&self.snapshot, state, &view)
        };
        let mut frame = build(&self.state);
        let before = self.state.clone();
        ui::reconcile(&mut self.state, &frame);
        if self.state != before {
            frame = build(&self.state);
        }
        self.frame = frame;
    }

    fn size(&self) -> (i32, i32) {
        (
            self.frame.width.round() as i32,
            self.frame.height.round() as i32,
        )
    }

    fn position(&self) -> (i32, i32) {
        let (w, h) = self.size();
        place(
            self.anchor,
            self.work,
            w,
            h,
            (MARGIN * self.scale).round() as i32,
        )
    }

    /// Move and resize the window to fit the current frame.
    fn fit(&mut self) {
        let (w, h) = self.size();
        let (x, y) = self.position();
        // SAFETY: our own window; the target, if any, belongs to it.
        unsafe {
            let _ = SetWindowPos(self.hwnd, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
        }
        if let Some(target) = &self.target {
            if render::resize(target, w.max(1) as u32, h.max(1) as u32).is_err() {
                self.target = None;
            }
        }
    }

    fn invalidate(&self) {
        // SAFETY: our own window.
        unsafe {
            let _ = InvalidateRect(Some(self.hwnd), None, false);
        }
    }

    fn paint(&mut self) {
        if self.target.is_none() {
            let (w, h) = self.size();
            self.target = self
                .renderer
                .window_target(self.hwnd, w.max(1) as u32, h.max(1) as u32)
                .ok();
        }
        let Some(target) = self
            .target
            .as_ref()
            .and_then(|t| render::as_render_target(t).ok())
        else {
            return;
        };
        if self.renderer.draw(&target, &self.frame).is_err() {
            // The device was lost (driver update, remote session). Start over next paint.
            self.target = None;
            self.invalidate();
        }
    }
}

/// Hand the renderer the icon of every app in the snapshot that it has not seen yet.
fn sync_icons(flyout: &mut Flyout, backend: &super::audio::WasapiBackend) {
    for app in flyout.snapshot.outputs.iter().flat_map(|d| d.apps.iter()) {
        if app.has_icon && !flyout.renderer.has_icon(&app.key) {
            if let Some(icon) = backend.icon(&app.key) {
                flyout.renderer.set_icon(&app.key, icon.size, &icon.bgra);
            }
        }
    }
}

fn icon_size(scale: f32) -> u32 {
    (ui::TILE * scale).round() as u32
}

pub fn arrow_cursor() -> HCURSOR {
    // SAFETY: loading a stock cursor.
    unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap_or_default()
}

/// Work area and scale of the monitor the flyout should appear on.
fn monitor(anchor: Option<Px>) -> (Px, f32) {
    // SAFETY: plain Win32 calls with local out parameters.
    unsafe {
        let mut point = POINT::default();
        match anchor {
            Some(a) => {
                point = POINT {
                    x: (a.left + a.right) / 2,
                    y: (a.top + a.bottom) / 2,
                }
            }
            None => {
                let _ = GetCursorPos(&mut point);
            }
        }
        let handle = MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let work = if GetMonitorInfoW(handle, &mut info).as_bool() {
            let r = info.rcWork;
            Px {
                left: r.left,
                top: r.top,
                right: r.right,
                bottom: r.bottom,
            }
        } else {
            Px {
                left: 0,
                top: 0,
                right: 1280,
                bottom: 720,
            }
        };
        let (mut dpi_x, mut dpi_y) = (96u32, 96u32);
        let _ = GetDpiForMonitor(handle, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y);
        (work, (dpi_x.clamp(96, 960) as f32) / 96.0)
    }
}

pub fn toggle(app: &mut App) {
    if app.flyout.is_some() {
        close(app);
    } else {
        open(app);
    }
}

pub fn open(app: &mut App) {
    if app.flyout.is_some() {
        return;
    }
    app.reload_config_if_changed();
    let anchor = app.tray_rect();
    let (work, scale) = monitor(anchor);
    let dark = match app.config.theme {
        ThemeChoice::Auto => settings::system_dark(),
        ThemeChoice::Dark => true,
        ThemeChoice::Light => false,
    };
    let snapshot = app
        .backend()
        .and_then(|b| {
            b.icon_size = icon_size(scale);
            b.snapshot().ok()
        })
        .unwrap_or_default();
    let renderer = match Renderer::new() {
        Ok(renderer) => renderer,
        Err(e) => {
            settings::log(&format!("drawing is unavailable: {e}"));
            app.release_if_idle();
            return;
        }
    };
    let margin = MARGIN * scale;
    let mut flyout = Flyout {
        hwnd: HWND::default(),
        renderer,
        target: None,
        snapshot,
        state: UiState::default(),
        frame: Frame::default(),
        theme: if dark { Theme::dark() } else { Theme::light() },
        scale,
        max_height: (work.height() as f32 - 2.0 * margin).max(120.0),
        anchor,
        work,
        ticks: 0,
        tracking_mouse: false,
    };
    if let Some(backend) = app.backend.as_ref() {
        sync_icons(&mut flyout, backend);
    }
    flyout.rebuild(app.config.show_inputs);
    let (w, h) = flyout.size();
    let (x, y) = flyout.position();
    // SAFETY: creating and showing our own window. Messages sent to it during these calls
    // find the app already borrowed and fall through to the default handler.
    unsafe {
        let created = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            FLYOUT_CLASS,
            w!("Lineout"),
            WS_POPUP,
            x,
            y,
            w,
            h,
            None,
            None::<HMENU>,
            Some(app.hinstance),
            None,
        );
        let Ok(hwnd) = created else {
            settings::log("could not create the flyout window");
            app.release_if_idle();
            return;
        };
        flyout.hwnd = hwnd;
        // Rounded corners on Windows 11; the call fails harmlessly on Windows 10.
        let round = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &round as *const _ as *const std::ffi::c_void,
            std::mem::size_of_val(&round) as u32,
        );
        app.flyout = Some(flyout);
        let _ = ShowWindow(hwnd, SW_SHOWNORMAL);
        let _ = SetForegroundWindow(hwnd);
        SetTimer(Some(hwnd), TIMER, TICK_MS, None);
    }
}

pub fn close(app: &mut App) {
    if let Some(flyout) = app.flyout.take() {
        // SAFETY: tearing down our own window.
        unsafe {
            let _ = KillTimer(Some(flyout.hwnd), TIMER);
            let _ = DestroyWindow(flyout.hwnd);
        }
    }
    app.release_if_idle();
}

/// Re-read devices and apps after something changed outside the flyout's own input.
pub fn refresh(app: &mut App) {
    let Some(scale) = app.flyout.as_ref().map(|f| f.scale) else {
        return;
    };
    let snapshot = app.backend().and_then(|b| {
        b.icon_size = icon_size(scale);
        b.snapshot().ok()
    });
    let show_inputs = app.config.show_inputs;
    if let (Some(flyout), Some(snapshot)) = (app.flyout.as_mut(), snapshot) {
        let before = flyout.size();
        flyout.snapshot = snapshot;
        if let Some(backend) = app.backend.as_ref() {
            sync_icons(flyout, backend);
        }
        flyout.rebuild(show_inputs);
        if flyout.size() != before {
            flyout.fit();
        }
        flyout.invalidate();
    }
}

fn tick(app: &mut App) {
    let show_inputs = app.config.show_inputs;
    let menu_open = app.menu_open;
    let Some(flyout) = app.flyout.as_mut() else {
        return;
    };
    flyout.ticks = flyout.ticks.wrapping_add(1);
    let full = flyout.ticks % REFRESH_EVERY == 0 && flyout.state.drag.is_none() && !menu_open;
    if full {
        refresh(app);
    } else if let Some(backend) = app.backend.as_mut() {
        backend.refresh_peaks(&mut flyout.snapshot);
        flyout.rebuild(show_inputs);
        flyout.invalidate();
    }
}

fn input(app: &mut App, event: Event) -> Option<Deferred> {
    let step = app.config.step();
    let show_inputs = app.config.show_inputs;
    let flyout = app.flyout.as_mut()?;
    let actions = ui::handle(
        event,
        &flyout.frame,
        &flyout.snapshot,
        &mut flyout.state,
        step,
    );
    if actions.is_empty() {
        return None;
    }
    let (mut deferred, mut dismiss, mut reread) = (None, false, false);
    for action in actions {
        match &action {
            Action::Close => dismiss = true,
            Action::Redraw => {}
            Action::OpenMenu { anchor } => deferred = Some(Deferred::MainMenu(*anchor)),
            Action::OpenRouteMenu {
                device_id,
                pid,
                anchor,
                ..
            } => {
                let devices = flyout
                    .snapshot
                    .outputs
                    .iter()
                    .map(|d| (d.id.clone(), d.name.clone()))
                    .collect();
                let pinned = app.backend.as_ref().and_then(|b| b.route_of(*pid));
                deferred = Some(Deferred::RouteMenu {
                    pid: *pid,
                    current_device: device_id.clone(),
                    anchor: *anchor,
                    devices,
                    pinned,
                });
            }
            other => {
                if let Some(backend) = app.backend.as_mut() {
                    match perform(backend, other) {
                        Ok(_) => apply_to_snapshot(&mut flyout.snapshot, other),
                        Err(e) => {
                            // The device or app went away under us; show what is really there.
                            settings::log(&format!("{other:?}: {e}"));
                            reread = true;
                        }
                    }
                }
            }
        }
    }
    if dismiss {
        close(app);
    } else if reread {
        refresh(app);
    } else {
        flyout.rebuild(show_inputs);
        flyout.invalidate();
    }
    deferred
}

fn screen_point(hwnd: HWND, anchor: &Rect) -> POINT {
    let mut point = POINT {
        x: anchor.x.round() as i32,
        y: (anchor.y + anchor.h).round() as i32,
    };
    // SAFETY: our own window, local out parameter.
    unsafe {
        let _ = ClientToScreen(hwnd, &mut point);
    }
    point
}

fn run_deferred(hwnd: HWND, deferred: Deferred) {
    match deferred {
        Deferred::MainMenu(anchor) => app::show_menu(hwnd, screen_point(hwnd, &anchor)),
        Deferred::RouteMenu {
            pid,
            current_device,
            anchor,
            devices,
            pinned,
        } => {
            const FOLLOW_DEFAULT: usize = 1;
            const DEVICE: usize = 100;
            with_app(|app| app.menu_open = true);
            let at = screen_point(hwnd, &anchor);
            // SAFETY: the menu is created, shown and destroyed here; strings outlive the calls.
            let chosen = unsafe {
                let Ok(menu) = CreatePopupMenu() else {
                    with_app(|app| app.menu_open = false);
                    return;
                };
                let add = |flags, id: usize, text: &str| {
                    let text = wide(text);
                    let _ = AppendMenuW(menu, flags, id, PCWSTR(text.as_ptr()));
                };
                let follows = pinned.is_none();
                add(
                    if follows {
                        MF_STRING | MF_CHECKED
                    } else {
                        MF_STRING
                    },
                    FOLLOW_DEFAULT,
                    "Follow the default device",
                );
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
                for (i, (id, name)) in devices.iter().enumerate() {
                    let here = pinned
                        .as_deref()
                        .map(|p| p.eq_ignore_ascii_case(id))
                        .unwrap_or(false)
                        || (follows && *id == current_device);
                    add(
                        if here && !follows {
                            MF_STRING | MF_CHECKED
                        } else {
                            MF_STRING
                        },
                        DEVICE + i,
                        name,
                    );
                }
                let chosen = TrackPopupMenu(
                    menu,
                    TPM_RETURNCMD | TPM_NONOTIFY,
                    at.x,
                    at.y,
                    None,
                    hwnd,
                    None,
                );
                let _ = DestroyMenu(menu);
                chosen.0 as usize
            };
            with_app(|app| {
                app.menu_open = false;
                let target = match chosen {
                    0 => return,
                    FOLLOW_DEFAULT => None,
                    n => match devices.get(n.wrapping_sub(DEVICE)) {
                        Some((id, _)) => Some(id.as_str()),
                        None => return,
                    },
                };
                if let Some(Err(e)) = app.backend().map(|b| b.route_app(pid, target)) {
                    settings::log(&format!("routing: {e}"));
                }
                refresh(app);
            });
        }
    }
}

fn point(lparam: LPARAM) -> (f32, f32) {
    let x = (lparam.0 & 0xFFFF) as u16 as i16;
    let y = ((lparam.0 >> 16) & 0xFFFF) as u16 as i16;
    (x as f32, y as f32)
}

/// The flyout's window procedure.
///
/// # Safety
/// Only Windows may call this, as the procedure of a window of class [`FLYOUT_CLASS`].
pub unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let send = |event: Event| {
        if let Some(Some(deferred)) = with_app(|app| input(app, event)) {
            run_deferred(hwnd, deferred);
        }
    };
    match message {
        WM_PAINT => {
            with_app(|app| {
                if let Some(flyout) = app.flyout.as_mut() {
                    flyout.paint();
                }
            });
            // SAFETY: our own window; marks the paint as done.
            unsafe {
                let _ = ValidateRect(Some(hwnd), None);
            }
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_TIMER => {
            with_app(tick);
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let needs_tracking = with_app(|app| {
                app.flyout
                    .as_mut()
                    .map(|f| !std::mem::replace(&mut f.tracking_mouse, true))
                    .unwrap_or(false)
            });
            if needs_tracking == Some(true) {
                let mut track = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                // SAFETY: asks for one WM_MOUSELEAVE on our own window.
                unsafe {
                    let _ = TrackMouseEvent(&mut track);
                }
            }
            let (x, y) = point(lparam);
            send(Event::MouseMove { x, y });
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            with_app(|app| {
                if let Some(flyout) = app.flyout.as_mut() {
                    flyout.tracking_mouse = false;
                }
            });
            send(Event::MouseLeave);
            LRESULT(0)
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            // SAFETY: capture keeps a drag alive when the pointer leaves the window.
            unsafe {
                SetCapture(hwnd);
            }
            let (x, y) = point(lparam);
            send(Event::MouseDown { x, y });
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            // SAFETY: releases the capture taken on button down.
            unsafe {
                let _ = ReleaseCapture();
            }
            send(Event::MouseUp);
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as u16 as i16;
            let (sx, sy) = point(lparam);
            let mut at = POINT {
                x: sx as i32,
                y: sy as i32,
            };
            // SAFETY: our own window, local out parameter.
            unsafe {
                let _ = ScreenToClient(hwnd, &mut at);
            }
            send(Event::Wheel {
                x: at.x as f32,
                y: at.y as f32,
                notches: delta as f32 / 120.0,
            });
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let key = match wparam.0 as u16 {
                k if k == VK_ESCAPE.0 => Some(Key::Escape),
                k if k == VK_UP.0 => Some(Key::Up),
                k if k == VK_DOWN.0 => Some(Key::Down),
                k if k == VK_LEFT.0 => Some(Key::Left),
                k if k == VK_RIGHT.0 => Some(Key::Right),
                0x4D => Some(Key::Mute),
                _ => None,
            };
            if let Some(key) = key {
                send(Event::Key(key));
            }
            LRESULT(0)
        }
        WM_ACTIVATE => {
            if (wparam.0 & 0xFFFF) as u32 == WA_INACTIVE {
                // Closing destroys this window; do it after activation has finished.
                // SAFETY: posting to our own window.
                unsafe {
                    let _ = PostMessageW(Some(hwnd), WM_APP_DISMISS, WPARAM(0), LPARAM(0));
                }
            }
            LRESULT(0)
        }
        WM_APP_DISMISS => {
            with_app(|app| {
                if !app.menu_open && app.flyout.as_ref().is_some_and(|f| f.hwnd == hwnd) {
                    close(app);
                }
            });
            LRESULT(0)
        }
        // SAFETY: default handling for everything else.
        _ => unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
    }
}
