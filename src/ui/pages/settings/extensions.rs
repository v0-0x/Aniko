//! Where extensions come from.

use egui::Ui;

use super::fields::Typed;
use super::looking;
use super::rows::{Row, setting_below, toggle};
use crate::settings::Settings;
use crate::ui::cx::{Cx, Route};
use crate::ui::widgets::{Button, Look, Size};

pub fn show(ui: &mut Ui, cx: &mut Cx<'_>, settings: &mut Settings) {
    let extensions = &mut settings.extensions;
    looking::group(ui, "Extensions", "", |ui| {
        let help = "Any compatible extension index works.";
        setting_below(ui, "Marketplace URL", help, |ui| {
            Typed::new("https://…").show(ui, &mut extensions.marketplace_url);
        });
        let help = "Installs newer versions when Aniko starts.";
        let updates = &mut extensions.auto_update;
        toggle(ui, "Keep extensions up to date", help, updates);
    });
    looking::group(ui, "Your extensions", "", |ui| {
        let row = Row::new("Installed extensions and the marketplace")
            .help("Manage them on the Extensions page.")
            .words("install update marketplace");
        row.beside(ui, |ui| {
            let button = Button::new("Open").look(Look::Quiet).size(Size::Small);
            if button.show(ui).clicked() {
                cx.open(Route::Extensions);
            }
        });
    });
}
