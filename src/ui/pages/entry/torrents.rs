//! Looking for torrents of an anime.

use std::collections::HashSet;
use std::sync::Arc;

use egui::{DragValue, Key, Popup, vec2};
use lucide_icons::Icon;

use crate::anilist::Media;
use crate::backend::Backend;
use crate::episodes;
use crate::jobs::{Fetch, Task};
use crate::player::{Play, TorrentPlay};
use crate::providers::{TorrentQuery, TorrentResult};
use crate::settings::TorrentClientKind;
use crate::torrents;
use crate::ui::cx::Cx;
use crate::ui::theme::Theme;
use crate::ui::widgets::{
    Look, button, check_box, choices, empty, icon_button, line, list_row, loading, menu_choice,
    menu_item, muted, name_and_facts, rows, switch, text_field,
};
use crate::util::format::{ago, file_size};
use crate::views::EntryView;

#[derive(Default)]
pub struct TorrentsTab {
    /// Once the tab was opened.
    search: Option<Search>,
    /// The episode it's to look for, if not the next.
    wanted: Option<i32>,
}

struct Search {
    providers: Vec<(String, String)>,
    provider: String,
    episode: i32,
    is_batch: bool,
    resolution: String,
    text: String,
    found: Fetch<Vec<TorrentResult>>,
    /// The results ticked, by their key.
    chosen: HashSet<String>,
    sending: Option<Task<bool>>,
}

/// What to do with a result.
enum Act {
    Tick,
    Download,
    Stream,
}

impl TorrentsTab {
    pub fn for_episode(episode: i32) -> Self {
        Self {
            search: None,
            wanted: Some(episode),
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>, view: &EntryView) {
        let search = self.search.get_or_insert_with(|| {
            let mut search = Search::new(cx, view, self.wanted);
            search.start(cx, &view.media);
            search
        });
        search.found.poll();
        if let Some(is_sent) = search.sending.as_ref().and_then(Task::take) {
            search.sending = None;
            if is_sent {
                search.chosen.clear();
            }
        }
        if search.controls(ui) {
            search.start(cx, &view.media);
        }
        ui.add_space(8.0);
        search.results(ui, cx, &view.media);
    }
}

impl Search {
    fn new(cx: &Cx<'_>, view: &EntryView, wanted: Option<i32>) -> Self {
        let settings = &cx.settings.torrent;
        let media = &view.media;
        // All of an anime that ended and wasn't started yet.
        let is_batch = wanted.is_none()
            && media.status == "FINISHED"
            && view.progress() == 0
            && !media.is_movie();
        let resolution = match settings.preferred_resolution.as_str() {
            "any" => String::new(),
            resolution => resolution.to_owned(),
        };
        Self {
            providers: torrents::providers(cx.backend),
            provider: settings.default_provider.clone(),
            episode: wanted.or(view.next).unwrap_or(1),
            is_batch,
            resolution,
            text: String::new(),
            found: Fetch::default(),
            chosen: HashSet::new(),
            sending: None,
        }
    }

    fn start(&mut self, cx: &Cx<'_>, media: &Arc<Media>) {
        self.chosen.clear();
        self.found = Fetch::default();
        let mut query = TorrentQuery {
            media: Some(Arc::clone(media)),
            text: self.text.trim().to_owned(),
            episode: if self.is_batch { 0 } else { self.episode },
            batch: self.is_batch,
            resolution: self.resolution.clone(),
            ..TorrentQuery::default()
        };
        let provider = self.provider.clone();
        let find = move |b: &Arc<Backend>| {
            if let Some(media) = &query.media
                && let Ok(known) = episodes::fetch(&b.db, media.id)
            {
                query.anidb_anime = known.anidb_id;
                query.anidb_episode = known.get(query.episode).map_or(0, |e| e.anidb_id);
            }
            torrents::search(b, &provider, &query)
        };
        self.found.start(cx.backend.run(find));
    }

    fn provider_name<'a>(&'a self, id: &'a str) -> &'a str {
        let provider = self.providers.iter().find(|(known, _)| known == id);
        provider.map_or(id, |(_, name)| name)
    }

