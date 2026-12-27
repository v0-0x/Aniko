//! What's written in, chosen or switched on: a line to write on, a menu of
//! choices, a slot with a knob.

use std::ops::RangeInclusive;

use egui::text::{CCursor, CCursorRange};
use egui::{
    Align2, Color32, CursorIcon, Margin, Painter, Popup, Rect, Response, RichText, Role, Sense,
    Stroke, StrokeKind, TextEdit, Ui, Vec2, ViewportCommand, WidgetInfo, pos2, vec2,
};
use lucide_icons::Icon;

use super::arrange::inside;
use super::buttons::focus_line;
use super::menus::{menu, menu_choice, menu_item};
use super::paint::{fit_text, paint_icon, paint_middle};
use super::words::words;
use crate::ui::theme::{self, Theme, rgb};

/// How tall a line to write on is.
const HEIGHT: f32 = 36.0;
/// And what's in a row of a list.
const SMALL_HEIGHT: f32 = 32.0;

/// Something to write in or choose from, with what it's called above it and
/// more about it below.
pub fn labeled<R>(ui: &mut Ui, label: &str, help: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    const GAP: f32 = 6.0;
    let theme = Theme::of(ui.ctx());
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = GAP;
        if !label.is_empty() {
            let color = theme.text.gamma_multiply(0.9);
            words(ui, label, theme::medium(13.0), color, 19.5);
        }
        let added = add(ui);
        if !help.is_empty() {
            words(ui, help, theme::sans(12.0), theme.faint, 16.0);
        }
        added
    })
    .inner
}

/// A line to write on.
pub fn text_field(ui: &mut Ui, text: &mut String, hint: &str, width: f32) -> Response {
    show_text_field(ui, TextEdit::singleline(text), hint, width, (2, HEIGHT))
}

/// The same with an icon at its start.
pub fn icon_field(
    ui: &mut Ui,
    symbol: Icon,
    text: &mut String,
    hint: &str,
    width: f32,
) -> Response {
    symbol_field(ui, symbol, None, text, hint, width)
}

/// The same with an icon that has a color of its own.
pub fn symbol_field(
    ui: &mut Ui,
    symbol: Icon,
    color: Option<Color32>,
    text: &mut String,
    hint: &str,
    width: f32,
) -> Response {
    let response = show_text_field(ui, TextEdit::singleline(text), hint, width, (28, HEIGHT));
    let at = response.rect.left_center() + vec2(10.0, 0.0);
    let color = color.unwrap_or(Theme::of(ui.ctx()).faint);
    paint_icon(ui.painter(), at, symbol, 16.0, color);
    response
}

/// The same in large letters, for what a page is about.
pub fn large_field(ui: &mut Ui, symbol: Icon, text: &mut String, hint: &str) -> Response {
    let font = theme::sans(18.0);
    let hint = RichText::new(hint).font(font.clone());
    let field = TextEdit::singleline(text).font(font);
    let response = show_text_field(ui, field, hint, f32::INFINITY, (36, 48.0));
    // On a whole pixel.
    let at = response.rect.left_center() + vec2(12.0, 0.5);
    let color = Theme::of(ui.ctx()).faint;
    paint_icon(ui.painter(), at, symbol, 20.0, color);
    response
}

/// The same for more than one line.
pub fn text_area(ui: &mut Ui, text: &mut String, hint: &str, width: f32) -> Response {
    let field = TextEdit::multiline(text).desired_rows(3);
    show_text_field(ui, field, hint, width, (2, HEIGHT))
}

/// The same for a password.
pub fn secret_field(ui: &mut Ui, text: &mut String, hint: &str, width: f32) -> Response {
    let field = TextEdit::singleline(text).password(true);
    show_text_field(ui, field, hint, width, (2, HEIGHT))
}

/// The same with a key at its start.
pub fn key_field(ui: &mut Ui, text: &mut String, hint: &str, width: f32) -> Response {
    let field = TextEdit::singleline(text).password(true);
    let response = show_text_field(ui, field, hint, width, (28, HEIGHT));
    let at = response.rect.left_center() + vec2(10.0, 0.0);
    let color = Theme::of(ui.ctx()).faint;
    paint_icon(ui.painter(), at, Icon::KeyRound, 16.0, color);
    response
}

/// `left` is the room before the text.
fn show_text_field(
    ui: &mut Ui,
    field: TextEdit<'_>,
    hint: impl Into<RichText>,
    width: f32,
    (left, height): (i8, f32),
) -> Response {
    let margin = Margin {
        left,
        right: 2,
        top: 8,
        bottom: 8,
    };
    let field = field
        .hint_text(hint.into())
        .align(Align2::LEFT_CENTER)
        .min_size(vec2(0.0, height))
        .frame(egui::Frame::NONE.inner_margin(margin))
        .desired_width(width);
    let response = with_text_menu(ui, field);
    line_below(ui, &response, response.has_focus());
    response
}

