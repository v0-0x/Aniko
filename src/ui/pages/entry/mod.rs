//! An anime's page: what it is, its episodes, and what's like it.

mod details;
mod online;
mod order;
mod torrents;

use std::sync::Arc;

use lucide_icons::Icon;

use online::OnlineTab;
use order::OrderTab;
use torrents::TorrentsTab;

use super::media_head::{Head, over_art, set_progress};
use crate::anilist::{Media, MediaId};
use crate::backend::Backend;
use crate::episodes::{self, Episodes};
use crate::filler::{self, Filler};
use crate::jobs::Fetch;
use crate::player::Play;
use crate::playlists::Item;
use crate::ui::cards::{self, EPISODE_WIDTH, EpisodeAction, Offer, episode_card};
use crate::ui::cx::{Action, Cx, Page};
use crate::ui::plugins;
use crate::ui::widgets::{Look, button, choices, empty, grid, heading, loading, menu_item, tabs};
use crate::views::{self, EntryView, EpisodeView, Tag};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    Library,
    Online,
    Torrents,
    Order,
    Details,
}

pub struct EntryPage {
    id: MediaId,
    is_started: bool,
    media: Fetch<Arc<Media>>,
    episodes: Fetch<Episodes>,
    filler: Fetch<Filler>,
    asked_for_filler: bool,
    /// What's shown, and the backend's revision it was made from.
    view: Option<(u64, EntryView)>,
    /// The library's when there's something in it, until one is chosen.
    tab: Option<Tab>,
    online: OnlineTab,
    torrents: TorrentsTab,
    order: OrderTab,
    head: Head,
    /// Also the episodes there's no file of.
    shows_all: bool,
}

impl EntryPage {
    pub fn new(id: MediaId) -> Self {
        Self {
            id,
            is_started: false,
            media: Fetch::default(),
            episodes: Fetch::default(),
            filler: Fetch::default(),
            asked_for_filler: false,
            view: None,
            tab: None,
            online: OnlineTab::default(),
            torrents: TorrentsTab::default(),
            order: OrderTab::default(),
            head: Head::default(),
            shows_all: false,
        }
    }

    fn start(&mut self, cx: &Cx<'_>, refresh: bool) {
        let (backend, id) = (cx.backend, self.id);
        let anilist = &backend.anilist;
        if let Some(known) = anilist
            .known_details(id)
            .or_else(|| anilist.known_media(id))
        {
            self.media.set(known);
        }
        if let Some(known) = episodes::known(&backend.db, id) {
            self.episodes.set(known);
        }
        self.media
            .start(backend.run(move |b| b.anilist.details(id, refresh)));
        self.episodes
            .start(backend.run(move |b| episodes::fetch(&b.db, id)));
    }

    /// Looks up which episodes are filler, once it's known what the anime is.
    fn find_filler(&mut self, cx: &Cx<'_>) {
        let has_titles = |m: &&Arc<Media>| !m.is_movie() && m.id_mal.is_some();
        let media = self.media.get().filter(has_titles);
        if let (false, Some(media)) = (self.asked_for_filler, media) {
            self.asked_for_filler = true;
            let media = Arc::clone(media);
            let find = move |b: &Arc<Backend>| Ok(filler::fetch(&b.db, &media));
            self.filler.start(cx.backend.run(find));
        }
    }

    /// Makes the view anew when something it's made from changed.
    fn update(&mut self, cx: &Cx<'_>) {
        if !self.is_started {
            self.is_started = true;
            self.start(cx, false);
        }
        let mut is_new = self.media.poll();
        is_new |= self.episodes.poll();
        self.find_filler(cx);
        is_new |= self.filler.poll();
        let revision = cx.backend.revision();
        is_new |= self
            .view
            .as_ref()
            .is_none_or(|(made_from, _)| *made_from != revision);
        if is_new && let Some(media) = self.media.get() {
            let none = Episodes::default();
            let info = self.episodes.get().unwrap_or(&none);
            let mut view = views::entry(cx.backend, Arc::clone(media), info);
            if let Some(filler) = self.filler.get() {
                tag_filler(&mut view, filler);
            }
            self.view = Some((revision, view));
        }
    }
}

impl Page for EntryPage {
    fn show(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>) {
        self.update(cx);
        let Some((_, view)) = self.view.take() else {
            ui.add_space(200.0);
            return match self.media.error() {
                Some(e) => empty(
                    ui,
                    Icon::CloudOff,
                    "Couldn't load this anime",
                    &e.to_string(),
                ),
                None => loading(ui),
            };
        };
        self.show_view(ui, cx, &view);
        self.view = Some((cx.backend.revision(), view));
    }
}

