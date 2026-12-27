//! Words of which one is chosen, and a page's sections.

use egui::{Color32, CursorIcon, Rect, Response, Role, Sense, Ui, WidgetInfo, pos2, vec2};
use lucide_icons::Icon;

use super::buttons::{Size, focus_line};
use super::paint::paint_icon;
use crate::ui::theme::{self, RADIUS, Theme};

/// Words of which one is chosen. Says whether another one is now.
pub fn choices<T: PartialEq + Clone>(ui: &mut Ui, chosen: &mut T, options: &[(T, &str)]) -> bool {
    let options = options.iter().map(|(option, name)| (option, *name, None));
    chips_of(ui, chosen, options)
}

/// The same with how many things each has.
pub fn chips<T: PartialEq + Clone>(
    ui: &mut Ui,
    chosen: &mut T,
    options: &[(T, &str, Option<usize>)],
) -> bool {
    let options = options
        .iter()
        .map(|(option, name, count)| (option, *name, *count));
    chips_of(ui, chosen, options)
}

fn chips_of<'a, T: PartialEq + Clone + 'a>(
    ui: &mut Ui,
    chosen: &mut T,
    options: impl DoubleEndedIterator<Item = (&'a T, &'a str, Option<usize>)>,
) -> bool {
    // In the same order in a row that starts from the right.
    let options: Vec<_> = if ui.layout().prefer_right_to_left() {
        options.rev().collect()
    } else {
        options.collect()
    };
    let mut changed = false;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        for (option, name, count) in options {
            let is_chosen = chosen == option;
            if chip(ui, is_chosen, name, count).clicked() && !is_chosen {
                *chosen = option.clone();
                changed = true;
            }
        }
    });
    changed
}

/// One of them.
pub fn chip(ui: &mut Ui, is_on: bool, name: &str, count: Option<usize>) -> Response {
    let chip = Chip {
        count,
        ..Chip::new(name)
    };
    chip.show(ui, is_on)
}

/// The same with a little more around it, for what a whole page is about.
pub fn wide_chip(ui: &mut Ui, is_on: bool, name: &str) -> bool {
    let chip = Chip {
        padding: Some(14.0),
        ..Chip::new(name)
    };
    chip.show(ui, is_on).clicked() && !is_on
}

/// One of them, with everything it can have.
pub struct Chip<'a> {
    name: &'a str,
    symbol: Option<Icon>,
    count: Option<usize>,
    size: Size,
    padding: Option<f32>,
}

impl<'a> Chip<'a> {
    pub fn new(name: &'a str) -> Self {
        Self {
            name,
            symbol: None,
            count: None,
            size: Size::Small,
            padding: None,
        }
    }

    pub fn with(self, symbol: Icon) -> Self {
        let symbol = Some(symbol);
        Self { symbol, ..self }
    }

    pub fn size(self, size: Size) -> Self {
        Self { size, ..self }
    }

    pub fn show(self, ui: &mut Ui, is_on: bool) -> Response {
        const ICON: f32 = 14.0;
        const GAP: f32 = 6.0;
        let theme = Theme::of(ui.ctx());
        let (height, padding, font) = match self.size {
            Size::Tiny => (28.0, 10.0, 12.0),
            Size::Small => (32.0, 12.0, 13.0),
            Size::Usual | Size::Large | Size::Fine => (36.0, 12.0, 13.0),
        };
        let padding = self.padding.unwrap_or(padding);
        let lay_out = |text: String, font| {
            ui.painter()
                .layout_no_wrap(text, font, Color32::PLACEHOLDER)
        };
        let text = lay_out(self.name.to_owned(), theme::medium(font));
        let count = self
            .count
            .map(|n| lay_out(n.to_string(), theme::medium(10.0)));
        let count_width = count.as_ref().map_or(0.0, |count| count.size().x + GAP);
        let icon_width = self.symbol.map_or(0.0, |_| ICON + GAP);
        let width = icon_width + text.size().x + count_width + 2.0 * padding;
        let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click());
        response.widget_info(|| WidgetInfo::selected(Role::Button, true, is_on, self.name));
        let hover = ui.ctx().animate_bool(response.id, response.hovered());
        let ground = if is_on { 0.12 } else { 0.08 * hover };
        let painter = ui.painter();
        painter.rect_filled(rect, RADIUS, theme.ink(ground));
        focus_line(painter, &response);
        let color = if is_on {
            theme.text
        } else {
            theme.muted.lerp_to_gamma(theme.text, hover)
        };
        let mut at = pos2(rect.left() + padding, rect.center().y);
        if let Some(symbol) = self.symbol {
            paint_icon(painter, at + vec2(ICON / 2.0, 0.0), symbol, ICON, color);
            at.x += icon_width;
        }
        if let Some(count) = count {
            let at = at + vec2(text.size().x + GAP, -count.size().y / 2.0);
            painter.galley(at, count, if is_on { theme.muted } else { theme.faint });
        }
        painter.galley(at - vec2(0.0, text.size().y / 2.0), text, color);
        response.on_hover_cursor(CursorIcon::PointingHand)
    }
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
    tab_of(ui, is_open, None, label, count)
}

/// The same with an icon before its words.
pub fn icon_tab(ui: &mut Ui, is_open: bool, symbol: Icon, label: &str) -> bool {
    tab_of(ui, is_open, Some(symbol), label, None)
}

fn tab_of(
    ui: &mut Ui,
    is_open: bool,
    symbol: Option<Icon>,
    label: &str,
    count: Option<usize>,
) -> bool {
    let theme = Theme::of(ui.ctx());
    let font = theme::medium(14.0);
    let text = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font, Color32::PLACEHOLDER);
    let count = count.map(|n| {
        let font = theme::sans(14.0);
        ui.painter()
            .layout_no_wrap(n.to_string(), font, theme.faint)
    });
    let count_width = count.as_ref().map_or(0.0, |c| c.size().x + 8.0);
    let icon_width = if symbol.is_some() { 24.0 } else { 0.0 };
    let size = vec2(icon_width + text.size().x + count_width, 40.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::Tab, true, is_open, label));
    let color = if is_open || response.hovered() {
        theme.text
    } else {
        theme.muted
    };
    let painter = ui.painter();
    if let Some(symbol) = symbol {
        let at = rect.left_center() + vec2(8.0, 1.0);
        paint_icon(painter, at, symbol, 16.0, color);
    }
    let left_center = rect.left_center() + vec2(icon_width, 0.0);
    let count_at = left_center + vec2(text.size().x + 8.0, 0.0);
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
