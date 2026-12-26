//! The small parts every page is made of. What can be clicked is a word, with
//! a soft ground under the pointer; one thing on a page is filled in.

use std::sync::Arc;

use egui::epaint::RectShape;
use egui::epaint::text::TextWrapping;
use egui::text::{CCursor, CCursorRange, LayoutJob};
use egui::{
    Align, Align2, Color32, ComboBox, CornerRadius, CursorIcon, Direction, FontId, Frame, Galley,
    Id, Layout, Margin, Modal, ModalResponse, Painter, Popup, Pos2, Rect, Response, RichText, Role,
    ScrollArea, Sense, Shape, Stroke, StrokeKind, TextEdit, TextFormat, TextureHandle, Ui,
    UiBuilder, Vec2, ViewportCommand, WidgetInfo, pos2, vec2,
};
use lucide_icons::Icon;

use super::theme::{self, RADIUS, Theme};
use crate::ui::images::Images;

/// Space between a page's content and the window's edge.
pub const PAGE_MARGIN: f32 = 40.0;
/// How high the bar at the top is. It lies over the pages.
pub const BAR_HEIGHT: f32 = 60.0;
/// How tall buttons are.
const BUTTON_HEIGHT: f32 = 36.0;

// --- painting -------------------------------------------------------------------

pub fn icon(icon: Icon, size: f32) -> RichText {
    RichText::new(char::from(icon)).font(theme::icons(size))
}

pub fn paint_icon(painter: &Painter, center: Pos2, icon: Icon, size: f32, color: Color32) {
    let font = theme::icons(size);
    painter.text(center, Align2::CENTER_CENTER, char::from(icon), font, color);
}

/// Text on at most so many lines, cut short with an ellipsis.
pub fn fit_text(
    painter: &Painter,
    text: &str,
    font: FontId,
    color: Color32,
    width: f32,
    lines: usize,
) -> Arc<Galley> {
    let mut job = LayoutJob::single_section(text.to_owned(), TextFormat::simple(font, color));
    job.wrap = TextWrapping {
        max_width: width.max(0.0),
        max_rows: lines,
        break_anywhere: lines == 1,
        ..TextWrapping::default()
    };
    painter.layout_job(job)
}

/// Paints one line of text and returns where it is.
pub fn paint_line(
    painter: &Painter,
    at: Pos2,
    text: &str,
    font: FontId,
    color: Color32,
    width: f32,
) -> Rect {
    let galley = fit_text(painter, text, font, color, width, 1);
    let rect = Rect::from_min_size(at, galley.size());
    painter.galley(at, galley, color);
    rect
}

/// Paints a picture so that it fills `rect`, cut off where its shape differs.
pub fn paint_picture(
    ui: &Ui,
    images: &mut Images,
    url: &str,
    rect: Rect,
    radius: impl Into<CornerRadius>,
    strength: f32,
) {
    if let Some(picture) = images.get(ui.ctx(), url, rect.width()) {
        paint_filling(ui, &picture, rect, radius, strength);
    }
}

/// The same for a picture that's there, and how much of it has arrived.
pub fn paint_filling(
    ui: &Ui,
    (texture, arrived): &(TextureHandle, f32),
    rect: Rect,
    radius: impl Into<CornerRadius>,
    strength: f32,
) {
    let size = texture.resolution_vec2();
    let scale = (rect.width() / size.x).max(rect.height() / size.y);
    let uv = Rect::from_center_size(pos2(0.5, 0.5), rect.size() / (size * scale));
    let tint = Color32::WHITE.gamma_multiply(strength * arrived);
    let shape = RectShape::filled(rect, radius, tint).with_texture(texture.id(), uv);
    ui.painter().add(shape);
}

