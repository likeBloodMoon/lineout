//! The seam between the UI and the operating system. The Windows build implements this with
//! Core Audio; tests and the demo use [`FakeBackend`].

use crate::model::{clamp01, App, Device, Flow, Snapshot};
use crate::ui::Action;
use std::fmt;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackendError(pub String);

impl fmt::Display for BackendError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for BackendError {}

pub type Result<T> = std::result::Result<T, BackendError>;

pub trait AudioBackend {
    /// Enumerate every active device and the apps on it.
    fn snapshot(&mut self) -> Result<Snapshot>;
    /// Update only the peak meters of a snapshot this backend produced. Cheap enough to
    /// call thirty times a second.
    fn refresh_peaks(&mut self, snapshot: &mut Snapshot);
    fn set_device_volume(&mut self, flow: Flow, device_id: &str, volume: f32) -> Result<()>;
    fn set_device_mute(&mut self, flow: Flow, device_id: &str, muted: bool) -> Result<()>;
    fn set_app_volume(&mut self, device_id: &str, app_key: &str, volume: f32) -> Result<()>;
    fn set_app_mute(&mut self, device_id: &str, app_key: &str, muted: bool) -> Result<()>;
    fn set_default_device(&mut self, flow: Flow, device_id: &str) -> Result<()>;
    /// Send an app's sound to one output device, or back to the default with `None`.
    fn route_app(&mut self, pid: u32, device_id: Option<&str>) -> Result<()>;
}

