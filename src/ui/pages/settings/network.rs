//! Whether Aniko uses the internet, and where other devices reach it.

use egui::Ui;

use super::fields::number;
use super::looking;
use super::rows::{Row, careful, note, setting};
use crate::settings::Settings;
use crate::ui::cx::Cx;
use crate::ui::theme::Theme;
use crate::ui::widgets::switch;

pub fn show(ui: &mut Ui, cx: &Cx<'_>, settings: &mut Settings) {
    looking::group(ui, "Network", "", |ui| {
        let help = "Nothing goes to the internet: Aniko uses what it has here (your list, downloads, covers seen) and list changes wait. Other devices at home still work.";
        let row = Row::new("Offline mode").help(help);
        row.words("internet no connection plane").beside(ui, |ui| {
            switch(ui, &mut settings.offline);
        });
        let help =
            "Where your other devices reach this one while library sharing is on. Changes at once.";
        setting(ui, "Port", help, |ui| {
            let mut port = u32::from(settings.server.port);
            number(ui, &mut port, 1024..=65535, 112.0);
            settings.server.port = u16::try_from(port).unwrap_or(settings.server.port);
        });
        if let Some(trouble) = cx.backend.server.trouble() {
            note(ui, &trouble, careful(Theme::of(ui.ctx())));
        }
    });
}
