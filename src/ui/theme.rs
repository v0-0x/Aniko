//! Fonts and the shapes of egui's own widgets.

use std::sync::Arc;

use egui::epaint::FontColorTransferFunction;
use egui::epaint::text::VariationCoords;
use egui::{
    Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, FontTweak, Id, Margin,
    Shadow, Stroke, TextStyle, Visuals,
    style::{HandleShape, ScrollStyle, WidgetVisuals},
    vec2,
};

use crate::theme::INTER;
pub use crate::theme::{ACCENTS, THEMES, Theme, rgb};

/// How round the corners of buttons and pictures are.
pub const RADIUS: u8 = 6;

impl Theme {
    pub fn line(self) -> Stroke {
        Stroke::new(1.0, self.thin)
    }

    /// What's on artwork that fades into the page, at some strength.
    pub fn over_art(self, strength: f32) -> Color32 {
        self.word(0, 0xff_ff_ff).gamma_multiply(strength)
    }

    /// What's behind that, darker or lighter than the page.
    pub fn under_art(self, strength: f32) -> Color32 {
        self.word(0xff_ff_ff, 0).gamma_multiply(strength)
    }

    /// The ground of buttons on artwork: the page's, see-through.
    pub fn glass(self) -> Color32 {
        self.background.gamma_multiply(0.62)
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
        if self.is_light {
            // For what stays dark.
            self.on_dark().set_style(ui, moves);
        }
        self.set_style(ui, moves);
        self.choose(ui);
    }

    /// Draws what's dark in a light theme too: its menus as well.
    pub fn stay_dark<R>(ui: &mut egui::Ui, draw: impl FnOnce(&mut egui::Ui) -> R) -> R {
        let theme = Self::of(ui.ctx());
        if !theme.is_light {
            return draw(ui);
        }
        theme.on_dark().choose(ui.ctx());
        let drawn = ui.scope(|ui| {
            ui.set_style(ui.global_style());
            draw(ui)
        });
        theme.choose(ui.ctx());
        drawn.inner
    }

    fn choose(self, ui: &egui::Context) {
        ui.data_mut(|d| d.insert_temp(Id::NULL, self));
        ui.set_theme(self.side());
    }

    fn side(self) -> egui::Theme {
        if self.is_light {
            egui::Theme::Light
        } else {
            egui::Theme::Dark
        }
    }

