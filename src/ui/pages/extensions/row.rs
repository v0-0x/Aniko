//! Extensions in columns: rows on hairlines, with what's to know of each on
//! up to four lines.

use egui::{
    Align, Color32, FontId, Layout, Rect, Response, Sense, Ui, UiBuilder, Vec2, pos2, vec2,
};
use lucide_icons::Icon;

use crate::images::extension_url;
use crate::ui::cx::Cx;
use crate::ui::theme::{self, Theme};
use crate::ui::widgets::{Hint, fit_text, paint_icon, paint_in_line, paint_picture};

/// Above what's in a row, and below it.
const EDGE: f32 = 12.0;
const ICON: f32 = 44.0;
const BESIDE: f32 = 12.0;
/// How much is left of what's off or doesn't work.
const PALE: f32 = 0.6;
/// The most lines there are for what went wrong.
const WHY_LINES: usize = 3;

pub const NAME: f32 = 24.0;
const FACTS: f32 = 22.0;
const ABOUT: f32 = 18.0;
const ABOVE_NOTES: f32 = 4.0;

/// How high a row is without notes.
pub const fn plain_height(has_about: bool) -> f32 {
    let about = if has_about { ABOUT } else { 0.0 };
    2.0 * EDGE + NAME + FACTS + about
}

/// The same with notes below, in a line this high.
pub const fn noted_height(has_about: bool, line: f32) -> f32 {
    plain_height(has_about) + ABOVE_NOTES + line
}

/// Lays rows out in as many columns as there's room for, and shows those that
/// can be seen. The ones beside each other are as high as the highest.
pub fn columns(
    ui: &mut Ui,
    count: usize,
    height: impl Fn(&Ui, usize) -> f32,
    mut show: impl FnMut(&mut Ui, usize, Rect),
) {
    const GAP: f32 = 32.0;
    let line = Theme::of(ui.ctx()).line();
    let available = ui.available_width();
    let columns = match ui.ctx().content_rect().width() {
        ..1024.0 => 1,
        1024.0..1536.0 => 2,
        _ => 3,
    };
    let width = (available - GAP * (columns - 1) as f32) / columns as f32;
    let hairline = |ui: &Ui, left: f32, width: f32, y: f32| {
        let line_at = left..=left + width;
        ui.painter().hline(line_at, y + 0.5, line);
    };
    let left = ui.cursor().left();
    if count > 0 {
        hairline(ui, left, available, ui.cursor().top());
        ui.add_space(1.0);
    }
    for first in (0..count).step_by(columns) {
        let row = first..(first + columns).min(count);
        let heights = row.clone().map(|index| height(ui, index));
        let height = heights.fold(0.0, f32::max);
        let (area, _) = ui.allocate_exact_size(vec2(available, height + 1.0), Sense::hover());
        if !ui.is_rect_visible(area) {
            continue;
        }
        for (column, index) in row.enumerate() {
            let left = left + column as f32 * (width + GAP);
            let rect = Rect::from_min_size(pos2(left, area.top()), vec2(width, height));
            hairline(ui, left, width, rect.bottom());
            show(ui, index, rect);
        }
    }
}

/// Something to know about an extension, below the rest.
pub struct Note {
    pub symbol: Option<Icon>,
    pub font: FontId,
    pub text: String,
    pub color: Color32,
    /// What it means, while it's pointed at.
    pub hint: String,
}

pub struct Row<'a> {
    pub icon: &'a str,
    pub name: &'a str,
    pub facts: Vec<String>,
    pub color: Color32,
    pub about: &'a str,
    pub notes: Vec<Note>,
    pub note_height: f32,
    /// What went wrong.
    pub why: Option<String>,
    /// It's off, or doesn't work.
    pub is_pale: bool,
}

/// What of a text goes on one line.
pub fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// How high the lines are that say what went wrong, with `width` for the row.
pub fn why_height(ui: &Ui, why: &str, width: f32) -> f32 {
    let room = width - ICON - 2.0 * BESIDE - super::installed::BUTTONS;
    let why = fit_text(
        ui.painter(),
        why,
        theme::sans(12.0),
        Color32::WHITE,
        room,
        WHY_LINES,
    );
    why.size().y
}

