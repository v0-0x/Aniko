//! Putting the library in order: what its files are matched to, what's
//! missing of it, and what could go.

mod cleanup;
mod file_rows;
mod files;
mod folders;
mod ignored;
mod missing;
mod unmatched;

use lucide_icons::Icon;

use cleanup::CleanUp;
use files::Files;
use folders::Folders;
use missing::MissingEpisodes;
use unmatched::Unmatched;

use super::content;
use crate::ui::cx::{Cx, Page, ToolsTab};
use crate::ui::widgets::{Button, icon_button, page_title_with, tabs};

pub struct LibraryToolsPage {
    tab: ToolsTab,
    folders: Folders,
    unmatched: Unmatched,
    missing: MissingEpisodes,
    clean_up: CleanUp,
    files: Files,
}

impl LibraryToolsPage {
    pub fn new(tab: ToolsTab) -> Self {
        Self {
            tab,
            folders: Folders::default(),
            unmatched: Unmatched::default(),
            missing: MissingEpisodes::default(),
            clean_up: CleanUp::default(),
            files: Files::default(),
        }
    }
}

impl Page for LibraryToolsPage {
    fn show(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>) {
        content(ui, |ui| {
            page_title_with(ui, "Library tools", |ui| scan_buttons(ui, cx));
            ui.add_space(18.0);
            let index = cx.backend.files();
            if let Some(mine) = cx.mine {
                self.missing.update(&mine.shelf);
            }
            let options = [
                (ToolsTab::Folders, "Folders & matches", None),
                (
                    ToolsTab::Unmatched,
                    "Unmatched",
                    Some(index.unmatched.len()),
                ),
                (
                    ToolsTab::Missing,
                    "Missing episodes",
                    Some(self.missing.count()),
                ),
                (ToolsTab::CleanUp, "Clean up", None),
                (ToolsTab::Files, "All files", None),
                (ToolsTab::Ignored, "Ignored", Some(index.ignored.len())),
            ];
            tabs(ui, &mut self.tab, &options);
            ui.add_space(17.0);
            match self.tab {
                ToolsTab::Folders => self.folders.show(ui, cx),
                ToolsTab::Unmatched => self.unmatched.show(ui, cx, &index),
                ToolsTab::Missing => self.missing.show(ui, cx),
                ToolsTab::CleanUp => self.clean_up.show(ui, cx),
                ToolsTab::Files => self.files.show(ui, cx),
                ToolsTab::Ignored => ignored::show(ui, cx, &index.ignored),
            }
        });
    }
}

fn scan_buttons(ui: &mut egui::Ui, cx: &Cx<'_>) {
    ui.spacing_mut().item_spacing.x = 4.0;
    let is_scanning = cx.backend.scan_progress().is_some();
    let can_scan = !is_scanning && !cx.settings.library.folders.is_empty();
    ui.add_enabled_ui(can_scan, |ui| {
        if icon_button(ui, Icon::RefreshCw, "Re-match everything").clicked() {
            cx.backend.scan(true);
        }
        let scan = Button::icon(Icon::FolderSync, "Scan for new files");
        if scan.loading(is_scanning).show(ui).clicked() {
            cx.backend.scan(false);
        }
    });
}
