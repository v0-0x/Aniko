//! Which rows Home has, and in which order.

use egui::Ui;
use lucide_icons::Icon;

use super::looking;
use super::rows::setting;
use crate::settings::UiSettings;
use crate::ui::widgets::{Button, Size, switch};

pub fn show(ui: &mut Ui, settings: &mut UiSettings) {
    let about = "The rows on Home, on this device: their order, and which are shown.";
    let mut rows = settings.home_rows();
    let last = rows.len().saturating_sub(1);
    let mut moved = None;
    looking::group(ui, "Home", about, |ui| {
        for (index, row) in rows.iter().enumerate() {
            let name = row.name();
            setting(ui, name, "", |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let mut is_shown = settings.shows_on_home(*row);
                if switch(ui, &mut is_shown).changed() {
                    settings.show_on_home(*row, is_shown);
                }
                ui.add_space(8.0);
                for (symbol, way, to, can_go) in [
                    (Icon::ChevronDown, "down", index + 1, index < last),
                    (Icon::ChevronUp, "up", index.saturating_sub(1), index > 0),
                ] {
                    let label = format!("Move {name} {way}");
                    let button = Button::icon(symbol, &label).size(Size::Small);
                    let show = |ui: &mut Ui| button.show(ui).clicked();
                    if ui.add_enabled_ui(can_go, show).inner {
                        moved = Some((index, to));
                    }
                }
            });
        }
    });
    if let Some((from, to)) = moved {
        rows.swap(from, to);
        settings.order_home(&rows);
    }
}
