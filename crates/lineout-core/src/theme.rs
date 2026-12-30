//! Colours. Warm neutrals with one ember accent; the same roles in dark and light.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

pub const fn rgb(hex: u32) -> Color {
    Color {
        r: (hex >> 16) as u8,
        g: (hex >> 8) as u8,
        b: hex as u8,
        a: 255,
    }
}

impl Color {
    pub const fn alpha(self, a: u8) -> Color {
        Color { a, ..self }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Theme {
    pub dark: bool,
    pub background: Color,
    pub hover: Color,
    pub divider: Color,
    pub text: Color,
    pub text_dim: Color,
    pub track: Color,
    pub accent: Color,
    /// The live level drawn over the filled part of a slider.
    pub peak: Color,
    pub muted: Color,
    pub tiles: [Color; 6],
}

impl Theme {
    pub fn dark() -> Self {
        Self {
            dark: true,
            background: rgb(0x1C1A19),
            hover: rgb(0x292625),
            divider: rgb(0x33302E),
            text: rgb(0xF3EFEA),
            text_dim: rgb(0xA69E95),
            track: rgb(0x3D3936),
            accent: rgb(0xF0703A),
            peak: rgb(0xFFC9A8),
            muted: rgb(0x6F6861),
            tiles: [
                rgb(0x9A4A2E),
                rgb(0x7A6A2B),
                rgb(0x3F6B4F),
                rgb(0x33607A),
                rgb(0x5B4A86),
                rgb(0x8A3F5C),
            ],
        }
    }

    pub fn light() -> Self {
        Self {
            dark: false,
            background: rgb(0xFAF8F5),
            hover: rgb(0xEFEBE6),
            divider: rgb(0xE3DDD5),
            text: rgb(0x1F1C19),
            text_dim: rgb(0x6B635A),
            track: rgb(0xD9D2C9),
            accent: rgb(0xC8491A),
            peak: rgb(0x7A2606),
            muted: rgb(0xA89F95),
            tiles: [
                rgb(0xA04A2C),
                rgb(0x77662A),
                rgb(0x3F6E50),
                rgb(0x336586),
                rgb(0x5E4C8E),
                rgb(0x913F60),
            ],
        }
    }
}

/// WCAG relative-luminance contrast ratio, used by the tests to keep text readable.
pub fn contrast(a: Color, b: Color) -> f32 {
    fn lum(c: Color) -> f32 {
        let f = |v: u8| {
            let v = v as f32 / 255.0;
            if v <= 0.03928 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * f(c.r) + 0.7152 * f(c.g) + 0.0722 * f(c.b)
    }
    let (hi, lo) = if lum(a) > lum(b) {
        (lum(a), lum(b))
    } else {
        (lum(b), lum(a))
    };
    (hi + 0.05) / (lo + 0.05)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_meets_wcag_aa_in_both_themes() {
        for t in [Theme::dark(), Theme::light()] {
            assert!(contrast(t.text, t.background) >= 7.0, "text {}", t.dark);
            assert!(contrast(t.text_dim, t.background) >= 4.5, "dim {}", t.dark);
            assert!(
                contrast(t.text_dim, t.hover) >= 4.5,
                "dim on hover {}",
                t.dark
            );
            assert!(contrast(t.accent, t.background) >= 3.0, "accent {}", t.dark);
            for tile in t.tiles {
                assert!(contrast(rgb(0xFFFFFF), tile) >= 4.5, "tile {tile:?}");
            }
        }
    }
}