/// The art behind the top of a page: it fades into the page below it, and
/// under the words at its left.
pub fn backdrop(ui: &Ui, images: &mut Images, url: &str, rect: Rect, strength: f32) {
    let theme = Theme::of(ui.ctx());
    paint_picture(ui, images, url, rect, 0.0, strength);
    let painter = ui.painter();
    let ground = |strength| theme.background.gamma_multiply(strength);
    let fade = |rect, direction, from, to| {
        painter.add(Shape::gradient_rect(
            rect,
            direction,
            [ground(from), ground(to)],
        ));
    };
    let middle = rect.center().y;
    // A little past the edge: a sliver of picture would show there.
    let lower = Rect::from_min_max(pos2(rect.left(), middle), rect.max + vec2(0.0, 1.0));
    fade(rect.with_max_y(middle), Direction::TopDown, 0.05, 0.5);
    fade(lower, Direction::TopDown, 0.5, 1.0);
    let left = rect.with_max_x(rect.left() + rect.width() * 0.6);
    fade(left, Direction::LeftToRight, 0.85, 0.0);
}

/// How much of something is done, 0 to 1.
pub fn progress_line(painter: &Painter, rect: Rect, share: f32) {
    share_line(painter, rect, share, Theme::of(painter.ctx()).accent);
}

/// The same in a color of its own.
pub fn share_line(painter: &Painter, rect: Rect, share: f32, color: Color32) {
    let theme = Theme::of(painter.ctx());
    let radius = rect.height() / 2.0;
    painter.rect_filled(rect, radius, theme.ink(0.2));
    let done = rect.with_max_x(rect.left() + rect.width() * share.clamp(0.0, 1.0));
    painter.rect_filled(done, radius, color);
}

/// A label on a picture, one of its corners at `at`.
pub fn badge(painter: &Painter, corner: Align2, at: Pos2, symbol: Option<Icon>, text: &str) {
    let ground = Color32::from_black_alpha(190);
    colored_badge(painter, corner, at, symbol, text, ground, Color32::WHITE);
}

pub fn colored_badge(
    painter: &Painter,
    corner: Align2,
    at: Pos2,
    symbol: Option<Icon>,
    text: &str,
    ground: Color32,
    color: Color32,
) {
    let galley = painter.layout_no_wrap(text.to_owned(), theme::medium(11.0), color);
    let icon_width = if symbol.is_some() { 15.0 } else { 0.0 };
    let size = vec2(galley.size().x + icon_width + 12.0, 20.0);
    let rect = corner.anchor_size(at, size);
    painter.rect_filled(rect, 4.0, ground);
    if let Some(symbol) = symbol {
        let center = pos2(rect.left() + 12.0, rect.center().y);
        paint_icon(painter, center, symbol, 11.0, color);
    }
    let left = rect.left() + 6.0 + icon_width;
    let text_at = pos2(left, rect.center().y - galley.size().y / 2.0);
    painter.galley(text_at, galley, color);
}

// --- buttons ----------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Look {
    /// The one thing to do here.
    Filled,
    /// The same on artwork: white or black, whatever the accent.
    OnArt,
    Word,
    /// A word that's the one chosen.
    Chosen,
}

struct ButtonColors {
    ground: Color32,
    text: Color32,
}

impl Look {
    fn colors(self, theme: Theme, hover: f32) -> ButtonColors {
        let colors = |ground, text| ButtonColors { ground, text };
        match self {
            Self::Filled => colors(
                theme.accent.gamma_multiply(1.0 - 0.15 * hover),
                theme.on_accent,
            ),
            // Under a light theme, artwork fades to white.
            Self::OnArt if theme.is_light => colors(
                Color32::BLACK.gamma_multiply(0.92 - 0.15 * hover),
                Color32::WHITE,
            ),
            Self::OnArt => colors(
                Color32::WHITE.gamma_multiply(1.0 - 0.15 * hover),
                Color32::BLACK,
            ),
            Self::Word => colors(
                theme.ink(0.08 * hover),
                theme.text.gamma_multiply(0.85 + 0.15 * hover),
            ),
            Self::Chosen => colors(theme.ink(0.12), theme.text),
        }
    }
}

