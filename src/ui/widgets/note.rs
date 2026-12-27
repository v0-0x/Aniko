//! Something to know or to answer, in a box of its own above a page.

use egui::{
    Align, Color32, Frame, Layout, Margin, Rect, RichText, Ui, UiBuilder, Vec2, pos2, vec2,
};
use lucide_icons::Icon;

use super::buttons::{Button, Look, Size};
use super::paint::{paint_fine_icon, paint_spinner};
use super::words::paragraph;
use crate::ui::theme::{self, Theme};

/// Between what's in it and its line.
const SIDE: f32 = 20.0;
const ABOVE: f32 = 16.0;
const ICON: f32 = 20.0;
/// How high its buttons are.
const BUTTONS: f32 = 32.0;

pub struct Note<'a> {
    /// `None` while something is under way.
    symbol: Option<Icon>,
    color: Color32,
    title: &'a str,
    text: &'a str,
}

impl<'a> Note<'a> {
    pub fn new(symbol: impl Into<Option<Icon>>, color: Color32, title: &'a str) -> Self {
        Self {
            symbol: symbol.into(),
            color,
            title,
            text: "",
        }
    }

    pub fn text(self, text: &'a str) -> Self {
        Self { text, ..self }
    }

    /// Shows it with its buttons, the last of them first, and what's below a
    /// line in it, if anything is.
    pub fn show(self, ui: &mut Ui, buttons: impl FnOnce(&mut Ui), below: Option<Below<'_>>) {
        let theme = Theme::of(ui.ctx());
        let frame = Frame::new().stroke(theme.line()).corner_radius(12);
        frame.show(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let font = theme::medium(16.0);
            self.show_head(ui, (font, theme.text, 24.0), buttons);
            if let Some(below) = below {
                show_below(ui, below);
            }
        });
    }

    /// The same for something that's missing, in the color of its icon.
    pub fn show_missing(
        self,
        ui: &mut Ui,
        buttons: impl FnOnce(&mut Ui),
        below: Option<Below<'_>>,
    ) {
        let theme = Theme::of(ui.ctx());
        let line = theme.word(0xb4_53_09, 0xfb_bf_24).gamma_multiply(0.45);
        let frame = Frame::new()
            .stroke((1.0, line))
            .corner_radius(theme::RADIUS);
        frame.show(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let color = theme.word(0x92_40_0e, 0xfd_e6_8a);
            self.show_head(ui, (theme::semibold(14.0), color, 20.0), buttons);
            if let Some(below) = below {
                show_below(ui, below);
            }
        });
    }

    fn show_head(
        &self,
        ui: &mut Ui,
        (font, color, height): (egui::FontId, Color32, f32),
        buttons: impl FnOnce(&mut Ui),
    ) {
        let theme = Theme::of(ui.ctx());
        let text_height = if self.text.is_empty() { 0.0 } else { 22.0 };
        let width = ui.available_width();
        let at = ui.cursor().min + vec2(SIDE, ABOVE);
        let size = vec2(width - 2.0 * SIDE, (height + text_height).max(BUTTONS));
        let head = Rect::from_min_size(at, size);
        let mut at_end = ui.new_child(
            UiBuilder::new()
                .id_salt("buttons")
                .max_rect(head)
                .layout(Layout::right_to_left(Align::Center)),
        );
        at_end.spacing_mut().item_spacing.x = 8.0;
        buttons(&mut at_end);
        let end = at_end.cursor().right();

        let middle = pos2(head.left() + ICON / 2.0, head.center().y);
        if let Some(symbol) = self.symbol {
            paint_fine_icon(ui.painter(), middle, symbol, ICON, self.color);
        } else {
            let space = Rect::from_center_size(middle, Vec2::splat(ICON));
            paint_spinner(ui.painter(), space, self.color);
        }
        let from = head.center().y - (height + text_height) / 2.0;
        let words = Rect::from_min_max(
            pos2(head.left() + ICON + 16.0, from),
            pos2(end - 8.0, head.bottom()),
        );
        let builder = UiBuilder::new().id_salt("words").max_rect(words);
        let mut words = ui.new_child(builder);
        paragraph(&mut words, self.title, font, color, height, 2);
        if !self.text.is_empty() {
            words.add_space(2.0);
            let font = theme::sans(14.0);
            paragraph(&mut words, self.text, font, theme.muted, 20.0, usize::MAX);
        }
        let bottom = words.min_rect().bottom().max(head.bottom());
        ui.allocate_space(vec2(width, bottom - at.y + 2.0 * ABOVE));
    }
}

/// What's below a line in one of them.
pub type Below<'a> = &'a mut dyn FnMut(&mut Ui);

fn show_below(ui: &mut Ui, below: Below<'_>) {
    let line = Theme::of(ui.ctx()).line();
    let top = ui.cursor().top();
    ui.painter().hline(ui.max_rect().x_range(), top, line);
    let margin = Margin::symmetric(SIDE as i8, ABOVE as i8);
    Frame::new().inner_margin(margin).show(ui, |ui| {
        ui.set_width(ui.available_width());
        below(ui);
    });
}

/// Something to run in a terminal, with a button to copy it.
pub fn command_line(ui: &mut Ui, command: &str) {
    const HEIGHT: f32 = 40.0;
    let width = ui.available_width();
    let layout = Layout::right_to_left(Align::Center);
    let line = ui.allocate_ui_with_layout(vec2(width, HEIGHT), layout, |ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let copy = Button::new("Copy").with(Icon::Copy).look(Look::Quiet);
        if copy.size(Size::Tiny).show(ui).clicked() {
            ui.copy_text(command.to_owned());
        }
        let left = Layout::left_to_right(Align::Center);
        ui.with_layout(left, |ui| {
            let command = RichText::new(command).font(theme::mono(12.0));
            ui.add(egui::Label::new(command).truncate().selectable(true));
        });
    });
    let rect = line.response.rect;
    let stroke = (1.0, Theme::of(ui.ctx()).strong);
    ui.painter().hline(rect.x_range(), rect.bottom(), stroke);
}