/// Carry out a UI action against a backend. Actions that only concern the window
/// (menus, closing, repainting) are left to the caller and return `Ok(false)`.
pub fn perform(backend: &mut dyn AudioBackend, action: &Action) -> Result<bool> {
    match action {
        Action::SetDeviceVolume {
            flow,
            device_id,
            value,
        } => {
            backend.set_device_volume(*flow, device_id, *value)?;
        }
        Action::SetDeviceMute {
            flow,
            device_id,
            muted,
        } => {
            backend.set_device_mute(*flow, device_id, *muted)?;
        }
        Action::SetDefault { flow, device_id } => backend.set_default_device(*flow, device_id)?,
        Action::SetAppVolume {
            device_id,
            app_key,
            value,
        } => {
            backend.set_app_volume(device_id, app_key, *value)?;
        }
        Action::SetAppMute {
            device_id,
            app_key,
            muted,
        } => {
            backend.set_app_mute(device_id, app_key, *muted)?;
        }
        Action::OpenRouteMenu { .. } | Action::OpenMenu { .. } | Action::Close | Action::Redraw => {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Mirror an action into a snapshot so the UI reflects it before the next full refresh.
pub fn apply_to_snapshot(snapshot: &mut Snapshot, action: &Action) {
    match action {
        Action::SetDeviceVolume {
            flow,
            device_id,
            value,
        } => {
            if let Some(d) = snapshot.device_mut(*flow, device_id) {
                d.volume = clamp01(*value);
            }
        }
        Action::SetDeviceMute {
            flow,
            device_id,
            muted,
        } => {
            if let Some(d) = snapshot.device_mut(*flow, device_id) {
                d.muted = *muted;
            }
        }
        Action::SetDefault { flow, device_id } => {
            let devices = snapshot.devices_mut(*flow);
            if devices.iter().any(|d| d.id == *device_id) {
                for d in devices.iter_mut() {
                    d.is_default = d.id == *device_id;
                }
            }
        }
        Action::SetAppVolume {
            device_id,
            app_key,
            value,
        } => {
            if let Some(a) = app_mut(snapshot, device_id, app_key) {
                a.volume = clamp01(*value);
            }
        }
        Action::SetAppMute {
            device_id,
            app_key,
            muted,
        } => {
            if let Some(a) = app_mut(snapshot, device_id, app_key) {
                a.muted = *muted;
            }
        }
        Action::OpenRouteMenu { .. } | Action::OpenMenu { .. } | Action::Close | Action::Redraw => {
        }
    }
}

fn app_mut<'a>(snapshot: &'a mut Snapshot, device_id: &str, app_key: &str) -> Option<&'a mut App> {
    snapshot
        .device_mut(Flow::Output, device_id)?
        .apps
        .iter_mut()
        .find(|a| a.key == app_key)
}

/// An in-memory audio system. It behaves like the real one closely enough to drive the UI
/// in tests and in the README demo, and it never touches a sound card.
#[derive(Clone, Debug)]
pub struct FakeBackend {
    pub state: Snapshot,
    /// Seconds since start; drives the animated peak meters.
    pub clock: f32,
}

impl FakeBackend {
    pub fn new(state: Snapshot) -> Self {
        Self { state, clock: 0.0 }
    }

    /// The sample machine used by the demo and by many tests.
    pub fn sample() -> Self {
        let app = |key: &str, pid: u32, name: &str, volume: f32| App {
            key: key.to_string(),
            pid,
            name: name.to_string(),
            volume,
            muted: false,
            peak: 0.0,
            has_icon: false,
        };
        Self::new(Snapshot {
            outputs: vec![
                Device {
                    id: "speakers".into(),
                    name: "Speakers (Realtek Audio)".into(),
                    is_default: true,
                    volume: 0.62,
                    muted: false,
                    peak: 0.0,
                    apps: vec![
                        app("c:\\apps\\spotify.exe", 4100, "Spotify", 0.80),
                        app("c:\\apps\\firefox.exe", 4200, "Firefox", 0.45),
                        app("c:\\games\\acs.exe", 4300, "Assetto Corsa", 0.70),
                        app("system", 0, "System sounds", 0.30),
                    ],
                },
                Device {
                    id: "headphones".into(),
                    name: "Headphones (USB DAC)".into(),
                    is_default: false,
                    volume: 0.40,
                    muted: false,
                    peak: 0.0,
                    apps: vec![app("c:\\apps\\discord.exe", 4400, "Discord", 0.65)],
                },
            ],
            inputs: vec![Device {
                id: "mic".into(),
                name: "Microphone (USB)".into(),
                is_default: true,
                volume: 0.75,
                muted: false,
                peak: 0.0,
                apps: Vec::new(),
            }],
            routing_available: true,
        })
    }

    fn err(what: &str) -> BackendError {
        BackendError(format!("{what} not found"))
    }

    /// A smooth, repeatable stand-in for a signal level.
    fn level(&self, seed: u32) -> f32 {
        let s = seed as f32;
        let t = self.clock;
        let wave = (t * (2.1 + s * 0.37)).sin() * 0.5 + (t * (5.3 + s * 0.71) + s).sin() * 0.3;
        clamp01(0.45 + wave * 0.5)
    }
}

impl AudioBackend for FakeBackend {
    fn snapshot(&mut self) -> Result<Snapshot> {
        let mut snap = self.state.clone();
        self.refresh_peaks(&mut snap);
        Ok(snap)
    }

    fn refresh_peaks(&mut self, snapshot: &mut Snapshot) {
        let mut seed = 0u32;
        for device in snapshot.outputs.iter_mut() {
            let mut loudest = 0.0f32;
            for app in device.apps.iter_mut() {
                seed += 1;
                app.peak = if app.muted || app.key == "system" {
                    0.0
                } else {
                    self.level(seed)
                };
                loudest = loudest.max(app.peak * app.volume);
            }
            device.peak = if device.muted { 0.0 } else { loudest };
        }
        for device in snapshot.inputs.iter_mut() {
            seed += 1;
            device.peak = if device.muted {
                0.0
            } else {
                self.level(seed) * 0.6
            };
        }
    }

    fn set_device_volume(&mut self, flow: Flow, device_id: &str, volume: f32) -> Result<()> {
        let d = self
            .state
            .device_mut(flow, device_id)
            .ok_or_else(|| Self::err("device"))?;
        d.volume = clamp01(volume);
        Ok(())
    }

    fn set_device_mute(&mut self, flow: Flow, device_id: &str, muted: bool) -> Result<()> {
        let d = self
            .state
            .device_mut(flow, device_id)
            .ok_or_else(|| Self::err("device"))?;
        d.muted = muted;
        Ok(())
    }

    fn set_app_volume(&mut self, device_id: &str, app_key: &str, volume: f32) -> Result<()> {
        let a = app_mut(&mut self.state, device_id, app_key).ok_or_else(|| Self::err("app"))?;
        a.volume = clamp01(volume);
        Ok(())
    }

    fn set_app_mute(&mut self, device_id: &str, app_key: &str, muted: bool) -> Result<()> {
        let a = app_mut(&mut self.state, device_id, app_key).ok_or_else(|| Self::err("app"))?;
        a.muted = muted;
        Ok(())
    }

    fn set_default_device(&mut self, flow: Flow, device_id: &str) -> Result<()> {
        let devices = self.state.devices_mut(flow);
        if !devices.iter().any(|d| d.id == device_id) {
            return Err(Self::err("device"));
        }
        for d in devices.iter_mut() {
            d.is_default = d.id == device_id;
        }
        Ok(())
    }

    fn route_app(&mut self, pid: u32, device_id: Option<&str>) -> Result<()> {
        let target = match device_id {
            Some(id) => id.to_string(),
            None => self
                .state
                .default_device(Flow::Output)
                .map(|d| d.id.clone())
                .ok_or_else(|| Self::err("default device"))?,
        };
        if !self.state.outputs.iter().any(|d| d.id == target) {
            return Err(Self::err("device"));
        }
        let mut moved = None;
        for d in self.state.outputs.iter_mut() {
            if let Some(i) = d.apps.iter().position(|a| a.pid == pid) {
                moved = Some(d.apps.remove(i));
                break;
            }
        }
        let app = moved.ok_or_else(|| Self::err("app"))?;
        if let Some(d) = self.state.device_mut(Flow::Output, &target) {
            d.apps.push(app);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fake_backend_round_trips_every_setter() {
        let mut b = FakeBackend::sample();
        b.set_device_volume(Flow::Output, "speakers", 0.25)
            .unwrap_or_default();
        b.set_device_mute(Flow::Input, "mic", true)
            .unwrap_or_default();
        b.set_app_volume("speakers", "c:\\apps\\firefox.exe", 0.9)
            .unwrap_or_default();
        b.set_app_mute("headphones", "c:\\apps\\discord.exe", true)
            .unwrap_or_default();
        let s = b.snapshot().unwrap_or_default();
        assert_eq!(s.outputs[0].volume, 0.25);
        assert!(s.inputs[0].muted);
        assert_eq!(s.outputs[0].apps[1].volume, 0.9);
        assert!(s.outputs[1].apps[0].muted);
    }

    #[test]
    fn volumes_are_clamped() {
        let mut b = FakeBackend::sample();
        b.set_device_volume(Flow::Output, "speakers", 3.0)
            .unwrap_or_default();
        assert_eq!(b.state.outputs[0].volume, 1.0);
        b.set_app_volume("speakers", "system", -2.0)
            .unwrap_or_default();
        assert_eq!(b.state.outputs[0].apps[3].volume, 0.0);
    }

    #[test]
    fn unknown_ids_are_errors_not_panics() {
        let mut b = FakeBackend::sample();
        assert!(b.set_device_volume(Flow::Output, "nope", 0.5).is_err());
        assert!(b.set_app_mute("speakers", "nope", true).is_err());
        assert!(b.set_default_device(Flow::Input, "nope").is_err());
        assert!(b.route_app(1, Some("speakers")).is_err());
        assert!(b.route_app(4100, Some("nope")).is_err());
    }

    #[test]
    fn only_one_default_per_flow() {
        let mut b = FakeBackend::sample();
        b.set_default_device(Flow::Output, "headphones")
            .unwrap_or_default();
        let defaults: Vec<_> = b.state.outputs.iter().filter(|d| d.is_default).collect();
        assert_eq!(defaults.len(), 1);
        assert_eq!(defaults[0].id, "headphones");
    }

    #[test]
    fn routing_moves_the_app_and_back() {
        let mut b = FakeBackend::sample();
        b.route_app(4300, Some("headphones")).unwrap_or_default();
        assert!(b.state.outputs[1].apps.iter().any(|a| a.pid == 4300));
        assert!(!b.state.outputs[0].apps.iter().any(|a| a.pid == 4300));
        b.route_app(4300, None).unwrap_or_default();
        assert!(b.state.outputs[0].apps.iter().any(|a| a.pid == 4300));
    }

    #[test]
    fn muted_things_show_no_peak() {
        let mut b = FakeBackend::sample();
        b.clock = 1.3;
        b.set_app_mute("speakers", "c:\\apps\\spotify.exe", true)
            .unwrap_or_default();
        b.set_device_mute(Flow::Output, "headphones", true)
            .unwrap_or_default();
        let s = b.snapshot().unwrap_or_default();
        assert_eq!(s.outputs[0].apps[0].peak, 0.0);
        assert_eq!(s.outputs[1].peak, 0.0);
        assert!(s.outputs[0].apps[1].peak > 0.0);
    }

    #[test]
    fn apply_to_snapshot_matches_backend() {
        let mut b = FakeBackend::sample();
        let mut shown = b.snapshot().unwrap_or_default();
        let actions = [
            Action::SetDeviceVolume {
                flow: Flow::Output,
                device_id: "speakers".into(),
                value: 0.1,
            },
            Action::SetAppMute {
                device_id: "speakers".into(),
                app_key: "c:\\apps\\spotify.exe".into(),
                muted: true,
            },
            Action::SetDefault {
                flow: Flow::Output,
                device_id: "headphones".into(),
            },
            Action::SetDefault {
                flow: Flow::Output,
                device_id: "missing".into(),
            },
        ];
        for a in &actions {
            let _ = perform(&mut b, a);
            apply_to_snapshot(&mut shown, a);
        }
        let mut real = b.snapshot().unwrap_or_default();
        for s in [&mut shown, &mut real] {
            for d in s.outputs.iter_mut().chain(s.inputs.iter_mut()) {
                d.peak = 0.0;
                d.apps.iter_mut().for_each(|a| a.peak = 0.0);
            }
        }
        assert_eq!(shown, real);
    }
}
