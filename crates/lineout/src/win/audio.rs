//! Core Audio behind the [`AudioBackend`] trait. Everything here reads or sets volumes,
//! mutes and defaults through the same interfaces the Windows mixer uses. A device or app
//! that disappears between two calls is skipped, never an error for the whole snapshot.

use super::com::{from_wide_buffer, take_pwstr, wide};
use super::policy::{self, Router};
use lineout_core::backend::{AudioBackend, BackendError, Result};
use lineout_core::model::{clamp01, App, Device, Flow, Snapshot};
use lineout_core::names;
use std::collections::HashMap;
use std::ffi::c_void;
use windows::core::{Interface, GUID, PCWSTR, PWSTR};
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Foundation::{CloseHandle, S_OK};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory,
    WICBitmapDitherTypeNone, WICBitmapPaletteTypeCustom,
};
use windows::Win32::Media::Audio::Endpoints::{IAudioEndpointVolume, IAudioMeterInformation};
use windows::Win32::Media::Audio::{
    eCapture, eCommunications, eConsole, eMultimedia, eRender, AudioSessionStateExpired, EDataFlow,
    IAudioSessionControl2, IAudioSessionManager2, IMMDevice, IMMDeviceEnumerator,
    ISimpleAudioVolume, MMDeviceEnumerator, DEVICE_STATE_ACTIVE,
};
use windows::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
};
use windows::Win32::System::Com::StructuredStorage::{PropVariantClear, PropVariantToString};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL, CLSCTX_INPROC_SERVER, STGM_READ};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, PrivateExtractIconsW, HICON};

/// Passed with every change we make, so other mixers can tell who made it.
const CONTEXT: GUID = GUID::from_u128(0x6c1a0e55_7b0e_4d7c_9a57_4c696e656f75);

fn fail<E: std::fmt::Display>(what: &'static str) -> impl FnOnce(E) -> BackendError {
    move |e| BackendError(format!("{what}: {e}"))
}

fn dataflow(flow: Flow) -> EDataFlow {
    match flow {
        Flow::Output => eRender,
        Flow::Input => eCapture,
    }
}

/// An app icon as square, premultiplied BGRA pixels, ready for Direct2D.
pub struct IconPixels {
    pub size: u32,
    pub bgra: Vec<u8>,
}

struct Session {
    volume: ISimpleAudioVolume,
    meter: Option<IAudioMeterInformation>,
}

struct AppEntry {
    key: String,
    sessions: Vec<Session>,
}

struct DeviceEntry {
    id: String,
    flow: Flow,
    endpoint: IAudioEndpointVolume,
    meter: Option<IAudioMeterInformation>,
    apps: Vec<AppEntry>,
}

pub struct WasapiBackend {
    enumerator: IMMDeviceEnumerator,
    router: Option<Router>,
    devices: Vec<DeviceEntry>,
    /// Executable path -> display name; looking up version resources is slow.
    names: HashMap<String, String>,
    /// App key -> icon, or `None` when the executable has none we can read.
    icons: HashMap<String, Option<IconPixels>>,
    /// Side of the icons to extract, in pixels. Zero (the default) skips icons, which is
    /// what hotkeys and the tray menu want.
    pub icon_size: u32,
    /// Also move the "communications" role when the default output changes.
    pub switch_communications: bool,
}

impl WasapiBackend {
    /// COM must already be initialised on the calling thread.
    pub fn new() -> Result<Self> {
        // SAFETY: documented activation of the device enumerator.
        let enumerator: IMMDeviceEnumerator =
            unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
                .map_err(fail("audio service unavailable"))?;
        Ok(Self {
            enumerator,
            router: Router::new(),
            devices: Vec::new(),
            names: HashMap::new(),
            icons: HashMap::new(),
            icon_size: 0,
            switch_communications: true,
        })
    }

    /// The icon extracted for an app during the last snapshot, if it has one.
    pub fn icon(&self, app_key: &str) -> Option<&IconPixels> {
        self.icons.get(app_key)?.as_ref()
    }

    pub fn routing_available(&self) -> bool {
        self.router.is_some()
    }

    /// The device an app was pinned to with [`AudioBackend::route_app`], if any.
    pub fn route_of(&self, pid: u32) -> Option<String> {
        self.router.as_ref()?.get(pid)
    }

