//! The bar's Themes menu: the colors, the holiday themes and what's in their
//! air. It stays open, to try one after another.

use egui::{
    Align, Align2, Color32, CursorIcon, FontId, Layout, Painter, Popup, PopupCloseBehavior, Rect,
    Response, RichText, Role, ScrollArea, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo, pos2,
    vec2,
};
use lucide_icons::Icon;

use super::cx::{Cx, Route, Section};
use super::holiday;
use super::theme::{self, RADIUS, THEMES, Theme};
use super::widgets::{fit_text, icon_button, menu_item, menu_label, paint_icon, switch};
use crate::settings::{Holiday, UiSettings};

const WIDTH: f32 = 336.0;
const GAP: f32 = 4.0;

pub fn show(ui: &mut Ui, cx: &mut Cx<'_>) {
    let holiday = cx.settings.ui.holiday.now();
    let button = if holiday == Holiday::Off {
        icon_button(ui, Icon::Palette, "Themes")
    } else {
        holiday_button(ui, holiday)
    };
    Popup::menu(&button)
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_width(WIDTH);
            let height = ui.ctx().content_rect().height() - 90.0;
            let menu = ScrollArea::vertical().min_scrolled_height(height.min(660.0));
            menu.show(ui, |ui| {
                let mut settings = cx.settings.clone();
                menu_of(ui, cx, &mut settings.ui, holiday);
                if settings != *cx.settings {
                    cx.backend.save_settings(settings);
                }
            });
        });
}

fn holiday_button(ui: &mut Ui, holiday: Holiday) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(35.0), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Themes"));
    if response.hovered() || response.has_focus() {
        let ground = Theme::of(ui.ctx()).ink(0.1);
        ui.painter().rect_filled(rect, RADIUS, ground);
    }
    holiday::icon::paint(ui.painter(), rect.center(), 18.0, 0.0, holiday);
    response
        .on_hover_text("Themes")
        .on_hover_cursor(CursorIcon::PointingHand)
}

fn menu_of(ui: &mut Ui, cx: &mut Cx<'_>, settings: &mut UiSettings, holiday: Holiday) {
    ui.spacing_mut().item_spacing = Vec2::splat(GAP);
    let theme = Theme::of(ui.ctx());
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(44.0, 32.0), Sense::hover());
        small_window(ui.painter(), rect, theme);
        ui.add_space(8.0);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.label(RichText::new("Themes").font(theme::bold(15.0)));
            let mut name = theme.name.to_owned();
            if holiday != Holiday::Off {
                name = format!("{name} with {}", holiday.name());
            }
            ui.label(RichText::new(name).size(12.0).color(theme.faint));
        });
    });

    ui.add_space(4.0);
    menu_label(ui, "Colors");
    tiles(ui, 4, 60.0, &THEMES, |ui, rect, option| {
        let is_on = settings.theme == option.id;
        if color_tile(ui, rect, *option, is_on) && !is_on {
            settings.theme = option.id.to_owned();
            // It comes with its own.
            settings.accent.clear();
        }
    });

    ui.add_space(4.0);
    menu_label(ui, "Holiday theme");
    let today = Holiday::Auto.now();
    let now = if today == Holiday::Off {
        "None right now".to_owned()
    } else {
        format!("{} now", today.name())
    };
    let modes = [
        (Holiday::Auto, now.as_str()),
        (Holiday::Off, "Plain colors all year"),
    ];
    tiles(ui, 2, 44.0, &modes, |ui, rect, (mode, note)| {
        let response = tile(ui, rect, settings.holiday == *mode, mode.name());
        let icon = if *mode == Holiday::Auto {
            Icon::Calendar
        } else {
            Icon::CircleDashed
        };
        let at = rect.left_center() + vec2(18.0, 0.0);
        paint_icon(ui.painter(), at, icon, 16.0, theme.muted);
        let words = rect.with_min_x(rect.left() + 34.0).shrink(6.0);
        let (font, small) = (theme::medium(12.5), theme::sans(11.0));
        words_in(ui, words, Align2::LEFT_TOP, mode.name(), font, theme.text);
        words_in(ui, words, Align2::LEFT_BOTTOM, note, small, theme.faint);
        if response.clicked() {
            settings.holiday = *mode;
        }
    });
    tiles(ui, 3, 48.0, &Holiday::THEMES, |ui, rect, option| {
        let response = tile(ui, rect, settings.holiday == *option, option.name());
        let at = rect.center_top() + vec2(0.0, 16.0);
        holiday::icon::paint(ui.painter(), at, 18.0, 0.0, *option);
        let words = rect.shrink(6.0);
        let font = theme::sans(11.5);
        let align = Align2::CENTER_BOTTOM;
        words_in(ui, words, align, option.name(), font, theme.text);
        if response.clicked() {
            settings.holiday = *option;
        }
    });

    ui.separator();
    let has_holiday = holiday != Holiday::Off;
    ui.add_enabled_ui(has_holiday, |ui| {
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            let name = if has_holiday {
                format!("Animation: {}", holiday.effect_name())
            } else {
                "Holiday animations".to_owned()
            };
            ui.label(RichText::new(name).size(13.5));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(4.0);
                let mut moves = settings.holiday_effects && has_holiday;
                if switch(ui, &mut moves).changed() {
                    settings.holiday_effects = moves;
                }
            });
        });
    });
    if menu_item(ui, Icon::Settings2, "More in Settings") {
        cx.open(Route::SettingsAt(Section::Appearance));
    }
}