/// The line something is written or chosen on: stronger under the pointer.
fn line_below(ui: &Ui, response: &Response, is_on: bool) {
    let theme = Theme::of(ui.ctx());
    let color = if is_on {
        theme.text
    } else if response.hovered() {
        theme.ink(0.45)
    } else {
        theme.strong
    };
    let y = response.rect.bottom() - 0.5;
    let line = Stroke::new(1.0, color);
    ui.painter().hline(response.rect.x_range(), y, line);
}

/// Something to write in, with what a right click on it usually has.
pub fn with_text_menu(ui: &mut Ui, field: TextEdit<'_>) -> Response {
    let mut shown = field.show(ui);
    let id = shown.response.id;
    let length = shown.galley.text().chars().count();
    let selected = shown.cursor_range.filter(|range| !range.is_empty());
    // The click itself would take the selection away.
    let kept = id.with("selected");
    let is_opened = shown.response.secondary_clicked();
    if !is_opened {
        ui.data_mut(|d| d.insert_temp(kept, selected));
    }
    Popup::context_menu(&shown.response).show(|ui| {
        let selected: Option<CCursorRange> = ui.data(|d| d.get_temp(kept)).flatten();
        let mut chosen = None;
        for (symbol, label, needs_selection, command) in [
            (Icon::Scissors, "Cut", true, ViewportCommand::RequestCut),
            (Icon::Copy, "Copy", true, ViewportCommand::RequestCopy),
            (
                Icon::Clipboard,
                "Paste",
                false,
                ViewportCommand::RequestPaste,
            ),
        ] {
            let is_possible = !needs_selection || selected.is_some();
            let show = |ui: &mut Ui| menu_item(ui, symbol, label);
            if ui.add_enabled_ui(is_possible, show).inner {
                chosen = Some((selected, Some(command)));
            }
        }
        if menu_item(ui, Icon::TextSelect, "Select all") {
            let all = CCursorRange::two(CCursor::new(0), CCursor::new(length));
            chosen = Some((Some(all), None));
        }
        if let Some((range, command)) = chosen {
            shown
                .state
                .cursor
                .set_char_range(range.or(shown.cursor_range));
            shown.state.clone().store(ui.ctx(), id);
            ui.memory_mut(|m| m.request_focus(id));
            if let Some(command) = command {
                ui.ctx().send_viewport_cmd(command);
            }
        }
    });
    shown.response.response
}

/// One of many, in a menu, as wide as the longest of them. Says whether
/// another one is chosen now.
pub fn dropdown<T: PartialEq + Clone, S: AsRef<str>>(
    ui: &mut Ui,
    id: &str,
    chosen: &mut T,
    options: &[(T, S)],
) -> bool {
    let painter = ui.painter();
    let width_of = |name: &str| {
        let font = theme::sans(14.0);
        let text = painter.layout_no_wrap(name.to_owned(), font, Color32::PLACEHOLDER);
        text.size().x
    };
    let widths = options.iter().map(|(_, name)| width_of(name.as_ref()));
    let width = widths.fold(0.0, f32::max) + 30.0;
    let width = width.min(ui.available_width().max(80.0));
    dropdown_of(ui, id, width, chosen, options)
}

/// The same, this wide.
pub fn dropdown_of<T: PartialEq + Clone, S: AsRef<str>>(
    ui: &mut Ui,
    id: &str,
    width: f32,
    chosen: &mut T,
    options: &[(T, S)],
) -> bool {
    let theme = Theme::of(ui.ctx());
    let name = options.iter().find(|(option, _)| option == chosen);
    let name = name
        .or(options.first())
        .map_or("", |(_, name)| name.as_ref());
    let (rect, _) = ui.allocate_exact_size(vec2(width, HEIGHT), Sense::hover());
    let response = ui.interact(rect, ui.scope_id().with(id), Sense::click());
    let is_enabled = ui.is_enabled();
    response.widget_info(|| WidgetInfo::labeled(Role::ComboBox, is_enabled, name));
    line_below(ui, &response, response.has_focus());
    let painter = ui.painter();
    let text = fit_text(
        painter,
        name,
        theme::sans(14.0),
        theme.text,
        width - 30.0,
        1,
    );
    let at = pos2(rect.left() + 2.0, rect.center().y - text.size().y / 2.0);
    painter.galley(at, text, theme.text);
    let at = rect.right_center() - vec2(10.0, 0.0);
    paint_icon(painter, at, Icon::ChevronDown, 16.0, theme.faint);
    let response = response.on_hover_cursor(CursorIcon::PointingHand);

    choose_from(&response, width, chosen, options)
}