pub fn button(ui: &mut Ui, look: Look, symbol: Option<Icon>, label: &str) -> Response {
    const ICON: f32 = 16.0;
    let padding = if matches!(look, Look::Filled | Look::OnArt) {
        16.0
    } else {
        11.0
    };
    let color = Color32::PLACEHOLDER;
    let text = ui
        .painter()
        .layout_no_wrap(label.to_owned(), theme::medium(13.0), color);
    let icon_width = symbol.map_or(0.0, |_| ICON + if label.is_empty() { 0.0 } else { 8.0 });
    let size = vec2(text.size().x + icon_width + 2.0 * padding, BUTTON_HEIGHT);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let is_enabled = ui.is_enabled();
    let is_chosen = look == Look::Chosen;
    response.widget_info(|| WidgetInfo::selected(Role::Button, is_enabled, is_chosen, label));

    let hover = ui.ctx().animate_bool(response.id, response.hovered());
    let colors = look.colors(Theme::of(ui.ctx()), hover);
    let painter = ui.painter();
    painter.rect_filled(rect, RADIUS, colors.ground);
    focus_line(painter, &response);
    let mut x = rect.left() + padding;
    if let Some(symbol) = symbol {
        let center = pos2(x + ICON / 2.0, rect.center().y);
        paint_icon(painter, center, symbol, ICON, colors.text);
        x += icon_width;
    }
    painter.galley(
        pos2(x, rect.center().y - text.size().y / 2.0),
        text,
        colors.text,
    );
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// What the keyboard is on: a line around it, a little off it.
fn focus_line(painter: &Painter, response: &Response) {
    if response.has_focus() {
        let stroke = Stroke::new(1.5, Theme::of(painter.ctx()).text);
        painter.rect_stroke(
            response.rect.expand(2.0),
            RADIUS + 2,
            stroke,
            StrokeKind::Outside,
        );
    }
}

/// A button that's only an icon; the tooltip says what it does.
pub fn icon_button(ui: &mut Ui, symbol: Icon, tooltip: &str) -> Response {
    let theme = Theme::of(ui.ctx());
    paint_icon_button(ui, symbol, 17.0, tooltip, theme.text)
}

/// The same on a video, whatever the theme.
pub fn video_button(ui: &mut Ui, symbol: Icon, size: f32, tooltip: &str) -> Response {
    paint_icon_button(ui, symbol, size, tooltip, Color32::WHITE)
}

fn paint_icon_button(
    ui: &mut Ui,
    symbol: Icon,
    size: f32,
    tooltip: &str,
    ink: Color32,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size + 18.0), Sense::click());
    let is_enabled = ui.is_enabled();
    response.widget_info(|| WidgetInfo::labeled(Role::Button, is_enabled, tooltip));
    let hover = ui.ctx().animate_bool(response.id, response.hovered());
    let painter = ui.painter();
    painter.rect_filled(rect, RADIUS, ink.gamma_multiply(0.1 * hover));
    focus_line(painter, &response);
    let strength = if is_enabled { 0.75 + 0.25 * hover } else { 0.3 };
    paint_icon(
        painter,
        rect.center(),
        symbol,
        size,
        ink.gamma_multiply(strength),
    );
    response
        .on_hover_text(tooltip)
        .on_hover_cursor(CursorIcon::PointingHand)
}

/// Whether a program was found.
pub fn badge_word(ui: &mut Ui, is_found: bool) {
    let theme = Theme::of(ui.ctx());
    let (text, color) = if is_found {
        ("Found", theme.good())
    } else {
        ("Not found", theme::BAD)
    };
    ui.label(RichText::new(text).size(13.0).color(color));
}

/// One of many, in a menu. Says whether another one is chosen now.
pub fn dropdown<T: PartialEq + Clone, S: AsRef<str>>(
    ui: &mut Ui,
    id: &str,
    chosen: &mut T,
    options: &[(T, S)],
) -> bool {
    let name = options.iter().find(|(option, _)| option == chosen);
    let name = name
        .or(options.first())
        .map_or("", |(_, name)| name.as_ref());
    let mut changed = false;
    ComboBox::from_id_salt(id)
        .selected_text(name)
        .show_ui(ui, |ui| {
            for (option, name) in options {
                let option = option.clone();
                changed |= ui.selectable_value(chosen, option, name.as_ref()).changed();
            }
        });
    changed
}

