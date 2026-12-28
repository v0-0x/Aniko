//! Something to answer or to look at before going on, over everything else.

use egui::{
    Align, Context, CornerRadius, Frame, Id, Layout, Margin, Modal, ModalResponse, Popup, Rect,
    ScrollArea, Stroke, Ui, UiBuilder, Vec2, vec2,
};
use lucide_icons::Icon;

use super::arrange::inside;
use super::buttons::{Button, Size};
use super::menus::behind;
use super::words::words;
use crate::ui::theme::{self, Theme};

/// Between what's in a dialog and its sides, and above and below that.
const SIDE: f32 = 24.0;
const BOTTOM: f32 = 20.0;
const BELOW_TITLE: f32 = 20.0;
/// The same below its buttons, and above them.
const AT_BUTTONS: f32 = 14.0;
/// Between a dialog and the window's edges, at least.
const AROUND: f32 = 16.0;
/// In a window lower than that, all of a dialog but its title is scrolled.
/// Only one where everything is shown larger can be.
const LOW: f32 = 560.0;

/// Whether a dialog or the search lies over everything else, which has none of
/// the keys then.
pub fn is_covered(ui: &Context) -> bool {
    ui.memory(|m| m.top_modal_layer().is_some())
}

/// Whether single keys are for the page: nothing is open on it, and no text
/// is being typed.
pub fn has_keys(ui: &Context) -> bool {
    !is_covered(ui) && !Popup::is_any_open(ui) && !ui.text_edit_focused()
}

/// `width` is that of what's in it, in a window with room for it.
pub fn dialog(
    ui: &egui::Context,
    name: &str,
    title: &str,
    width: f32,
    add: impl FnOnce(&mut Ui),
) -> ModalResponse<()> {
    let theme = Theme::of(ui);
    let window = ui.content_rect().size();
    let width = width.min(window.x - 2.0 * (AROUND + SIDE));
    let frame = Frame::popup(&ui.global_style())
        .fill(theme.background)
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin {
            left: SIDE as i8,
            right: SIDE as i8,
            top: SIDE as i8,
            bottom: AT_BUTTONS as i8,
        });
    Modal::new(Id::unique(name))
        .frame(frame)
        .backdrop_color(behind(theme))
        .show(ui, |ui| {
            ui.set_width(width);
            let corner = ui.max_rect().right_top() + vec2(8.0, -4.0);
            let close = Rect::from_min_size(corner - vec2(32.0, 0.0), Vec2::splat(32.0));
            let mut above = ui.new_child(UiBuilder::new().id_salt("close").max_rect(close));
            let button = Button::icon(Icon::X, "").size(Size::Small);
            if button.show(&mut above).clicked() {
                ui.close();
            }
            ui.scope(|ui| {
                ui.set_max_width(width - 40.0);
                words(ui, title, theme::bold(18.0), theme.text, 28.0);
            });
            ui.add_space(-ui.spacing().item_spacing.y);
            let rest = |ui: &mut Ui| {
                ui.add_space(BELOW_TITLE);
                add(ui);
                ui.add_space(BOTTOM - AT_BUTTONS - ui.spacing().item_spacing.y);
            };
            if window.y < LOW {
                let above = ui.min_rect().height() + SIDE + AT_BUTTONS;
                dialog_scrolled_at(ui, window.y - 2.0 * AROUND - above, rest);
            } else {
                rest(ui);
            }
        })
}

/// More about a dialog, first in it: right below its title.
pub fn dialog_note(ui: &mut Ui, text: &str) {
    let theme = Theme::of(ui.ctx());
    ui.add_space(2.0 - BELOW_TITLE);
    words(ui, text, theme::sans(14.0), theme.muted, 20.0);
    ui.add_space(BELOW_TITLE - ui.spacing().item_spacing.y);
}

/// The same where only the buttons come after it.
pub fn dialog_question(ui: &mut Ui, text: &str) {
    dialog_note(ui, text);
    ui.add_space(ui.spacing().item_spacing.y);
}

/// The middle of a dialog, scrolled where the window is too low for all of it.
pub fn dialog_scrolled(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    const OTHERS: f32 = 150.0;
    let window = ui.ctx().content_rect().height();
    dialog_scrolled_at(ui, (window * 0.88 - OTHERS).max(120.0), add);
}

/// The same with a height of its own.
pub fn dialog_scrolled_at(ui: &mut Ui, height: f32, add: impl FnOnce(&mut Ui)) {
    // As wide as the dialog, for its handle to be at the edge.
    let area = ui.available_rect_before_wrap();
    let wide = area.expand2(vec2(SIDE, 0.0));
    let shown = inside(ui, "middle", wide, |ui| {
        scrolled_at(height).show(ui, |ui| {
            let margin = Margin::symmetric(SIDE as i8, 0);
            Frame::new().inner_margin(margin).show(ui, add);
        })
    });
    ui.allocate_space(vec2(area.width(), shown.content_size.y.min(height)));
}

/// A dialog's buttons at its end, below a line: from the right, the one to go
/// on with first.
pub fn dialog_buttons(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    let line = Stroke::new(1.0, Theme::of(ui.ctx()).thin);
    ui.add_space(BOTTOM - ui.spacing().item_spacing.y);
    let sides = ui.max_rect().x_range().expand(SIDE - 1.0);
    ui.painter().hline(sides, ui.cursor().top(), line);
    ui.add_space(AT_BUTTONS);
    let size = vec2(ui.available_width(), 36.0);
    ui.allocate_ui_with_layout(size, Layout::right_to_left(Align::Center), add);
    // They're the last of it, with less below them than anything else has.
    ui.add_space(-ui.spacing().item_spacing.y);
}

/// A part of a dialog or a menu that's scrolled once it's higher than that.
/// They're as high as what's in them, which leaves other ones hardly any room.
pub fn scrolled_at(height: f32) -> ScrollArea {
    let area = ScrollArea::vertical().max_height(height);
    area.min_scrolled_height(height)
}
