//! Where extensions come from.

use lucide_icons::Icon;

use super::{committed_field, setting, toggle};
use crate::settings::Settings;
use crate::ui::cx::{Cx, Route};
use crate::ui::widgets::{Look, button};

pub fn show(ui: &mut egui::Ui, cx: &mut Cx<'_>, settings: &mut Settings) {
    let extensions = &mut settings.extensions;
    let help = "The address of the list of extensions. Seanime's works.";
    setting(ui, "Marketplace", help, |ui| {
        let address = &mut extensions.marketplace_url;
        committed_field(ui, "marketplace", address, "https://…", 420.0, false);
    });
    let help = "Installs newer versions when Sabiko starts.";
    toggle(
        ui,
        "Keep extensions up to date",
        help,
        &mut extensions.auto_update,
    );
    setting(ui, "Your extensions", "And the marketplace's.", |ui| {
        if button(ui, Look::Word, Some(Icon::Puzzle), "Open").clicked() {
            cx.open(Route::Extensions);
        }
    });
}