    fn set_style(self, ui: &egui::Context, moves: bool) {
        ui.style_mut_of(self.side(), |style| {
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
        spacing.menu_margin = Margin::same(4);
        spacing.window_margin = Margin::same(24);
        // A thin handle on nothing, a little stronger under the pointer.
        spacing.scroll = ScrollStyle {
            floating: true,
            foreground_color: true,
            bar_width: 4.0,
            floating_width: 4.0,
            bar_outer_margin: 3.0,
            dormant_background_opacity: 0.0,
            active_background_opacity: 0.0,
            interact_background_opacity: 0.0,
            dormant_handle_opacity: 0.12,
            active_handle_opacity: 0.16,
            interact_handle_opacity: 0.26,
            ..ScrollStyle::floating()
        };
        spacing.slider_width = 180.0;

        let mut visuals = if self.is_light {
            Visuals::light()
        } else {
            Visuals::dark()
        };
        if !self.is_light {
            // As strong as a browser draws them.
            visuals.text_options.color_transfer_function = FontColorTransferFunction::Gamma(0.8);
        }
        visuals.panel_fill = self.background;
        visuals.window_fill = self.panel;
        visuals.window_stroke = Stroke::new(1.0, self.strong);
        visuals.window_corner_radius = CornerRadius::same(10);
        visuals.menu_corner_radius = CornerRadius::same(10);
        visuals.popup_shadow = Shadow {
            offset: [0, 18],
            blur: 50,
            spread: 0,
            color: Color32::from_black_alpha(if self.is_light { 50 } else { 120 }),
        };
        visuals.window_shadow = visuals.popup_shadow;
        visuals.extreme_bg_color = self.ink(0.12);
        visuals.text_edit_bg_color = Some(Color32::TRANSPARENT);
        visuals.hyperlink_color = self.accent;
        visuals.weak_text_color = Some(self.faint);
        visuals.text_cursor.stroke = Stroke::new(1.0, self.text);
        visuals.selection.bg_fill = self.accent.gamma_multiply(0.45);
        visuals.selection.stroke = Stroke::new(1.0, self.text);
        visuals.slider_trailing_fill = true;
        visuals.handle_shape = HandleShape::Circle;
        // A word has no box until it's pointed at.
        let states: [(&mut WidgetVisuals, f32, f32); 5] = [
            (&mut visuals.widgets.noninteractive, 0.0, 0.0),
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
        visuals.widgets.noninteractive.bg_stroke = self.line();
        style.visuals = visuals;
    }
}

// --- fonts ------------------------------------------------------------------

const MEDIUM: &str = "medium";
const SEMIBOLD: &str = "semibold";
const BOLD: &str = "bold";
const ICONS: &str = "icons";
const FINE_ICONS: &str = "fine icons";

fn named(family: &str, size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(family.into()))
}

pub fn sans(size: f32) -> FontId {
    FontId::proportional(size)
}

pub fn medium(size: f32) -> FontId {
    named(MEDIUM, size)
}

/// For what stands out without being a title.
pub fn semibold(size: f32) -> FontId {
    named(SEMIBOLD, size)
}

/// For titles.
pub fn bold(size: f32) -> FontId {
    named(BOLD, size)
}

pub fn mono(size: f32) -> FontId {
    FontId::monospace(size)
}

pub fn icons(size: f32) -> FontId {
    named(ICONS, size)
}

/// The same icons drawn with thinner lines, for the bar and menus.
pub fn fine_icons(size: f32) -> FontId {
    named(FINE_ICONS, size)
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
            weighing(500.0),
            FontFamily::Name(MEDIUM.into()),
        ),
        (
            "Inter Semibold",
            INTER,
            weighing(600.0),
            FontFamily::Name(SEMIBOLD.into()),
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
        (
            "Lucide Fine",
            include_bytes!("../../assets/fonts/LucideFine.ttf"),
            FontTweak::default(),
            FontFamily::Name(FINE_ICONS.into()),
        ),
    ];
    // Titles in Japanese and other scripts come from the system's fonts.
    let mut definitions = FontDefinitions::empty();
    for (name, bytes, tweak, family) in fonts {
        let data = if name == "Inter Bold" {
            FontData::from_owned(closer(bytes))
        } else {
            FontData::from_static(bytes)
        };
        let data = data.tweak(tweak);
        definitions.font_data.insert(name.into(), Arc::new(data));
        definitions.families.insert(family, vec![name.into()]);
    }
    // Only the icons used in Sabiko are in the fine one: another is as usual.
    let fine = FontFamily::Name(FINE_ICONS.into());
    definitions
        .families
        .entry(fine)
        .or_default()
        .push("Lucide".into());
    ui.set_fonts(definitions);
}

/// How much closer the letters of titles are than those of other text, as a
/// share of their size.
const CLOSER: f32 = 0.022;

/// A font whose letters are that much closer to each other: each one's width
/// is in its table `hmtx`, in 65536ths of what `head` says.
fn closer(font: &[u8]) -> Vec<u8> {
    let mut font = font.to_vec();
    let word = |font: &[u8], at: usize| u16::from_be_bytes([font[at], font[at + 1]]);
    let table = |font: &[u8], name: &[u8]| {
        let entries = font[12..].as_chunks::<16>().0.iter();
        let count = usize::from(word(font, 4));
        let entry = entries.take(count).find(|entry| entry.starts_with(name))?;
        let offset: [u8; 4] = entry[8..12].try_into().ok()?;
        usize::try_from(u32::from_be_bytes(offset)).ok()
    };
    let tables = (|| {
        Some((
            table(&font, b"head")?,
            table(&font, b"hhea")?,
            table(&font, b"hmtx")?,
        ))
    })();
    let Some((head, hhea, hmtx)) = tables else {
        return font;
    };
    let by = (f32::from(word(&font, head + 18)) * CLOSER) as u16;
    let count = usize::from(word(&font, hhea + 34));
    for letter in 0..count {
        let at = hmtx + 4 * letter;
        let width = word(&font, at);
        if width > by {
            font[at..at + 2].copy_from_slice(&(width - by).to_be_bytes());
        }
    }
    font
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_are_closer() {
        let width = |bold: bool| {
            let bytes = if bold { closer(INTER) } else { INTER.to_vec() };
            let mut definitions = FontDefinitions::empty();
            let data = Arc::new(FontData::from_owned(bytes));
            definitions.font_data.insert("Inter".into(), data);
            let family = definitions.families.entry(FontFamily::Proportional);
            family.or_default().push("Inter".into());
            let mut fonts = egui::epaint::text::Fonts::new(Default::default(), definitions);
            let mut fonts = fonts.with_pixels_per_point(1.0);
            let text = "a".repeat(10);
            let galley = fonts.layout_no_wrap(text, sans(100.0), Color32::WHITE);
            galley.size().x
        };
        let less = width(false) - width(true);
        assert!((21.0..24.0).contains(&less), "{less}");
    }
}
