//! A point-in-time picture of the machine's audio: devices, and the apps playing on each.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Flow {
    Output,
    Input,
}

/// One application on one device. An app that opened several streams is still one row;
/// changing it changes all of its streams.
#[derive(Clone, Debug, PartialEq)]
pub struct App {
    /// Stable identity across refreshes: the lower-cased executable path, `system` for the
    /// Windows system sounds, or `pid:<n>` when the path cannot be read.
    pub key: String,
    pub pid: u32,
    pub name: String,
    /// 0.0 ..= 1.0
    pub volume: f32,
    pub muted: bool,
    /// 0.0 ..= 1.0, the loudest sample in the last few milliseconds.
    pub peak: f32,
    /// The platform layer has this app's icon and can draw it; otherwise a letter tile
    /// is shown.
    pub has_icon: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub is_default: bool,
    pub volume: f32,
    pub muted: bool,
    pub peak: f32,
    pub apps: Vec<App>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snapshot {
    pub outputs: Vec<Device>,
    pub inputs: Vec<Device>,
    /// False when this Windows build does not offer the per-app routing interface.
    pub routing_available: bool,
}

impl Snapshot {
    pub fn devices(&self, flow: Flow) -> &[Device] {
        match flow {
            Flow::Output => &self.outputs,
            Flow::Input => &self.inputs,
        }
    }

    pub fn devices_mut(&mut self, flow: Flow) -> &mut Vec<Device> {
        match flow {
            Flow::Output => &mut self.outputs,
            Flow::Input => &mut self.inputs,
        }
    }

    pub fn device_mut(&mut self, flow: Flow, id: &str) -> Option<&mut Device> {
        self.devices_mut(flow).iter_mut().find(|d| d.id == id)
    }

    pub fn default_device(&self, flow: Flow) -> Option<&Device> {
        self.devices(flow).iter().find(|d| d.is_default)
    }
}

/// Volumes are stored as fractions; people read whole percents.
pub fn percent(volume: f32) -> u32 {
    (clamp01(volume) * 100.0).round() as u32
}

pub fn clamp01(v: f32) -> f32 {
    if v.is_nan() {
        0.0
    } else {
        v.clamp(0.0, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_rounds_and_clamps() {
        assert_eq!(percent(0.0), 0);
        assert_eq!(percent(0.004), 0);
        assert_eq!(percent(0.005), 1);
        assert_eq!(percent(0.726), 73);
        assert_eq!(percent(1.0), 100);
        assert_eq!(percent(7.0), 100);
        assert_eq!(percent(-1.0), 0);
        assert_eq!(percent(f32::NAN), 0);
    }
}
