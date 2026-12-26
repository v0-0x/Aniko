//! What there is of an anime in the library.

use std::collections::BTreeSet;
use std::path::PathBuf;

use egui::Popup;
use lucide_icons::Icon;

use super::act_on;
use crate::jobs::Fetch;
use crate::languages;
use crate::library::Missing;
use crate::player::{Play, dual_audio};
use crate::settings::StreamMode;
use crate::ui::cards::{self, EPISODE_WIDTH, EpisodeAction, Offer, episode_card, extra_card};
use crate::ui::cx::{Action, Cx, Route, ToolsTab};
use crate::ui::dialogs::Question;
use crate::ui::widgets::{Look, button, empty, grid, heading, line, menu_item, muted};
use crate::util::format::ranges;
use crate::views::EntryView;

#[derive(Default)]
pub struct FilesTab {
    /// Also the episodes there's no file of.
    shows_all: bool,
    audio: Audio,
}

/// Where to look instead.
pub enum Leave {
    Online,
    /// For an episode, if it's one.
    Torrents(Option<i32>),
}

impl FilesTab {
    pub fn show(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>, view: &EntryView) -> Option<Leave> {
        let here: Vec<i32> = view
            .episodes
            .iter()
            .filter(|e| e.file.is_some())
            .map(|e| e.number)
            .collect();
        if here.is_empty() && view.others.is_empty() {
            return nothing(ui, cx, view);
        }
        let mut leave = None;
        line(ui, |ui| {
            leave = self.summary(ui, cx, view, &here);
        });
        ui.add_space(8.0);

        let is_shown = |i: &usize| self.shows_all || view.episodes[*i].file.is_some();
        let shown: Vec<usize> = (0..view.episodes.len()).filter(is_shown).collect();
        let (columns, height) = (EPISODE_WIDTH, cards::episode_height);
        let media = &view.media;
        grid(ui, shown.len(), columns, height, |ui, i, rect| {
            let index = shown[i];
            let episode = &view.episodes[index];
            let offer = match episode.file {
                Some(_) => Offer::File,
                None => Offer::Missing,
            };
            let action = episode_card(ui, cx, media, &view.episodes, index, offer, rect);
            if action == Some(EpisodeAction::FindTorrent) {
                leave = Some(Leave::Torrents(Some(episode.number)));
            } else if let Some(action) = action {
                let play = |number| Play::Episode(media.id, number);
                act_on(cx, media, &view.episodes, index, action, play);
            }
        });
        if !view.others.is_empty() {
            ui.add_space(26.0);
            heading(ui, "Specials and extras", Some(view.others.len()));
            grid(ui, view.others.len(), columns, height, |ui, i, rect| {
                extra_card(ui, cx, media, &view.others[i], rect);
            });
        }
        leave
    }

    /// How many there are, what's missing, and what to do about the files.
    fn summary(
        &mut self,
        ui: &mut egui::Ui,
        cx: &mut Cx<'_>,
        view: &EntryView,
        here: &[i32],
    ) -> Option<Leave> {
        let mut leave = None;
        let all = view.episodes.len();
        muted(ui, format!("{} of {all} {}", here.len(), whereabouts(view)));
        let gaps = Missing::of(&view.media, here).gaps;
        if let Some(first) = gaps.first() {
            let label = format!("Missing {}", ranges(&gaps));
            let find = button(ui, Look::Word, Some(Icon::Magnet), &label);
            if find.on_hover_text("Find torrents").clicked() {
                leave = Some(Leave::Torrents(Some(*first)));
            }
        }
        self.audio.show(ui, cx, view);
        if all > here.len() {
            let label = match self.shows_all {
                true => "Only those here",
                false => "All episodes",
            };
            if button(ui, Look::Word, None, label).clicked() {
                self.shows_all = !self.shows_all;
            }
        }
        manage(ui, cx, view);
        leave
    }
}

