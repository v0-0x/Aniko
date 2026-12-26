//! Where extensions come from.

use super::{committed_field, setting, toggle};
use crate::settings::Settings;

pub fn show(ui: &mut egui::Ui, settings: &mut Settings) {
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
}
