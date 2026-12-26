//! The colors Sabiko can have, and the font it's written in: for the window
//! and for the page.

use ecolor::Color32;

pub const INTER: &[u8] = include_bytes!("../assets/fonts/Inter.ttf");

/// One ink on one ground: everything else is that ink at some strength.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Theme {
    /// What the settings call it.
    pub id: &'static str,
    pub name: &'static str,
    pub is_light: bool,
    pub background: Color32,
    /// Behind pictures that aren't there yet, and menus.
    pub surface: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub faint: Color32,
    pub accent: Color32,
    /// Text on the accent.
    pub on_accent: Color32,
}

pub const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

const fn theme(id: &'static str, name: &'static str, is_light: bool, colors: [u32; 7]) -> Theme {
    let [background, surface, text, muted, faint, accent, on_accent] = colors;
    Theme {
        id,
        name,
        is_light,
        background: rgb(background),
        surface: rgb(surface),
        text: rgb(text),
        muted: rgb(muted),
        faint: rgb(faint),
        accent: rgb(accent),
        on_accent: rgb(on_accent),
    }
}

#[rustfmt::skip]
pub const THEMES: [Theme; 9] = [
    theme("rust", "Rust", false, [0x100c0a, 0x1d1613, 0xf3eae4, 0xa8988e, 0x85766d, 0xe8622c, 0x140a05]),
    theme("black", "Black", false, [0x0a0a0a, 0x171717, 0xededed, 0x9a9a9a, 0x7b7b7b, 0xededed, 0x0a0a0a]),
    theme("white", "White", true, [0xf6f6f4, 0xe8e8e4, 0x111111, 0x5c5c5c, 0x70706b, 0x111111, 0xf6f6f4]),
    theme("graphite", "Graphite", false, [0x18181a, 0x252528, 0xe6e6e8, 0xa0a0a7, 0x828288, 0xe6e6e8, 0x18181a]),
    theme("paper", "Paper", true, [0xf3eee3, 0xe3dccd, 0x2a2620, 0x6b6456, 0x72695c, 0xb8481a, 0xfff8ef]),
    theme("phosphor", "Phosphor", false, [0x07100b, 0x101d15, 0xdff5e6, 0x86ab93, 0x63836f, 0x8dfab4, 0x07100b]),
    theme("amber", "Amber", false, [0x110c05, 0x1e160b, 0xf5e9d3, 0xad9973, 0x8a7b5e, 0xffc86b, 0x110c05]),
    theme("ice", "Ice", false, [0x070c12, 0x101923, 0xe1edf7, 0x8a9fb3, 0x6b7d90, 0xa9d8ff, 0x070c12]),
    theme("rose", "Rose", false, [0x120a0d, 0x1f1218, 0xf7e4ea, 0xb08f9b, 0x8f757e, 0xff9ec0, 0x120a0d]),
];

/// Accents to choose from, each with its name.
pub const ACCENTS: [(u32, &str); 9] = [
    (0xe8622c, "Rust"),
    (0xff6fae, "Pink"),
    (0x8b7cf6, "Violet"),
    (0x5b8cff, "Blue"),
    (0x22c3a6, "Teal"),
    (0xf2557a, "Rose"),
    (0xf59e0b, "Amber"),
    (0x38bdf8, "Sky"),
    (0xa3e635, "Lime"),
];

pub const BAD: Color32 = rgb(0xef_6a_62);

impl Default for Theme {
    fn default() -> Self {
        THEMES[0]
    }
}

impl Theme {
    pub fn find(id: &str) -> Self {
        THEMES.into_iter().find(|t| t.id == id).unwrap_or_default()
    }

    /// The theme with another accent, like `#e8622c`.
    pub fn with_accent(self, hex: &str) -> Self {
        let Ok(accent) = Color32::from_hex(hex) else {
            return self;
        };
        Self {
            accent,
            on_accent: Self::on(accent),
            ..self
        }
    }

    /// What's readable on a colour.
    pub fn on(color: Color32) -> Color32 {
        if color.intensity() > 0.45 {
            rgb(0x0a_0a_0a)
        } else {
            Color32::WHITE
        }
    }

    /// The ink at some strength: lines, and the ground under the pointer.
    pub fn ink(self, strength: f32) -> Color32 {
        self.text.gamma_multiply(strength)
    }

    /// What went well.
    pub fn good(self) -> Color32 {
        if self.is_light {
            rgb(0x1f_80_48)
        } else {
            rgb(0x5f_c9_85)
        }
    }

    /// The accent over pictures and video, where a light theme's is too dark.
    pub fn accent_on_art(self) -> Color32 {
        if self.is_light {
            Color32::WHITE
        } else {
            self.accent
        }
    }
}
