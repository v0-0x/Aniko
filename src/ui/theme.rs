//! Fonts and the shapes of egui's own widgets.

use std::sync::Arc;

use egui::epaint::text::VariationCoords;
use egui::{
    Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, FontTweak, Id, Margin,
    Shadow, Stroke, TextStyle, Visuals,
    style::{HandleShape, WidgetVisuals},
    vec2,
};

use crate::theme::INTER;
pub use crate::theme::{ACCENTS, BAD, THEMES, Theme, rgb};

/// How round the corners of buttons and pictures are.
pub const RADIUS: u8 = 6;

impl Theme {
    pub fn line(self) -> Stroke {
        Stroke::new(1.0, self.ink(0.1))
    }

    /// The theme in use.
    pub fn of(ui: &egui::Context) -> Self {
        Self::applied(ui).unwrap_or_default()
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