/// Words of which one is chosen. Says whether another one is now.
pub fn choices<T: PartialEq + Clone>(ui: &mut Ui, chosen: &mut T, options: &[(T, &str)]) -> bool {
    let mut changed = false;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        for (option, label) in options {
            let is_chosen = chosen == option;
            let look = if is_chosen { Look::Chosen } else { Look::Word };
            if button(ui, look, None, label).clicked() && !is_chosen {
                *chosen = option.clone();
                changed = true;
            }
        }
    });
    changed
}

/// A page's sections: words on a line, the open one underlined.
pub fn tabs<T: PartialEq + Copy>(ui: &mut Ui, open: &mut T, options: &[(T, &str, Option<usize>)]) {
    let theme = Theme::of(ui.ctx());
    // In two rows where the window is too narrow for one.
    let row = ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(24.0, 0.0);
        for (option, label, count) in options {
            if tab(ui, open == option, label, *count) {
                *open = *option;
            }
        }
    });
    let y = row.response.rect.bottom();
    ui.painter().hline(ui.max_rect().x_range(), y, theme.line());
}

/// One of them, and whether it was clicked.
pub fn tab(ui: &mut Ui, is_open: bool, label: &str, count: Option<usize>) -> bool {
    let theme = Theme::of(ui.ctx());
    let font = theme::medium(14.0);
    let text = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font, Color32::PLACEHOLDER);
    let count = count.map(|n| {
        let font = theme::sans(11.0);
        ui.painter()
            .layout_no_wrap(n.to_string(), font, theme.faint)
    });
    let count_width = count.as_ref().map_or(0.0, |c| c.size().x + 8.0);
    let size = vec2(text.size().x + count_width, 40.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::Tab, true, is_open, label));
    let color = if is_open || response.hovered() {
        theme.text
    } else {
        theme.muted
    };
    let left_center = rect.left_center();
    let count_at = left_center + vec2(text.size().x + 8.0, 0.0);
    let painter = ui.painter();
    painter.galley(left_center - vec2(0.0, text.size().y / 2.0), text, color);
    if let Some(count) = count {
        let up = vec2(0.0, count.size().y / 2.0);
        painter.galley(count_at - up, count, theme.faint);
    }
    open_mark(ui, &response, is_open, rect.bottom());
    response.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

/// The line under the open one of some words, drawn out from its middle.
pub fn open_mark(ui: &Ui, response: &Response, is_open: bool, bottom: f32) {
    let theme = Theme::of(ui.ctx());
    let id = response.id.with("open");
    let width = response.rect.width() * ui.ctx().animate_bool_with_time(id, is_open, 0.25);
    let center = pos2(response.rect.center().x, bottom - 1.0);
    let line = Rect::from_center_size(center, vec2(width, 2.0));
    ui.painter().rect_filled(line, 1.0, theme.accent);
}

/// A line to write on.
pub fn text_field(ui: &mut Ui, text: &mut String, hint: &str, width: f32) -> Response {
    show_text_field(ui, TextEdit::singleline(text), hint, width)
}

/// The same for more than one line.
pub fn text_area(ui: &mut Ui, text: &mut String, hint: &str, width: f32) -> Response {
    let field = TextEdit::multiline(text).desired_rows(3);
    show_text_field(ui, field, hint, width)
}

/// The same for a password.
pub fn secret_field(ui: &mut Ui, text: &mut String, hint: &str, width: f32) -> Response {
    show_text_field(ui, TextEdit::singleline(text).password(true), hint, width)
}