    fn device(&self, flow: Flow, id: &str) -> Result<&DeviceEntry> {
        self.devices
            .iter()
            .find(|d| d.flow == flow && d.id == id)
            .ok_or_else(|| BackendError("device is no longer available".into()))
    }

    fn app(&self, device_id: &str, app_key: &str) -> Result<&AppEntry> {
        self.device(Flow::Output, device_id)?
            .apps
            .iter()
            .find(|a| a.key == app_key)
            .ok_or_else(|| BackendError("app is no longer playing".into()))
    }

    fn default_id(&self, flow: Flow) -> Option<String> {
        // SAFETY: plain COM calls on interfaces we own.
        unsafe {
            let device = self
                .enumerator
                .GetDefaultAudioEndpoint(dataflow(flow), eMultimedia)
                .ok()?;
            Some(take_pwstr(device.GetId().ok()?))
        }
    }

    fn read_device(
        &mut self,
        device: &IMMDevice,
        flow: Flow,
        default: Option<&str>,
    ) -> Option<(DeviceEntry, Device)> {
        // SAFETY: plain COM calls; every failure drops this device from the snapshot.
        unsafe {
            let id = take_pwstr(device.GetId().ok()?);
            let endpoint: IAudioEndpointVolume = device.Activate(CLSCTX_ALL, None).ok()?;
            let meter: Option<IAudioMeterInformation> = device.Activate(CLSCTX_ALL, None).ok();
            let volume = endpoint.GetMasterVolumeLevelScalar().ok()?;
            let muted = endpoint.GetMute().ok()?.as_bool();
            let peak = meter
                .as_ref()
                .and_then(|m| m.GetPeakValue().ok())
                .unwrap_or(0.0);
            let mut model = Device {
                name: friendly_name(device).unwrap_or_else(|| "Audio device".to_string()),
                is_default: default == Some(id.as_str()),
                volume: clamp01(volume),
                muted,
                peak: clamp01(peak),
                apps: Vec::new(),
                id: id.clone(),
            };
            let mut entry = DeviceEntry {
                id,
                flow,
                endpoint,
                meter,
                apps: Vec::new(),
            };
            if flow == Flow::Output {
                self.read_sessions(device, &mut entry, &mut model);
            }
            Some((entry, model))
        }
    }

    fn read_sessions(&mut self, device: &IMMDevice, entry: &mut DeviceEntry, model: &mut Device) {
        // SAFETY: plain COM calls; a session that fails any step is skipped.
        unsafe {
            let Ok(manager) = device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else {
                return;
            };
            let Ok(sessions) = manager.GetSessionEnumerator() else {
                return;
            };
            let count = sessions.GetCount().unwrap_or(0);
            for i in 0..count {
                let Ok(control) = sessions.GetSession(i) else {
                    continue;
                };
                if control
                    .GetState()
                    .map(|s| s == AudioSessionStateExpired)
                    .unwrap_or(true)
                {
                    continue;
                }
                let Ok(control) = control.cast::<IAudioSessionControl2>() else {
                    continue;
                };
                let Ok(simple) = control.cast::<ISimpleAudioVolume>() else {
                    continue;
                };
                let meter = control.cast::<IAudioMeterInformation>().ok();
                let system = control.IsSystemSoundsSession() == S_OK;
                let pid = if system {
                    0
                } else {
                    control.GetProcessId().unwrap_or(0)
                };
                let (key, name, has_icon) = if system {
                    ("system".to_string(), "System sounds".to_string(), false)
                } else {
                    self.identify(pid)
                };
                let volume = clamp01(simple.GetMasterVolume().unwrap_or(1.0));
                let muted = simple.GetMute().map(|m| m.as_bool()).unwrap_or(false);
                let peak = clamp01(
                    meter
                        .as_ref()
                        .and_then(|m| m.GetPeakValue().ok())
                        .unwrap_or(0.0),
                );
                let session = Session {
                    volume: simple,
                    meter,
                };
                match entry.apps.iter().position(|a| a.key == key) {
                    Some(at) => {
                        entry.apps[at].sessions.push(session);
                        let app = &mut model.apps[at];
                        app.volume = app.volume.max(volume);
                        app.muted &= muted;
                        app.peak = app.peak.max(peak);
                    }
                    None => {
                        entry.apps.push(AppEntry {
                            key: key.clone(),
                            sessions: vec![session],
                        });
                        model.apps.push(App {
                            key,
                            pid,
                            name,
                            volume,
                            muted,
                            peak,
                            has_icon,
                        });
                    }
                }
            }
        }
        // Keep rows in one predictable order: by name, system sounds last.
        let mut order: Vec<usize> = (0..model.apps.len()).collect();
        order.sort_by_key(|i| {
            let a = &model.apps[*i];
            (a.key == "system", a.name.to_lowercase(), a.key.clone())
        });
        let mut apps: Vec<Option<App>> = model.apps.drain(..).map(Some).collect();
        let mut entries: Vec<Option<AppEntry>> = entry.apps.drain(..).map(Some).collect();
        for i in order {
            model.apps.extend(apps[i].take());
            entry.apps.extend(entries[i].take());
        }
    }

