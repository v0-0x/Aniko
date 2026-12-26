//! What can be done with the files of an anime.

use lucide_icons::Icon;

use super::cx::{Action, Cx};
use super::widgets::{menu_item, menu_label};
use crate::anilist::MediaId;
use crate::backend::NoticeKind;
use crate::shelf::main_folder;
use crate::util::format::count;
use crate::util::process;

/// The part of an anime's menu that's about its files here.
pub fn files_menu(ui: &mut egui::Ui, cx: &mut Cx<'_>, id: MediaId) {
    let index = cx.backend.files();
    let files = index.files(id);
    if files.is_empty() {
        return;
    }
    menu_label(ui, &format!("{} here", count(files.len(), "file")));
    if menu_item(ui, Icon::FolderOpen, "Open folder") {
        open_folder(cx, id);
    }
    if menu_item(ui, Icon::Link2, "Match to another anime…") {
        cx.actions.push(Action::MatchFiles(files.to_vec()));
    }
    if menu_item(ui, Icon::Link2Off, "Unmatch its files") {
        cx.backend.unmatch_files(files.to_vec());
    }
    if menu_item(ui, Icon::EyeOff, "Ignore its files") {
        cx.backend.ignore_files(files.to_vec());
    }
}

/// Shows the folder most of an anime's files are in.
pub fn open_folder(cx: &Cx<'_>, id: MediaId) {
    let folder = main_folder(cx.backend.files().files(id));
    if let Err(e) = process::open_folder(&folder) {
        cx.backend.notify(NoticeKind::Error, e.0);
    }
}
