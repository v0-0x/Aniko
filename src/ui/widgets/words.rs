//! Titles, notes, and what's there instead of nothing.

use egui::text::{LayoutJob, TextWrapping};
use egui::{
    Align, Color32, CursorIcon, FontId, Label, Layout, Rect, Response, RichText, Role, Sense,
    Stroke, TextFormat, Ui, UiBuilder, WidgetInfo, vec2,
};
use lucide_icons::Icon;

use super::buttons::Button;
use super::paint::{fit_text, icon, line_shift, paint_icon, paint_in_line, spinner};
use crate::ui::theme::{self, Theme};

/// How tall buttons and fields in a row are, and a page's title.
const LINE_HEIGHT: f32 = 36.0;
const TITLE_HEIGHT: f32 = 42.0;

pub fn page_title(ui: &mut Ui, text: &str) {
    page_title_with(ui, text, |_| {});
}

/// Words, fields and buttons in a row, centered on each other.
pub fn line<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let size = vec2(ui.available_width(), LINE_HEIGHT);
    let layout = Layout::left_to_right(Align::Center);
    ui.allocate_ui_with_layout(size, layout, add).inner
}

/// A page's title with its buttons at the other end, from the right.
pub fn page_title_with(ui: &mut Ui, text: &str, add_buttons: impl FnOnce(&mut Ui)) {
    let size = vec2(ui.available_width(), TITLE_HEIGHT);
    ui.allocate_ui_with_layout(size, Layout::left_to_right(Align::Center), |ui| {
        ui.label(RichText::new(text).font(theme::bold(28.0)));
        ui.with_layout(Layout::right_to_left(Align::Center), add_buttons);
    });
    ui.add_space(6.0);
}

/// A page's title with a line about it below, after a dot when it has a
/// color. Its buttons are at the other end, from the right.
pub fn page_head(
    ui: &mut Ui,
    title: &str,
    (dot, about): (Option<Color32>, &str),
    add_buttons: impl FnOnce(&mut Ui),
) {
    let theme = Theme::of(ui.ctx());
    let height = TITLE_HEIGHT + if about.is_empty() { 0.0 } else { 24.0 };
    let size = vec2(ui.available_width(), height);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let builder = UiBuilder::new()
        .max_rect(rect)
        .layout(Layout::right_to_left(Align::Center));
    let mut buttons = ui.new_child(builder);
    add_buttons(&mut buttons);
    let room = rect.with_max_x(buttons.min_rect().left() - 16.0);
    let painter = ui.painter();
    let width = room.width();
    let font = theme::bold(28.0);
    paint_in_line(
        painter,
        room.min,
        TITLE_HEIGHT,
        title,
        font,
        theme.text,
        width,
    );
    let mut at = room.left_bottom() - vec2(0.0, 20.0);
    if let Some(color) = dot {
        painter.circle_filled(at + vec2(4.0, 10.0), 4.0, color);
        at.x += 16.0;
    }
    let width = room.right() - at.x;
    paint_in_line(
        painter,
        at,
        20.0,
        about,
        theme::sans(14.0),
        theme.muted,
        width,
    );
    ui.add_space(24.0);
}