    /// Stable key, display name and whether an icon is available for a process.
    fn identify(&mut self, pid: u32) -> (String, String, bool) {
        let Some(path) = process_path(pid) else {
            return (format!("pid:{pid}"), format!("Process {pid}"), false);
        };
        let key = path.to_lowercase();
        let name = self
            .names
            .entry(key.clone())
            .or_insert_with(|| {
                file_description(&path).unwrap_or_else(|| names::from_exe_path(&path))
            })
            .clone();
        let size = self.icon_size;
        let has_icon = size > 0
            && self
                .icons
                .entry(key.clone())
                .or_insert_with(|| extract_icon(&path, size))
                .is_some();
        (key, name, has_icon)
    }

    /// Step the default output device forward or back through the active devices.
    /// Returns the new default's name.
    pub fn cycle_default_output(&mut self, forward: bool) -> Result<String> {
        let snapshot = self.snapshot()?;
        let outputs = &snapshot.outputs;
        if outputs.is_empty() {
            return Err(BackendError("no output devices".into()));
        }
        let at = outputs.iter().position(|d| d.is_default).unwrap_or(0);
        let next = if forward {
            (at + 1) % outputs.len()
        } else {
            (at + outputs.len() - 1) % outputs.len()
        };
        self.set_default_device(Flow::Output, &outputs[next].id)?;
        Ok(outputs[next].name.clone())
    }

    /// Flip the mute of the default microphone. Returns the new state.
    pub fn toggle_microphone_mute(&mut self) -> Result<bool> {
        let snapshot = self.snapshot()?;
        let mic = snapshot
            .default_device(Flow::Input)
            .ok_or_else(|| BackendError("no microphone".into()))?;
        let muted = !mic.muted;
        self.set_device_mute(Flow::Input, &mic.id, muted)?;
        Ok(muted)
    }

    /// Nudge the volume of every stream belonging to the app that owns `pid`.
    /// `delta` of `None` toggles mute instead.
    pub fn adjust_process(&mut self, pid: u32, delta: Option<f32>) -> Result<()> {
        let (key, _, _) = self.identify(pid);
        let snapshot = self.snapshot()?;
        let mut found = false;
        for device in &snapshot.outputs {
            for app in device.apps.iter().filter(|a| a.key == key) {
                found = true;
                match delta {
                    Some(d) => self.set_app_volume(&device.id, &app.key, app.volume + d)?,
                    None => self.set_app_mute(&device.id, &app.key, !app.muted)?,
                }
            }
        }
        if found {
            Ok(())
        } else {
            Err(BackendError("the focused app is not playing sound".into()))
        }
    }
}

impl AudioBackend for WasapiBackend {
    fn snapshot(&mut self) -> Result<Snapshot> {
        let mut snapshot = Snapshot {
            routing_available: self.router.is_some(),
            ..Snapshot::default()
        };
        let mut entries = Vec::new();
        for flow in [Flow::Output, Flow::Input] {
            let default = self.default_id(flow);
            // SAFETY: plain COM calls on the enumerator we own.
            let collection = unsafe {
                self.enumerator
                    .EnumAudioEndpoints(dataflow(flow), DEVICE_STATE_ACTIVE)
            }
            .map_err(fail("could not list audio devices"))?;
            let count = unsafe { collection.GetCount() }.unwrap_or(0);
            let mut found = Vec::new();
            for i in 0..count {
                let Ok(device) = (unsafe { collection.Item(i) }) else {
                    continue;
                };
                found.extend(self.read_device(&device, flow, default.as_deref()));
            }
            found.sort_by_key(|(_, model)| (model.name.to_lowercase(), model.id.clone()));
            for (entry, model) in found {
                entries.push(entry);
                snapshot.devices_mut(flow).push(model);
            }
        }
        self.devices = entries;
        Ok(snapshot)
    }