impl EntryPage {
    fn show_view(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>, view: &EntryView) {
        over_art(ui, cx, &view.media, |ui, cx| {
            self.head(ui, cx, view);
            ui.add_space(24.0);

            let here =
                view.episodes.iter().filter(|e| e.file.is_some()).count() + view.others.len();
            let is_online = cx.settings.online_stream.enabled;
            let first = if here > 0 || !is_online {
                Tab::Library
            } else {
                Tab::Online
            };
            let mut tab = self.tab.unwrap_or(first);
            let library = (here > 0).then_some(here);
            let mut options = vec![
                (Tab::Library, "Library", library),
                (Tab::Online, "Watch online", None),
                (Tab::Torrents, "Torrents", None),
                (Tab::Order, "Watch order", None),
                (Tab::Details, "Details", None),
            ];
            options.retain(|(tab, ..)| is_online || *tab != Tab::Online);
            plugins::slot(ui, cx, "before-anime-entry-episode-list");
            tabs(ui, &mut tab, &options);
            if tab != self.tab.unwrap_or(first) {
                self.tab = Some(tab);
            }
            ui.add_space(12.0);
            match tab {
                Tab::Library => self.library_tab(ui, cx, view, here),
                Tab::Online => self.online.show(ui, cx, view),
                Tab::Torrents => self.torrents.show(ui, cx, view),
                Tab::Order => self.order.show(ui, cx, view.media.id),
                Tab::Details => details::show(ui, cx, &view.media),
            }
            for place in [
                "after-anime-entry-episode-list",
                "after-anime-episode-list",
                "anime-screen-bottom",
            ] {
                plugins::slot(ui, cx, place);
            }
        });
    }

    fn head(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>, view: &EntryView) {
        let (media, entry) = (&view.media, view.entry.as_ref());
        let play = |ui: &mut egui::Ui, cx: &mut Cx<'_>| play_button(ui, cx, view);
        let more = |ui: &mut egui::Ui| menu_item(ui, Icon::RefreshCw, "Refresh details");
        if self.head.show(ui, cx, media, entry, play, more) {
            self.start(cx, true);
        }
    }

    fn library_tab(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>, view: &EntryView, here: usize) {
        if here == 0 {
            empty(
                ui,
                Icon::HardDrive,
                "No files yet",
                "None of your files are of this anime.",
            );
            ui.vertical_centered(|ui| {
                if !cx.settings.online_stream.enabled {
                    return;
                }
                if button(ui, Look::Filled, Some(Icon::Globe), "Watch online").clicked() {
                    self.tab = Some(Tab::Online);
                }
            });
            return;
        }
        choices(
            ui,
            &mut self.shows_all,
            &[(false, "Files here"), (true, "All episodes")],
        );
        ui.add_space(8.0);
        let shown: Vec<_> = view
            .episodes
            .iter()
            .filter(|e| e.file.is_some() || self.shows_all)
            .collect();
        grid(
            ui,
            shown.len(),
            EPISODE_WIDTH,
            cards::episode_height,
            |ui, i, rect| {
                let episode = shown[i];
                let offer = match episode.file {
                    Some(_) => Offer::File,
                    None => Offer::Missing,
                };
                let action = episode_card(ui, cx, episode, offer, rect);
                if action == Some(EpisodeAction::FindTorrent) {
                    self.torrents = TorrentsTab::for_episode(episode.number);
                    self.tab = Some(Tab::Torrents);
                } else if let Some(action) = action {
                    let play = Play::Episode(view.media.id, episode.number);
                    act_on(cx, view, episode, action, play);
                }
            },
        );
        if view.others.is_empty() {
            return;
        }
        ui.add_space(26.0);
        heading(ui, "Specials and extras", Some(view.others.len()));
        for file in &view.others {
            if button(ui, Look::Word, Some(Icon::Play), &file.name()).clicked() {
                cx.play(Play::File(file.path.clone()));
            }
        }
    }
}

fn play_button(ui: &mut egui::Ui, cx: &mut Cx<'_>, view: &EntryView) {
    let next = view.next_episode();
    let Some(next) = next.filter(|e| e.has_aired || e.file.is_some()) else {
        return;
    };
    let verb = match &view.entry {
        _ if next.progress > 0.0 => "Resume",
        Some(entry) if entry.progress > 0 => "Continue",
        _ => "Watch",
    };
    let label = format!("{verb} · Ep {}", next.number);
    if button(ui, Look::OnArt, Some(Icon::Play), &label).clicked() {
        cx.play(Play::Episode(view.media.id, next.number));
    }
    ui.add_space(4.0);
}

fn tag_filler(view: &mut EntryView, filler: &Filler) {
    for episode in &mut view.episodes {
        episode.tag = if filler.filler.contains(&episode.number) {
            Some(Tag::Filler)
        } else if filler.recap.contains(&episode.number) {
            Some(Tag::Recap)
        } else {
            None
        };
    }
}

/// Plays an episode, or changes how far the anime was watched.
fn act_on(
    cx: &mut Cx<'_>,
    view: &EntryView,
    episode: &EpisodeView,
    action: EpisodeAction,
    play: Play,
) {
    match action {
        EpisodeAction::Play => cx.play(play),
        EpisodeAction::MarkWatched(true) => {
            cx.backend.mark_watched(view.media.id, episode.number);
        }
        EpisodeAction::MarkWatched(false) => {
            set_progress(cx, view.media.id, episode.number - 1);
        }
        EpisodeAction::AddToPlaylist => {
            let media = &view.media;
            let (title, image) = (cx.title(media), &*episode.image);
            let (id, number) = (media.id, episode.number);
            let item = match (&play, &episode.file) {
                (Play::Online(.., via), _) => Item::online(id, number, title, image, via),
                (_, Some(file)) => Item::local(id, number, title, image, &file.path),
                // Then as the anime is watched online.
                _ => {
                    let via = crate::online::via_for(cx.backend, id);
                    Item::online(id, number, title, image, &via)
                }
            };
            cx.actions.push(Action::AddToPlaylist(vec![item]));
        }
        EpisodeAction::Download | EpisodeAction::FindTorrent => {}
    }
}
