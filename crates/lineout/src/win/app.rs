//! The long-running part: a hidden window that owns the tray icon, the global hotkeys and
//! the menus. While the flyout is closed this is all that exists; no audio interfaces are
//! held and no timers run.

use super::audio::WasapiBackend;
use super::com::wide;
use super::flyout::{self, Flyout};
use super::settings;
use lineout_core::backend::AudioBackend;
use lineout_core::config::Config;
use lineout_core::hotkey;
use lineout_core::model::Flow;
use lineout_core::placement::Px;
use std::cell::RefCell;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::time::SystemTime;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{
    GetLastError, ERROR_ALREADY_EXISTS, HINSTANCE, HWND, LPARAM, LRESULT, POINT, WPARAM,
};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{
    CreateMutexW, GetCurrentProcess, SetProcessWorkingSetSize,
};
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_NOREPEAT,
};
use windows::Win32::UI::Shell::{
    ShellExecuteW, Shell_NotifyIconGetRect, Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP,
    NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NIM_SETVERSION, NIN_SELECT, NOTIFYICONDATAW,
    NOTIFYICONIDENTIFIER, NOTIFYICON_VERSION_4,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
    DispatchMessageW, FindWindowW, GetCursorPos, GetForegroundWindow, GetMessageW,
    GetSystemMetrics, GetWindowThreadProcessId, LoadIconW, LoadImageW, PostMessageW,
    PostQuitMessage, RegisterClassExW, RegisterWindowMessageW, SetForegroundWindow, TrackPopupMenu,
    TranslateMessage, CS_DBLCLKS, HICON, HMENU, IDI_APPLICATION, IMAGE_ICON, LR_DEFAULTCOLOR,
    MF_CHECKED, MF_GRAYED, MF_SEPARATOR, MF_STRING, MSG, SM_CXSMICON, SM_CYSMICON, SW_SHOWNORMAL,
    TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON, WINDOW_EX_STYLE, WM_APP, WM_CONTEXTMENU,
    WM_DESTROY, WM_HOTKEY, WM_NULL, WNDCLASSEXW, WS_OVERLAPPED,
};

pub const MESSAGE_CLASS: PCWSTR = w!("LineoutMessageWindow");
pub const FLYOUT_CLASS: PCWSTR = w!("LineoutFlyout");
const WM_TRAY: u32 = WM_APP + 1;
pub const WM_APP_TOGGLE: u32 = WM_APP + 2;
pub const WM_APP_QUIT: u32 = WM_APP + 3;
const NIN_KEYSELECT: u32 = NIN_SELECT + 1;
const TRAY_ID: u32 = 1;
const REPOSITORY: &str = "https://github.com/likeBloodMoon/lineout";

const CMD_AUTOSTART: usize = 1;
const CMD_OPEN_SETTINGS: usize = 2;
const CMD_RELOAD: usize = 3;
const CMD_WEBSITE: usize = 4;
const CMD_QUIT: usize = 5;
const CMD_DEVICE: usize = 1000;

/// The hidden window's handle, for the panic hook to remove the tray icon.
static MESSAGE_WINDOW: AtomicIsize = AtomicIsize::new(0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HotkeyAction {
    ToggleFlyout,
    NextOutput,
    PreviousOutput,
    MuteMicrophone,
    FocusedUp,
    FocusedDown,
    FocusedMute,
}

const HOTKEYS: [HotkeyAction; 7] = [
    HotkeyAction::ToggleFlyout,
    HotkeyAction::NextOutput,
    HotkeyAction::PreviousOutput,
    HotkeyAction::MuteMicrophone,
    HotkeyAction::FocusedUp,
    HotkeyAction::FocusedDown,
    HotkeyAction::FocusedMute,
];

pub struct App {
    pub hinstance: HINSTANCE,
    pub window: HWND,
    pub config: Config,
    config_seen: Option<SystemTime>,
    /// Problems to show at the top of the menu: a broken settings file, a hotkey in use.
    pub warnings: Vec<String>,
    pub backend: Option<WasapiBackend>,
    pub flyout: Option<Flyout>,
    pub menu_open: bool,
    icon: HICON,
    taskbar_created: u32,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

/// Run `f` with the app state. Window procedures can be re-entered while a call that pumps
/// messages is in progress; in that case this returns `None` and the nested message falls
/// through to the default handler instead of panicking on a double borrow.
pub fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|cell| {
        let mut guard = cell.try_borrow_mut().ok()?;
        guard.as_mut().map(f)
    })
}

