//! `%APPDATA%\Lineout\config.toml`. A broken file never stops the app: every field falls
//! back to its default and the problem is reported in the tray menu.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeChoice {
    #[default]
    Auto,
    Dark,
    Light,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Hotkeys {
    pub toggle_flyout: String,
    pub next_output: String,
    pub previous_output: String,
    pub mute_microphone: String,
    pub focused_app_up: String,
    pub focused_app_down: String,
    pub focused_app_mute: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Percent changed by one wheel notch, arrow key or hotkey press. 1 ..= 20.
    pub volume_step: u32,
    pub theme: ThemeChoice,
    pub show_inputs: bool,
    /// When switching the default output, also make it the device used for calls.
    pub switch_communications_device: bool,
    pub hotkeys: Hotkeys,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            volume_step: 2,
            theme: ThemeChoice::Auto,
            show_inputs: true,
            switch_communications_device: true,
            hotkeys: Hotkeys::default(),
        }
    }
}

impl Config {
    /// Parse a config file. Always returns a usable config; the second value is a message
    /// for the user when the text could not be read as written.
    pub fn parse(text: &str) -> (Config, Option<String>) {
        match toml::from_str::<Config>(text) {
            Ok(mut c) => {
                let warning = c.sanitize();
                (c, warning)
            }
            Err(e) => (Config::default(), Some(first_line(&e.to_string()))),
        }
    }

    fn sanitize(&mut self) -> Option<String> {
        if !(1..=20).contains(&self.volume_step) {
            let was = self.volume_step;
            self.volume_step = self.volume_step.clamp(1, 20);
            return Some(format!(
                "volume_step {was} is outside 1..20, using {}",
                self.volume_step
            ));
        }
        None
    }

    pub fn step(&self) -> f32 {
        self.volume_step as f32 / 100.0
    }

    /// The file written on first run: every option, commented.
    pub fn template() -> &'static str {
        TEMPLATE
    }
}

fn first_line(s: &str) -> String {
    s.lines()
        .next()
        .unwrap_or("could not read config")
        .trim()
        .to_string()
}

const TEMPLATE: &str = r#"# Lineout settings. Saved changes apply the next time the flyout opens,
# or right away with "Reload settings" in the tray menu.

# Percent changed by one mouse-wheel notch, arrow key or hotkey press (1-20).
volume_step = 2

# "auto" follows Windows, or force "dark" / "light".
theme = "auto"

# Show microphones under the output devices.
show_inputs = true

# When you switch the default output, also use it for calls (Teams, Discord...).
switch_communications_device = true

# Global hotkeys. Empty means off. Format: modifiers + key, for example
# "Ctrl+Shift+F9" or "Win+Alt+M". Modifiers: Ctrl, Alt, Shift, Win.
# Keys: A-Z, 0-9, F1-F24, Space, Tab, Home, End, PageUp, PageDown, Insert, Delete,
# Up, Down, Left, Right. Avoid Ctrl+Alt+letter: on many keyboards that is AltGr.
[hotkeys]
toggle_flyout = ""
next_output = ""
previous_output = ""
mute_microphone = ""
focused_app_up = ""
focused_app_down = ""
focused_app_mute = ""
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn template_parses_to_defaults() {
        let (c, warning) = Config::parse(Config::template());
        assert_eq!(c, Config::default());
        assert_eq!(warning, None);
    }

    #[test]
    fn empty_file_is_defaults() {
        assert_eq!(Config::parse("").0, Config::default());
    }

    #[test]
    fn partial_file_keeps_other_defaults() {
        let (c, w) = Config::parse("theme = \"light\"\n[hotkeys]\nnext_output = \"Win+Alt+O\"\n");
        assert_eq!(w, None);
        assert_eq!(c.theme, ThemeChoice::Light);
        assert_eq!(c.hotkeys.next_output, "Win+Alt+O");
        assert_eq!(c.volume_step, 2);
        assert!(c.show_inputs);
    }

    #[test]
    fn broken_file_falls_back_and_explains() {
        let (c, w) = Config::parse("volume_step = \n theme = dark");
        assert_eq!(c, Config::default());
        assert!(w.is_some());
    }

    #[test]
    fn wrong_types_fall_back() {
        let (c, w) = Config::parse("volume_step = \"loud\"");
        assert_eq!(c, Config::default());
        assert!(w.is_some());
    }

    #[test]
    fn step_is_clamped() {
        let (c, w) = Config::parse("volume_step = 500");
        assert_eq!(c.volume_step, 20);
        assert!(w.is_some());
        let (c, _) = Config::parse("volume_step = 0");
        assert_eq!(c.volume_step, 1);
    }

    #[test]
    fn garbage_never_panics() {
        let mut seed = 0x2545_F491u32;
        for _ in 0..2000 {
            let mut bytes = Vec::new();
            for _ in 0..(seed % 60) {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                bytes.push(b" \n=[]\"#.abtv019_-"[(seed % 17) as usize]);
            }
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let text = String::from_utf8_lossy(&bytes).into_owned();
            let (c, _) = Config::parse(&text);
            assert!((1..=20).contains(&c.volume_step));
        }
    }
}