    fn refresh_peaks(&mut self, snapshot: &mut Snapshot) {
        let read = |meter: &Option<IAudioMeterInformation>| {
            // SAFETY: plain COM call; a dead meter reads as silence.
            clamp01(
                meter
                    .as_ref()
                    .and_then(|m| unsafe { m.GetPeakValue() }.ok())
                    .unwrap_or(0.0),
            )
        };
        for entry in &self.devices {
            let Some(device) = snapshot.device_mut(entry.flow, &entry.id) else {
                continue;
            };
            device.peak = read(&entry.meter);
            for app in &entry.apps {
                if let Some(shown) = device.apps.iter_mut().find(|a| a.key == app.key) {
                    shown.peak = app
                        .sessions
                        .iter()
                        .map(|s| read(&s.meter))
                        .fold(0.0, f32::max);
                }
            }
        }
    }

    fn set_device_volume(&mut self, flow: Flow, device_id: &str, volume: f32) -> Result<()> {
        let device = self.device(flow, device_id)?;
        // SAFETY: plain COM call.
        unsafe {
            device
                .endpoint
                .SetMasterVolumeLevelScalar(clamp01(volume), &CONTEXT)
        }
        .map_err(fail("could not set device volume"))
    }

    fn set_device_mute(&mut self, flow: Flow, device_id: &str, muted: bool) -> Result<()> {
        let device = self.device(flow, device_id)?;
        // SAFETY: plain COM call.
        unsafe { device.endpoint.SetMute(muted, &CONTEXT) }.map_err(fail("could not mute device"))
    }

    fn set_app_volume(&mut self, device_id: &str, app_key: &str, volume: f32) -> Result<()> {
        for session in &self.app(device_id, app_key)?.sessions {
            // SAFETY: plain COM call.
            unsafe { session.volume.SetMasterVolume(clamp01(volume), &CONTEXT) }
                .map_err(fail("could not set app volume"))?;
        }
        Ok(())
    }

    fn set_app_mute(&mut self, device_id: &str, app_key: &str, muted: bool) -> Result<()> {
        for session in &self.app(device_id, app_key)?.sessions {
            // SAFETY: plain COM call.
            unsafe { session.volume.SetMute(muted, &CONTEXT) }
                .map_err(fail("could not mute app"))?;
        }
        Ok(())
    }

    fn set_default_device(&mut self, flow: Flow, device_id: &str) -> Result<()> {
        let mut roles = vec![eConsole, eMultimedia];
        if self.switch_communications {
            roles.push(eCommunications);
        }
        policy::set_default_endpoint(device_id, &roles)
            .map_err(fail("could not change the default device"))?;
        let _ = flow;
        Ok(())
    }

    fn route_app(&mut self, pid: u32, device_id: Option<&str>) -> Result<()> {
        if pid == 0 {
            return Err(BackendError(
                "system sounds always follow the default device".into(),
            ));
        }
        let router = self
            .router
            .as_ref()
            .ok_or_else(|| BackendError("routing is not available on this Windows build".into()))?;
        router
            .set(pid, device_id)
            .map_err(fail("could not move the app"))
    }
}

fn friendly_name(device: &IMMDevice) -> Option<String> {
    // SAFETY: the PROPVARIANT is initialised by GetValue and cleared before we return.
    unsafe {
        let store = device.OpenPropertyStore(STGM_READ).ok()?;
        let mut value = store.GetValue(&PKEY_Device_FriendlyName).ok()?;
        let mut buffer = [0u16; 256];
        let ok = PropVariantToString(&value, &mut buffer).is_ok();
        let _ = PropVariantClear(&mut value);
        let name = from_wide_buffer(&buffer);
        (ok && !name.is_empty()).then_some(name)
    }
}

