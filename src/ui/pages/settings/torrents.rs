//! The torrent client, searching for torrents, and downloading them by themselves.

use crate::settings::Settings;
use crate::ui::cx::Cx;
use crate::ui::widgets::muted;

pub fn show(ui: &mut egui::Ui, _: &mut Cx<'_>, settings: &mut Settings) {
    let _ = settings;
    muted(ui, "Not here yet.");
}