    /// What to look for and where. Says whether to.
    fn controls(&mut self, ui: &mut egui::Ui) -> bool {
        let mut starts = false;
        ui.horizontal_wrapped(|ui| {
            let name = match self.provider.as_str() {
                torrents::ALL => "All providers",
                id => self.provider_name(id),
            };
            let provider = button(ui, Look::Word, Some(Icon::Globe), name);
            Popup::menu(&provider).show(|ui| {
                let all = (torrents::ALL.to_owned(), "All providers".to_owned());
                for (id, name) in [&all].into_iter().chain(&self.providers) {
                    if menu_choice(ui, *id == self.provider, name) {
                        self.provider.clone_from(id);
                        starts = true;
                    }
                }
            });
            ui.add_enabled_ui(!self.is_batch, |ui| {
                ui.label("Episode");
                let field = DragValue::new(&mut self.episode).range(1..=9999);
                let field = ui.add(field);
                starts |= field.drag_stopped() || (field.lost_focus() && !field.dragged());
            });
            ui.add_space(8.0);
            starts |= switch(ui, &mut self.is_batch).changed();
            ui.label("Batch");
            ui.add_space(8.0);
            let resolutions = [
                ("", "Any"),
                ("2160", "2160p"),
                ("1080", "1080p"),
                ("720", "720p"),
                ("480", "480p"),
            ]
            .map(|(resolution, name)| (resolution.to_owned(), name));
            starts |= choices(ui, &mut self.resolution, &resolutions);
        });
        line(ui, |ui| {
            let hint = "Or search for something else";
            let field = text_field(ui, &mut self.text, hint, 360.0);
            starts |= field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            starts |= button(ui, Look::Word, Some(Icon::Search), "Search").clicked();
        });
        starts
    }

    fn results(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>, media: &Arc<Media>) {
        let Some(results) = self.found.get() else {
            return match self.found.error() {
                Some(e) => {
                    let title = "Couldn't search for torrents";
                    empty(ui, Icon::CloudOff, title, &e.to_string());
                    let again = |ui: &mut egui::Ui| {
                        button(ui, Look::Word, Some(Icon::RefreshCw), "Try again").clicked()
                    };
                    if ui.vertical_centered(again).inner {
                        self.start(cx, media);
                    }
                }
                None => loading(ui),
            };
        };
        if results.is_empty() {
            let text = "Try another episode, any resolution, or your own words.";
            return empty(ui, Icon::Magnet, "No torrents found", text);
        }
        let mut wanted: Vec<TorrentResult> = Vec::new();
        self.selection(ui, cx, results, &mut wanted);
        let mut acts = Vec::new();
        rows(ui, |ui| {
            for (index, result) in results.iter().enumerate() {
                if let Some(act) = ui.push_id(index, |ui| self.row(ui, result)).inner {
                    acts.push((act, result.clone()));
                }
            }
        });
        for (act, result) in acts {
            match act {
                Act::Tick => {
                    let key = key(&result);
                    if !self.chosen.remove(&key) {
                        self.chosen.insert(key);
                    }
                }
                Act::Download => wanted.push(result),
                Act::Stream => {
                    let episode = result.episode_number.unwrap_or(self.episode);
                    let episode = if media.is_movie() { 1 } else { episode };
                    let torrent = TorrentPlay {
                        result,
                        episodes: Vec::new(),
                    };
                    cx.play(Play::Torrent(media.id, episode, Box::new(torrent)));
                }
            }
        }
        if !wanted.is_empty() && self.sending.is_none() {
            let media = Arc::clone(media);
            let send = move |b: &Arc<Backend>| torrents::download(b, &media, &wanted);
            self.sending = Some(cx.backend.attempt(send));
        }
    }

