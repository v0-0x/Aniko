//! What Sabiko looks like, and what it shows.

use egui::{Color32, Sense, vec2};
use lucide_icons::Icon;

use super::{looking, setting, toggle};
use crate::settings::{CardSize, Holiday, HomeRow, Settings, TitleLanguage, UiSettings};
use crate::ui::theme::{self, THEMES, Theme};
use crate::ui::widgets::{
    Look, button, choices, dropdown, icon_button, list_row, muted, rows, switch,
};

/// Colours to choose from, each with its name.
const ACCENTS: [(u32, &str); 9] = [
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

pub fn show(ui: &mut egui::Ui, settings: &mut Settings) {
    if looking::shows(ui, "theme colors dark light black white") {
        ui.label(egui::RichText::new("Theme").font(theme::medium(14.0)));
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(14.0, 14.0);
            for option in THEMES {
                if theme_card(ui, option, settings.ui.theme == option.id) {
                    settings.ui.theme = option.id.to_owned();
                    // With the color it's made for.
                    settings.ui.accent.clear();
                }
            }
        });
        ui.add_space(20.0);
    }
    if looking::shows(ui, "accent color") {
        accent(ui, &mut settings.ui);
    }
    setting(
        ui,
        "Size",
        if cfg!(target_os = "macos") {
            "How large everything is. Also with ⌘ and + or −."
        } else {
            "How large everything is. Also with Ctrl and + or −."
        },
        |ui| {
            let sizes = [
                (1.5, "150%"),
                (1.25, "125%"),
                (1.1, "110%"),
                (1.0, "100%"),
                (0.9, "90%"),
            ];
            choices(ui, &mut settings.ui.scale, &sizes);
        },
    );
    setting(ui, "Covers", "", |ui| {
        let sizes = [
            (CardSize::Large, "Large"),
            (CardSize::Medium, "Medium"),
            (CardSize::Small, "Small"),
        ];
        choices(ui, &mut settings.ui.card_size, &sizes);
    });
    holidays(ui, &mut settings.ui);
    toggle(ui, "Less motion", "", &mut settings.ui.reduced_motion);
    looking::part(ui, "What's shown");
    setting(ui, "Titles", "", |ui| {
        let languages = [
            (TitleLanguage::Romaji, "Romaji"),
            (TitleLanguage::English, "English"),
        ];
        choices(ui, &mut settings.ui.title_language, &languages);
    });
    let help = "Pictures and names of episodes show once you've watched them.";
    toggle(ui, "Hide spoilers", help, &mut settings.ui.blur_unwatched);
    toggle(ui, "Hide adult anime", "", &mut settings.ui.hide_adult);
    looking::part(ui, "Home");
    if looking::shows(ui, "home rows order") {
        rows(ui, |ui| home_rows(ui, &mut settings.ui));
    }
}

fn holidays(ui: &mut egui::Ui, settings: &mut UiSettings) {
    let now = settings.holiday.now();
    let help = match settings.holiday {
        Holiday::Auto => {
            let each =
                Holiday::THEMES.map(|holiday| format!("{} {}", holiday.name(), holiday.when()));
            let on_now = match now {
                Holiday::Off => String::new(),
                now => format!(" {} is on now.", now.name()),
            };
            format!("Each in its time: {}.{on_now}", each.join(", "))
        }
        Holiday::Off => "No holiday colors, decorations or animations.".to_owned(),
        _ => format!("{}, whatever the date.", now.name()),
    };
    let always = Holiday::THEMES.map(|holiday| (holiday, format!("Always {}", holiday.name())));
    let mut options = vec![
        (Holiday::Auto, "By the date".to_owned()),
        (Holiday::Off, "Off".to_owned()),
    ];
    options.extend(always);
    setting(ui, "Holiday themes", &help, |ui| {
        dropdown(ui, "holiday", &mut settings.holiday, &options);
    });
    if settings.holiday != Holiday::Off {
        let help = format!(
            "{} over the pages. The window is drawn all the time then, which takes power. Off with less motion.",
            now.effect_name()
        );
        toggle(
            ui,
            "Holiday animations",
            &help,
            &mut settings.holiday_effects,
        );
    }
}