/// A line of words at one side of `rect`.
fn words_in(ui: &Ui, rect: Rect, align: Align2, text: &str, font: FontId, color: Color32) {
    let line = fit_text(ui.painter(), text, font, color, rect.width(), 1);
    let at = align.align_size_within_rect(line.size(), rect).min;
    ui.painter().galley(at, line, color);
}

/// Things in rows of `columns`, each `height` high.
fn tiles<T>(
    ui: &mut Ui,
    columns: usize,
    height: f32,
    things: &[T],
    mut add: impl FnMut(&mut Ui, Rect, &T),
) {
    let gaps = GAP * (columns - 1) as f32;
    let size = vec2((ui.available_width() - gaps) / columns as f32, height);
    for row in things.chunks(columns) {
        ui.horizontal(|ui| {
            for thing in row {
                let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                add(ui, rect, thing);
            }
        });
    }
}

/// A box to choose something with, lit while it's the one that's chosen.
fn tile(ui: &mut Ui, rect: Rect, is_on: bool, name: &str) -> Response {
    let theme = Theme::of(ui.ctx());
    let response = ui.interact(rect, ui.scope_id().with(name), Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, is_on, name));
    let ground = match (is_on, response.hovered() || response.has_focus()) {
        (true, _) => theme.accent.gamma_multiply(0.14),
        (false, true) => theme.ink(0.08),
        (false, false) => theme.ink(0.03),
    };
    ui.painter().rect_filled(rect, RADIUS, ground);
    if is_on {
        let line = Stroke::new(1.0, theme.accent.gamma_multiply(0.5));
        ui.painter()
            .rect_stroke(rect, RADIUS, line, StrokeKind::Inside);
    }
    response.on_hover_cursor(CursorIcon::PointingHand)
}

fn color_tile(ui: &mut Ui, rect: Rect, option: Theme, is_on: bool) -> bool {
    let theme = Theme::of(ui.ctx());
    let response = ui.interact(rect, ui.scope_id().with(option.id), Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, is_on, option.name));
    if response.hovered() || response.has_focus() {
        ui.painter().rect_filled(rect, RADIUS, theme.ink(0.06));
    }
    let window = Rect::from_min_size(rect.min + Vec2::splat(5.0), vec2(rect.width() - 10.0, 34.0));
    small_window(ui.painter(), window, option);
    let (line, around) = if is_on {
        (Stroke::new(1.5, theme.text), window.expand(2.5))
    } else {
        (Stroke::new(1.0, theme.ink(0.2)), window)
    };
    let painter = ui.painter();
    painter.rect_stroke(around, RADIUS, line, StrokeKind::Outside);
    if is_on {
        let at = window.right_top() + vec2(-1.0, 1.0);
        painter.circle_filled(at, 7.5, theme.text);
        paint_icon(painter, at, Icon::Check, 10.0, theme.background);
    }
    let color = if is_on { theme.text } else { theme.muted };
    let words = rect.with_min_y(window.bottom()).shrink2(vec2(2.0, 1.0));
    let font = theme::sans(11.5);
    words_in(ui, words, Align2::CENTER_BOTTOM, option.name, font, color);
    response.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

/// A theme in small: its ground, a title and lines in its inks, the accent.
fn small_window(painter: &Painter, rect: Rect, theme: Theme) {
    let painter = painter.with_clip_rect(rect.intersect(painter.clip_rect()));
    painter.rect_filled(rect, RADIUS, theme.background);
    let bar = |x: f32, y: f32, width: f32, height: f32, color| {
        let at = pos2(
            rect.left() + rect.width() * x,
            rect.top() + rect.height() * y,
        );
        let size = rect.size() * vec2(width, height);
        painter.rect_filled(Rect::from_min_size(at, size), 0.0, color);
    };
    bar(0.12, 0.22, 0.34, 0.14, theme.text);
    bar(0.12, 0.50, 0.52, 0.07, theme.faint);
    bar(0.12, 0.66, 0.40, 0.07, theme.faint);
    bar(0.74, 0.58, 0.14, 0.22, theme.accent);
}
