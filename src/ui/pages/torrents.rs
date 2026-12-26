//! The torrent client's torrents.

use super::content;
use crate::ui::cx::{Cx, Page};
use crate::ui::widgets::page_title;

#[derive(Default)]
pub struct TorrentsPage;

impl Page for TorrentsPage {
    fn show(&mut self, ui: &mut egui::Ui, _: &mut Cx<'_>) {
        content(ui, |ui| page_title(ui, "Torrents"));
    }
}