fn accent(ui: &mut egui::Ui, settings: &mut UiSettings) {
    let theme = Theme::of(ui.ctx());
    let chosen = Color32::from_hex(&settings.accent).ok();
    ui.label(egui::RichText::new("Accent color").font(theme::medium(14.0)));
    match settings.holiday.now() {
        Holiday::Off => {}
        now => {
            let name = now.name();
            muted(
                ui,
                format!("While the {name} theme is on, its color is used instead."),
            );
        }
    }
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 12.0;
        let look = if chosen.is_none() {
            Look::Chosen
        } else {
            Look::Word
        };
        if button(ui, look, None, "The theme's").clicked() {
            settings.accent.clear();
        }
        for (hex, name) in ACCENTS {
            let color = theme::rgb(hex);
            let (rect, response) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::click());
            ui.painter().circle_filled(rect.center(), 10.0, color);
            let ring = if chosen == Some(color) {
                1.0
            } else if response.hovered() {
                0.4
            } else {
                0.0
            };
            let line = egui::Stroke::new(1.5, theme.ink(ring));
            ui.painter().circle_stroke(rect.center(), 13.0, line);
            let pointing = response.on_hover_cursor(egui::CursorIcon::PointingHand);
            if pointing.on_hover_text(name).clicked() {
                settings.accent = color.to_hex();
            }
        }
        let mut any = chosen.unwrap_or(Theme::find(&settings.theme).accent);
        let picker = ui.color_edit_button_srgba(&mut any);
        if picker.on_hover_text("Any other").changed() {
            settings.accent = any.to_opaque().to_hex();
        }
    });
    ui.add_space(18.0);
}

/// Which rows Home has, and in which order.
fn home_rows(ui: &mut egui::Ui, settings: &mut UiSettings) {
    let theme = Theme::of(ui.ctx());
    let mut rows = settings.home_rows();
    let mut moved = None;
    for (index, row) in rows.iter().enumerate() {
        let mut is_shown = settings.shows_on_home(*row);
        let (_, rect) = list_row(ui, 46.0, 150.0, |ui| {
            ui.push_id(index, |ui| {
                switch(ui, &mut is_shown);
                ui.add_space(8.0);
                let mut step = |is_enabled, symbol, label, to| {
                    let add = |ui: &mut egui::Ui| icon_button(ui, symbol, label).clicked();
                    if ui.add_enabled_ui(is_enabled, add).inner {
                        moved = Some((index, to));
                    }
                };
                let is_last = index + 1 == HomeRow::ALL.len();
                step(!is_last, Icon::ArrowDown, "Move down", index + 1);
                let above = index.saturating_sub(1);
                step(index > 0, Icon::ArrowUp, "Move up", above);
            });
        });
        let color = if is_shown { theme.text } else { theme.faint };
        let font = theme::medium(14.0);
        let at = rect.left_center();
        let painter = ui.painter();
        painter.text(at, egui::Align2::LEFT_CENTER, row.name(), font, color);
        if is_shown != settings.shows_on_home(*row) {
            settings.show_on_home(*row, is_shown);
        }
    }
    if let Some((from, to)) = moved {
        rows.swap(from, to);
        settings.order_home(&rows);
    }
}

/// A theme in its own colours. Says whether it was chosen.
fn theme_card(ui: &mut egui::Ui, option: Theme, is_chosen: bool) -> bool {
    let theme = Theme::of(ui.ctx());
    let (rect, response) = ui.allocate_exact_size(vec2(124.0, 74.0), egui::Sense::click());
    let line = if is_chosen {
        egui::Stroke::new(2.0, theme.accent)
    } else {
        egui::Stroke::new(1.0, theme.ink(if response.hovered() { 0.45 } else { 0.15 }))
    };
    let painter = ui.painter();
    painter.rect(
        rect,
        10.0,
        option.background,
        line,
        egui::StrokeKind::Inside,
    );
    let at = rect.left_top() + vec2(14.0, 12.0);
    let font = theme::medium(13.5);
    painter.text(at, egui::Align2::LEFT_TOP, option.name, font, option.text);
    let dots = [option.accent, option.muted, option.surface];
    for (index, color) in dots.into_iter().enumerate() {
        let center = rect.left_bottom() + vec2(20.0 + index as f32 * 18.0, -18.0);
        painter.circle_filled(center, 6.0, color);
    }
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}