fn show_text_field(ui: &mut Ui, field: TextEdit<'_>, hint: &str, width: f32) -> Response {
    let theme = Theme::of(ui.ctx());
    let field = field
        .hint_text(RichText::new(hint).color(theme.faint))
        .margin(Margin::symmetric(2, 8))
        .frame(egui::Frame::NONE)
        .desired_width(width);
    let response = with_text_menu(ui, field);
    let strength = if response.has_focus() {
        1.0
    } else if response.hovered() {
        0.45
    } else {
        0.2
    };
    let line = Stroke::new(1.0, theme.ink(strength));
    ui.painter()
        .hline(response.rect.x_range(), response.rect.bottom(), line);
    response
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
    let line = theme.ink(0.2).lerp_to_gamma(theme.accent, at);
    let painter = ui.painter();
    painter.rect(
        rect,
        10.0,
        ground,
        Stroke::new(1.0, line),
        StrokeKind::Inside,
    );
    let x = egui::lerp(rect.left() + 10.0..=rect.right() - 10.0, at);
    let knob = theme.muted.lerp_to_gamma(theme.on_accent, at);
    painter.circle_filled(pos2(x, rect.center().y), 6.0, knob);
    focus_line(painter, &response);
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// A line of a menu. Clicking it closes the menu.
pub fn menu_item(ui: &mut Ui, symbol: impl Into<Option<Icon>>, label: &str) -> bool {
    let theme = Theme::of(ui.ctx());
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), theme::sans(13.5), theme.text);
    let size = vec2((galley.size().x + 52.0).max(200.0), 32.0);
    let (rect, response) = ui.allocate_at_least(size, Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
    let is_on = response.hovered() || response.has_focus();
    let painter = ui.painter();
    if is_on {
        painter.rect_filled(rect, RADIUS, theme.ink(0.08));
    }
    let color = if is_on { theme.text } else { theme.muted };
    if let Some(symbol) = symbol.into() {
        paint_icon(
            painter,
            rect.left_center() + vec2(18.0, 0.0),
            symbol,
            15.0,
            color,
        );
    }
    let at = rect.left_center() + vec2(36.0, -galley.size().y / 2.0);
    painter.galley(at, galley, theme.text);
    if response.clicked() {
        ui.close();
    }
    response.clicked()
}

/// The same for a choice, with a check at the one that's on.
pub fn menu_choice(ui: &mut Ui, is_on: bool, label: &str) -> bool {
    menu_item(ui, is_on.then_some(Icon::Check), label)
}

/// A caption in a menu.
pub fn menu_label(ui: &mut Ui, text: &str) {
    let theme = Theme::of(ui.ctx());
    let text = RichText::new(text).size(12.0).color(theme.faint);
    ui.horizontal(|ui| {
        ui.add_space(8.0);
        ui.add(egui::Label::new(text).truncate());
    });
}

// --- words ------------------------------------------------------------------------

pub fn page_title(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).font(theme::bold(30.0)));
    ui.add_space(6.0);
}

/// Words, fields and buttons in a row, centered on each other.
pub fn line<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let size = vec2(ui.available_width(), BUTTON_HEIGHT);
    let layout = Layout::left_to_right(Align::Center);
    ui.allocate_ui_with_layout(size, layout, add).inner
}

/// A page's title with its buttons at the other end, from the right.
pub fn page_title_with(ui: &mut Ui, text: &str, add_buttons: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(text).font(theme::bold(30.0)));
        ui.with_layout(Layout::right_to_left(Align::Center), add_buttons);
    });
    ui.add_space(6.0);
}

/// A section's title, with a hairline to the end of its row.
pub fn heading(ui: &mut Ui, text: &str, count: Option<usize>) {
    heading_note(ui, text, &count.map_or(String::new(), |n| n.to_string()));
}

/// The same with a few words at its end, about what it counts.
pub fn heading_note(ui: &mut Ui, text: &str, note: &str) {
    let theme = Theme::of(ui.ctx());
    let painter = ui.painter();
    let title = painter.layout_no_wrap(text.to_owned(), theme::bold(20.0), theme.text);
    let note_room = if note.is_empty() { 0.0 } else { 12.0 };
    let note = painter.layout_no_wrap(note.to_owned(), theme::sans(13.0), theme.faint);
    let size = vec2(ui.available_width(), title.size().y);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let from = rect.left() + title.size().x + 12.0;
    let to = rect.right() - note.size().x - note_room;
    let painter = ui.painter();
    painter.hline(from..=to.max(from), rect.bottom() - 7.0, theme.line());
    let note_at = rect.right_bottom() - note.size() - vec2(0.0, 1.0);
    painter.galley(note_at, note, theme.faint);
    painter.galley(rect.min, title, theme.text);
    ui.add_space(6.0);
}

