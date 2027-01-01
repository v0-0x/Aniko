//! What can be done with the files of an anime.

use lucide_icons::Icon;

use super::cx::{Action, Cx};
use super::widgets::{menu_item, menu_label, menu_line};
use crate::anilist::MediaId;
use crate::backend::NoticeKind;
use crate::shelf::main_folder;
use crate::util::format::count;
use crate::util::process;

/// Whether this computer has files of an anime.
pub fn has_own_files(cx: &Cx<'_>, id: MediaId) -> bool {
    cx.backend.files().own(id).next().is_some()
}

/// The part of an anime's menu that's about its files here.
pub fn files_menu(ui: &mut egui::Ui, cx: &mut Cx<'_>, id: MediaId) {
    let index = cx.backend.files();
    let files: Vec<_> = index.own(id).cloned().collect();
    if files.is_empty() {
        return;
    }
    let label = format!("{} on this computer", count(files.len(), "file"));
    menu_label(ui, &label);
    if menu_item(ui, Icon::EyeOff, "Ignore its files") {
        cx.backend.ignore_files(files.clone());
    }
    if menu_item(ui, Icon::Link2Off, "Unmatch files") {
        cx.backend.unmatch_files(files.clone());
    }
    if menu_item(ui, Icon::Link2, "Match to another anime…") {
        cx.actions.push(Action::MatchFiles(files));
    }
    menu_line(ui);
    if menu_item(ui, Icon::FolderOpen, "Open folder") {
        open_folder(cx, id);
    }
}

/// Shows the folder most of an anime's files are in.
pub fn open_folder(cx: &Cx<'_>, id: MediaId) {
    let folder = main_folder(cx.backend.files().own(id));
    if let Err(e) = process::open_folder(&folder) {
        cx.backend.notify(NoticeKind::Error, e.0);
    }
}
