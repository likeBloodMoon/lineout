//! Files and registry values Lineout owns: its config, its log, and one optional
//! "start with Windows" entry under the current user. Nothing here needs administrator
//! rights or touches machine-wide settings.

use super::com::{from_wide_buffer, wide};
use lineout_core::config::Config;
use std::ffi::c_void;
use std::io::Write;
use std::path::PathBuf;
use std::time::SystemTime;
use windows::core::PCWSTR;
use windows::Win32::System::Registry::{
    RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_DWORD,
    RRF_RT_REG_SZ,
};

const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const RUN_VALUE: &str = "Lineout";
const THEME_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize";
const MAX_LOG_BYTES: u64 = 256 * 1024;

fn folder(variable: &str) -> Option<PathBuf> {
    let base = std::env::var_os(variable)?;
    let dir = PathBuf::from(base).join("Lineout");
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir)
}

pub fn config_path() -> Option<PathBuf> {
    Some(folder("APPDATA")?.join("config.toml"))
}

pub fn config_modified() -> Option<SystemTime> {
    std::fs::metadata(config_path()?).ok()?.modified().ok()
}

/// Read the config, writing the commented template on first run.
pub fn load_config() -> (Config, Option<String>) {
    let Some(path) = config_path() else {
        return (
            Config::default(),
            Some("could not find the settings folder".into()),
        );
    };
    match std::fs::read_to_string(&path) {
        Ok(text) => Config::parse(&text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let _ = std::fs::write(&path, Config::template());
            (Config::default(), None)
        }
        Err(e) => (
            Config::default(),
            Some(format!("could not read settings: {e}")),
        ),
    }
}

/// Append a line to `%LOCALAPPDATA%\Lineout\lineout.log`. The file starts over when it
/// passes 256 KB, so it can never grow without bound.
pub fn log(message: &str) {
    let Some(path) = folder("LOCALAPPDATA").map(|d| d.join("lineout.log")) else {
        return;
    };
    let too_big = std::fs::metadata(&path)
        .map(|m| m.len() > MAX_LOG_BYTES)
        .unwrap_or(false);
    let file = std::fs::OpenOptions::new()
        .create(true)
        .append(!too_big)
        .write(true)
        .truncate(too_big)
        .open(&path);
    if let Ok(mut file) = file {
        let seconds = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let _ = writeln!(file, "{seconds} {message}");
    }
}

/// True when Windows is set to dark mode for apps.
pub fn system_dark() -> bool {
    let (key, value) = (wide(THEME_KEY), wide("AppsUseLightTheme"));
    let mut data = 1u32;
    let mut size = std::mem::size_of::<u32>() as u32;
    // SAFETY: `data` is a u32 and `size` is its size, as RRF_RT_REG_DWORD requires.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(key.as_ptr()),
            PCWSTR(value.as_ptr()),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut data as *mut u32 as *mut c_void),
            Some(&mut size),
        )
    };
    status.is_ok() && data == 0
}

fn autostart_command() -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    Some(format!("\"{}\"", exe.display()))
}

/// Whether the current-user Run entry points at this executable.
pub fn autostart_enabled() -> bool {
    let (key, value) = (wide(RUN_KEY), wide(RUN_VALUE));
    let mut buffer = [0u16; 1024];
    let mut size = (buffer.len() * 2) as u32;
    // SAFETY: the buffer is `size` bytes long.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(key.as_ptr()),
            PCWSTR(value.as_ptr()),
            RRF_RT_REG_SZ,
            None,
            Some(buffer.as_mut_ptr() as *mut c_void),
            Some(&mut size),
        )
    };
    status.is_ok()
        && autostart_command().is_some_and(|c| c.eq_ignore_ascii_case(&from_wide_buffer(&buffer)))
}

/// Add or remove the Run entry. Only `HKEY_CURRENT_USER` is written.
pub fn set_autostart(enabled: bool) -> Result<(), String> {
    let (key, value) = (wide(RUN_KEY), wide(RUN_VALUE));
    // SAFETY: `data` is a zero-terminated UTF-16 string and the byte count matches it.
    let status = unsafe {
        if enabled {
            let command = autostart_command().ok_or("could not find this program's path")?;
            let data = wide(&command);
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                PCWSTR(key.as_ptr()),
                PCWSTR(value.as_ptr()),
                REG_SZ.0,
                Some(data.as_ptr() as *const c_void),
                (data.len() * 2) as u32,
            )
        } else {
            RegDeleteKeyValueW(
                HKEY_CURRENT_USER,
                PCWSTR(key.as_ptr()),
                PCWSTR(value.as_ptr()),
            )
        }
    };
    status.ok().map_err(|e| e.message())
}