/// A section's title with something to do about it at its other end. Says
/// whether to do it.
pub fn heading_with(ui: &mut Ui, text: &str, action: &str) -> bool {
    let theme = Theme::of(ui.ctx());
    let painter = ui.painter();
    let font = theme::medium(13.0);
    let word = painter.layout_no_wrap(action.to_owned(), font, Color32::PLACEHOLDER);
    let room = ui.available_width() - word.size().x - 24.0;
    let title = fit_text(painter, text, theme::bold(20.0), theme.text, room, 1);
    let size = vec2(ui.available_width(), title.size().y);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let at = rect.right_bottom() - word.size() - vec2(0.0, 1.0);
    let id = ui.scope_id().with((text, action));
    let space = Rect::from_min_size(at, word.size()).expand(6.0);
    let response = ui.interact(space, id, Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Link, true, action));
    let from = rect.left() + title.size().x + 12.0;
    let painter = ui.painter();
    let to = (at.x - 12.0).max(from);
    painter.hline(from..=to, rect.bottom() - 7.0, theme.line());
    painter.galley(rect.min, title, theme.text);
    let is_lit = response.hovered() || response.has_focus();
    painter.galley(at, word, if is_lit { theme.text } else { theme.muted });
    ui.add_space(6.0);
    response.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

pub fn muted(ui: &mut Ui, text: impl Into<String>) -> Response {
    let theme = Theme::of(ui.ctx());
    ui.label(RichText::new(text).size(13.0).color(theme.muted))
}

/// Something to answer before going on, over everything else.
pub fn dialog(
    ui: &egui::Context,
    name: &str,
    title: &str,
    width: f32,
    add: impl FnOnce(&mut Ui),
) -> ModalResponse<()> {
    let frame = Frame::popup(&ui.global_style()).inner_margin(Margin::same(24));
    Modal::new(Id::unique(name))
        .frame(frame)
        .backdrop_color(Color32::from_black_alpha(150))
        .show(ui, |ui| {
            ui.set_width(width);
            ui.label(RichText::new(title).font(theme::bold(20.0)));
            add(ui);
        })
}

/// A part of a dialog or a menu that's scrolled once it's higher than that.
/// They're as high as what's in them, which leaves other ones hardly any room.
pub fn scrolled_at(height: f32) -> ScrollArea {
    let area = ScrollArea::vertical().max_height(height);
    area.min_scrolled_height(height)
}

/// What there is instead of nothing.
pub fn empty(ui: &mut Ui, symbol: Icon, title: &str, text: &str) {
    let theme = Theme::of(ui.ctx());
    ui.vertical_centered(|ui| {
        ui.add_space(56.0);
        ui.label(icon(symbol, 28.0).color(theme.faint));
        ui.add_space(4.0);
        ui.label(RichText::new(title).font(theme::bold(15.0)));
        muted(ui, text);
        ui.add_space(8.0);
    });
}

/// What couldn't be loaded, and why. Says whether to try again.
pub fn failed(ui: &mut Ui, title: &str, why: &str, is_trying: bool) -> bool {
    empty(ui, Icon::CloudOff, title, why);
    let again = |ui: &mut Ui| {
        let label = if is_trying { "Trying" } else { "Try again" };
        ui.add_enabled_ui(!is_trying, |ui| {
            button(ui, Look::Word, Some(Icon::RotateCcw), label).clicked()
        })
    };
    ui.vertical_centered(again).inner.inner
}