/// What a few things have in common, small above them.
pub fn group_name(ui: &mut Ui, text: &str) {
    let theme = Theme::of(ui.ctx());
    let size = vec2(ui.available_width(), 20.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let (at, font) = (rect.min, theme::medium(12.0));
    paint_in_line(ui.painter(), at, 20.0, text, font, theme.muted, size.x);
    ui.add_space(4.0 - ui.spacing().item_spacing.y);
}

/// A section's title, with a hairline to the end of its row.
pub fn heading(ui: &mut Ui, text: &str, count: Option<usize>) {
    heading_note(ui, text, &count.map_or(String::new(), |n| n.to_string()));
}

/// A section's title without the hairline, and a few words about it right
/// after it.
pub fn plain_heading(ui: &mut Ui, text: &str, note: &str) {
    const HEIGHT: f32 = 28.0;
    let theme = Theme::of(ui.ctx());
    let size = vec2(ui.available_width(), HEIGHT);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter();
    let title = painter.layout_no_wrap(text.to_owned(), theme::bold(20.0), theme.text);
    let note = painter.layout_no_wrap(note.to_owned(), theme::sans(14.0), theme.faint);
    let title_at = rect.min + vec2(0.0, ((HEIGHT - title.size().y) / 2.0).floor());
    // On the same line to stand on.
    let down = ((title.size().y - note.size().y) * 0.8).floor();
    painter.galley(
        title_at + vec2(title.size().x + 8.0, down),
        note,
        theme.faint,
    );
    painter.galley(title_at, title, theme.text);
}

/// How tall a section's title is, and how far its hairline is off the bottom.
const HEADING: f32 = 25.0;
const RULE_UP: f32 = 9.0;

/// The same with a few words at its end, about what it counts.
pub fn heading_note(ui: &mut Ui, text: &str, note: &str) {
    let theme = Theme::of(ui.ctx());
    let painter = ui.painter();
    let title = painter.layout_no_wrap(text.to_owned(), theme::bold(20.0), theme.text);
    let note_room = if note.is_empty() { 0.0 } else { 16.0 };
    let note = painter.layout_no_wrap(note.to_owned(), theme::medium(12.0), theme.faint);
    let size = vec2(ui.available_width(), HEADING);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let from = rect.left() + title.size().x + 16.0;
    let to = rect.right() - note.size().x - note_room;
    let painter = ui.painter();
    painter.hline(from..=to.max(from), rect.bottom() - RULE_UP, theme.line());
    let note_at = rect.right_bottom() - note.size() - vec2(0.0, 4.0);
    painter.galley(note_at, note, theme.faint);
    let title_at = rect.left_center() - vec2(0.0, title.size().y / 2.0);
    painter.galley(title_at, title, theme.text);
    below_heading(ui);
}

fn below_heading(ui: &mut Ui) {
    ui.add_space(16.0 - ui.spacing().item_spacing.y);
}

/// A section's title without the hairline, and a few words about it right
/// after it.
pub fn noted_heading(ui: &mut Ui, text: &str, note: &str) {
    const HEIGHT: f32 = 28.0;
    let theme = Theme::of(ui.ctx());
    let size = vec2(ui.available_width(), HEIGHT);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter();
    let title = painter.layout_no_wrap(text.to_owned(), theme::bold(20.0), theme.text);
    let note = painter.layout_no_wrap(note.to_owned(), theme::sans(14.0), theme.faint);
    let title_at = rect.min + vec2(0.0, ((HEIGHT - title.size().y) / 2.0).floor());
    // On the same line to stand on.
    let down = ((title.size().y - note.size().y) * 0.8).floor();
    painter.galley(
        title_at + vec2(title.size().x + 8.0, down),
        note,
        theme.faint,
    );
    painter.galley(title_at, title, theme.text);
}

/// Text in lines as high as `height`, in the middle of each.
pub fn words(
    ui: &mut Ui,
    text: impl Into<String>,
    font: FontId,
    color: Color32,
    height: f32,
) -> Response {
    let text = text.into();
    let label = RichText::new(&text).font(font).line_height(Some(height));
    let (at, galley, response) = Label::new(label).layout_in_ui(ui);
    response.widget_info(|| WidgetInfo::labeled(Role::Label, ui.is_enabled(), &text));
    if ui.is_rect_visible(response.rect) {
        let color = if ui.is_enabled() {
            color
        } else {
            ui.style().visuals.disable(color)
        };
        let at = at + vec2(0.0, line_shift(&galley, height));
        ui.painter()
            .galley_with_override_text_color(at, galley, color);
    }
    response
}

/// Words in a row, which stay together: all of them go to the next line if
/// they don't fit.
pub fn words_in_row(
    ui: &mut Ui,
    text: &str,
    font: FontId,
    color: Color32,
    height: f32,
) -> Response {
    let mut job = LayoutJob::simple(text.to_owned(), font, color, ui.max_rect().width());
    for section in &mut job.sections {
        section.format.line_height = Some(height);
    }
    let galley = ui.painter().layout_job(job);
    let (rect, response) = ui.allocate_exact_size(galley.size(), Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(Role::Label, ui.is_enabled(), text));
    let at = rect.min + vec2(0.0, line_shift(&galley, height));
    ui.painter().galley(at, galley, color);
    response
}

/// A section's title with something to do about it at its other end. Says
/// whether to do it.
pub fn heading_with(ui: &mut Ui, text: &str, action: &str) -> bool {
    let theme = Theme::of(ui.ctx());
    let painter = ui.painter();
    let font = theme::medium(13.0);
    let word = painter.layout_no_wrap(action.to_owned(), font, Color32::PLACEHOLDER);
    let room = ui.available_width() - word.size().x - 32.0;
    let title = fit_text(painter, text, theme::bold(20.0), theme.text, room, 1);
    let size = vec2(ui.available_width(), HEADING);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let at = rect.right_bottom() - word.size() - vec2(0.0, 3.0);
    let id = ui.scope_id().with((text, action));
    let space = Rect::from_min_size(at, word.size()).expand(6.0);
    let response = ui.interact(space, id, Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Link, true, action));
    let from = rect.left() + title.size().x + 16.0;
    let painter = ui.painter();
    let to = (at.x - 16.0).max(from);
    painter.hline(from..=to, rect.bottom() - RULE_UP, theme.line());
    let title_at = rect.left_center() - vec2(0.0, title.size().y / 2.0);
    painter.galley(title_at, title, theme.text);
    let is_lit = response.hovered() || response.has_focus();
    painter.galley(at, word, if is_lit { theme.text } else { theme.muted });
    below_heading(ui);
    response.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

/// A section's title that ends in the name of something, underlined. Says
/// whether to go there.
pub fn heading_to(ui: &mut Ui, text: &str, name: &str) -> bool {
    const LINE_UP: f32 = 1.0;
    let theme = Theme::of(ui.ctx());
    let size = vec2(ui.available_width(), HEADING);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter();
    let font = theme::bold(20.0);
    let text = painter.layout_no_wrap(format!("{text} "), font.clone(), theme.text);
    let at = rect.left_center() - vec2(0.0, text.size().y / 2.0);
    let name_at = at + vec2(text.size().x, 0.0);
    let room = rect.right() - name_at.x - 32.0;
    let title = fit_text(painter, name, font, theme.text, room, 1);
    let space = Rect::from_min_size(name_at, title.size());
    let id = ui.scope_id().with(name);
    let response = ui.interact(space, id, Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Link, true, name));
    let is_lit = response.hovered() || response.has_focus();
    let color = if is_lit { theme.text } else { theme.strong };
    let painter = ui.painter();
    let line_y = space.bottom() - LINE_UP;
    painter.hline(space.x_range(), line_y, Stroke::new(1.0, color));
    let from = space.right() + 16.0;
    painter.hline(
        from..=rect.right().max(from),
        rect.bottom() - RULE_UP,
        theme.line(),
    );
    painter.galley(at, text, theme.text);
    painter.galley(name_at, title, theme.text);
    below_heading(ui);
    response.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

/// Words on lines this high, on at most so many of them.
pub fn paragraph(
    ui: &mut Ui,
    text: &str,
    font: FontId,
    color: Color32,
    height: f32,
    lines: usize,
) -> Response {
    let format = TextFormat::simple(font, color);
    paragraph_of(ui, [(text, format)], height, lines)
}

/// The same for words of which some are different from others.
pub fn paragraph_of<'a>(
    ui: &mut Ui,
    parts: impl IntoIterator<Item = (&'a str, TextFormat)>,
    height: f32,
    lines: usize,
) -> Response {
    let mut job = LayoutJob::default();
    for (text, format) in parts {
        let line_height = Some(height);
        let format = TextFormat {
            line_height,
            ..format
        };
        job.append(text, 0.0, format);
    }
    job.wrap = TextWrapping {
        max_width: ui.available_width(),
        max_rows: lines,
        break_anywhere: lines == 1,
        ..TextWrapping::default()
    };
    let galley = ui.painter().layout_job(job);
    let size = vec2(galley.size().x, height * galley.rows.len() as f32);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().galley(rect.min, galley, Color32::PLACEHOLDER);
    response
}

pub fn muted(ui: &mut Ui, text: impl Into<String>) -> Response {
    let theme = Theme::of(ui.ctx());
    ui.label(RichText::new(text).size(13.0).color(theme.muted))
}

/// A word or two about something, small and in their own color.
pub fn note_word(ui: &mut Ui, text: &str, color: Color32) -> Response {
    let text = RichText::new(text).font(theme::medium(12.0)).color(color);
    ui.add(egui::Label::new(text).sense(Sense::click()))
}

/// What there is instead of nothing.
pub fn empty(ui: &mut Ui, symbol: impl Into<Option<Icon>>, title: &str, text: &str) {
    let theme = Theme::of(ui.ctx());
    ui.vertical_centered(|ui| {
        ui.spacing_mut().item_spacing.y = 8.0;
        ui.add_space(56.0);
        if let Some(symbol) = symbol.into() {
            ui.label(
                icon(symbol, 28.0)
                    .font(theme::fine_icons(28.0))
                    .color(theme.faint),
            );
            ui.add_space(4.0);
        }
        words(ui, title, theme::bold(15.0), theme.text, 22.5);
        if !text.is_empty() {
            ui.scope(|ui| {
                ui.set_max_width(448.0);
                words(ui, text, theme::sans(14.0), theme.muted, 20.0);
            });
        }
        ui.add_space(8.0);
    });
}

/// What to do about there being nothing, right below that. Says whether to do
/// it.
pub fn below_empty(ui: &mut Ui, button: Button<'_>) -> bool {
    ui.add_space(-ui.spacing().item_spacing.y);
    let show = |ui: &mut Ui| button.show(ui).clicked();
    ui.vertical_centered(show).inner
}

/// What couldn't be loaded, and why. Says whether to try again.
pub fn failed(ui: &mut Ui, title: &str, why: &str, is_trying: bool) -> bool {
    empty(ui, Icon::TriangleAlert, title, why);
    let button = Button::new("Try again").with(Icon::RefreshCw);
    below_empty(ui, button.loading(is_trying))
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

/// Words already painted at `rect`, underlined under the pointer. Says whether
/// they were clicked.
pub fn underlined_link(ui: &Ui, id: impl egui::AsIdSalt, rect: Rect, color: Color32) -> bool {
    let link = ui.interact(rect, ui.scope_id().with(id), Sense::click());
    if link.hovered() {
        let line = Stroke::new(1.0, color);
        let y = rect.bottom() - 1.0;
        ui.painter().hline(rect.x_range(), y, line);
    }
    link.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

/// A word that does something when it's clicked, brighter under the pointer.
pub fn word_link(ui: &mut Ui, text: &str, font: FontId, color: Color32) -> Response {
    let painter = ui.painter();
    let words = painter.layout_no_wrap(text.to_owned(), font, Color32::PLACEHOLDER);
    let (rect, response) = ui.allocate_exact_size(words.size(), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Link, true, text));
    let is_lit = response.hovered() || response.has_focus();
    let hover = ui.ctx().animate_bool(response.id, is_lit);
    let color = color.lerp_to_gamma(Theme::of(ui.ctx()).text, hover);
    ui.painter().galley(rect.min, words, color);
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// A word with an icon before it, in a color of its own.
pub fn icon_link(ui: &mut Ui, symbol: Icon, text: &str, color: Color32) -> Response {
    const ICON: f32 = 16.0;
    const GAP: f32 = 6.0;
    let painter = ui.painter();
    let words = painter.layout_no_wrap(text.to_owned(), theme::sans(14.0), color);
    let size = vec2(ICON + GAP + words.size().x, 20.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Link, true, text));
    let hover = ui.ctx().animate_bool(response.id, response.hovered());
    let color = color.lerp_to_gamma(Theme::of(ui.ctx()).text, 0.4 * hover);
    let painter = ui.painter();
    let middle = rect.left_center();
    paint_icon(painter, middle + vec2(ICON / 2.0, 0.0), symbol, ICON, color);
    let at = middle + vec2(ICON + GAP, -words.size().y / 2.0);
    painter.galley_with_override_text_color(at, words, color);
    response.on_hover_cursor(CursorIcon::PointingHand)
}

pub fn loading(ui: &mut Ui) {
    ui.vertical_centered(|ui| {
        ui.add_space(72.0);
        spinner(ui, 20.0);
    });
}
