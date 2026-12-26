//! Something to answer or to look at before going on, over everything else.

use egui::{
    Align, CornerRadius, Frame, Id, Layout, Margin, Modal, ModalResponse, Rect, RichText,
    ScrollArea, Stroke, Ui, UiBuilder, Vec2, vec2,
};
use lucide_icons::Icon;

use super::buttons::{Button, Size};
use super::menus::BEHIND;
use crate::ui::theme::{self, Theme};

/// Between what's in a dialog and its sides, and above and below that.
const SIDE: f32 = 24.0;
const BOTTOM: f32 = 20.0;

/// `width` is that of what's in it.
pub fn dialog(
    ui: &egui::Context,
    name: &str,
    title: &str,
    width: f32,
    add: impl FnOnce(&mut Ui),
) -> ModalResponse<()> {
    let theme = Theme::of(ui);
    let frame = Frame::popup(&ui.global_style())
        .fill(theme.background)
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin {
            left: SIDE as i8,
            right: SIDE as i8,
            top: SIDE as i8,
            bottom: BOTTOM as i8,
        });
    Modal::new(Id::unique(name))
        .frame(frame)
        .backdrop_color(BEHIND)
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
                ui.label(RichText::new(title).font(theme::bold(18.0)));
            });
            ui.add_space(4.0);
            add(ui);
        })
}

/// A dialog's buttons at its end, below a line: from the right, the one to go
/// on with first.
pub fn dialog_buttons(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    let line = Stroke::new(1.0, Theme::of(ui.ctx()).thin);
    ui.add_space(BOTTOM - ui.spacing().item_spacing.y);
    let sides = ui.max_rect().x_range().expand(SIDE - 1.0);
    ui.painter().hline(sides, ui.cursor().top(), line);
    ui.add_space(14.0);
    let size = vec2(ui.available_width(), 36.0);
    ui.allocate_ui_with_layout(size, Layout::right_to_left(Align::Center), add);
    // Less than there is below everything else.
    ui.add_space(14.0 - BOTTOM - ui.spacing().item_spacing.y);
}

/// A part of a dialog or a menu that's scrolled once it's higher than that.
/// They're as high as what's in them, which leaves other ones hardly any room.
pub fn scrolled_at(height: f32) -> ScrollArea {
    let area = ScrollArea::vertical().max_height(height);
    area.min_scrolled_height(height)
}
