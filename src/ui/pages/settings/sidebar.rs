//! The settings' pages at the left, below a field to look for one setting in
//! all of them.

use std::env::consts::OS;

use egui::{CursorIcon, Key, Rect, Role, ScrollArea, Sense, Stroke, Ui, WidgetInfo, pos2, vec2};
use lucide_icons::Icon;

use super::parts::{PAGES, Page};
use super::rows::{paragraph, words_of};
use crate::ui::brand;
use crate::ui::cx::Section;
use crate::ui::theme::{self, Theme};
use crate::ui::widgets::{dropdown_of, fit_text, focus_line, icon_field, paint_fine_icon};
use crate::updates::Version;

/// How wide the names of the pages are.
const WIDTH: f32 = 224.0;

/// The title and the field, and the pages' names below them. Gives the page
/// that's chosen, if one is.
pub fn show(
    ui: &mut Ui,
    open: Option<&'static Page>,
    looked_for: &mut String,
    is_narrow: bool,
) -> Option<Section> {
    let theme = Theme::of(ui.ctx());
    paragraph(ui, "Settings", theme::bold(28.0), theme.text, 42.0);
    ui.add_space(16.0);
    let mut chosen = None;
    if is_narrow {
        search(ui, looked_for, ui.available_width());
        ui.add_space(16.0);
        let mut page = open.map_or(Section::default(), Page::first);
        let pages: Vec<_> = PAGES.iter().map(|page| (page.first(), page.name)).collect();
        if dropdown_of(ui, "page", ui.available_width(), &mut page, &pages) {
            chosen = Some(page);
        }
        return chosen;
    }
    ui.horizontal(|ui| {
        ui.add_space(2.0);
        search(ui, looked_for, WIDTH - 4.0);
    });
    ui.add_space(16.0);
    // What's below them may not fit a low window.
    let room = ui.clip_rect().bottom() - ui.cursor().top() - 48.0;
    let names = ScrollArea::vertical().max_height(room.max(100.0));
    let names = names.min_scrolled_height(room.max(100.0));
    names.show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for page in &PAGES {
            let is_open = open.is_some_and(|open| open.name == page.name);
            if name_of(ui, page, is_open) {
                chosen = Some(page.first());
            }
            ui.add_space(2.0);
        }
        ui.add_space(22.0);
        for line in [about(), "Made by simo :)".to_owned()] {
            let line = words_of(ui, &line, theme::sans(12.0), theme.faint, 16.0, WIDTH);
            let (rect, _) = ui.allocate_exact_size(line.size(), Sense::hover());
            let at = rect.min + vec2(10.0, 0.0);
            ui.painter().galley(at, line, theme.faint);
            ui.add_space(4.0);
        }
    });
    chosen
}

fn search(ui: &mut Ui, looked_for: &mut String, width: f32) {
    let field = icon_field(ui, Icon::Search, looked_for, "Search settings", width);
    let is_left = field.has_focus() || field.lost_focus();
    if is_left && ui.input(|i| i.key_pressed(Key::Escape)) {
        looked_for.clear();
    }
}

fn name_of(ui: &mut Ui, page: &Page, is_open: bool) -> bool {
    let theme = Theme::of(ui.ctx());
    let (rect, response) = ui.allocate_exact_size(vec2(WIDTH, 32.0), Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::Tab, true, is_open, page.name));
    let is_lit = is_open || response.hovered() || response.has_focus();
    let color = if is_lit { theme.text } else { theme.muted };
    let line = if is_open { theme.text } else { theme.thin };
    let painter = ui.painter();
    let x = rect.left() + 0.5;
    painter.vline(x, rect.y_range(), Stroke::new(1.0, line));
    let at = rect.left_center() + vec2(18.0, 0.0);
    paint_fine_icon(painter, at, page.icon, 16.0, color);
    let words = Rect::from_min_max(pos2(rect.left() + 36.0, rect.top()), rect.max);
    let width = words.width() - 10.0;
    let font = theme::medium(13.5);
    let name = fit_text(painter, page.name, font, color, width, 1);
    let at = words.left_center() - vec2(0.0, name.size().y / 2.0);
    painter.galley(at, name, color);
    focus_line(painter, &response);
    response.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

/// The system it runs on.
pub fn system() -> &'static str {
    match OS {
        "windows" => "Windows",
        "macos" => "macOS",
        "android" => "Android",
        _ => "Linux",
    }
}

fn about() -> String {
    let here = Version::here();
    format!("{} {} · {} · Desktop", brand::NAME, here.name(), system())
}