/// The same with a box around it, smaller: for one in every row of a list.
pub fn small_dropdown<T: PartialEq + Clone>(
    ui: &mut Ui,
    id: &str,
    width: f32,
    chosen: &mut T,
    options: &[(T, &str)],
) -> bool {
    let theme = Theme::of(ui.ctx());
    let name = options.iter().find(|(option, _)| option == chosen);
    let name = name.map_or("", |(_, name)| name);
    let (rect, _) = ui.allocate_exact_size(vec2(width, SMALL_HEIGHT), Sense::hover());
    let response = ui.interact(rect, ui.scope_id().with(id), Sense::click());
    let is_enabled = ui.is_enabled();
    response.widget_info(|| WidgetInfo::labeled(Role::ComboBox, is_enabled, name));
    let painter = ui.painter();
    paint_box(painter, rect, theme);
    let at = rect.left_center() + vec2(12.0, 0.0);
    let font = theme::sans(12.0);
    paint_middle(painter, at, name, font, theme.text, width - 32.0);
    let at = rect.right_center() - vec2(13.0, 0.0);
    paint_icon(painter, at, Icon::ChevronDown, 12.0, theme.text);
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    choose_from(&response, width, chosen, options)
}

fn paint_box(painter: &Painter, rect: Rect, theme: Theme) {
    painter.rect(rect, 8.0, theme.surface, theme.line(), StrokeKind::Inside);
}

/// The menu of a dropdown. Says whether another one is chosen now.
fn choose_from<T: PartialEq + Clone, S: AsRef<str>>(
    opener: &Response,
    width: f32,
    chosen: &mut T,
    options: &[(T, S)],
) -> bool {
    let mut changed = false;
    menu(opener).show(|ui| {
        let height = ui.ctx().content_rect().height() * 0.5;
        egui::ScrollArea::vertical()
            .max_height(height)
            .show(ui, |ui| {
                ui.set_min_width(width - 10.0);
                for (option, name) in options {
                    let is_on = option == chosen;
                    if menu_choice(ui, is_on, name.as_ref()) && !is_on {
                        *chosen = option.clone();
                        changed = true;
                    }
                }
            });
    });
    changed
}

/// A number to write or to step up and down.
pub struct NumberField<'a> {
    id: &'a str,
    width: f32,
    range: RangeInclusive<i32>,
    /// Said before it, faintly.
    label: &'a str,
    /// Smaller, with a box around it.
    is_small: bool,
}

impl<'a> NumberField<'a> {
    pub fn new(id: &'a str, width: f32, range: RangeInclusive<i32>) -> Self {
        Self {
            id,
            width,
            range,
            label: "",
            is_small: false,
        }
    }

    pub fn label(self, label: &'a str) -> Self {
        Self { label, ..self }
    }

    pub fn small(self) -> Self {
        let is_small = true;
        Self { is_small, ..self }
    }

    /// Says whether it's another number now: once it's written, not while.
    pub fn show(self, ui: &mut Ui, value: &mut i32) -> bool {
        const STEPS: f32 = 16.0;
        let theme = Theme::of(ui.ctx());
        let (height, font, left) = match self.is_small {
            true => (SMALL_HEIGHT, 12.0, 9.0),
            false if self.label.is_empty() => (HEIGHT, 14.0, 2.0),
            false => (HEIGHT, 14.0, 28.0),
        };
        let (rect, whole) = ui.allocate_exact_size(vec2(self.width, height), Sense::hover());
        let id = ui.scope_id().with(self.id);
        let is_writing = ui.memory(|m| m.has_focus(id));
        let kept: Option<String> = ui.data(|d| d.get_temp(id));
        let kept = kept.filter(|_| is_writing);
        let mut text = kept.unwrap_or_else(|| value.to_string());
        if self.is_small {
            paint_box(ui.painter(), rect, theme);
        }
        let at = rect.left_center() + vec2(2.0, 1.5);
        let label_font = theme::sans(12.0);
        paint_middle(ui.painter(), at, self.label, label_font, theme.faint, 24.0);

        let mut space = rect.shrink2(vec2(0.0, 1.0));
        space.min.x += left;
        space.max.x -= STEPS + 4.0;
        let response = inside(ui, id.with("text"), space, |ui| {
            let field = TextEdit::singleline(&mut text)
                .id(id)
                .font(theme::sans(font))
                .margin(Margin::ZERO)
                .align(Align2::LEFT_CENTER)
                .min_size(space.size())
                .frame(egui::Frame::NONE)
                .desired_width(space.width());
            ui.add(field)
        });
        if !self.is_small {
            line_below(ui, &whole, response.has_focus());
        }
        let has_minus = *self.range.start() < 0;
        text.retain(|c| c.is_ascii_digit() || has_minus && c == '-');
        let is_kept = response.lost_focus() && !ui.input(|i| i.key_pressed(egui::Key::Escape));
        let written = text.parse::<i32>().ok().filter(|_| is_kept);
        ui.data_mut(|d| d.insert_temp(id, text));

        let mut stepped = None;
        for (symbol, up, by) in [(Icon::ChevronUp, -1.0, 1), (Icon::ChevronDown, 1.0, -1)] {
            let center = rect.right_center() + vec2(-STEPS / 2.0 - 3.0, up * 4.5);
            let space = Rect::from_center_size(center, vec2(STEPS, 9.0));
            let step = ui.interact(space, id.with(by), Sense::click());
            let color = if step.hovered() {
                theme.text
            } else {
                theme.faint
            };
            paint_icon(ui.painter(), center, symbol, 10.0, color);
            if step.clicked() {
                stepped = Some(value.saturating_add(by));
            }
        }
        let new = stepped.or(written);
        let new = new.map(|new| new.clamp(*self.range.start(), *self.range.end()));
        let new = new.filter(|new| new != value);
        *value = new.unwrap_or(*value);
        new.is_some()
    }
}

