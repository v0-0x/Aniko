//! The colors there are, and the fonts everything is written in: for the window
//! and for the page.

use ecolor::Color32;

pub const INTER: &[u8] = include_bytes!("../assets/fonts/Inter.ttf");
pub const JETBRAINS_MONO: &[u8] = include_bytes!("../assets/fonts/JetBrainsMono.ttf");
/// The letters of subtitles, in a font called "Inter Subtitles".
#[cfg(not(target_os = "android"))]
pub const SUBTITLES: &[u8] = include_bytes!("../assets/fonts/Subtitles.ttf");
/// The icons with thinner lines.
pub const LUCIDE_FINE: &[u8] = include_bytes!("../assets/fonts/LucideFine.ttf");

/// One ink on one ground: everything else is that ink at some strength.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Theme {
    /// What the settings call it.
    pub id: &'static str,
    pub name: &'static str,
    pub is_light: bool,
    pub background: Color32,
    /// Menus.
    pub panel: Color32,
    /// Behind pictures that aren't there yet, and tooltips.
    pub surface: Color32,
    /// Round buttons over a page, and what's lighter still under the pointer.
    pub raised: Color32,
    pub bright: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub faint: Color32,
    pub accent: Color32,
    /// Text on the accent.
    pub on_accent: Color32,
    /// Between parts of a page, and around what's over it.
    pub thin: Color32,
    pub strong: Color32,
}

pub const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

/// The color of a theme's lines, and how strong the two kinds are, of 255.
type Lines = (u32, u8, u8);

/// Lines on dark, and on white.
const ON_DARK: Lines = (0xff_ff_ff, 26, 51);
const ON_WHITE: Lines = (0, 26, 56);

const fn theme(
    id: &'static str,
    name: &'static str,
    colors: [u32; 9],
    (line, thin, strong): Lines,
) -> Theme {
    let [
        background,
        panel,
        surface,
        raised,
        bright,
        text,
        muted,
        faint,
        accent,
    ] = colors;
    let line = rgb(line);
    let accent = rgb(accent);
    let is_light = background > 0x80_00_00;
    Theme {
        id,
        name,
        is_light,
        background: rgb(background),
        panel: rgb(panel),
        surface: rgb(surface),
        raised: rgb(raised),
        bright: rgb(bright),
        text: rgb(text),
        muted: rgb(muted),
        faint: rgb(faint),
        accent,
        on_accent: if is_light { Color32::WHITE } else { DARK },
        thin: Color32::from_rgba_unmultiplied_const(line.r(), line.g(), line.b(), thin),
        strong: Color32::from_rgba_unmultiplied_const(line.r(), line.g(), line.b(), strong),
    }
}

/// Text on what's light.
const DARK: Color32 = rgb(0x0a_0a_0a);

/// Aniko's, with its names for them.
#[rustfmt::skip]
pub const THEMES: [Theme; 8] = [
    theme("black", "Black", [0x0a0a0a, 0x111111, 0x171717, 0x1f1f1f, 0x292929, 0xededed, 0x9a9a9a, 0x7b7b7b, 0xededed], ON_DARK),
    theme("white", "White", [0xf6f6f4, 0xefefec, 0xe8e8e4, 0xdfdfda, 0xd3d3cd, 0x111111, 0x5c5c5c, 0x70706b, 0x111111], ON_WHITE),
    theme("graphite", "Graphite", [0x18181a, 0x1e1e21, 0x252528, 0x2c2c30, 0x353539, 0xe6e6e8, 0xa0a0a7, 0x828288, 0xe6e6e8], ON_DARK),
    theme("paper", "Paper", [0xf3eee3, 0xebe5d8, 0xe3dccd, 0xd9d1c0, 0xcdc4b1, 0x2a2620, 0x6b6456, 0x72695c, 0x2a2620], (0x2a2620, 31, 66)),
    theme("phosphor", "Phosphor", [0x07100b, 0x0b1610, 0x101d15, 0x15251b, 0x1b2e22, 0xdff5e6, 0x86ab93, 0x63836f, 0x8dfab4], (0x8dfab4, 26, 51)),
    theme("amber", "Amber", [0x110c05, 0x171108, 0x1e160b, 0x261c0f, 0x2f2313, 0xf5e9d3, 0xad9973, 0x8a7b5e, 0xffc86b], (0xffc86b, 26, 51)),
    theme("ice", "Ice", [0x070c12, 0x0b121a, 0x101923, 0x15212d, 0x1b2a38, 0xe1edf7, 0x8a9fb3, 0x6b7d90, 0xa9d8ff], (0xa9d8ff, 26, 51)),
    theme("rose", "Rose", [0x120a0d, 0x180d12, 0x1f1218, 0x27171f, 0x301d27, 0xf7e4ea, 0xb08f9b, 0x8f757e, 0xff9ec0], (0xff9ec0, 26, 51)),
];