impl App {
    /// The audio backend, created on first use and dropped again when nothing needs it.
    pub fn backend(&mut self) -> Option<&mut WasapiBackend> {
        if self.backend.is_none() {
            match WasapiBackend::new() {
                Ok(backend) => self.backend = Some(backend),
                Err(e) => settings::log(&format!("audio: {e}")),
            }
        }
        if let Some(backend) = self.backend.as_mut() {
            backend.switch_communications = self.config.switch_communications_device;
        }
        self.backend.as_mut()
    }

    /// Let go of every audio interface and hand unused memory back to Windows.
    pub fn release_if_idle(&mut self) {
        if self.flyout.is_none() && !self.menu_open {
            self.backend = None;
            // SAFETY: documented way to trim the working set of the current process.
            unsafe {
                let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
            }
        }
    }

    pub fn reload_config(&mut self) {
        let (config, warning) = settings::load_config();
        self.config = config;
        self.config_seen = settings::config_modified();
        self.warnings = warning
            .into_iter()
            .map(|w| format!("Settings: {w}"))
            .collect();
        self.register_hotkeys();
    }

    pub fn reload_config_if_changed(&mut self) {
        if settings::config_modified() != self.config_seen {
            self.reload_config();
        }
    }

    fn register_hotkeys(&mut self) {
        let h = &self.config.hotkeys;
        let texts = [
            ("toggle_flyout", h.toggle_flyout.clone()),
            ("next_output", h.next_output.clone()),
            ("previous_output", h.previous_output.clone()),
            ("mute_microphone", h.mute_microphone.clone()),
            ("focused_app_up", h.focused_app_up.clone()),
            ("focused_app_down", h.focused_app_down.clone()),
            ("focused_app_mute", h.focused_app_mute.clone()),
        ];
        for (id, (name, text)) in texts.iter().enumerate() {
            let id = id as i32 + 1;
            // SAFETY: plain Win32 calls on our own window.
            unsafe {
                let _ = UnregisterHotKey(Some(self.window), id);
            }
            match hotkey::parse(text) {
                Ok(None) => {}
                Ok(Some(key)) => {
                    let modifiers = HOT_KEY_MODIFIERS(key.modifiers) | MOD_NOREPEAT;
                    // SAFETY: as above.
                    if unsafe { RegisterHotKey(Some(self.window), id, modifiers, key.vk) }.is_err()
                    {
                        self.warnings
                            .push(format!("Hotkey {text} ({name}) is used by another app"));
                    }
                }
                Err(e) => self.warnings.push(format!("Hotkey {name}: {e}")),
            }
        }
    }

