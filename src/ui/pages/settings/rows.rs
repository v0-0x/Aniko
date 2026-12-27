//! Settings in rows: what one is called and does, and how it's set beside or
//! below that.

use std::sync::Arc;

use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{Align, Color32, FontId, Galley, Layout, Rect, Response, Sense, Ui, UiBuilder, vec2};

use super::looking;
use crate::ui::theme::{self, Theme};
use crate::ui::widgets::switch;

/// Above and below what's in a row.
const PADDING: f32 = 14.0;
/// Between what a setting is called and how it's set.
const GAP: f32 = 24.0;
/// How narrow what it's called gets at least.
const NARROWEST: f32 = 150.0;

/// Text on lines this high, at most `width` wide.
pub fn words_of(
    ui: &Ui,
    text: &str,
    font: FontId,
    color: Color32,
    line_height: f32,
    width: f32,
) -> Arc<Galley> {
    let format = TextFormat {
        line_height: Some(line_height),
        ..TextFormat::simple(font, color)
    };
    lay_out(ui, [(text, format)], width)
}

fn lay_out<'a>(
    ui: &Ui,
    parts: impl IntoIterator<Item = (&'a str, TextFormat)>,
    width: f32,
) -> Arc<Galley> {
    let mut job = LayoutJob::default();
    for (text, format) in parts {
        job.append(text, 0.0, format);
    }
    job.wrap = TextWrapping::wrap_at_width(width.max(NARROWEST));
    ui.painter().layout_job(job)
}

/// Such text, below what's there.
pub fn paragraph(ui: &mut Ui, text: &str, font: FontId, color: Color32, line_height: f32) {
    let galley = words_of(ui, text, font, color, line_height, ui.available_width());
    let (rect, _) = ui.allocate_exact_size(galley.size(), Sense::hover());
    ui.painter().galley(rect.min, galley, color);
}

/// A setting.
#[derive(Clone, Copy)]
pub struct Row<'a> {
    name: &'a str,
    help: &'a str,
    /// Some of those that stand out.
    marked: &'a str,
    /// Other words it's found by.
    words: &'a str,
    /// What it's told from others by, where its name changes.
    id: Option<&'a str>,
    /// A word after its name, in its color.
    badge: Option<(&'a str, Color32)>,
    /// One before its name.
    dot: Option<Color32>,
    /// Its name stands out though it's small.
    is_strong: bool,
    /// One of several that go with something: smaller, with no line.
    is_small: bool,
}

impl<'a> Row<'a> {
    pub fn new(name: &'a str) -> Self {
        Self {
            name,
            help: "",
            marked: "",
            words: "",
            id: None,
            badge: None,
            dot: None,
            is_strong: false,
            is_small: false,
        }
    }

    pub fn help(self, help: &'a str) -> Self {
        Self { help, ..self }
    }

    /// With what stands out of what it does.
    pub fn marked(self, marked: &'a str) -> Self {
        Self { marked, ..self }
    }

    pub fn words(self, words: &'a str) -> Self {
        Self { words, ..self }
    }

    pub fn id(self, id: &'a str) -> Self {
        let id = Some(id);
        Self { id, ..self }
    }

    pub fn badge(self, badge: Option<(&'a str, Color32)>) -> Self {
        Self { badge, ..self }
    }

    pub fn strong(self) -> Self {
        let is_strong = true;
        Self { is_strong, ..self }
    }

    pub fn dot(self, color: Color32) -> Self {
        let dot = Some(color);
        Self { dot, ..self }
    }

    /// With how it's set at its right, the last of that first.
    pub fn beside(self, ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
        if looking::shows(ui, &[self.name, self.help, self.words]) {
            ui.push_id(self.id.unwrap_or(self.name), |ui| {
                ui.add_space(PADDING);
                self.show(ui, add);
                ui.add_space(PADDING);
            });
        }
    }

    /// The same for one that goes with something else, which shows already.
    pub fn small(self, ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
        let row = Self {
            is_small: true,
            ..self
        };
        ui.push_id(self.id.unwrap_or(self.name), |ui| row.show(ui, add));
    }

    /// With how it's set below its name, as wide as the page.
    pub fn below(self, ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
        if !looking::shows(ui, &[self.name, self.help, self.words]) {
            return;
        }
        let theme = Theme::of(ui.ctx());
        ui.push_id(self.id.unwrap_or(self.name), |ui| {
            ui.add_space(PADDING);
            paragraph(ui, self.name, theme::medium(14.0), theme.text, 20.0);
            ui.add_space(8.0);
            ui.scope(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                add(ui);
            });
            if !self.help.is_empty() {
                ui.add_space(8.0);
                paragraph(ui, self.help, theme::sans(12.5), theme.muted, 17.2);
            }
            ui.add_space(PADDING);
        });
    }

