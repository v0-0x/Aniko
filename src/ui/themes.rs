//! The bar's Themes menu: the colors, the holiday themes and what's in their
//! air. It stays open, to try one after another.

use egui::{
    Align2, Color32, CursorIcon, FontId, Margin, Painter, PopupCloseBehavior, Rect, Response, Role,
    ScrollArea, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo, pos2, vec2,
};
use lucide_icons::Icon;

use super::cx::{Cx, Route, Section};
use super::holiday;
use super::theme::{self, THEMES, Theme};
use super::widgets::{Hint, bar_button, fit_text, focus_line, menu, paint_fine_icon, paint_icon};
use crate::settings::{Holiday, UiSettings};

const WIDTH: f32 = 334.0;
const EDGE: i8 = 8;
const GAP: f32 = 4.0;
const TILE_RADIUS: f32 = 10.0;

pub fn show(ui: &mut Ui, cx: &mut Cx<'_>) {
    let holiday = cx.settings.ui.holiday.now();
    let button = if holiday == Holiday::Off {
        bar_button(ui, Icon::Palette, "Themes", false)
    } else {
        holiday_button(ui, holiday)
    };
    menu(&button)
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        .gap(8.0)
        .style(|style: &mut egui::Style| style.spacing.menu_margin = Margin::same(EDGE))
        .show(|ui| {
            ui.set_width(WIDTH - 2.0 * f32::from(EDGE));
            let height = ui.ctx().content_rect().height() - 90.0;
            let menu = ScrollArea::vertical().min_scrolled_height(height.min(660.0));
            menu.show(ui, |ui| {
                let mut settings = cx.settings.clone();
                menu_of(ui, cx, &mut settings.ui, holiday);
                if settings != *cx.settings {
                    cx.backend.save_edited_settings(cx.settings, settings);
                }
            });
        });
}

fn holiday_button(ui: &mut Ui, holiday: Holiday) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(36.0), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Themes"));
    focus_line(ui.painter(), &response);
    holiday::icon::paint(ui.painter(), rect.center(), 18.0, 0.0, holiday);
    response
        .hint("Themes")
        .on_hover_cursor(CursorIcon::PointingHand)
}

fn menu_of(ui: &mut Ui, cx: &mut Cx<'_>, settings: &mut UiSettings, holiday: Holiday) {
    ui.spacing_mut().item_spacing = Vec2::splat(GAP);
    let theme = Theme::of(ui.ctx());
    let (head, _) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::hover());
    let window = Rect::from_min_size(head.min + vec2(6.0, 8.0), vec2(44.0, 32.0));
    small_window(ui.painter(), window, theme);
    let words = head
        .with_min_x(window.right() + 12.0)
        .shrink2(vec2(6.0, 5.0));
    let (font, color) = (theme::bold(15.0), theme.text);
    words_in(ui, words, Align2::LEFT_TOP, "Themes", font, color);
    let mut name = theme.name.to_owned();
    if holiday != Holiday::Off {
        name = format!("{name} with {}", holiday.name());
    }
    let (font, color) = (theme::sans(12.0), theme.faint);
    words_in(ui, words, Align2::LEFT_BOTTOM, &name, font, color);

    caption(ui, "Colors");
    tiles(ui, 4, 71.0, &THEMES, |ui, rect, option| {
        let is_on = settings.theme == option.id;
        if color_tile(ui, rect, *option, is_on) && !is_on {
            settings.theme = option.id.to_owned();
            // It comes with its own.
            settings.accent.clear();
        }
    });

    caption(ui, "Holiday theme");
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
        let is_on = settings.holiday == *mode;
        let response = tile(ui, rect, is_on, mode.name());
        let icon = if *mode == Holiday::Auto {
            Icon::Calendar
        } else {
            Icon::CircleDashed
        };
        let at = rect.left_center() + vec2(18.0, 0.0);
        paint_fine_icon(ui.painter(), at, icon, 16.0, theme.muted);
        let words = rect.with_min_x(rect.left() + 36.0).shrink2(vec2(10.0, 7.0));
        let words = words.with_min_x(rect.left() + 36.0);
        let (font, small) = (theme::medium(12.5), theme::sans(11.0));
        let color = if is_on { theme.text } else { theme.muted };
        words_in(ui, words, Align2::LEFT_TOP, mode.name(), font, color);
        words_in(ui, words, Align2::LEFT_BOTTOM, note, small, theme.faint);
        if response.clicked() {
            settings.holiday = *mode;
        }
    });
    tiles(ui, 3, 48.0, &Holiday::THEMES, |ui, rect, option| {
        let is_on = settings.holiday == *option;
        let response = tile(ui, rect, is_on, option.name());
        let at = rect.center_top() + vec2(0.0, 13.5);
        holiday::icon::paint(ui.painter(), at, 18.0, 0.0, *option);
        let words = rect.shrink2(vec2(4.0, 5.0));
        let (font, color) = if is_on {
            (theme::medium(11.5), theme.text)
        } else {
            (theme::sans(11.5), theme.muted)
        };
        let align = Align2::CENTER_BOTTOM;
        words_in(ui, words, align, option.name(), font, color);
        if response.clicked() {
            settings.holiday = *option;
        }
    });

    ui.add_space(4.0);
    let line = ui.max_rect().x_range();
    ui.painter().hline(line, ui.cursor().top(), theme.line());
    ui.add_space(1.0);
    let has_holiday = holiday != Holiday::Off;
    ui.add_enabled_ui(has_holiday, |ui| {
        let moves = settings.holiday_effects && has_holiday;
        if effects_item(ui, holiday, moves).clicked() {
            settings.holiday_effects = !moves;
        }
    });
    let (rect, response) = line_item(ui, Icon::Settings2, "More in Settings", theme.muted);
    let at = rect.right_center() - vec2(17.0, 0.0);
    paint_icon(ui.painter(), at, Icon::ChevronRight, 14.0, theme.faint);
    if response.clicked() {
        cx.open(Route::SettingsAt(Section::Appearance));
        ui.close();
    }
}