    fn tray_data(&self) -> NOTIFYICONDATAW {
        let mut data = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.window,
            uID: TRAY_ID,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP,
            uCallbackMessage: WM_TRAY,
            hIcon: self.icon,
            ..Default::default()
        };
        data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        data
    }

    fn set_tip(data: &mut NOTIFYICONDATAW, tip: &str) {
        let text: Vec<u16> = tip.encode_utf16().take(data.szTip.len() - 1).collect();
        data.szTip = [0; 128];
        data.szTip[..text.len()].copy_from_slice(&text);
    }

    fn add_tray_icon(&self) {
        let mut data = self.tray_data();
        Self::set_tip(&mut data, "Lineout");
        // SAFETY: `data` is fully initialised and outlives the calls. Failure (no taskbar
        // yet) is fine: Windows broadcasts TaskbarCreated and we add the icon then.
        unsafe {
            if Shell_NotifyIconW(NIM_ADD, &data).as_bool() {
                let _ = Shell_NotifyIconW(NIM_SETVERSION, &data);
            }
        }
    }

    fn show_tip(&self, tip: &str) {
        let mut data = self.tray_data();
        data.uFlags = NIF_TIP | NIF_SHOWTIP;
        Self::set_tip(&mut data, tip);
        // SAFETY: as in `add_tray_icon`.
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &data);
        }
    }

    /// Where the tray icon is on screen, when Windows will say.
    pub fn tray_rect(&self) -> Option<Px> {
        let id = NOTIFYICONIDENTIFIER {
            cbSize: std::mem::size_of::<NOTIFYICONIDENTIFIER>() as u32,
            hWnd: self.window,
            uID: TRAY_ID,
            ..Default::default()
        };
        // SAFETY: `id` is fully initialised.
        let r = unsafe { Shell_NotifyIconGetRect(&id) }.ok()?;
        Some(Px {
            left: r.left,
            top: r.top,
            right: r.right,
            bottom: r.bottom,
        })
    }

    fn hotkey(&mut self, action: HotkeyAction) {
        if action == HotkeyAction::ToggleFlyout {
            flyout::toggle(self);
            return;
        }
        let step = self.config.step();
        let result = match self.backend() {
            None => Err("audio is unavailable".to_string()),
            Some(backend) => match action {
                HotkeyAction::NextOutput => backend
                    .cycle_default_output(true)
                    .map(|name| format!("Output: {name}")),
                HotkeyAction::PreviousOutput => backend
                    .cycle_default_output(false)
                    .map(|name| format!("Output: {name}")),
                HotkeyAction::MuteMicrophone => backend.toggle_microphone_mute().map(|muted| {
                    if muted {
                        "Microphone muted"
                    } else {
                        "Microphone on"
                    }
                    .to_string()
                }),
                HotkeyAction::FocusedUp | HotkeyAction::FocusedDown | HotkeyAction::FocusedMute => {
                    let delta = match action {
                        HotkeyAction::FocusedUp => Some(step),
                        HotkeyAction::FocusedDown => Some(-step),
                        _ => None,
                    };
                    backend
                        .adjust_process(foreground_pid(), delta)
                        .map(|()| "Lineout".to_string())
                }
                HotkeyAction::ToggleFlyout => Ok("Lineout".to_string()),
            }
            .map_err(|e| e.to_string()),
        };
        match result {
            Ok(tip) => self.show_tip(&tip),
            Err(e) => settings::log(&format!("hotkey {action:?}: {e}")),
        }
        flyout::refresh(self);
        self.release_if_idle();
    }
}

fn foreground_pid() -> u32 {
    let mut pid = 0u32;
    // SAFETY: plain Win32 calls; a missing foreground window leaves `pid` at 0.
    unsafe {
        GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut pid));
    }
    pid
}

/// What the menu needs to know, gathered before the menu's own message loop starts.
struct MenuData {
    devices: Vec<(String, String, bool)>,
    warnings: Vec<String>,
    autostart: bool,
}