/// A word or a few to click on, in a line of others.
pub fn link(ui: &mut Ui, text: RichText) -> bool {
    let label = egui::Label::new(text).sense(Sense::click());
    let response = ui.add(label.truncate());
    if response.hovered() {
        let line = Stroke::new(1.0, Theme::of(ui.ctx()).muted);
        let rect = response.rect;
        ui.painter().hline(rect.x_range(), rect.bottom(), line);
    }
    response.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

pub fn loading(ui: &mut Ui) {
    let theme = Theme::of(ui.ctx());
    ui.vertical_centered(|ui| {
        ui.add_space(72.0);
        ui.add(egui::Spinner::new().size(22.0).color(theme.accent));
    });
}

/// A row on a hairline with its buttons at the right, the last of them first.
/// Also gives where the rest of it goes.
pub fn list_row(
    ui: &mut Ui,
    height: f32,
    buttons_width: f32,
    add_buttons: impl FnOnce(&mut Ui),
) -> (Response, Rect) {
    let theme = Theme::of(ui.ctx());
    let size = vec2(ui.available_width(), height);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    ui.painter()
        .hline(rect.x_range(), rect.bottom(), theme.line());
    let buttons = rect.with_min_x(rect.right() - buttons_width);
    let builder = UiBuilder::new()
        .max_rect(buttons)
        .layout(egui::Layout::right_to_left(egui::Align::Center));
    // Not a scope: that would move where the next row goes.
    let mut ui = ui.new_child(builder);
    ui.spacing_mut().item_spacing.x = 2.0;
    add_buttons(&mut ui);
    (response, rect.with_max_x(buttons.left() - 12.0))
}

/// Passes over a row that can't be seen. Says whether it did.
pub fn is_unseen(ui: &mut Ui, height: f32) -> bool {
    let size = vec2(ui.available_width(), height);
    let is_unseen = !ui.is_rect_visible(Rect::from_min_size(ui.cursor().min, size));
    if is_unseen {
        ui.allocate_space(size);
    }
    is_unseen
}

/// Any number of rows as high as each other, of which only those that can be
/// seen are made.
pub fn seen_rows(ui: &mut Ui, height: f32, count: usize, mut show: impl FnMut(&mut Ui, usize)) {
    let size = vec2(ui.available_width(), height * count as f32);
    let (area, _) = ui.allocate_exact_size(size, Sense::hover());
    let seen = ui.clip_rect();
    let row_at = |y: f32| ((y - area.top()) / height).max(0.0) as usize;
    for index in row_at(seen.top())..(row_at(seen.bottom()) + 1).min(count) {
        let top = area.top() + index as f32 * height;
        let row = Rect::from_min_size(pos2(area.left(), top), vec2(size.x, height));
        inside(ui, ("row", index), row, |ui| show(ui, index));
    }
}

/// What something is and more about it, on two lines in the middle of `rect`.
pub fn name_and_facts(ui: &Ui, rect: Rect, name: &str, facts: &str, color: Color32) {
    let theme = Theme::of(ui.ctx());
    let (painter, width) = (ui.painter(), rect.width());
    let at = pos2(rect.left(), rect.center().y - 21.0);
    paint_line(painter, at, name, theme::medium(14.0), theme.text, width);
    let at = at + vec2(0.0, 22.0);
    paint_line(painter, at, facts, theme::sans(12.5), color, width);
}

/// Rows of [`list_row`]s, one right below the other.
pub fn rows(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        add(ui);
    });
}

/// A small box that's ticked or not.
pub fn check_box(ui: &mut Ui, rect: Rect, is_on: bool, label: &str) -> bool {
    let theme = Theme::of(ui.ctx());
    let response = ui.interact(rect, ui.scope_id().with(label), Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, is_on, label));
    let square = Rect::from_center_size(rect.center(), Vec2::splat(16.0));
    let painter = ui.painter();
    if is_on {
        painter.rect_filled(square, 4.0, theme.accent);
        paint_icon(painter, square.center(), Icon::Check, 12.0, theme.on_accent);
    } else {
        let line = Stroke::new(1.0, theme.ink(if response.hovered() { 0.6 } else { 0.3 }));
        painter.rect_stroke(square, 4.0, line, StrokeKind::Inside);
    }
    response.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

// --- arranging things -----------------------------------------------------------------

