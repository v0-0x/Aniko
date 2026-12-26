//! What Aniko looks like, and what it shows.

use egui::color_picker::{Alpha, color_picker_color32};
use egui::{
    Color32, CornerRadius, CursorIcon, PopupCloseBehavior, Rect, Response, Role, Sense, Stroke,
    StrokeKind, Ui, Vec2, WidgetInfo, pos2, vec2,
};

use super::rows::{Row, setting, setting_below, toggle};
use super::{home_rows, looking};
use crate::settings::{CardSize, Holiday, Settings, TitleLanguage, UiSettings};
use crate::ui::theme::{self, ACCENTS, THEMES, Theme};
use crate::ui::widgets::{Hint, dropdown_of, focus_line, menu, switch};

/// Between two themes, and two colors.
const GAP: f32 = 10.0;

/// How large everything can be, as with the keys for it.
const SIZES: [(f32, &str); 9] = [
    (0.7, "70%"),
    (0.8, "80%"),
    (0.9, "90%"),
    (1.0, "100%"),
    (1.1, "110%"),
    (1.25, "125%"),
    (1.5, "150%"),
    (1.75, "175%"),
    (2.0, "200%"),
];

pub fn show(ui: &mut Ui, settings: &mut Settings) {
    let look = &mut settings.ui;
    looking::group(ui, "Theme", "", |ui| {
        let words = "theme dark light black white";
        let colors = Row::new("Colors").words(words);
        colors.below(ui, |ui| themes(ui, look));
        accent(ui, look);
        holidays(ui, look);
        setting(ui, "Card size", "", |ui| {
            let sizes = [
                (CardSize::Small, "Compact"),
                (CardSize::Medium, "Comfortable"),
                (CardSize::Large, "Large"),
            ];
            dropdown_of(ui, "card size", 144.0, &mut look.card_size, &sizes);
        });
        let help = "Turn off animations";
        toggle(ui, "Reduce motion", help, &mut look.reduced_motion);
        let help = if cfg!(target_os = "macos") {
            "Smaller fits more in the window. Also with ⌘ and + or −."
        } else {
            "Smaller fits more in the window. Also with Ctrl and + or −."
        };
        setting(ui, "Size of everything", help, |ui| {
            dropdown_of(ui, "size", 144.0, &mut look.scale, &SIZES);
        });
    });
    home_rows::show(ui, look);
    looking::group(ui, "Content", "", |ui| {
        let help = "Japanese titles are in romaji.";
        setting(ui, "Anime titles", help, |ui| {
            let languages = [
                (TitleLanguage::English, "English"),
                (TitleLanguage::Romaji, "Japanese"),
            ];
            dropdown_of(ui, "titles", 144.0, &mut look.title_language, &languages);
        });
        let help = "Blur thumbnails of unwatched episodes";
        toggle(ui, "Hide spoilers", help, &mut look.blur_unwatched);
        let help = "Include 18+ entries in search and discover";
        let mut shows_adult = !look.hide_adult;
        if toggle(ui, "Show adult content", help, &mut shows_adult) {
            look.hide_adult = !shows_adult;
        }
    });
}

fn holidays(ui: &mut Ui, settings: &mut UiSettings) {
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
        dropdown_of(ui, "holiday", 176.0, &mut settings.holiday, &options);
    });
    let effect = match now {
        Holiday::Off => "Snow, bats, hearts",
        now => now.effect_name(),
    };
    let help = format!("{effect} over the pages. Off with Reduce motion.");
    setting(ui, "Holiday animations", &help, |ui| {
        let can_be = settings.holiday != Holiday::Off;
        ui.add_enabled_ui(can_be, |ui| switch(ui, &mut settings.holiday_effects));
    });
}

// --- themes -------------------------------------------------------------------------

fn themes(ui: &mut Ui, settings: &mut UiSettings) {
    const HEIGHT: f32 = 101.5;
    let columns = if ui.available_width() < 560.0 { 2 } else { 4 };
    let gaps = GAP * (columns - 1) as f32;
    let size = vec2((ui.available_width() - gaps) / columns as f32, HEIGHT);
    let count = THEMES.len().div_ceil(columns) as f32;
    let whole = vec2(ui.available_width(), count * (HEIGHT + GAP) - GAP);
    let (area, _) = ui.allocate_exact_size(whole, Sense::hover());
    let chosen = Theme::find(&settings.theme).id;
    for (index, option) in THEMES.into_iter().enumerate() {
        let at = vec2((index % columns) as f32, (index / columns) as f32);
        let tile = Rect::from_min_size(area.min + at * (size + Vec2::splat(GAP)), size);
        let is_on = chosen == option.id;
        if theme_tile(ui, tile, option, is_on).clicked() && !is_on {
            settings.theme = option.id.to_owned();
            // It comes with its own.
            settings.accent.clear();
        }
    }
}