/// Show the main menu at a screen position and carry out the choice. Must be called
/// without the app borrowed, because the menu runs its own message loop.
pub fn show_menu(owner: HWND, at: POINT) {
    let Some(data) = with_app(|app| {
        app.reload_config_if_changed();
        app.menu_open = true;
        let devices = app
            .backend()
            .and_then(|b| b.snapshot().ok())
            .map(|s| {
                s.outputs
                    .into_iter()
                    .map(|d| (d.id, d.name, d.is_default))
                    .collect()
            })
            .unwrap_or_default();
        MenuData {
            devices,
            warnings: app.warnings.clone(),
            autostart: settings::autostart_enabled(),
        }
    }) else {
        return;
    };

    // SAFETY: the menu handle is created, used and destroyed here; strings outlive the calls.
    let command = unsafe {
        let Ok(menu) = CreatePopupMenu() else { return };
        let add = |flags, id: usize, text: &str| {
            let text = wide(text);
            let _ = AppendMenuW(menu, flags, id, PCWSTR(text.as_ptr()));
        };
        for warning in &data.warnings {
            add(MF_STRING | MF_GRAYED, 0, warning);
        }
        if !data.warnings.is_empty() {
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        }
        for (i, (_, name, default)) in data.devices.iter().enumerate() {
            add(
                if *default {
                    MF_STRING | MF_CHECKED
                } else {
                    MF_STRING
                },
                CMD_DEVICE + i,
                name,
            );
        }
        if !data.devices.is_empty() {
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        }
        add(
            if data.autostart {
                MF_STRING | MF_CHECKED
            } else {
                MF_STRING
            },
            CMD_AUTOSTART,
            "Start with Windows",
        );
        add(MF_STRING, CMD_OPEN_SETTINGS, "Open settings file");
        add(MF_STRING, CMD_RELOAD, "Reload settings");
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        add(
            MF_STRING,
            CMD_WEBSITE,
            concat!("Lineout ", env!("CARGO_PKG_VERSION"), " on GitHub"),
        );
        add(MF_STRING, CMD_QUIT, "Quit");
        // A menu owned by a background window only closes on an outside click if that
        // window is the foreground one.
        let _ = SetForegroundWindow(owner);
        let flags = TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON;
        let chosen = TrackPopupMenu(menu, flags, at.x, at.y, None, owner, None);
        let _ = PostMessageW(Some(owner), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        chosen.0 as usize
    };

    let mut quit = false;
    with_app(|app| {
        app.menu_open = false;
        match command {
            CMD_AUTOSTART => {
                if let Err(e) = settings::set_autostart(!data.autostart) {
                    settings::log(&format!("autostart: {e}"));
                }
            }
            CMD_OPEN_SETTINGS => {
                if let Some(path) = settings::config_path() {
                    open(&path.to_string_lossy());
                }
            }
            CMD_RELOAD => app.reload_config(),
            CMD_WEBSITE => open(REPOSITORY),
            CMD_QUIT => quit = true,
            n if n >= CMD_DEVICE => {
                if let Some((id, name, _)) = data.devices.get(n - CMD_DEVICE) {
                    let result = app
                        .backend()
                        .map(|b| b.set_default_device(Flow::Output, id));
                    match result {
                        Some(Ok(())) => app.show_tip(&format!("Output: {name}")),
                        Some(Err(e)) => settings::log(&format!("default device: {e}")),
                        None => {}
                    }
                }
            }
            _ => {}
        }
        // Opened from the tray, the menu took the focus away from an open flyout.
        // SAFETY: plain Win32 query.
        let foreground = unsafe { GetForegroundWindow() };
        if app.flyout.as_ref().is_some_and(|f| f.hwnd != foreground) {
            flyout::close(app);
        }
        flyout::refresh(app);
        app.release_if_idle();
    });
    if quit {
        let window = with_app(|app| {
            flyout::close(app);
            app.window
        });
        if let Some(window) = window {
            // SAFETY: destroying our own window; WM_DESTROY ends the message loop.
            unsafe {
                let _ = DestroyWindow(window);
            }
        }
    }
}

/// Open a file or URL with whatever the user has associated with it.
fn open(what: &str) {
    let what = wide(what);
    // SAFETY: both strings are zero-terminated and outlive the call.
    unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(what.as_ptr()),
            None,
            None,
            SW_SHOWNORMAL,
        );
    }
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_TRAY => {
            let event = (lparam.0 as u32) & 0xFFFF;
            if event == NIN_SELECT || event == NIN_KEYSELECT {
                with_app(flyout::toggle);
            } else if event == WM_CONTEXTMENU {
                let mut at = POINT::default();
                // SAFETY: plain Win32 call with a local out parameter.
                unsafe {
                    let _ = GetCursorPos(&mut at);
                }
                show_menu(hwnd, at);
            }
            LRESULT(0)
        }
        WM_HOTKEY => {
            let index = wparam.0.wrapping_sub(1);
            if let Some(action) = HOTKEYS.get(index) {
                with_app(|app| app.hotkey(*action));
            }
            LRESULT(0)
        }
        WM_APP_TOGGLE => {
            with_app(flyout::toggle);
            LRESULT(0)
        }
        WM_APP_QUIT => {
            with_app(flyout::close);
            // SAFETY: destroying our own window.
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            remove_tray_icon();
            // SAFETY: ends this thread's message loop.
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        other => {
            let recreated =
                with_app(|app| other == app.taskbar_created && other != 0).unwrap_or(false);
            if recreated {
                // Explorer restarted; our icon went with the old taskbar.
                with_app(|app| app.add_tray_icon());
                return LRESULT(0);
            }
            // SAFETY: default handling for everything we do not use.
            unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
        }
    }
}

