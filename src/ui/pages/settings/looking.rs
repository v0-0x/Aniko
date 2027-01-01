//! Which settings show: all of an open page's, or those that have every word
//! that's looked for. Headings wait for the first setting below them.

use std::sync::Arc;

use egui::{CornerRadius, CursorIcon, Id, Rect, Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo};
use lucide_icons::Icon;

use super::parts::Part;
use super::rows::{paragraph, words_of};
use crate::ui::theme::{self, Theme};
use crate::ui::widgets::{ease, paint_icon};

/// How far a card's rows are from its sides, its line included.
const INSET: f32 = 17.0;

#[derive(Clone, Default)]
struct Looking {
    words: Arc<[String]>,
    /// Shows everything, as what it's in has the words.
    has_all: bool,
    /// The part whose name is still to be shown, and whether it's the first.
    part: Option<(&'static Part, bool)>,
    /// Its name was clicked.
    is_opened: bool,
    group: Option<Group>,
    /// How many groups of the part show already, and rows of the group.
    groups: usize,
    rows: usize,
    found: usize,
}

#[derive(Clone)]
struct Group {
    title: String,
    about: String,
    has_all: bool,
    is_shown: bool,
    /// Where the card around it begins, if there's one.
    card: Option<f32>,
}

fn id() -> Id {
    Id::unique("looking for a setting")
}

fn state(ui: &Ui) -> Looking {
    ui.data(|d| d.get_temp(id())).unwrap_or_default()
}

fn keep(ui: &Ui, state: Looking) {
    ui.data_mut(|d| d.insert_temp(id(), state));
}

/// The words of what was typed.
pub fn words(text: &str) -> Arc<[String]> {
    split(text).collect()
}

fn split(text: &str) -> impl Iterator<Item = String> + '_ {
    let words = text.split(|letter: char| !letter.is_alphanumeric());
    words.filter(|word| !word.is_empty()).map(str::to_lowercase)
}

/// Whether each word begins one of these texts' words.
fn has_all(texts: &[&str], words: &[String]) -> bool {
    if words.is_empty() {
        return true;
    }
    let there: Vec<_> = texts.iter().copied().flat_map(split).collect();
    let is_there = |word: &String| there.iter().any(|other| other.starts_with(word));
    words.iter().all(is_there)
}

/// Shows all of a page's part.
pub fn all(ui: &mut Ui, show: impl FnOnce(&mut Ui)) {
    keep(ui, Looking::default());
    show(ui);
    keep(ui, Looking::default());
}

/// What was found in a part.
pub struct Found {
    pub is_any: bool,
    /// Whether to go to it.
    pub is_opened: bool,
}

/// Shows what a part has of these words: all of it, if none of its settings
/// has them but its own name.
pub fn part(
    ui: &mut Ui,
    part: &'static Part,
    words: &Arc<[String]>,
    is_first: bool,
    mut show: impl FnMut(&mut Ui),
) -> Found {
    let mut look = |ui: &mut Ui, has_all| {
        let looking = Looking {
            words: Arc::clone(words),
            has_all,
            part: Some((part, is_first)),
            ..Looking::default()
        };
        keep(ui, looking);
        ui.push_id(part.name, |ui| show(ui));
        let looking = state(ui);
        keep(ui, Looking::default());
        looking
    };
    let mut looked = look(ui, false);
    if looked.found == 0 && has_all(&[part.name, part.about, part.words], words) {
        looked = look(ui, true);
    }
    Found {
        is_any: looked.found > 0,
        is_opened: looked.is_opened,
    }
}

/// Whether something is looked for, and not all is shown for it.
pub fn is_partial(ui: &Ui) -> bool {
    let state = state(ui);
    let is_group_all = state.group.is_some_and(|group| group.has_all);
    !state.words.is_empty() && !state.has_all && !is_group_all
}

