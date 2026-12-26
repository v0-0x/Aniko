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
use crate::ui::widgets::{Look, button, page_title_with, tabs};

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
            let index = cx.backend.files();
            if let Some(mine) = cx.mine {
                self.missing.update(&mine.shelf);
            }
            let options = [
                (ToolsTab::Folders, "Folders and matches", None),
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
            ui.add_space(16.0);
            match self.tab {
                ToolsTab::Folders => self.folders.show(ui, cx),
                ToolsTab::Unmatched => self.unmatched.show(ui, cx, &index),
                ToolsTab::Missing => self.missing.show(ui, cx),
                ToolsTab::CleanUp => self.clean_up.show(ui, cx),
                ToolsTab::Files => self.files.show(ui, cx, &index),
                ToolsTab::Ignored => ignored::show(ui, cx, &index.ignored),
            }
        });
    }
}

fn scan_buttons(ui: &mut egui::Ui, cx: &Cx<'_>) {
    let progress = cx.backend.scan_progress();
    let can_scan = progress.is_none() && !cx.settings.library.folders.is_empty();
    ui.add_enabled_ui(can_scan, |ui| {
        let label = "Match everything again";
        let again = button(ui, Look::Word, Some(Icon::RefreshCw), label);
        if again
            .on_hover_text("What you matched by hand stays")
            .clicked()
        {
            cx.backend.scan(true);
        }
        let label = if progress.is_some() {
            "Scanning…"
        } else {
            "Scan"
        };
        let scan = button(ui, Look::Word, Some(Icon::FolderSync), label);
        if scan.on_hover_text("Look for new files").clicked() {
            cx.backend.scan(false);
        }
    });
}