impl Row<'_> {
    /// Shows it with its buttons, the last of them first.
    pub fn show(
        &self,
        ui: &mut Ui,
        cx: &mut Cx<'_>,
        rect: Rect,
        add_buttons: impl FnOnce(&mut Ui, &mut Cx<'_>),
    ) -> Response {
        let theme = Theme::of(ui.ctx());
        let response = ui.interact(rect, ui.scope_id().with("row"), Sense::click());
        let layout = Layout::right_to_left(Align::Center);
        let builder = UiBuilder::new().max_rect(rect).layout(layout);
        let mut buttons = ui.new_child(builder);
        add_buttons(&mut buttons, cx);
        let right = buttons.min_rect().left() - BESIDE;

        let strength = if self.is_pale { PALE } else { 1.0 };
        let center = rect.left_center() + vec2(ICON / 2.0, 0.0);
        let icon = Rect::from_center_size(center, Vec2::splat(ICON));
        show_icon(ui, cx, icon, self.icon, strength);

        let left = icon.right() + BESIDE;
        let width = right - left;
        let painter = ui.painter();
        let why = self.why.as_ref().map(|why| {
            let font = theme::sans(12.0);
            fit_text(painter, why, font, theme.bad(), width, WHY_LINES)
        });
        let has_notes = !self.notes.is_empty() || why.is_some();
        let about = one_line(self.about);
        let mut height = plain_height(!about.is_empty()) - 2.0 * EDGE;
        if has_notes {
            let why = why.as_ref().map_or(0.0, |why| why.size().y);
            height += ABOVE_NOTES + self.note_height.max(why);
        }
        let mut at = pos2(left, rect.center().y - height / 2.0);
        let line = |at, height, text: &str, font, color| {
            paint_in_line(painter, at, height, text, font, color, width)
        };
        let color = theme.text.gamma_multiply(strength);
        line(at, NAME, self.name, theme::medium(16.0), color);
        at.y += NAME + 2.0;
        let facts = self.facts.iter().filter(|fact| !fact.is_empty());
        let facts = facts.map(String::as_str).collect::<Vec<_>>().join(" · ");
        line(at, FACTS - 2.0, &facts, theme::sans(14.0), self.color);
        at.y += FACTS;
        if !about.is_empty() {
            let font = theme::sans(12.0);
            let shown = line(at, ABOUT - 2.0, &about, font, theme.faint);
            let id = response.id.with("about");
            ui.interact(shown, id, Sense::hover()).hint(self.about);
            at.y += ABOUT;
        }
        at.y += ABOVE_NOTES - 2.0;
        for (index, note) in self.notes.iter().enumerate() {
            let shown = self.show_note(ui, note, at, right - at.x);
            let id = response.id.with(("note", index));
            if !note.hint.is_empty() {
                ui.interact(shown, id, Sense::hover()).hint(&note.hint);
            }
            at.x = shown.right() + BESIDE;
        }
        if let Some(why) = why {
            let color = theme.bad();
            ui.painter().galley(at, why, color);
        }
        response
    }

    fn show_note(&self, ui: &Ui, note: &Note, at: egui::Pos2, width: f32) -> Rect {
        const SYMBOL: f32 = 12.0;
        let painter = ui.painter();
        let mut text_at = at;
        if let Some(symbol) = note.symbol {
            let center = at + vec2(SYMBOL / 2.0, self.note_height / 2.0);
            paint_icon(painter, center, symbol, SYMBOL, note.color);
            text_at.x += SYMBOL + 4.0;
        }
        let (height, room) = (self.note_height, width - (text_at.x - at.x));
        let font = note.font.clone();
        let shown = paint_in_line(painter, text_at, height, &note.text, font, note.color, room);
        shown.with_min_x(at.x)
    }
}

/// An extension's icon, or what stands for one.
fn show_icon(ui: &Ui, cx: &mut Cx<'_>, rect: Rect, url: &str, strength: f32) {
    const CORNERS: f32 = 8.0;
    let theme = Theme::of(ui.ctx());
    let url = (!url.is_empty()).then(|| extension_url(url));
    let mut is_there = |url: &String| cx.images.get(ui.ctx(), url, rect.width()).is_some();
    if let Some(url) = url.filter(|url| is_there(url)) {
        paint_picture(ui, cx.images, &url, rect, CORNERS, strength);
    } else {
        let ground = theme.ink(0.06 * strength);
        ui.painter().rect_filled(rect, CORNERS, ground);
        let color = theme.muted.gamma_multiply(strength);
        paint_icon(ui.painter(), rect.center(), Icon::Puzzle, 20.0, color);
    }
}