/// Settings below one heading, with a line between them.
pub fn group(ui: &mut Ui, title: &str, about: &str, add: impl FnOnce(&mut Ui)) {
    let mut state = state(ui);
    state.rows = 0;
    state.group = Some(Group {
        title: title.to_owned(),
        about: about.to_owned(),
        has_all: !state.words.is_empty() && has_all(&[title, about], &state.words),
        is_shown: false,
        card: None,
    });
    keep(ui, state);
    ui.push_id(title, add);
    end_group(ui);
}

/// Settings in a card that's folded until it's opened, or something in it is
/// looked for.
pub fn folded(ui: &mut Ui, title: &str, add: impl FnOnce(&mut Ui)) {
    let mut now = state(ui);
    let id = Id::unique(("unfolded", title));
    let is_looking = !now.words.is_empty();
    let mut is_open = is_looking || ui.data(|d| d.get_temp(id)).unwrap_or(false);
    now.rows = 0;
    now.group = Some(Group {
        title: title.to_owned(),
        about: String::new(),
        has_all: is_looking && has_all(&[title], &now.words),
        is_shown: false,
        card: Some(0.0),
    });
    keep(ui, now);
    let margin = egui::Margin::symmetric(INSET as i8, 0);
    egui::Frame::new().inner_margin(margin).show(ui, |ui| {
        ui.set_width(ui.available_width());
        if !is_looking {
            let mut now = state(ui);
            let is_clicked = show_headings(ui, &mut now, is_open);
            keep(ui, now);
            if is_clicked {
                is_open = !is_open;
                ui.data_mut(|d| d.insert_temp(id, is_open));
            }
        }
        if is_open {
            ui.push_id(title, add);
        }
    });
    end_group(ui);
}

fn end_group(ui: &mut Ui) {
    let mut state = state(ui);
    let group = state.group.take();
    if let Some(group) = group.filter(|group| group.is_shown) {
        state.groups += 1;
        if let Some(top) = group.card {
            let width = ui.max_rect().x_range();
            let card = Rect::from_x_y_ranges(width, top..=ui.cursor().top());
            let line = Theme::of(ui.ctx()).line();
            let round = CornerRadius::same(12);
            ui.painter()
                .rect_stroke(card, round, line, StrokeKind::Inside);
        }
    }
    keep(ui, state);
}

/// Whether to show a setting of these texts, below its group's line or the
/// one between it and the last.
pub fn shows(ui: &mut Ui, texts: &[&str]) -> bool {
    let mut now = state(ui);
    let is_group_all = now.group.as_ref().is_some_and(|group| group.has_all);
    if !now.has_all && !is_group_all && !has_all(texts, &now.words) {
        return false;
    }
    show_headings(ui, &mut now, true);
    if let Some(group) = &now.group {
        let theme = Theme::of(ui.ctx());
        let is_card = group.card.is_some();
        let color = if now.rows == 0 && !is_card {
            theme.strong
        } else {
            theme.thin
        };
        let sides = if is_card { INSET - 1.0 } else { 0.0 };
        let width = ui.max_rect().x_range().expand(sides);
        let line = Stroke::new(1.0, color);
        ui.painter().hline(width, ui.cursor().top() + 0.5, line);
        ui.add_space(1.0);
    } else {
        now.groups += 1;
    }
    now.rows += 1;
    now.found += 1;
    keep(ui, now);
    true
}

/// The names of the part and the group that are still to be shown. Says
/// whether the group's was clicked, if that folds it.
fn show_headings(ui: &mut Ui, now: &mut Looking, is_open: bool) -> bool {
    let is_looking = !now.words.is_empty();
    if let Some((part, is_first)) = now.part.take() {
        if !is_first {
            ui.add_space(40.0);
        }
        now.is_opened = part_name(ui, part);
        ui.add_space(16.0);
    }
    let is_new = now.group.as_ref().is_none_or(|group| !group.is_shown);
    if is_new && now.groups > 0 {
        ui.add_space(if is_looking { 24.0 } else { 32.0 });
    }
    let Some(group) = now.group.as_mut().filter(|group| !group.is_shown) else {
        return false;
    };
    group.is_shown = true;
    if group.card.is_some() {
        group.card = Some(ui.cursor().top());
        return card_name(ui, &group.title, is_open);
    }
    let theme = Theme::of(ui.ctx());
    paragraph(ui, &group.title, theme::bold(12.0), theme.muted, 18.0);
    if group.about.is_empty() {
        ui.add_space(8.0);
    } else {
        ui.add_space(6.0);
        paragraph(ui, &group.about, theme::sans(13.0), theme.muted, 19.5);
        ui.add_space(12.0);
    }
    false
}