/// Lays `count` equally large things out in as many columns as fit, and shows
/// those that can be seen. `height` tells how high one is for its width.
pub fn grid(
    ui: &mut Ui,
    count: usize,
    min_width: f32,
    height: impl Fn(f32) -> f32,
    mut show: impl FnMut(&mut Ui, usize, Rect),
) {
    const GAP: Vec2 = vec2(18.0, 26.0);
    if count == 0 {
        return;
    }
    let available = ui.available_width();
    let columns = (((available + GAP.x) / (min_width + GAP.x)) as usize).max(1);
    let width = (available - GAP.x * (columns - 1) as f32) / columns as f32;
    let height = height(width);
    let rows = count.div_ceil(columns);
    let total = vec2(available, rows as f32 * (height + GAP.y) - GAP.y);
    let (area, _) = ui.allocate_exact_size(total, Sense::hover());

    let seen = ui.clip_rect();
    let row_at = |y: f32| ((y - area.top()) / (height + GAP.y)).max(0.0) as usize;
    let first = row_at(seen.top());
    let last = (row_at(seen.bottom()) + 1).min(rows);
    for index in first * columns..(last * columns).min(count) {
        let cell = vec2((index % columns) as f32, (index / columns) as f32);
        let at = area.min + cell * (vec2(width, height) + GAP);
        show(ui, index, Rect::from_min_size(at, vec2(width, height)));
    }
}

/// A row of equally large things. Arrows over its ends move it sideways.
pub fn row(
    ui: &mut Ui,
    name: &str,
    count: usize,
    size: Vec2,
    picture_height: f32,
    mut show: impl FnMut(&mut Ui, usize, Rect),
) {
    const GAP: f32 = 18.0;
    let available = ui.available_width();
    let (area, _) = ui.allocate_exact_size(vec2(available, size.y), Sense::hover());
    if !ui.is_rect_visible(area) {
        return;
    }
    let id = ui.scope_id().with(("row", name));
    let step = size.x + GAP;
    let furthest = (count as f32 * step - GAP - available).max(0.0);
    let offset: f32 = ui.data(|d| d.get_temp(id)).unwrap_or(0.0);
    let time = ui.style().animation_time * 1.5;
    let shown = ui
        .ctx()
        .animate_value_with_time(id.with("shown"), offset, time);

    // Room for a card that's lifted. At the right it runs on to the window's edge.
    let clip = area.expand(6.0).with_max_x(area.right() + PAGE_MARGIN);
    let mut row = ui.new_child(UiBuilder::new().id_salt(name).max_rect(area));
    row.set_clip_rect(clip.intersect(ui.clip_rect()));
    let first = (shown / step).max(0.0) as usize;
    let last = (((shown + available + PAGE_MARGIN) / step).ceil() as usize).min(count);
    for index in first..last {
        let x = area.left() + index as f32 * step - shown;
        show(
            &mut row,
            index,
            Rect::from_min_size(pos2(x, area.top()), size),
        );
    }

    let page = ((available + GAP) / step).floor().max(1.0) * step;
    let y = area.top() + picture_height / 2.0;
    let mut target = offset;
    if offset > 0.0 && round_arrow(ui, pos2(area.left() + 4.0, y), Icon::ChevronLeft, "Back") {
        target -= page;
    }
    if offset < furthest && round_arrow(ui, pos2(area.right() - 4.0, y), Icon::ChevronRight, "More")
    {
        target += page;
    }
    ui.data_mut(|d| d.insert_temp(id, target.clamp(0.0, furthest)));
}

/// A round button over artwork.
pub fn round_arrow(ui: &mut Ui, center: Pos2, symbol: Icon, label: &str) -> bool {
    let rect = Rect::from_center_size(center, Vec2::splat(38.0));
    let response = ui.interact(
        rect,
        ui.scope_id().with((label, center.y as i32)),
        Sense::click(),
    );
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
    let hover = ui.ctx().animate_bool(response.id, response.hovered());
    let painter = ui.painter();
    let ground = Color32::from_black_alpha(160 + (60.0 * hover) as u8);
    painter.circle(
        center,
        19.0,
        ground,
        Stroke::new(1.0, Color32::from_white_alpha(26)),
    );
    paint_icon(painter, center, symbol, 19.0, Color32::WHITE);
    response.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

/// Runs `add` in `rect`, without moving what's laid out around it.
pub fn inside<R>(
    ui: &mut Ui,
    id: impl egui::AsIdSalt,
    rect: Rect,
    add: impl FnOnce(&mut Ui) -> R,
) -> R {
    let layout = egui::Layout::top_down(egui::Align::Min);
    let builder = UiBuilder::new().id_salt(id).max_rect(rect).layout(layout);
    add(&mut ui.new_child(builder))
}
