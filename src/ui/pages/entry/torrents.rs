//! Looking for torrents of an anime.

use crate::ui::cx::Cx;
use crate::ui::widgets::muted;
use crate::views::EntryView;

#[derive(Default)]
pub struct TorrentsTab;

impl TorrentsTab {
    pub fn show(&mut self, ui: &mut egui::Ui, _: &mut Cx<'_>, _: &EntryView) {
        muted(ui, "Not here yet.");
    }
}
