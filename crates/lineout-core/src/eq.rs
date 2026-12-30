//! Equalizer settings, written as a configuration file for Equalizer APO.
//!
//! Lineout does no audio processing of its own. If Equalizer APO is installed, Lineout
//! writes one file, `lineout.txt`, into its config folder and adds a single
//! `Include: lineout.txt` line to `config.txt`. Everything here is plain text handling,
//! so it is tested without Equalizer APO or a sound card.

use std::fmt::Write as _;

/// Centre frequencies of the ten-band equalizer, in hertz.
pub const BANDS: [u32; 10] = [31, 62, 125, 250, 500, 1000, 2000, 4000, 8000, 16000];
/// The furthest a graphic band may be pushed, in decibels.
pub const MAX_BAND_DB: f32 = 12.0;
pub const INCLUDE_FILE: &str = "lineout.txt";
const INCLUDE_LINE: &str = "Include: lineout.txt";
const MAX_FILTERS: usize = 64;

pub struct Preset {
    pub name: &'static str,
    pub gains: [f32; 10],
}

pub const PRESETS: [Preset; 6] = [
    Preset {
        name: "Flat",
        gains: [0.0; 10],
    },
    Preset {
        name: "Bass boost",
        gains: [6.0, 5.0, 4.0, 2.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
    },
    Preset {
        name: "Bass cut",
        gains: [-6.0, -5.0, -3.0, -1.5, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
    },
    Preset {
        name: "Treble boost",
        gains: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.5, 3.0, 4.5, 5.0],
    },
    Preset {
        name: "Voice",
        gains: [-4.0, -3.0, -1.0, 0.0, 1.5, 3.0, 3.5, 2.5, 0.0, -1.0],
    },
    Preset {
        name: "Late night",
        gains: [-5.0, -4.0, -2.0, 0.0, 1.0, 2.0, 2.0, 1.0, -1.0, -2.0],
    },
];

pub fn preset(name: &str) -> Option<&'static Preset> {
    PRESETS.iter().find(|p| p.name.eq_ignore_ascii_case(name))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FilterKind {
    Peak,
    LowShelf,
    HighShelf,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Filter {
    pub kind: FilterKind,
    pub frequency: f32,
    pub gain_db: f32,
    pub q: f32,
}

/// A parametric correction, such as a headphone profile from AutoEq.
#[derive(Clone, Debug, PartialEq)]
pub struct Profile {
    pub preamp_db: f32,
    pub filters: Vec<Filter>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Curve {
    /// Gains in decibels for each of [`BANDS`].
    Graphic([f32; 10]),
    Parametric(Profile),
}

impl Curve {
    /// True when applying the curve would change nothing.
    pub fn is_flat(&self) -> bool {
        match self {
            Curve::Graphic(gains) => gains.iter().all(|g| g.abs() < 0.05),
            Curve::Parametric(profile) => profile.filters.iter().all(|f| f.gain_db.abs() < 0.05),
        }
    }
}

fn number(value: f32) -> String {
    let rounded = (value * 10.0).round() / 10.0;
    if rounded == rounded.trunc() {
        format!("{}", rounded as i64)
    } else {
        format!("{rounded:.1}")
    }
}

/// Read an AutoEq `ParametricEQ.txt` (the same syntax Equalizer APO uses). Only `Preamp`
/// and `Filter` lines are accepted, and every number is range-checked, so an imported
/// file can never smuggle in other commands or extreme settings.
pub fn parse_profile(text: &str) -> Result<Profile, String> {
    let mut preamp = None;
    let mut filters = Vec::new();
    for (index, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let problem = |what: &str| format!("line {}: {what}", index + 1);
        let (command, rest) = line
            .split_once(':')
            .ok_or_else(|| problem("not a Preamp or Filter line"))?;
        let words: Vec<&str> = rest.split_whitespace().collect();
        let command = command.trim().to_ascii_lowercase();
        if command == "preamp" {
            let value = words
                .first()
                .and_then(|w| w.parse::<f32>().ok())
                .filter(|v| v.is_finite());
            let value = value.ok_or_else(|| problem("Preamp needs a number"))?;
            if !(-40.0..=0.0).contains(&value) {
                return Err(problem("Preamp must be between -40 and 0 dB"));
            }
            preamp = Some(value);
        } else if command == "filter" || command.starts_with("filter ") {
            if words
                .first()
                .map(|w| w.eq_ignore_ascii_case("OFF"))
                .unwrap_or(false)
            {
                continue;
            }
            let kind = match words.get(1).map(|w| w.to_ascii_uppercase()).as_deref() {
                Some("PK" | "PEQ") => FilterKind::Peak,
                Some("LSC" | "LS") => FilterKind::LowShelf,
                Some("HSC" | "HS") => FilterKind::HighShelf,
                _ => return Err(problem("only PK, LSC and HSC filters are supported")),
            };
            let after = |label: &str| {
                let at = words.iter().position(|w| w.eq_ignore_ascii_case(label))?;
                words
                    .get(at + 1)?
                    .parse::<f32>()
                    .ok()
                    .filter(|v| v.is_finite())
            };
            let frequency = after("Fc").ok_or_else(|| problem("missing Fc"))?;
            let gain_db = after("Gain").ok_or_else(|| problem("missing Gain"))?;
            let q = after("Q").unwrap_or(0.707);
            if !(10.0..=24000.0).contains(&frequency) {
                return Err(problem("Fc must be between 10 and 24000 Hz"));
            }
            if !(-30.0..=30.0).contains(&gain_db) {
                return Err(problem("Gain must be between -30 and 30 dB"));
            }
            if !(0.05..=30.0).contains(&q) {
                return Err(problem("Q must be between 0.05 and 30"));
            }
            if filters.len() == MAX_FILTERS {
                return Err(format!("more than {MAX_FILTERS} filters"));
            }
            filters.push(Filter {
                kind,
                frequency,
                gain_db,
                q,
            });
        } else {
            return Err(problem("not a Preamp or Filter line"));
        }
    }
    if filters.is_empty() {
        return Err("no filters found".to_string());
    }
    // Without a stated preamp, leave room for the largest boost so nothing clips.
    let headroom = filters.iter().map(|f| f.gain_db).fold(0.0f32, f32::max);
    Ok(Profile {
        preamp_db: preamp.unwrap_or(-headroom),
        filters,
    })
}

/// The word Equalizer APO can match a device by: the endpoint's GUID, without braces.
/// Core Audio ids look like `{0.0.0.00000000}.{guid}`.
pub fn device_word(device_id: &str) -> Option<&str> {
    let guid = device_id.rsplit_once('{')?.1.strip_suffix('}')?;
    let shaped = guid.len() == 36 && guid.chars().all(|c| c.is_ascii_hexdigit() || c == '-');
    shaped.then_some(guid)
}

fn section(out: &mut String, device_id: &str, curve: &Curve) {
    let Some(device) = device_word(device_id) else {
        return;
    };
    if curve.is_flat() {
        return;
    }
    let _ = writeln!(out, "Device: {device}");
    match curve {
        Curve::Graphic(gains) => {
            let gains = gains.map(|g| {
                if g.is_finite() {
                    g.clamp(-MAX_BAND_DB, MAX_BAND_DB)
                } else {
                    0.0
                }
            });
            let headroom = gains.iter().copied().fold(0.0f32, f32::max);
            if headroom > 0.0 {
                let _ = writeln!(out, "Preamp: -{} dB", number(headroom));
            }
            let pairs: Vec<String> = BANDS
                .iter()
                .zip(gains)
                .map(|(band, gain)| format!("{band} {}", number(gain)))
                .collect();
            let _ = writeln!(out, "GraphicEQ: {}", pairs.join("; "));
        }
        Curve::Parametric(profile) => {
            let _ = writeln!(
                out,
                "Preamp: {} dB",
                number(profile.preamp_db.clamp(-40.0, 0.0))
            );
            for filter in profile.filters.iter().take(MAX_FILTERS) {
                let kind = match filter.kind {
                    FilterKind::Peak => "PK",
                    FilterKind::LowShelf => "LSC",
                    FilterKind::HighShelf => "HSC",
                };
                let _ = writeln!(
                    out,
                    "Filter: ON {kind} Fc {} Hz Gain {} dB Q {:.2}",
                    number(filter.frequency),
                    number(filter.gain_db),
                    filter.q
                );
            }
        }
    }
}

/// The whole of `lineout.txt` for the given devices. Flat curves and unrecognised device
/// ids are left out. The file ends by selecting all devices again, so nothing that follows
/// the include in the user's own configuration is affected.
pub fn document(devices: &[(String, Curve)]) -> String {
    let mut out = String::from(
        "# Written by Lineout. Change these settings in Lineout; edits here are overwritten.\n",
    );
    for (device_id, curve) in devices {
        section(&mut out, device_id, curve);
    }
    out.push_str("Device: all\n");
    out
}

fn is_include(line: &str) -> bool {
    let line = line.trim();
    line.split_once(':').is_some_and(|(command, file)| {
        command.trim().eq_ignore_ascii_case("include")
            && file.trim().eq_ignore_ascii_case(INCLUDE_FILE)
    })
}

pub fn has_include(config: &str) -> bool {
    config.lines().any(is_include)
}

/// `config.txt` with our include line appended, unless it is already there. Everything
/// else in the file is kept byte for byte.
pub fn with_include(config: &str) -> String {
    if has_include(config) {
        return config.to_string();
    }
    let newline = if config.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let mut out = config.to_string();
    if !out.is_empty() && !out.ends_with('\n') {
        out.push_str(newline);
    }
    out.push_str(INCLUDE_LINE);
    out.push_str(newline);
    out
}

/// `config.txt` with our include line removed; the rest is untouched.
pub fn without_include(config: &str) -> String {
    config
        .split_inclusive('\n')
        .filter(|line| !is_include(line))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SPEAKERS: &str = "{0.0.0.00000000}.{8f4d1c2e-6a53-4b0f-9c1d-2f7b8a1e4d55}";

    #[test]
    fn presets_are_sane() {
        assert!(preset("flat").is_some_and(|p| Curve::Graphic(p.gains).is_flat()));
        assert!(preset("BASS BOOST").is_some());
        assert!(preset("nope").is_none());
        for p in &PRESETS {
            assert!(p.gains.iter().all(|g| g.abs() <= MAX_BAND_DB), "{}", p.name);
        }
    }

    #[test]
    fn device_word_is_the_guid() {
        assert_eq!(
            device_word(SPEAKERS),
            Some("8f4d1c2e-6a53-4b0f-9c1d-2f7b8a1e4d55")
        );
        assert_eq!(device_word("speakers"), None);
        assert_eq!(device_word("{0.0.0.00000000}.{not-a-guid}"), None);
        assert_eq!(
            device_word("{0.0.0.00000000}.{8f4d1c2e-6a53-4b0f-9c1d-2f7b8a1e4d55} x"),
            None
        );
    }

    #[test]
    fn graphic_curve_leaves_headroom_for_its_largest_boost() {
        let bass = preset("Bass boost").unwrap().gains;
        let text = document(&[(SPEAKERS.to_string(), Curve::Graphic(bass))]);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[1], "Device: 8f4d1c2e-6a53-4b0f-9c1d-2f7b8a1e4d55");
        assert_eq!(lines[2], "Preamp: -6 dB");
        assert_eq!(
            lines[3],
            "GraphicEQ: 31 6; 62 5; 125 4; 250 2; 500 0; 1000 0; 2000 0; 4000 0; 8000 0; 16000 0"
        );
        assert_eq!(lines[4], "Device: all");
        assert_eq!(lines.len(), 5);
    }

    #[test]
    fn cuts_need_no_preamp_and_wild_values_are_clamped() {
        let text = document(&[(
            SPEAKERS.to_string(),
            Curve::Graphic(preset("Bass cut").unwrap().gains),
        )]);
        assert!(!text.contains("Preamp"));
        let mut wild = [0.0f32; 10];
        wild[0] = 90.0;
        wild[1] = f32::NAN;
        wild[2] = -90.0;
        let text = document(&[(SPEAKERS.to_string(), Curve::Graphic(wild))]);
        assert!(text.contains("Preamp: -12 dB"));
        assert!(text.contains("GraphicEQ: 31 12; 62 0; 125 -12;"));
    }

    #[test]
    fn flat_curves_and_unknown_devices_write_nothing() {
        let text = document(&[
            (SPEAKERS.to_string(), Curve::Graphic([0.0; 10])),
            ("weird".to_string(), Curve::Graphic([3.0; 10])),
        ]);
        assert_eq!(text.lines().count(), 2, "{text}");
        assert!(text.ends_with("Device: all\n"));
    }

    const AUTOEQ: &str = "Preamp: -6.2 dB\r\nFilter 1: ON LSC Fc 105 Hz Gain 6.1 dB Q 0.70\r\nFilter 2: ON PK Fc 2400 Hz Gain -3.5 dB Q 1.85\r\nFilter 3: ON HSC Fc 10000 Hz Gain -2 dB Q 0.7\r\nFilter 4: OFF PK Fc 50 Hz Gain 9 dB Q 1\r\n";

    #[test]
    fn autoeq_profile_round_trips() {
        let profile = parse_profile(AUTOEQ).unwrap();
        assert_eq!(profile.preamp_db, -6.2);
        assert_eq!(profile.filters.len(), 3, "the OFF filter is skipped");
        assert_eq!(profile.filters[0].kind, FilterKind::LowShelf);
        let text = document(&[(SPEAKERS.to_string(), Curve::Parametric(profile.clone()))]);
        assert!(text.contains("Preamp: -6.2 dB\n"));
        assert!(text.contains("Filter: ON LSC Fc 105 Hz Gain 6.1 dB Q 0.70\n"));
        assert!(text.contains("Filter: ON PK Fc 2400 Hz Gain -3.5 dB Q 1.85\n"));
        assert!(text.contains("Filter: ON HSC Fc 10000 Hz Gain -2 dB Q 0.70\n"));
        // What we write can be read back to the same thing.
        let body: String = text
            .lines()
            .filter(|l| l.starts_with("Preamp") || l.starts_with("Filter"))
            .map(|l| format!("{l}\n"))
            .collect();
        assert_eq!(parse_profile(&body).unwrap(), profile);
    }

    #[test]
    fn profile_without_preamp_gets_headroom() {
        let profile = parse_profile(
            "Filter: ON PK Fc 100 Hz Gain 4.5 dB Q 1\nFilter: ON PK Fc 900 Hz Gain -2 dB Q 1",
        )
        .unwrap();
        assert_eq!(profile.preamp_db, -4.5);
    }

    #[test]
    fn imported_files_cannot_carry_other_commands_or_extremes() {
        for bad in [
            "Include: C:\\evil.txt\nFilter: ON PK Fc 100 Hz Gain 1 dB Q 1",
            "Device: all\nFilter: ON PK Fc 100 Hz Gain 1 dB Q 1",
            "Eval: readRegString(\"x\",\"y\")",
            "Filter: ON PK Fc 100 Hz Gain 99 dB Q 1",
            "Filter: ON PK Fc 0 Hz Gain 1 dB Q 1",
            "Filter: ON PK Fc 100 Hz Gain 1 dB Q 0",
            "Filter: ON NOTCH Fc 100 Hz",
            "Filter: ON PK Fc 100 Hz Gain inf dB Q 1",
            "Preamp: 12 dB\nFilter: ON PK Fc 100 Hz Gain 1 dB Q 1",
            "Preamp: -3 dB",
            "",
            "just some text",
        ] {
            assert!(parse_profile(bad).is_err(), "accepted: {bad}");
        }
        let many = "Filter: ON PK Fc 100 Hz Gain 1 dB Q 1\n".repeat(65);
        assert!(parse_profile(&many).is_err());
    }

    #[test]
    fn include_line_is_added_once_and_removed_cleanly() {
        let original = "Preamp: -3 dB\r\nInclude: example.txt\r\nGraphicEQ: 25 6; 40 4.5";
        let added = with_include(original);
        assert_eq!(added, "Preamp: -3 dB\r\nInclude: example.txt\r\nGraphicEQ: 25 6; 40 4.5\r\nInclude: lineout.txt\r\n");
        assert_eq!(with_include(&added), added, "adding twice changes nothing");
        assert!(has_include(&added) && !has_include(original));
        assert_eq!(
            without_include(&added),
            "Preamp: -3 dB\r\nInclude: example.txt\r\nGraphicEQ: 25 6; 40 4.5\r\n"
        );
        assert_eq!(
            without_include(original),
            original,
            "nothing of ours, nothing changes"
        );
    }

    #[test]
    fn include_handling_tolerates_odd_files() {
        assert_eq!(with_include(""), "Include: lineout.txt\n");
        assert_eq!(with_include("a\n"), "a\nInclude: lineout.txt\n");
        assert!(has_include("  include :  LINEOUT.TXT  \n"));
        assert_eq!(without_include("a\n include: lineout.txt\nb"), "a\nb");
        assert!(!has_include("# Include: lineout.txt.bak"));
        assert!(!has_include("Include: other/lineout.txt"));
    }
}
