//! Colours, fonts and the shapes of egui's own widgets.

use std::sync::Arc;

use egui::epaint::text::VariationCoords;
use egui::{
    Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, FontTweak, Id, Margin,
    Shadow, Stroke, TextStyle, Visuals,
    style::{HandleShape, WidgetVisuals},
    vec2,
};

pub const INTER: &[u8] = include_bytes!("../../assets/fonts/Inter.ttf");

/// How round the corners of buttons and pictures are.
pub const RADIUS: u8 = 6;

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

const RUST: Theme = THEMES[0];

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

impl Theme {
    pub fn find(id: &str) -> Self {
        THEMES.into_iter().find(|t| t.id == id).unwrap_or(RUST)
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

    pub fn line(self) -> Stroke {
        Stroke::new(1.0, self.ink(0.1))
    }

    /// The theme in use.
    pub fn of(ui: &egui::Context) -> Self {
        Self::applied(ui).unwrap_or(RUST)
    }

    pub fn applied(ui: &egui::Context) -> Option<Self> {
        ui.data(|d| d.get_temp(Id::NULL))
    }

    /// Has everything drawn with this theme from now on.
    pub fn apply(self, ui: &egui::Context, moves: bool) {
        ui.data_mut(|d| d.insert_temp(Id::NULL, self));
        let theme = if self.is_light {
            egui::Theme::Light
        } else {
            egui::Theme::Dark
        };
        ui.set_theme(theme);
        ui.style_mut_of(theme, |style| {
            self.style(style);
            if !moves {
                style.animation_time = 0.0;
            }
        });
    }

    fn style(self, style: &mut egui::Style) {
        style.text_styles = [
            (TextStyle::Small, sans(12.0)),
            (TextStyle::Body, sans(14.0)),
            (TextStyle::Button, medium(13.0)),
            (TextStyle::Heading, bold(20.0)),
            (TextStyle::Monospace, mono(12.5)),
        ]
        .into();
        style.animation_time = 0.16;
        style.interaction.selectable_labels = false;
        style.interaction.tooltip_delay = 0.35;

        let spacing = &mut style.spacing;
        spacing.item_spacing = vec2(8.0, 8.0);
        spacing.button_padding = vec2(10.0, 6.0);
        spacing.interact_size.y = 32.0;
        spacing.menu_margin = Margin::same(6);
        spacing.window_margin = Margin::same(24);
        spacing.scroll.floating = true;
        spacing.scroll.bar_width = 8.0;
        spacing.slider_width = 180.0;

        let mut visuals = if self.is_light {
            Visuals::light()
        } else {
            Visuals::dark()
        };
        visuals.panel_fill = self.background;
        visuals.window_fill = self.surface;
        visuals.window_stroke = Stroke::new(1.0, self.ink(0.2));
        visuals.window_corner_radius = CornerRadius::same(10);
        visuals.menu_corner_radius = CornerRadius::same(10);
        visuals.popup_shadow = Shadow {
            offset: [0, 14],
            blur: 36,
            spread: 0,
            color: Color32::from_black_alpha(110),
        };
        visuals.window_shadow = visuals.popup_shadow;
        visuals.extreme_bg_color = self.ink(0.12);
        visuals.text_edit_bg_color = Some(Color32::TRANSPARENT);
        visuals.hyperlink_color = self.accent;
        visuals.weak_text_color = Some(self.muted);
        visuals.selection.bg_fill = self.accent.gamma_multiply(0.45);
        visuals.selection.stroke = Stroke::new(1.0, self.text);
        visuals.slider_trailing_fill = true;
        visuals.handle_shape = HandleShape::Circle;
        // A word has no box until it's pointed at.
        let states: [(&mut WidgetVisuals, f32, f32); 5] = [
            (&mut visuals.widgets.noninteractive, 0.0, 0.1),
            (&mut visuals.widgets.inactive, 0.0, 0.0),
            (&mut visuals.widgets.hovered, 0.08, 0.0),
            (&mut visuals.widgets.active, 0.12, 0.0),
            (&mut visuals.widgets.open, 0.08, 0.0),
        ];
        for (widget, ground, line) in states {
            widget.bg_fill = self.ink(ground.max(0.12));
            widget.weak_bg_fill = self.ink(ground);
            widget.bg_stroke = Stroke::new(1.0, self.ink(line));
            widget.fg_stroke = Stroke::new(1.0, self.text);
            widget.corner_radius = CornerRadius::same(RADIUS);
            widget.expansion = 0.0;
        }
        style.visuals = visuals;
    }
}

// --- fonts ------------------------------------------------------------------

const MEDIUM: &str = "medium";
const BOLD: &str = "bold";
const ICONS: &str = "icons";

fn named(family: &str, size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(family.into()))
}

pub fn sans(size: f32) -> FontId {
    FontId::proportional(size)
}

pub fn medium(size: f32) -> FontId {
    named(MEDIUM, size)
}

pub fn bold(size: f32) -> FontId {
    named(BOLD, size)
}

pub fn mono(size: f32) -> FontId {
    FontId::monospace(size)
}

pub fn icons(size: f32) -> FontId {
    named(ICONS, size)
}

pub fn install_fonts(ui: &egui::Context) {
    const JETBRAINS_MONO: &[u8] = include_bytes!("../../assets/fonts/JetBrainsMono.ttf");
    let weighing = |weight| FontTweak {
        coords: VariationCoords::new([(b"wght", weight)]),
        ..FontTweak::default()
    };
    let fonts = [
        ("Inter", INTER, weighing(400.0), FontFamily::Proportional),
        (
            "Inter Medium",
            INTER,
            weighing(520.0),
            FontFamily::Name(MEDIUM.into()),
        ),
        (
            "Inter Bold",
            INTER,
            weighing(650.0),
            FontFamily::Name(BOLD.into()),
        ),
        (
            "JetBrains Mono",
            JETBRAINS_MONO,
            weighing(500.0),
            FontFamily::Monospace,
        ),
        (
            "Lucide",
            lucide_icons::LUCIDE_FONT_BYTES,
            FontTweak::default(),
            FontFamily::Name(ICONS.into()),
        ),
    ];
    // Titles in Japanese and other scripts come from the system's fonts.
    let mut definitions = FontDefinitions::empty();
    for (name, bytes, tweak, family) in fonts {
        let data = FontData::from_static(bytes).tweak(tweak);
        definitions.font_data.insert(name.into(), Arc::new(data));
        definitions.families.insert(family, vec![name.into()]);
    }
    ui.set_fonts(definitions);
}