    /// The button for what's ticked.
    fn selection(
        &self,
        ui: &mut egui::Ui,
        cx: &Cx<'_>,
        results: &[TorrentResult],
        wanted: &mut Vec<TorrentResult>,
    ) {
        line(ui, |ui| {
            ui.set_height(36.0);
            if self.sending.is_some() {
                ui.spinner();
                muted(ui, "Sending to the torrent client");
            } else if !self.chosen.is_empty() {
                let client = match cx.settings.torrent.default_client {
                    TorrentClientKind::Transmission => "Transmission",
                    _ => "qBittorrent",
                };
                let label = format!("Send {} to {client}", self.chosen.len());
                if button(ui, Look::Filled, Some(Icon::Download), &label).clicked() {
                    let is_chosen = |r: &&TorrentResult| self.chosen.contains(&key(r));
                    wanted.extend(results.iter().filter(is_chosen).cloned());
                }
            } else {
                muted(ui, format!("{} found", results.len()));
            }
        });
    }

    fn row(&self, ui: &mut egui::Ui, result: &TorrentResult) -> Option<Act> {
        let theme = Theme::of(ui.ctx());
        let mut act = None;
        let menu = |ui: &mut egui::Ui, act: &mut Option<Act>| {
            if result.has_magnet() && menu_item(ui, Icon::Play, "Play without downloading") {
                *act = Some(Act::Stream);
            }
            if menu_item(ui, Icon::Download, "Send to the torrent client") {
                *act = Some(Act::Download);
            }
            if !result.link.is_empty() && menu_item(ui, Icon::ExternalLink, "Open its page") {
                ui.ctx().open_url(egui::OpenUrl::new_tab(&result.link));
            }
            let magnet = torrents::search::magnet_of(result);
            if result.has_magnet() && menu_item(ui, Icon::Copy, "Copy the magnet link") {
                ui.ctx().copy_text(magnet);
            }
        };
        let (row, rect) = list_row(ui, 62.0, 124.0, |ui| {
            let more = icon_button(ui, Icon::Ellipsis, "More");
            Popup::menu(&more).show(|ui| menu(ui, &mut act));
            if icon_button(ui, Icon::Download, "Send to the torrent client").clicked() {
                act = Some(Act::Download);
            }
            if result.has_magnet() && icon_button(ui, Icon::Play, "Play it").clicked() {
                act = Some(Act::Stream);
            }
        });
        let tick = rect.with_max_x(rect.left() + 26.0);
        if check_box(ui, tick, self.chosen.contains(&key(result)), &result.name) {
            act = Some(Act::Tick);
        }
        let text = rect.with_min_x(tick.right() + 14.0);
        name_and_facts(ui, text, &result.name, &self.facts(result), theme.muted);
        // How well it's shared, as a dot before the ends of the row.
        let color = match result.seeders {
            20.. => theme.good(),
            1.. => theme.accent,
            _ => theme.faint,
        };
        let dot = text.left_center() + vec2(-9.0, 9.0);
        ui.painter().circle_filled(dot, 2.5, color);
        Popup::context_menu(&row).show(|ui| menu(ui, &mut act));
        if row.on_hover_text(&result.name).clicked() {
            act = Some(Act::Tick);
        }
        act
    }

    fn facts(&self, result: &TorrentResult) -> String {
        let mut facts = vec![format!(
            "{} seeding, {} getting it",
            result.seeders, result.leechers
        )];
        if self.provider == torrents::ALL {
            facts.push(self.provider_name(&result.provider).to_owned());
        }
        facts.push(result.release_group.clone());
        facts.push(result.resolution.clone());
        match result.episode_number {
            _ if result.is_batch => facts.push("Batch".into()),
            Some(episode) => facts.push(format!("Episode {episode}")),
            None => {}
        }
        let marks = [
            (result.dub, "Dual audio"),
            (result.trusted, "Trusted"),
            (result.confirmed, "Confirmed"),
            (result.is_best_release, "Best release"),
            (result.remake, "Remake"),
        ];
        let marks = marks.into_iter().filter(|(is_so, _)| *is_so);
        facts.extend(marks.map(|(_, name)| name.to_owned()));
        if result.size > 0 {
            facts.push(file_size(result.size));
        }
        facts.extend(result.published().map(ago));
        facts.retain(|fact| !fact.is_empty());
        facts.join(" · ")
    }
}

fn key(result: &TorrentResult) -> String {
    let keys = [&result.info_hash, &result.link, &result.name];
    keys.into_iter()
        .find(|key| !key.is_empty())
        .cloned()
        .unwrap_or_default()
}
