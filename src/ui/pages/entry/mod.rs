//! An anime's page: what it is, its episodes, and what's like it.

mod details;
mod files;
mod online;
mod order;
mod torrents;

use std::sync::Arc;

use lucide_icons::Icon;

use files::{FilesTab, Leave};
use online::OnlineTab;
use order::OrderTab;
use torrents::TorrentsTab;

use super::media_head::{Head, over_art, set_progress};
use crate::anilist::{Media, MediaId};
use crate::backend::Backend;
use crate::episodes::{self, Episodes};
use crate::filler::{self, Filler};
use crate::jobs::Fetch;
use crate::online::via_for;
use crate::player::Play;
use crate::playlists::Item;
use crate::ui::cards::EpisodeAction;
use crate::ui::cx::{Action, Cx, Page};
use crate::ui::library_menu::open_folder;
use crate::ui::plugins;
use crate::ui::widgets::{Look, button, empty, loading, menu_item, tabs};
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
    files: FilesTab,
    head: Head,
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
            files: FilesTab::default(),
            head: Head::default(),
        }
    }

    /// Open where torrents of an episode are.
    pub fn with_torrents(id: MediaId, episode: i32) -> Self {
        Self {
            tab: Some(Tab::Torrents),
            torrents: TorrentsTab::for_episode(episode),
            ..Self::new(id)
        }
    }

    /// Open at what the anime is about.
    pub fn at_details(id: MediaId) -> Self {
        Self {
            tab: Some(Tab::Details),
            ..Self::new(id)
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
        // AniList knows some episodes' names too.
        if is_new && self.episodes.get().is_none() {
            let named = episodes::known(&cx.backend.db, self.id);
            named.into_iter().for_each(|known| self.episodes.set(known));
        }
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
        let Some((made_from, view)) = self.view.take() else {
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
        self.view = Some((made_from, view));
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
                Tab::Library => match self.files.show(ui, cx, view) {
                    Some(Leave::Online) => self.tab = Some(Tab::Online),
                    Some(Leave::Torrents(episode)) => self.find_torrent(episode),
                    None => {}
                },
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

    fn find_torrent(&mut self, episode: Option<i32>) {
        if let Some(episode) = episode {
            self.torrents = TorrentsTab::for_episode(episode);
        }
        self.tab = Some(Tab::Torrents);
    }

    fn head(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>, view: &EntryView) {
        let (media, entry) = (&view.media, view.entry.as_ref());
        let mut needs_torrent = false;
        let play = |ui: &mut egui::Ui, cx: &mut Cx<'_>| {
            needs_torrent = play_button(ui, cx, view);
        };
        let has_files = cx.backend.files().own(media.id).next().is_some();
        let mut opens_folder = false;
        let more = |ui: &mut egui::Ui| {
            opens_folder = has_files && menu_item(ui, Icon::FolderOpen, "Open folder");
            menu_item(ui, Icon::RefreshCw, "Refresh details")
        };
        if self.head.show(ui, cx, media, entry, play, more) {
            self.start(cx, true);
        }
        if opens_folder {
            open_folder(cx, media.id);
        }
        if needs_torrent {
            self.find_torrent(view.next);
        }
    }
}

/// Says whether there's nowhere to play the next episode from.
fn play_button(ui: &mut egui::Ui, cx: &mut Cx<'_>, view: &EntryView) -> bool {
    let next = view.next_episode();
    let Some(next) = next.filter(|e| e.has_aired || e.file.is_some()) else {
        return false;
    };
    let verb = match &view.entry {
        _ if next.progress > 0.0 => "Resume",
        Some(entry) if entry.progress > 0 => "Continue",
        _ => "Watch",
    };
    let label = format!("{verb} · Ep {}", next.number);
    let is_clicked = button(ui, Look::OnArt, Some(Icon::Play), &label).clicked();
    ui.add_space(4.0);
    let can_play = next.file.is_some() || cx.settings.online_stream.enabled;
    if is_clicked && can_play {
        cx.play(Play::Episode(view.media.id, next.number));
    }
    is_clicked && !can_play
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

/// Does what was asked for on the card of one of `episodes`. `play` is how
/// one of them plays.
fn act_on(
    cx: &mut Cx<'_>,
    media: &Media,
    episodes: &[EpisodeView],
    index: usize,
    action: EpisodeAction,
    play: impl Fn(i32) -> Play,
) {
    let episode = &episodes[index];
    let item = |episode: &EpisodeView| {
        let (title, image) = (cx.title(media), &*episode.image);
        let (id, number) = (media.id, episode.number);
        match (play(number), &episode.file) {
            (Play::Online(.., via), _) => Item::online(id, number, title, image, &via),
            (_, Some(file)) => Item::local(id, number, title, image, &file.path),
            // Then as the anime is watched online.
            _ => Item::online(id, number, title, image, &via_for(cx.backend, id)),
        }
    };
    match action {
        EpisodeAction::Play(once) => cx.play_once(play(episode.number), once),
        EpisodeAction::MarkWatched(true) => cx.backend.mark_watched(media.id, episode.number),
        EpisodeAction::MarkWatched(false) => set_progress(cx, media.id, episode.number - 1),
        EpisodeAction::AddToPlaylist => {
            let items = vec![item(episode)];
            cx.actions.push(Action::AddToPlaylist(items));
        }
        EpisodeAction::AddRest => {
            // From the same place, or it's another episode's gap.
            let has_file = episode.file.is_some();
            let is_it = |e: &&EpisodeView| e.file.is_some() == has_file && e.has_aired;
            let items = episodes[index..].iter().filter(is_it).map(item).collect();
            cx.actions.push(Action::AddToPlaylist(items));
        }
        EpisodeAction::Download | EpisodeAction::FindTorrent => {}
    }
}