/// Where the episodes are: here, on other computers, or both.
fn whereabouts(view: &EntryView) -> String {
    let files = || view.episodes.iter().filter_map(|e| e.file.as_ref());
    let hosts: BTreeSet<_> = files().filter_map(|f| f.host.as_ref()).collect();
    if hosts.is_empty() {
        return "here".to_owned();
    }
    let hosts: Vec<_> = hosts.into_iter().map(|h| h.name.as_str()).collect();
    let hosts = hosts.join(", ");
    match files().any(|f| f.host.is_none()) {
        true => format!("here · some on {hosts}"),
        false => format!("on {hosts}"),
    }
}

/// The menu for all of an anime's files.
fn manage(ui: &mut egui::Ui, cx: &mut Cx<'_>, view: &EntryView) {
    let media = &view.media;
    let menu = button(ui, Look::Word, Some(Icon::FolderCog), "Files");
    Popup::menu(&menu).show(|ui| {
        if menu_item(ui, Icon::FolderInput, "Add files from the library…") {
            cx.actions.push(Action::AddFiles(media.clone()));
        }
        let index = cx.backend.files();
        let files: Vec<_> = index.own(media.id).cloned().collect();
        if !files.is_empty() && menu_item(ui, Icon::Link2, "Match to another anime…") {
            cx.actions.push(Action::MatchFiles(files.clone()));
        }
        if !files.is_empty() && menu_item(ui, Icon::Link2Off, "Unmatch all files…") {
            let title = cx.title(media).to_owned();
            let question = Question::Unmatch(files, title);
            cx.actions.push(Action::Ask(question));
        }
        ui.separator();
        if menu_item(ui, Icon::Wrench, "Library tools") {
            cx.open(Route::LibraryTools(ToolsTab::Folders));
        }
    });
}

fn nothing(ui: &mut egui::Ui, cx: &mut Cx<'_>, view: &EntryView) -> Option<Leave> {
    let text = "None of your files are of this anime.";
    empty(ui, Icon::HardDrive, "No files yet", text);
    let mut leave = None;
    let is_online = cx.settings.online_stream.enabled;
    let width = if is_online { 460.0 } else { 310.0 };
    ui.vertical_centered(|ui| {
        ui.allocate_ui(egui::vec2(width, 40.0), |ui| {
            line(ui, |ui| {
                if is_online
                    && button(ui, Look::Filled, Some(Icon::Globe), "Watch online").clicked()
                {
                    leave = Some(Leave::Online);
                }
                if button(ui, Look::Word, Some(Icon::Magnet), "Find torrents").clicked() {
                    leave = Some(Leave::Torrents(None));
                }
                let add = button(ui, Look::Word, Some(Icon::FolderInput), "Add from library");
                if add.clicked() {
                    cx.actions.push(Action::AddFiles(view.media.clone()));
                }
            });
        });
    });
    leave
}

/// The original audio or the dub, for files that have both.
#[derive(Default)]
struct Audio {
    /// The file that was looked at.
    file: Option<PathBuf>,
    names: Fetch<Option<[String; 2]>>,
}

impl Audio {
    fn show(&mut self, ui: &mut egui::Ui, cx: &Cx<'_>, view: &EntryView) {
        let file = view
            .episodes
            .iter()
            .filter_map(|e| e.file.as_ref())
            .find(|f| f.host.is_none());
        let Some(file) = file else {
            return;
        };
        if self.file.as_ref() != Some(&file.path) {
            self.file = Some(file.path.clone());
            let path = file.path.clone();
            let look = cx.backend.run(move |_| Ok(dual_audio(&path)));
            self.names.start(look);
        }
        self.names.poll();
        let Some(Some([original, dub])) = self.names.get() else {
            return;
        };
        let id = view.media.id;
        let chosen = cx.backend.tracks.stream_mode(id);
        let chosen = chosen.unwrap_or(cx.settings.ani_cli.default_mode);
        let modes = [
            (
                StreamMode::Sub,
                "Sub",
                format!("{original}, with subtitles"),
            ),
            (
                StreamMode::Dub,
                "Dub",
                format!("{dub}, with only signs and songs translated"),
            ),
        ];
        for (mode, label, about) in modes {
            let look = if mode == chosen {
                Look::Chosen
            } else {
                Look::Word
            };
            let choice = button(ui, look, None, label).on_hover_text(about);
            if choice.clicked() && mode != chosen {
                cx.backend.attempt(move |b| languages::choose(b, id, mode));
            }
        }
    }
}
