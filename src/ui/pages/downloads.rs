//! What's being downloaded, and what was.

use super::content;
use crate::ui::cx::{Cx, Page};
use crate::ui::widgets::page_title;

#[derive(Default)]
pub struct DownloadsPage;

impl Page for DownloadsPage {
    fn show(&mut self, ui: &mut egui::Ui, _: &mut Cx<'_>) {
        content(ui, |ui| page_title(ui, "Downloads"));
    }
}
