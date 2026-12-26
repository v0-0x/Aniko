//! Rules for torrents to download by themselves.

use super::content;
use crate::ui::cx::{Cx, Page};
use crate::ui::widgets::page_title;

#[derive(Default)]
pub struct AutoDownloaderPage;

impl Page for AutoDownloaderPage {
    fn show(&mut self, ui: &mut egui::Ui, _: &mut Cx<'_>) {
        content(ui, |ui| page_title(ui, "Auto downloader"));
    }
}