/// A part's name above what was found in it. Says whether to go there.
fn part_name(ui: &mut Ui, part: &Part) -> bool {
    let theme = Theme::of(ui.ctx());
    let width = ui.available_width() - 48.0;
    let name = words_of(ui, part.name, theme::bold(18.0), theme.text, 28.0, width);
    let size = egui::vec2(name.size().x + 48.0, 28.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Link, true, part.name));
    let painter = ui.painter();
    let middle = rect.left_center();
    let at = middle + egui::vec2(8.0, 0.0);
    paint_icon(painter, at, part.icon, 16.0, theme.muted);
    let words = Rect::from_min_size(rect.min + egui::vec2(24.0, 0.0), name.size());
    if response.hovered() || response.has_focus() {
        let line = Stroke::new(1.0, theme.text);
        painter.hline(words.x_range(), words.bottom() - 4.0, line);
    }
    painter.galley(words.min, name, theme.text);
    let at = middle + egui::vec2(size.x - 8.0, 0.0);
    paint_icon(painter, at, Icon::ChevronRight, 16.0, theme.faint);
    response.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

/// The name of a card that folds. Says whether it was clicked.
fn card_name(ui: &mut Ui, title: &str, is_open: bool) -> bool {
    let theme = Theme::of(ui.ctx());
    ui.add_space(1.0);
    let size = egui::vec2(ui.available_width(), 50.5);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let whole = rect.expand2(egui::vec2(INSET - 1.0, 0.0));
    let response = ui.interact(whole, ui.scope_id().with("fold"), Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::Button, true, is_open, title));
    let font = theme::medium(15.0);
    let name = words_of(ui, title, font, theme.text, 22.5, rect.width() - 24.0);
    let at = rect.left_center() - egui::vec2(0.0, name.size().y / 2.0);
    ui.painter().galley(at, name, theme.text);
    let at = rect.right_center() - egui::vec2(8.0, 0.0);
    turning_arrow(ui, &response, at, is_open);
    response.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

/// An arrow that points down, and up once what's below it is open.
pub fn turning_arrow(ui: &Ui, response: &egui::Response, at: egui::Pos2, is_open: bool) {
    let theme = Theme::of(ui.ctx());
    let id = response.id.with("arrow");
    let turned = ease(ui.ctx().animate_bool_with_time(id, is_open, 0.2));
    let wide = 4.0;
    let tall = 2.0 * (1.0 - 2.0 * turned);
    let points = [
        at + egui::vec2(-wide, -tall),
        at + egui::vec2(0.0, tall),
        at + egui::vec2(wide, -tall),
    ];
    let line = Stroke::new(1.33, theme.muted);
    ui.painter().line(points.to_vec(), line);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_by_every_word() {
        let looked_for = words(" Skip  OPEN");
        assert!(has_all(&["Skip openings"], &looked_for));
        assert!(!has_all(&["Skip endings"], &looked_for));
        assert!(has_all(&["anything"], &[]));
        assert!(has_all(&["skip", "The opening"], &looked_for));
    }

    #[test]
    fn a_word_is_found_by_its_start() {
        assert!(has_all(&["Port"], &words("port")));
        assert!(!has_all(&["Import"], &words("port")));
        assert!(has_all(&["ani-cli not found"], &words("ani-cli")));
    }
}