/// Something that's on or off: a slot with a knob in it.
pub fn switch(ui: &mut Ui, on: &mut bool) -> Response {
    let theme = Theme::of(ui.ctx());
    let (rect, mut response) = ui.allocate_exact_size(vec2(36.0, 20.0), Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    response.widget_info(|| WidgetInfo::selected(Role::Switch, true, *on, ""));
    let at = ui.ctx().animate_bool(response.id, *on);
    let ground = theme.accent.gamma_multiply(at);
    let still = if response.hovered() {
        theme.ink(0.45)
    } else {
        theme.strong
    };
    let line = Stroke::new(1.0, still.lerp_to_gamma(theme.accent, at));
    let painter = ui.painter();
    painter.rect(rect, 10.0, ground, line, StrokeKind::Inside);
    let x = egui::lerp(rect.left() + 10.0..=rect.right() - 9.0, at);
    let knob = theme.muted.lerp_to_gamma(theme.on_accent, at);
    painter.circle_filled(pos2(x, rect.center().y), 6.0, knob);
    focus_line(painter, &response);
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// One of several choices, with a dot at the one that's on. Says whether this
/// one is chosen now.
pub fn radio(ui: &mut Ui, is_on: bool, label: &str) -> bool {
    const DOT: f32 = 13.0;
    const GAP: f32 = 10.0;
    let theme = Theme::of(ui.ctx());
    let painter = ui.painter();
    let words = painter.layout_no_wrap(label.to_owned(), theme::sans(14.0), theme.text);
    let size = vec2(DOT + GAP + words.size().x, 20.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, is_on, label));
    let (ground, line) = if theme.is_light {
        (Color32::WHITE, 0x76_76_76)
    } else {
        (rgb(0x3b_3b_3b), 0x85_85_85)
    };
    let line = if is_on { theme.accent } else { rgb(line) };
    let painter = ui.painter();
    let center = rect.left_center() + vec2(DOT / 2.0, 0.0);
    painter.circle(center, DOT / 2.0 - 0.5, ground, Stroke::new(1.0, line));
    if is_on {
        painter.circle_filled(center, 4.0, theme.accent);
    }
    focus_line(painter, &response);
    let at = rect.right_center() - vec2(words.size().x, words.size().y / 2.0);
    painter.galley(at, words, theme.text);
    let is_clicked = response.on_hover_cursor(CursorIcon::PointingHand).clicked();
    is_clicked && !is_on
}

/// A small box that's ticked or not.
pub fn check_box(ui: &mut Ui, rect: Rect, is_on: bool, label: &str) -> bool {
    let theme = Theme::of(ui.ctx());
    let response = ui.interact(rect, ui.scope_id().with(label), Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, is_on, label));
    let square = Rect::from_center_size(rect.center(), Vec2::splat(16.0));
    let painter = ui.painter();
    if is_on {
        painter.rect_filled(square, 2.5, theme.accent);
        paint_icon(painter, square.center(), Icon::Check, 12.0, theme.on_accent);
    } else {
        let (ground, line) = if theme.is_light {
            (Color32::WHITE, 0x76_76_76)
        } else {
            (rgb(0x3b_3b_3b), 0x85_85_85)
        };
        let line = rgb(line).lerp_to_gamma(theme.text, if response.hovered() { 0.3 } else { 0.0 });
        painter.rect(
            square,
            2.5,
            ground,
            Stroke::new(1.0, line),
            StrokeKind::Inside,
        );
    }
    response.on_hover_cursor(CursorIcon::PointingHand).clicked()
}