/// A theme with the window in small in its colors: the bar, a banner with its
/// button, covers.
fn theme_tile(ui: &mut Ui, tile: Rect, option: Theme, is_on: bool) -> Response {
    let theme = Theme::of(ui.ctx());
    let response = ui.interact(tile, ui.scope_id().with(option.id), Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, is_on, option.name));
    let painter = ui.painter();
    painter.rect_filled(tile, 8.0, option.background);
    if is_on {
        let line = Stroke::new(2.0, theme.text);
        painter.rect_stroke(tile.expand(2.0), 10.0, line, StrokeKind::Outside);
    } else {
        let ink = if response.hovered() { 0.45 } else { 0.2 };
        let line = Stroke::new(1.0, theme.ink(ink));
        painter.rect_stroke(tile, 8.0, line, StrokeKind::Inside);
    }
    let window = Rect::from_min_size(
        tile.min + Vec2::splat(11.0),
        vec2(tile.width() - 22.0, 52.0),
    );
    let bar = |left: f32, top: f32, width: f32, height: f32, color| {
        let bar = Rect::from_min_size(window.min + vec2(left, top), vec2(width, height));
        painter.rect_filled(bar, height / 2.0, color);
    };
    let middle = window.width() / 2.0 - 26.0;
    bar(middle + 4.0, 0.0, 12.0, 4.0, option.accent);
    bar(middle + 20.0, 0.0, 12.0, 4.0, option.bright);
    bar(middle + 36.0, 0.0, 12.0, 4.0, option.bright);
    let banner = Rect::from_min_max(
        window.min + vec2(0.0, 8.0),
        pos2(window.right(), window.top() + 32.0),
    );
    painter.rect_filled(banner, 4.0, option.surface);
    bar(4.0, 22.0, 16.0, 6.0, option.accent);
    let width = (window.width() - 16.0) / 5.0;
    for index in 0..5 {
        let left = window.left() + index as f32 * (width + 4.0);
        let cover = Rect::from_min_size(pos2(left, window.bottom() - 16.0), vec2(width, 16.0));
        painter.rect_filled(cover, 4.0, option.raised);
    }
    let name = painter.layout_no_wrap(option.name.to_owned(), theme::medium(13.0), option.text);
    let at = pos2(window.left(), tile.top() + 82.8 - name.size().y / 2.0);
    painter.galley(at, name, option.text);
    focus_line(painter, &response);
    response.on_hover_cursor(CursorIcon::PointingHand)
}

// --- accents ------------------------------------------------------------------------

fn accent(ui: &mut Ui, settings: &mut UiSettings) {
    let help = match settings.holiday.now() {
        Holiday::Off => String::new(),
        now => format!(
            "While the {} theme is on, its color is used instead.",
            now.name()
        ),
    };
    setting_below(ui, "Accent color", &help, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(GAP);
            let chosen = Color32::from_hex(&settings.accent).ok();
            if own_accent(ui, chosen.is_none()).clicked() {
                settings.accent.clear();
            }
            for (hex, name) in ACCENTS {
                let color = theme::rgb(hex);
                if accent_circle(ui, color, name, chosen == Some(color)).clicked() {
                    settings.accent = color.to_hex();
                }
            }
            let now = chosen.unwrap_or(Theme::find(&settings.theme).accent);
            if let Some(other) = other_accent(ui, now) {
                settings.accent = other.to_hex();
            }
        });
    });
}

/// A word for the color a theme is made for.
fn own_accent(ui: &mut Ui, is_on: bool) -> Response {
    const LABEL: &str = "Theme's own";
    let theme = Theme::of(ui.ctx());
    let font = theme::medium(12.0);
    let text = ui
        .painter()
        .layout_no_wrap(LABEL.to_owned(), font, Color32::PLACEHOLDER);
    let size = vec2(text.size().x + 24.0, 36.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, is_on, LABEL));
    let is_up = response.hovered() || response.has_focus();
    let ground = match (is_on, is_up) {
        (true, _) => 0.12,
        (false, true) => 0.08,
        (false, false) => 0.0,
    };
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(theme::RADIUS), theme.ink(ground));
    let color = if is_on || is_up {
        theme.text
    } else {
        theme.muted
    };
    painter.galley(rect.center() - text.size() / 2.0, text, color);
    response.on_hover_cursor(CursorIcon::PointingHand)
}

fn accent_circle(ui: &mut Ui, color: Color32, name: &str, is_on: bool) -> Response {
    let theme = Theme::of(ui.ctx());
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(36.0), Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, is_on, name));
    let ring = match (is_on, response.hovered() || response.has_focus()) {
        (true, _) => 1.0,
        (false, true) => 0.3,
        (false, false) => 0.0,
    };
    let painter = ui.painter();
    painter.circle_filled(rect.center(), 18.0, color);
    painter.circle_stroke(rect.center(), 21.0, Stroke::new(2.0, theme.ink(ring)));
    response
        .on_hover_cursor(CursorIcon::PointingHand)
        .hint(name)
}

/// Any other color, chosen in a menu of its own. Gives it while it's changed.
fn other_accent(ui: &mut Ui, now: Color32) -> Option<Color32> {
    const LABEL: &str = "Another color";
    let theme = Theme::of(ui.ctx());
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(36.0), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, LABEL));
    let painter = ui.painter();
    let line = Stroke::new(1.0, theme.strong);
    painter.circle_stroke(rect.center(), 17.5, line);
    painter.circle_filled(rect.center(), 13.0, now);
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    let mut color = now;
    let picker = menu(&response).close_behavior(PopupCloseBehavior::CloseOnClickOutside);
    let picked = picker.show(|ui| {
        ui.spacing_mut().slider_width = 220.0;
        ui.spacing_mut().item_spacing.y = 8.0;
        color_picker_color32(ui, &mut color, Alpha::Opaque)
    });
    response.hint(LABEL);
    picked.is_some_and(|picked| picked.inner).then_some(color)
}
