//! What there is of an anime in the library.

use std::path::PathBuf;

use egui::{RichText, Sense, Vec2, vec2};
use lucide_icons::Icon;

use super::act_on;
use super::order::Order;
use crate::jobs::Fetch;
use crate::languages;
use crate::library::Missing;
use crate::player::{Play, dual_audio};
use crate::settings::StreamMode;
use crate::ui::cards::{self, EPISODE_WIDTH, EpisodeAction, Offer, episode_card, extra_card};
use crate::ui::cx::{Action, Cx, Route, ToolsTab};
use crate::ui::dialogs::Question;
use crate::ui::theme::{self, Theme};
use crate::ui::widgets::{
    Button, Chip, Hint, Item, Look, Size, at_end, button, empty, grid_apart, in_middle, menu,
    menu_item, menu_line, paint_middle, underlined_link, word_link, words,
};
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

/// Between the episodes, and between the parts of a tab.
pub const GAPS: Vec2 = vec2(20.0, 24.0);

impl FilesTab {
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        cx: &mut Cx<'_>,
        view: &EntryView,
        lacks_titles: bool,
        order: &mut Order,
    ) -> Option<Leave> {
        let here: Vec<i32> = view
            .episodes
            .iter()
            .filter(|e| e.file.is_some())
            .map(|e| e.number)
            .collect();
        ui.spacing_mut().item_spacing.y = 0.0;
        if here.is_empty() && view.others.is_empty() {
            let leave = nothing(ui, cx, view);
            order.show(ui, cx, view.media.id, 40.0);
            return leave;
        }
        let mut leave = self.summary(ui, cx, view, &here);
        ui.add_space(GAPS.y);

        let is_shown = |i: &usize| self.shows_all || view.episodes[*i].file.is_some();
        let shown: Vec<usize> = (0..view.episodes.len()).filter(is_shown).collect();
        let height = cards::episode_height;
        let media = &view.media;
        grid_apart(
            ui,
            shown.len(),
            EPISODE_WIDTH,
            GAPS,
            height,
            |ui, i, rect| {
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
            },
        );
        let others = &view.others;
        if !others.is_empty() {
            const WIDTH: f32 = 220.0;
            ui.add_space(GAPS.y);
            let muted = Theme::of(ui.ctx()).muted;
            words(ui, "Specials & extras", theme::medium(14.0), muted, 20.0);
            ui.add_space(12.0);
            grid_apart(ui, others.len(), WIDTH, GAPS, height, |ui, i, rect| {
                extra_card(ui, cx, media, &others[i], rect);
            });
        }
        if lacks_titles {
            let text = "Episode titles and pictures couldn't be loaded from ani.zip just now. The episodes still play; Aniko tries again next time.";
            let faint = Theme::of(ui.ctx()).faint;
            ui.add_space(GAPS.y);
            words(ui, text, theme::sans(12.0), faint, 16.0);
        }
        order.show(ui, cx, media.id, GAPS.y);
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
        let theme = Theme::of(ui.ctx());
        let mut leave = None;
        let all = view.episodes.len();
        let size = vec2(ui.available_width(), 32.0);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let end = at_end(ui, rect, |ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            manage(ui, cx, view);
            if all > here.len() {
                let label = match self.shows_all {
                    true => "Downloaded only",
                    false => "All episodes",
                };
                if word_link(ui, label, theme::medium(14.0), theme.muted).clicked() {
                    self.shows_all = !self.shows_all;
                }
            }
            self.audio.show(ui, cx, view);
        });
        let text = format!("{} of {all} {}", here.len(), view.whereabouts());
        let (at, font) = (rect.left_center(), theme::sans(14.0));
        let width = end - 16.0 - at.x;
        let text = paint_middle(ui.painter(), at, &text, font.clone(), theme.muted, width);
        let gaps = Missing::of(&view.media, here).gaps;
        if let Some(first) = gaps.first() {
            let at = at + vec2(text.width() + 16.0, 0.0);
            let label = format!("Missing {}", ranges(&gaps));
            let color = theme.warning_link().gamma_multiply(0.85);
            let width = end - 16.0 - at.x;
            let missing = paint_middle(ui.painter(), at, &label, font, color, width);
            if underlined_link(ui, "missing", missing, color) {
                leave = Some(Leave::Torrents(Some(*first)));
            }
        }
        leave
    }
}

/// The menu for all of an anime's files.
fn manage(ui: &mut egui::Ui, cx: &mut Cx<'_>, view: &EntryView) {
    let media = &view.media;
    let opener = Button::new("Manage files").look(Look::Quiet);
    let opener = opener.with(Icon::Settings2).size(Size::Small).show(ui);
    menu(&opener).show(|ui| {
        if menu_item(ui, Icon::FolderInput, "Add files from library…") {
            cx.actions.push(Action::AddFiles(media.clone()));
        }
        let index = cx.backend.files();
        let files: Vec<_> = index.own(media.id).cloned().collect();
        if !files.is_empty() {
            if menu_item(ui, Icon::Link2, "Match to another anime…") {
                cx.actions.push(Action::MatchFiles(files.clone()));
            }
            let unmatch = Item::new("Unmatch all files").with(Icon::Link2Off);
            if unmatch.danger().show(ui) {
                let title = cx.title(media).to_owned();
                let question = Question::Unmatch(files, title);
                cx.actions.push(Action::Ask(question));
            }
        }
        menu_line(ui);
        if menu_item(ui, Icon::FolderSearch, "Library tools") {
            cx.open(Route::LibraryTools(ToolsTab::Folders));
        }
    });
}

fn nothing(ui: &mut egui::Ui, cx: &mut Cx<'_>, view: &EntryView) -> Option<Leave> {
    empty(ui, Icon::HardDrive, "No files yet", "");
    let mut leave = None;
    in_middle(ui, "instead", |ui| {
        let online = Button::new("Watch online").look(Look::Filled);
        let is_online = cx.settings.online_stream.enabled;
        if is_online && online.with(Icon::Tv).show(ui).clicked() {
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
    ui.add_space(56.0);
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
                StreamMode::Dub,
                "Dub",
                format!("English audio ({dub}), signs & songs subtitles"),
            ),
            (
                StreamMode::Sub,
                "Sub",
                format!("Original audio ({original}) with full subtitles"),
            ),
        ];
        ui.spacing_mut().item_spacing.x = 2.0;
        // From the right.
        for (mode, label, about) in modes {
            let is_on = mode == chosen;
            let chip = Chip::new(label).size(Size::Tiny).show(ui, is_on);
            if chip.hint(about).clicked() && !is_on {
                cx.backend.attempt(move |b| languages::choose(b, id, mode));
            }
        }
        ui.add_space(6.0);
        let faint = Theme::of(ui.ctx()).faint;
        ui.label(
            RichText::new("Audio")
                .font(theme::medium(12.0))
                .color(faint),
        );
        ui.spacing_mut().item_spacing.x = 12.0;
    }
}
