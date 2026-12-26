//! Where extensions come from.

use super::setting;
use crate::settings::Settings;
use crate::ui::cx::Cx;
use crate::ui::widgets::text_field;

pub fn show(ui: &mut egui::Ui, _: &mut Cx<'_>, settings: &mut Settings) {
    setting(ui, "Marketplace", "The address of its list.", |ui| {
        text_field(
            ui,
            &mut settings.extensions.marketplace_url,
            "https://…",
            360.0,
        );
    });
}