    fn show(&self, ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
        let theme = Theme::of(ui.ctx());
        let (help_font, help_height, help_color) = if self.is_small {
            (theme::sans(12.0), 16.0, theme.faint)
        } else {
            (theme::sans(12.5), 17.2, theme.muted)
        };
        let font = if self.is_small && !self.is_strong {
            theme::sans(14.0)
        } else {
            theme::medium(14.0)
        };
        // How large the control is, is only known once it's there: this is
        // from the last time.
        let id = ui.scope_id().with("control size");
        let known = ui.data(|d| d.get_temp::<egui::Vec2>(id));
        let control = known.unwrap_or(vec2(180.0, 20.0));
        let whole = ui.available_rect_before_wrap();
        let width = (whole.width() - control.x - GAP).max(NARROWEST);

        let badge = self.badge.map(|(text, color)| {
            let badge = words_of(ui, text, theme::medium(12.0), color, 20.0, width);
            (badge, color)
        });
        let badge_width = badge.as_ref().map_or(0.0, |(b, _)| b.size().x + 8.0);
        let left = if self.dot.is_some() { 16.0 } else { 0.0 };
        let name_width = width - badge_width - left;
        let name = words_of(ui, self.name, font, theme.text, 20.0, name_width);
        let help = (!self.help.is_empty()).then(|| {
            let plain = TextFormat {
                line_height: Some(help_height),
                ..TextFormat::simple(help_font, help_color)
            };
            let bold = TextFormat {
                font_id: theme::semibold(plain.font_id.size),
                ..plain.clone()
            };
            let split = self.help.split_once(self.marked);
            let (before, after) = split.unwrap_or(("", self.help));
            let marked = if split.is_some() { self.marked } else { "" };
            let parts = [(before, plain.clone()), (marked, bold), (after, plain)];
            lay_out(ui, parts, width)
        });
        let help_room = help.as_ref().map_or(0.0, |help| help.size().y + 2.0);
        let words_height = name.size().y + help_room;

        let height = words_height.max(control.y);
        let size = vec2(whole.width(), height);
        let (row, _) = ui.allocate_exact_size(size, Sense::hover());
        let at = row.left_center() - vec2(0.0, words_height / 2.0);
        let painter = ui.painter();
        if let Some(color) = self.dot {
            painter.circle_filled(at + vec2(4.0, 10.0), 4.0, color);
        }
        if let Some((badge, color)) = badge {
            let after = left + name.size().x + 8.0;
            painter.galley(at + vec2(after, 0.0), badge, color);
        }
        let below = at + vec2(0.0, name.size().y + 2.0);
        painter.galley(at + vec2(left, 0.0), name, theme.text);
        if let Some(help) = help {
            painter.galley(below, help, help_color);
        }

        let space = Rect::from_min_max(row.min + vec2(NARROWEST + GAP, 0.0), row.max);
        let builder = UiBuilder::new()
            .id_salt("control")
            .max_rect(space)
            .layout(Layout::right_to_left(Align::Center));
        let mut beside = ui.new_child(builder);
        beside.spacing_mut().item_spacing = vec2(8.0, 8.0);
        add(&mut beside);
        let used = beside.min_rect().size();
        if (used - control).abs().max_elem() > 0.5 {
            ui.data_mut(|d| d.insert_temp(id, used));
            ui.ctx()
                .request_discard("a setting's control has another size");
        }
    }
}

pub fn setting(ui: &mut Ui, name: &str, help: &str, add: impl FnOnce(&mut Ui)) {
    Row::new(name).help(help).beside(ui, add);
}

pub fn setting_below(ui: &mut Ui, name: &str, help: &str, add: impl FnOnce(&mut Ui)) {
    Row::new(name).help(help).below(ui, add);
}

/// Says whether it was switched.
pub fn toggle(ui: &mut Ui, name: &str, help: &str, on: &mut bool) -> bool {
    let mut is_switched = false;
    setting(ui, name, help, |ui| is_switched = switch(ui, on).changed());
    is_switched
}

/// The color of a sentence that warns of something.
pub fn careful(theme: Theme) -> Color32 {
    theme.word(0x92_40_0e, 0xfd_e6_8a).gamma_multiply(0.8)
}

/// Words among the rows that aren't a setting.
pub fn note(ui: &mut Ui, text: &str, color: Color32) {
    if !looking::is_partial(ui) && looking::shows(ui, &[]) {
        ui.add_space(PADDING);
        paragraph(ui, text, theme::sans(12.0), color, 16.0);
        ui.add_space(PADDING);
    }
}

/// How something is, in a word.
pub fn status(ui: &mut Ui, text: &str, color: Color32) -> Response {
    let words = words_of(ui, text, theme::medium(12.0), color, 20.0, f32::INFINITY);
    let (rect, response) = ui.allocate_exact_size(words.size(), Sense::hover());
    ui.painter().galley(rect.min, words, color);
    response
}

/// What was found, in green, or that it wasn't.
pub fn found(ui: &mut Ui, name: &str, is_found: bool) -> Response {
    let theme = Theme::of(ui.ctx());
    if is_found {
        status(ui, &format!("{name} found"), theme.good())
    } else {
        status(ui, &format!("{name} not found"), theme.bad())
    }
}

/// A command, a path or the like, on a ground of its own.
pub fn code(ui: &mut Ui, text: &str) -> Response {
    let theme = Theme::of(ui.ctx());
    let ground = if theme.is_light {
        theme.ink(0.06)
    } else {
        Color32::from_black_alpha(77)
    };
    let frame = egui::Frame::new()
        .fill(ground)
        .corner_radius(4)
        .inner_margin(egui::Margin::symmetric(6, 2));
    let shown = frame.show(ui, |ui| {
        let text = egui::RichText::new(text).font(theme::mono(12.0));
        ui.add(egui::Label::new(text).truncate());
    });
    shown.response
}