fn process_path(pid: u32) -> Option<String> {
    if pid == 0 {
        return None;
    }
    // SAFETY: the handle is closed on every path; the buffer length is passed in `size`.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buffer = [0u16; 1024];
        let mut size = buffer.len() as u32;
        let ok = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buffer.as_mut_ptr()),
            &mut size,
        )
        .is_ok();
        let _ = CloseHandle(handle);
        let len = (size as usize).min(buffer.len());
        (ok && len > 0).then(|| String::from_utf16_lossy(&buffer[..len]))
    }
}

/// The "File description" a program ships in its version resource, e.g. `Firefox`.
fn file_description(path: &str) -> Option<String> {
    let file = wide(path);
    // SAFETY: `data` is sized by GetFileVersionInfoSizeW; pointers returned by VerQueryValueW
    // point into `data` and are only read while it is alive, within the reported lengths.
    unsafe {
        let size = GetFileVersionInfoSizeW(PCWSTR(file.as_ptr()), None);
        if size == 0 || size > 4 * 1024 * 1024 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        GetFileVersionInfoW(
            PCWSTR(file.as_ptr()),
            None,
            size,
            data.as_mut_ptr() as *mut c_void,
        )
        .ok()?;

        let mut pointer: *mut c_void = std::ptr::null_mut();
        let mut length = 0u32;
        let query = wide("\\VarFileInfo\\Translation");
        let found = VerQueryValueW(
            data.as_ptr() as *const c_void,
            PCWSTR(query.as_ptr()),
            &mut pointer,
            &mut length,
        );
        if !found.as_bool() || pointer.is_null() || length < 4 {
            return None;
        }
        let pair = std::slice::from_raw_parts(pointer as *const u16, 2);
        let query = wide(&format!(
            "\\StringFileInfo\\{:04x}{:04x}\\FileDescription",
            pair[0], pair[1]
        ));
        let found = VerQueryValueW(
            data.as_ptr() as *const c_void,
            PCWSTR(query.as_ptr()),
            &mut pointer,
            &mut length,
        );
        if !found.as_bool() || pointer.is_null() || length == 0 {
            return None;
        }
        let text = std::slice::from_raw_parts(pointer as *const u16, length as usize);
        names::tidy_description(&String::from_utf16_lossy(text))
    }
}

/// The icon embedded in an executable, at `size` x `size` pixels. `None` when the file has
/// no icon, cannot be read, or its path is too long for the extraction API.
pub fn extract_icon(path: &str, size: u32) -> Option<IconPixels> {
    let wide: Vec<u16> = path.encode_utf16().collect();
    if size == 0 || size > 256 || wide.is_empty() || wide.len() >= 260 {
        return None;
    }
    let mut file = [0u16; 260];
    file[..wide.len()].copy_from_slice(&wide);
    // SAFETY: `file` is zero-terminated; the one icon handle we receive is destroyed
    // before returning.
    unsafe {
        let mut icons = [HICON::default()];
        let found = PrivateExtractIconsW(
            &file,
            0,
            size as i32,
            size as i32,
            Some(&mut icons),
            None,
            0,
        );
        if found == 0 || found == u32::MAX || icons[0].is_invalid() {
            return None;
        }
        let pixels = icon_pixels(icons[0]);
        let _ = DestroyIcon(icons[0]);
        pixels
    }
}

/// Convert an icon handle to premultiplied BGRA through the Windows Imaging Component,
/// which handles both alpha-channel icons and old mask-only ones.
///
/// # Safety
/// `icon` must be a valid icon handle, and COM must be initialised on this thread.
unsafe fn icon_pixels(icon: HICON) -> Option<IconPixels> {
    unsafe {
        let wic: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let bitmap = wic.CreateBitmapFromHICON(icon).ok()?;
        let converter = wic.CreateFormatConverter().ok()?;
        converter
            .Initialize(
                &bitmap,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )
            .ok()?;
        let (mut width, mut height) = (0u32, 0u32);
        converter.GetSize(&mut width, &mut height).ok()?;
        if width == 0 || width != height || width > 256 {
            return None;
        }
        let mut bgra = vec![0u8; (width * height * 4) as usize];
        converter
            .CopyPixels(std::ptr::null(), width * 4, &mut bgra)
            .ok()?;
        // A fully transparent icon would leave an empty hole; fall back to the letter tile.
        let visible = bgra.iter().skip(3).step_by(4).any(|alpha| *alpha != 0);
        visible.then_some(IconPixels { size: width, bgra })
    }
}