/// Themes that have another name now.
const RENAMED: [(&str, &str); 7] = [
    ("aniko", "black"),
    ("midnight", "ice"),
    ("ocean", "ice"),
    ("forest", "phosphor"),
    ("sakura", "rose"),
    ("ember", "amber"),
    ("dusk", "graphite"),
];

/// Accents to choose from, each with its name.
pub const ACCENTS: [(u32, &str); 8] = [
    (0xff6fae, "Pink"),
    (0x8b7cf6, "Violet"),
    (0x5b8cff, "Blue"),
    (0x22c3a6, "Teal"),
    (0xf2557a, "Rose"),
    (0xf59e0b, "Amber"),
    (0x38bdf8, "Sky"),
    (0xa3e635, "Lime"),
];

/// What everyone's settings had as the accent once, without choosing it.
const NEVER_CHOSEN: [&str; 2] = ["#7c6cf2", "#ff7eb6"];

impl Default for Theme {
    fn default() -> Self {
        THEMES[0]
    }
}

impl Theme {
    /// The first one for a name that's unknown.
    pub fn find(id: &str) -> Self {
        let renamed = RENAMED.iter().find(|(old, _)| *old == id);
        let id = renamed.map_or(id, |(_, new)| new);
        THEMES.into_iter().find(|t| t.id == id).unwrap_or_default()
    }

    /// The theme with another accent, like `#ff6fae`.
    pub fn with_accent(self, hex: &str) -> Self {
        let was_chosen = !NEVER_CHOSEN.contains(&hex.to_lowercase().as_str());
        match Color32::from_hex(hex) {
            Ok(accent) if was_chosen => Self {
                accent,
                on_accent: Self::on(accent),
                ..self
            },
            _ => self,
        }
    }

    /// What's readable on a color.
    pub fn on(color: Color32) -> Color32 {
        if luminance(color) > 0.36 {
            DARK
        } else {
            Color32::WHITE
        }
    }

    /// The ink at some strength: lines, and the ground under the pointer.
    pub fn ink(self, strength: f32) -> Color32 {
        self.text.gamma_multiply(strength)
    }

    /// The words for what went well.
    pub fn good(self) -> Color32 {
        self.word(0x04_78_57, 0x5e_e9_b5)
    }

    /// For what needs a look.
    pub fn warning(self) -> Color32 {
        self.word(0xb4_53_09, 0xff_d2_30)
    }

    /// The same for what leads to where it's looked at.
    pub fn warning_link(self) -> Color32 {
        self.word(0x92_40_0e, 0xfd_e6_8a)
    }

    /// For what went wrong, or can't be undone.
    pub fn bad(self) -> Color32 {
        self.word(0xbe_12_3c, 0xff_a1_ad)
    }

    pub fn info(self) -> Color32 {
        self.word(0x03_69_a1, 0x74_d4_ff)
    }

    /// A color for words: one on a light page, another on a dark one.
    pub fn word(self, on_light: u32, on_dark: u32) -> Color32 {
        rgb(if self.is_light { on_light } else { on_dark })
    }

    /// The accent in words: a little lighter, or darker on a light page.
    pub fn accent_word(self) -> Color32 {
        let end = if self.is_light {
            Color32::BLACK
        } else {
            Color32::WHITE
        };
        self.accent.lerp_to_gamma(end, 0.3)
    }

    /// The accent over pictures and video, where a dark one can't be seen.
    pub fn accent_on_art(self) -> Color32 {
        if luminance(self.accent) < 0.12 {
            THEMES[0].accent
        } else {
            self.accent
        }
    }

    /// What it's like where everything stays dark: the player, a reader.
    pub fn on_dark(self) -> Self {
        if !self.is_light {
            return self;
        }
        Self {
            accent: self.accent_on_art(),
            on_accent: DARK,
            ..THEMES[0]
        }
    }
}

/// How bright a color looks, 0 to 1.
fn luminance(color: Color32) -> f32 {
    let [r, g, b, _] = ecolor::Rgba::from(color).to_array();
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_themes() {
        assert_eq!(Theme::find("ember").id, "amber");
        assert_eq!(Theme::find("rust").id, "black");
        let black = Theme::find("black");
        assert_eq!(black.with_accent("#7c6cf2"), black);
        assert_eq!(black.with_accent("nothing"), black);
        assert_eq!(black.with_accent("#5b8cff").on_accent, Color32::WHITE);
        for theme in THEMES {
            assert_eq!(theme.on_accent, Theme::on(theme.accent), "{}", theme.id);
        }
    }
}
