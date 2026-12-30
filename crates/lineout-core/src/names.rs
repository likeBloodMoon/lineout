//! Readable app names from what Windows gives us.

/// Fallback when an executable has no description: `"C:\\x\\firefox.exe"` -> `"Firefox"`.
pub fn from_exe_path(path: &str) -> String {
    let file = path.rsplit(['\\', '/']).next().unwrap_or(path);
    let stem = match file.rfind('.') {
        Some(i) if i > 0 && file[i..].eq_ignore_ascii_case(".exe") => &file[..i],
        _ => file,
    };
    let mut out = String::with_capacity(stem.len());
    let mut start_of_word = true;
    for c in stem.chars() {
        if c == '_' || c == '-' {
            out.push(' ');
            start_of_word = true;
        } else if start_of_word {
            out.extend(c.to_uppercase());
            start_of_word = false;
        } else {
            out.push(c);
        }
    }
    let out = out.trim().to_string();
    if out.is_empty() {
        "Unknown app".to_string()
    } else {
        out
    }
}

/// Some executables describe themselves with a sentence or leave padding; keep one clean line.
pub fn tidy_description(description: &str) -> Option<String> {
    let d = description.trim_matches(|c: char| c.is_whitespace() || c == '\0');
    if d.is_empty() || d.chars().count() > 48 {
        None
    } else {
        Some(d.to_string())
    }
}

/// Two letters for the coloured tile shown beside an app.
pub fn monogram(name: &str) -> String {
    let mut words = name
        .split_whitespace()
        .filter(|w| w.chars().any(char::is_alphanumeric));
    let first = words
        .next()
        .and_then(|w| w.chars().find(|c| c.is_alphanumeric()));
    let second = words
        .next()
        .and_then(|w| w.chars().find(|c| c.is_alphanumeric()));
    match (first, second) {
        (Some(a), Some(b)) => a.to_uppercase().chain(b.to_uppercase()).collect(),
        (Some(a), None) => a.to_uppercase().collect(),
        _ => "?".to_string(),
    }
}

/// A small stable number from a name, for picking a tile colour.
pub fn hue_index(name: &str, choices: usize) -> usize {
    if choices == 0 {
        return 0;
    }
    let mut h = 0x811C_9DC5u32;
    for b in name.bytes() {
        h = (h ^ b as u32).wrapping_mul(0x0100_0193);
    }
    h as usize % choices
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exe_paths_become_names() {
        assert_eq!(
            from_exe_path(r"C:\Program Files\Mozilla Firefox\firefox.exe"),
            "Firefox"
        );
        assert_eq!(from_exe_path("vlc.EXE"), "Vlc");
        assert_eq!(
            from_exe_path(r"D:\games\assetto_corsa.exe"),
            "Assetto Corsa"
        );
        assert_eq!(from_exe_path("obs-studio"), "Obs Studio");
        assert_eq!(from_exe_path(""), "Unknown app");
        assert_eq!(from_exe_path(".exe"), ".exe");
        assert_eq!(from_exe_path(r"C:\x\élan.exe"), "Élan");
    }

    #[test]
    fn descriptions() {
        assert_eq!(tidy_description("  Firefox\0"), Some("Firefox".into()));
        assert_eq!(tidy_description(""), None);
        assert_eq!(tidy_description(&"x".repeat(49)), None);
    }

    #[test]
    fn monograms() {
        assert_eq!(monogram("Assetto Corsa"), "AC");
        assert_eq!(monogram("Spotify"), "S");
        assert_eq!(monogram("  "), "?");
        assert_eq!(monogram("-- 7zip"), "7");
        assert_eq!(monogram("élan vital"), "ÉV");
    }

    #[test]
    fn hue_is_stable_and_in_range() {
        assert_eq!(hue_index("Spotify", 6), hue_index("Spotify", 6));
        assert!(hue_index("anything", 6) < 6);
        assert_eq!(hue_index("x", 0), 0);
    }
}