/// Remove the tray icon. Safe to call from the panic hook: it touches no app state.
pub fn remove_tray_icon() {
    let window = MESSAGE_WINDOW.swap(0, Ordering::SeqCst);
    if window == 0 {
        return;
    }
    let data = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: HWND(window as *mut std::ffi::c_void),
        uID: TRAY_ID,
        ..Default::default()
    };
    // SAFETY: `data` identifies our icon; deleting a missing icon is harmless.
    unsafe {
        let _ = Shell_NotifyIconW(NIM_DELETE, &data);
    }
}

fn load_icon(hinstance: HINSTANCE) -> HICON {
    // SAFETY: resource 1 is the icon embedded by build.rs; the stock icon is the fallback.
    unsafe {
        let (cx, cy) = (GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON));
        // MAKEINTRESOURCE(1): an integer id passed where a string pointer is expected.
        #[allow(clippy::manual_dangling_ptr)]
        let resource = PCWSTR(1 as *const u16);
        match LoadImageW(
            Some(hinstance),
            resource,
            IMAGE_ICON,
            cx,
            cy,
            LR_DEFAULTCOLOR,
        ) {
            Ok(handle) => HICON(handle.0),
            Err(_) => LoadIconW(None, IDI_APPLICATION).unwrap_or_default(),
        }
    }
}

/// Find the hidden window of an instance that is already running.
pub fn running_instance() -> Option<HWND> {
    // SAFETY: plain Win32 lookup by class name.
    unsafe { FindWindowW(MESSAGE_CLASS, PCWSTR::null()) }
        .ok()
        .filter(|h| !h.is_invalid())
}

/// Start the tray app and run until the user quits. Returns the process exit code.
pub fn run() -> i32 {
    // SAFETY: process-wide setup done once on the main thread before any window exists.
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        // The mutex is held until the process exits; a second copy sees it and leaves.
        let mutex = CreateMutexW(None, true, w!("Local\\Lineout.SingleInstance"));
        if mutex.is_err() || GetLastError() == ERROR_ALREADY_EXISTS {
            return 0;
        }
        std::mem::forget(mutex);
        if CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_err() {
            settings::log("could not initialise COM");
            return 1;
        }
    }
    let code = run_message_loop();
    // SAFETY: balances the CoInitializeEx above, after every COM object is gone.
    unsafe { CoUninitialize() };
    code
}

fn run_message_loop() -> i32 {
    // SAFETY: standard window-class registration and message loop on one thread.
    unsafe {
        let Ok(module) = GetModuleHandleW(None) else {
            return 1;
        };
        let hinstance = HINSTANCE(module.0);
        let class = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(window_proc),
            hInstance: hinstance,
            lpszClassName: MESSAGE_CLASS,
            ..Default::default()
        };
        let flyout_class = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_DBLCLKS,
            lpfnWndProc: Some(flyout::window_proc),
            hInstance: hinstance,
            lpszClassName: FLYOUT_CLASS,
            hCursor: flyout::arrow_cursor(),
            ..Default::default()
        };
        if RegisterClassExW(&class) == 0 || RegisterClassExW(&flyout_class) == 0 {
            settings::log("could not register window classes");
            return 1;
        }
        // An ordinary hidden window, not a message-only one: only top-level windows get
        // the TaskbarCreated broadcast.
        let window = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            MESSAGE_CLASS,
            w!("Lineout"),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            None,
            None::<HMENU>,
            Some(hinstance),
            None,
        );
        let Ok(window) = window else {
            settings::log("could not create the tray window");
            return 1;
        };
        MESSAGE_WINDOW.store(window.0 as isize, Ordering::SeqCst);

        let mut app = App {
            hinstance,
            window,
            config: Config::default(),
            config_seen: None,
            warnings: Vec::new(),
            backend: None,
            flyout: None,
            menu_open: false,
            icon: load_icon(hinstance),
            taskbar_created: RegisterWindowMessageW(w!("TaskbarCreated")),
        };
        app.reload_config();
        app.add_tray_icon();
        APP.with(|cell| *cell.borrow_mut() = Some(app));

        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
        // Drop the app (and with it every COM object) before COM is torn down.
        APP.with(|cell| cell.borrow_mut().take());
        message.wParam.0 as i32
    }
}
