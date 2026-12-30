//! Turns `"Ctrl+Shift+F9"` into the modifier mask and virtual-key code Windows wants.

pub const MOD_ALT: u32 = 0x1;
pub const MOD_CONTROL: u32 = 0x2;
pub const MOD_SHIFT: u32 = 0x4;
pub const MOD_WIN: u32 = 0x8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hotkey {
    pub modifiers: u32,
    pub vk: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HotkeyError {
    Empty,
    UnknownKey(String),
    NoKey,
    TwoKeys,
    NeedsModifier,
}

impl std::fmt::Display for HotkeyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Empty => f.write_str("empty"),
            Self::UnknownKey(k) => write!(f, "unknown key \"{k}\""),
            Self::NoKey => f.write_str("no key after the modifiers"),
            Self::TwoKeys => f.write_str("more than one key"),
            Self::NeedsModifier => {
                f.write_str("needs Ctrl, Alt, Shift or Win (F13-F24 work alone)")
            }
        }
    }
}

/// `Ok(None)` for an empty string, which means "this hotkey is off".
pub fn parse(text: &str) -> Result<Option<Hotkey>, HotkeyError> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    let mut modifiers = 0;
    let mut vk = None;
    for part in text.split('+') {
        let part = part.trim();
        if part.is_empty() {
            return Err(HotkeyError::Empty);
        }
        match part.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => modifiers |= MOD_CONTROL,
            "alt" => modifiers |= MOD_ALT,
            "shift" => modifiers |= MOD_SHIFT,
            "win" | "windows" | "super" => modifiers |= MOD_WIN,
            key => {
                let code =
                    key_code(key).ok_or_else(|| HotkeyError::UnknownKey(part.to_string()))?;
                if vk.replace(code).is_some() {
                    return Err(HotkeyError::TwoKeys);
                }
            }
        }
    }
    let vk = vk.ok_or(HotkeyError::NoKey)?;
    // A bare letter as a global hotkey would swallow typing in every app.
    let stands_alone = (0x7C..=0x87).contains(&vk);
    if modifiers == 0 && !stands_alone {
        return Err(HotkeyError::NeedsModifier);
    }
    Ok(Some(Hotkey { modifiers, vk }))
}

fn key_code(key: &str) -> Option<u32> {
    let bytes = key.as_bytes();
    if bytes.len() == 1 {
        let b = bytes[0];
        if b.is_ascii_lowercase() {
            return Some(b.to_ascii_uppercase() as u32);
        }
        if b.is_ascii_digit() {
            return Some(b as u32);
        }
    }
    if let Some(n) = key.strip_prefix('f').and_then(|n| n.parse::<u32>().ok()) {
        if (1..=24).contains(&n) {
            return Some(0x70 + n - 1);
        }
    }
    Some(match key {
        "space" => 0x20,
        "tab" => 0x09,
        "pageup" | "pgup" => 0x21,
        "pagedown" | "pgdn" => 0x22,
        "end" => 0x23,
        "home" => 0x24,
        "left" => 0x25,
        "up" => 0x26,
        "right" => 0x27,
        "down" => 0x28,
        "insert" | "ins" => 0x2D,
        "delete" | "del" => 0x2E,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok(s: &str) -> Hotkey {
        parse(s).unwrap().unwrap()
    }

    #[test]
    fn empty_means_off() {
        assert_eq!(parse(""), Ok(None));
        assert_eq!(parse("   "), Ok(None));
    }

    #[test]
    fn parses_common_combinations() {
        assert_eq!(
            ok("Ctrl+Shift+F9"),
            Hotkey {
                modifiers: MOD_CONTROL | MOD_SHIFT,
                vk: 0x78
            }
        );
        assert_eq!(
            ok("win + alt + m"),
            Hotkey {
                modifiers: MOD_WIN | MOD_ALT,
                vk: 0x4D
            }
        );
        assert_eq!(
            ok("ALT+0"),
            Hotkey {
                modifiers: MOD_ALT,
                vk: 0x30
            }
        );
        assert_eq!(
            ok("Ctrl+PageUp"),
            Hotkey {
                modifiers: MOD_CONTROL,
                vk: 0x21
            }
        );
        assert_eq!(
            ok("F13"),
            Hotkey {
                modifiers: 0,
                vk: 0x7C
            }
        );
        assert_eq!(
            ok("F24"),
            Hotkey {
                modifiers: 0,
                vk: 0x87
            }
        );
    }

    #[test]
    fn rejects_what_would_break_typing() {
        assert_eq!(parse("M"), Err(HotkeyError::NeedsModifier));
        assert_eq!(parse("F5"), Err(HotkeyError::NeedsModifier));
        assert_eq!(parse("Space"), Err(HotkeyError::NeedsModifier));
    }

    #[test]
    fn rejects_malformed_input() {
        assert_eq!(parse("Ctrl+"), Err(HotkeyError::Empty));
        assert_eq!(parse("Ctrl+Shift"), Err(HotkeyError::NoKey));
        assert_eq!(parse("Ctrl+A+B"), Err(HotkeyError::TwoKeys));
        assert_eq!(
            parse("Ctrl+F25"),
            Err(HotkeyError::UnknownKey("F25".into()))
        );
        assert_eq!(parse("Ctrl+é"), Err(HotkeyError::UnknownKey("é".into())));
    }
}