/// Whether something moves in the holiday's air, with a small switch.
fn effects_item(ui: &mut Ui, holiday: Holiday, moves: bool) -> Response {
    let theme = Theme::of(ui.ctx());
    let name = match holiday {
        Holiday::Off => "Holiday animations".to_owned(),
        holiday => format!("Animation: {}", holiday.effect_name()),
    };
    let (rect, response) = line_item(ui, Icon::Sparkles, &name, theme.text);
    let center = rect.right_center() - vec2(10.0 + 16.0, 0.0);
    let switch = Rect::from_center_size(center, vec2(32.0, 18.0));
    let painter = ui.painter();
    let (ground, line, knob, x) = if moves {
        (theme.accent, theme.accent, theme.on_accent, 7.0)
    } else {
        (Color32::TRANSPARENT, theme.strong, theme.muted, -7.0)
    };
    let line = Stroke::new(1.0, line);
    painter.rect(switch, 9.0, ground, line, StrokeKind::Inside);
    painter.circle_filled(center + vec2(x, 0.0), 5.0, knob);
    response
}

/// A line of the menu that has something of its own at its end.
fn line_item(ui: &mut Ui, symbol: Icon, name: &str, color: Color32) -> (Rect, Response) {
    let theme = Theme::of(ui.ctx());
    let size = vec2(ui.available_width(), 36.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
    if response.hovered() || response.has_focus() {
        ui.painter().rect_filled(rect, 8.0, theme.ink(0.09));
    }
    let at = rect.left_center() + vec2(18.0, 0.0);
    paint_fine_icon(ui.painter(), at, symbol, 16.0, theme.muted);
    let words = rect
        .with_min_x(rect.left() + 36.0)
        .with_max_x(rect.right() - 46.0);
    let font = theme::sans(13.0);
    words_in(ui, words, Align2::LEFT_CENTER, name, font, color);
    (rect, response)
}

fn caption(ui: &mut Ui, text: &str) {
    let theme = Theme::of(ui.ctx());
    let size = vec2(ui.available_width(), 26.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let font = theme::medium(12.0);
    let words = rect.with_min_y(rect.top() + 6.0).shrink2(vec2(6.0, 0.0));
    words_in(ui, words, Align2::LEFT_CENTER, text, font, theme.faint);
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
        (true, _) => theme.accent.gamma_multiply(0.16),
        (false, true) => theme.ink(0.07),
        (false, false) => theme.ink(0.025),
    };
    ui.painter().rect_filled(rect, TILE_RADIUS, ground);
    if is_on {
        let line = Stroke::new(1.0, theme.accent.gamma_multiply(0.45));
        ui.painter()
            .rect_stroke(rect, TILE_RADIUS, line, StrokeKind::Inside);
    }
    response.on_hover_cursor(CursorIcon::PointingHand)
}

fn color_tile(ui: &mut Ui, rect: Rect, option: Theme, is_on: bool) -> bool {
    let theme = Theme::of(ui.ctx());
    let response = ui.interact(rect, ui.scope_id().with(option.id), Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, is_on, option.name));
    let is_up = response.hovered() || response.has_focus();
    if is_up {
        let ground = theme.ink(0.06);
        ui.painter().rect_filled(rect, TILE_RADIUS, ground);
    }
    let up = if is_up { 5.0 } else { 6.0 };
    let window = Rect::from_min_size(rect.min + vec2(6.0, up), vec2(rect.width() - 12.0, 36.0));
    small_window(ui.painter(), window, option);
    let painter = ui.painter();
    if is_on {
        let line = Stroke::new(1.5, theme.text);
        painter.rect_stroke(window.expand(2.0), 10.0, line, StrokeKind::Outside);
        let at = window.right_top() + vec2(-4.0, 4.0);
        painter.circle_filled(at, 8.0, theme.text);
        paint_icon(painter, at, Icon::Check, 10.0, theme.background);
    } else {
        let line = Stroke::new(1.0, theme.strong);
        painter.rect_stroke(window, 8.0, line, StrokeKind::Outside);
    }
    let (font, color) = if is_on {
        (theme::medium(11.5), theme.text)
    } else {
        (theme::sans(11.5), theme.muted)
    };
    let words = rect.with_min_y(rect.top() + 48.0).shrink2(vec2(2.0, 0.0));
    let words = words.with_max_y(words.top() + 17.0);
    words_in(ui, words, Align2::CENTER_CENTER, option.name, font, color);
    response.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

/// A theme in small: its ground, a title and lines in its inks, the accent.
fn small_window(painter: &Painter, rect: Rect, theme: Theme) {
    let painter = painter.with_clip_rect(rect.intersect(painter.clip_rect()));
    painter.rect_filled(rect, 8.0, theme.background);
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
