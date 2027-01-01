//! Looking for torrents of an anime.

use std::collections::HashSet;
use std::sync::Arc;

use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{CursorIcon, Key, Rect, RichText, Sense, StrokeKind, Vec2, pos2, vec2};
use lucide_icons::Icon;

use crate::anilist::Media;
use crate::backend::Backend;
use crate::episodes;
use crate::jobs::{Fetch, Task};
use crate::player::{Once, Play, TorrentPlay};
use crate::providers::{TorrentQuery, TorrentResult};
use crate::settings::{Screen, TorrentClientKind};
use crate::torrents;
use crate::ui::cx::Cx;
use crate::ui::theme::{self, RADIUS, Theme};
use crate::ui::widgets::{
    BAR_HEIGHT, Button, Hint, Look, NumberField, Size, at_end, check_box, context_menu,
    dropdown_of, empty, failed, icon_field, is_unseen, menu, menu_item, paint_middle,
    paint_waiting, switch,
};
use crate::util::format::{ago, file_size};
use crate::views::EntryView;

/// How high a result is, with the line below it.
const ROW: f32 = 63.0;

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
    /// Play it while it downloads.
    Stream(Option<Once>),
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
        ui.add_space(16.0 - ui.spacing().item_spacing.y);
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
        const PROVIDER: f32 = 176.0;
        const SMALL: f32 = 96.0;
        const LEAST: f32 = 160.0;
        let mut starts = false;
        ui.horizontal_wrapped(|ui| {
            let all = format!("All providers ({})", self.providers.len());
            let mut providers = vec![(torrents::ALL.to_owned(), all)];
            providers.extend(self.providers.iter().cloned());
            starts |= dropdown_of(ui, "provider", PROVIDER, &mut self.provider, &providers);
            ui.add_enabled_ui(!self.is_batch, |ui| {
                let field = NumberField::new("episode", SMALL, 1..=9999).label("Ep");
                starts |= field.show(ui, &mut self.episode);
            });
            let resolutions = [
                ("", "Any"),
                ("2160", "2160p"),
                ("1080", "1080p"),
                ("720", "720p"),
                ("480", "480p"),
            ]
            .map(|(resolution, name)| (resolution.to_owned(), name));
            starts |= dropdown_of(ui, "resolution", SMALL, &mut self.resolution, &resolutions);
            ui.add_space(4.0);
            starts |= switch(ui, &mut self.is_batch).changed();
            let batch = RichText::new("Batch").font(theme::sans(14.0));
            ui.label(batch.color(Theme::of(ui.ctx()).muted));
            ui.add_space(4.0);
            let search = 102.0;
            let width = (ui.available_size_before_wrap().x - search - 8.0).max(LEAST);
            let field = icon_field(ui, Icon::Search, &mut self.text, "Custom query", width);
            starts |= field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            let button = Button::new("Search").look(Look::Filled).with(Icon::Search);
            let button = button.wide(search).loading(self.found.is_loading());
            starts |= button.show(ui).clicked();
        });
        starts
    }

    fn results(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>, media: &Arc<Media>) {
        const BAR: f32 = 50.0;
        let Some(results) = self.found.get() else {
            if let Some(e) = self.found.error() {
                let title = "Couldn't search for torrents";
                if failed(ui, title, &e.to_string(), false) {
                    self.start(cx, media);
                }
                return;
            }
            let size = vec2(ui.available_width(), 160.0);
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            return paint_waiting(ui, rect, 12);
        };
        if results.is_empty() {
            return empty(ui, Icon::Magnet, "No torrents found", "");
        }
        ui.spacing_mut().item_spacing.y = 0.0;
        let mut wanted: Vec<TorrentResult> = Vec::new();
        let bar = ui.cursor().with_max_y(ui.cursor().top() + BAR);
        let has_bar = !self.chosen.is_empty();
        if has_bar {
            ui.add_space(BAR + 16.0);
        }
        let mut acts = Vec::new();
        let screen = cx.settings.playback.stream_screen;
        let line = Theme::of(ui.ctx()).line();
        let top = ui.cursor().top();
        ui.painter().hline(ui.max_rect().x_range(), top, line);
        for (index, result) in results.iter().enumerate() {
            if is_unseen(ui, ROW) {
                continue;
            }
            if let Some(act) = ui.push_id(index, |ui| self.row(ui, result, screen)).inner {
                acts.push((act, result.clone()));
            }
        }
        if has_bar {
            // It stays in sight, over the results that went under it.
            let top = bar.top().max(ui.clip_rect().top() + BAR_HEIGHT + 12.0);
            let bar = bar.translate(vec2(0.0, top - bar.top()));
            self.selection(ui, cx, bar, results, &mut wanted);
        }
        for (act, result) in acts {
            match act {
                Act::Tick => {
                    let key = key(&result);
                    if !self.chosen.remove(&key) {
                        self.chosen.insert(key);
                    }
                }
                Act::Download => wanted.push(result),
                Act::Stream(once) => {
                    let episode = result.episode_number.unwrap_or(self.episode);
                    let episode = if media.is_movie() { 1 } else { episode };
                    let torrent = TorrentPlay {
                        result,
                        episodes: Vec::new(),
                    };
                    cx.play_once(Play::Torrent(media.id, episode, Box::new(torrent)), once);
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
        rect: Rect,
        results: &[TorrentResult],
        wanted: &mut Vec<TorrentResult>,
    ) {
        let theme = Theme::of(ui.ctx());
        // What's below it isn't clicked through it.
        ui.interact(rect, ui.scope_id().with("chosen"), Sense::click());
        let (painter, line) = (ui.painter(), theme.line());
        painter.rect(rect, RADIUS, theme.background, line, StrokeKind::Inside);
        let at = rect.left_center() + vec2(17.0, 0.0);
        let text = format!("{} selected", self.chosen.len());
        let font = theme::medium(13.0);
        paint_middle(painter, at, &text, font, theme.text, rect.width());
        let client = match cx.settings.torrent.default_client {
            TorrentClientKind::Transmission => "Transmission",
            _ => "qBittorrent",
        };
        let label = format!("Send to {client}");
        at_end(ui, rect.shrink2(vec2(9.0, 0.0)), |ui| {
            let send = Button::new(&label).look(Look::Filled).size(Size::Small);
            let send = send.with(Icon::ArrowDownToLine);
            if send.loading(self.sending.is_some()).show(ui).clicked() {
                let is_chosen = |r: &&TorrentResult| self.chosen.contains(&key(r));
                wanted.extend(results.iter().filter(is_chosen).cloned());
            }
        });
    }

    fn row(&self, ui: &mut egui::Ui, result: &TorrentResult, screen: Screen) -> Option<Act> {
        let theme = Theme::of(ui.ctx());
        let mut act = None;
        let items = |ui: &mut egui::Ui, act: &mut Option<Act>| {
            if result.has_magnet() {
                if menu_item(ui, Icon::Play, "Stream") {
                    *act = Some(Act::Stream(None));
                }
                let elsewhere = match screen {
                    Screen::Here => "Stream in mpv",
                    Screen::Mpv => "Stream in in-app player",
                };
                if menu_item(ui, Icon::MonitorPlay, elsewhere) {
                    *act = Some(Act::Stream(Some(Once::Elsewhere)));
                }
            }
            if !result.link.is_empty() && menu_item(ui, Icon::ExternalLink, "Open page") {
                ui.ctx().open_url(egui::OpenUrl::new_tab(&result.link));
            }
            if result.has_magnet() && menu_item(ui, Icon::Copy, "Copy magnet") {
                let magnet = torrents::search::magnet_of(result);
                ui.ctx().copy_text(magnet);
            }
        };
        let size = vec2(ui.available_width(), ROW);
        let (whole, _) = ui.allocate_exact_size(size, Sense::hover());
        let row = ui.interact(whole, ui.scope_id().with("row"), Sense::click());
        let is_on = self.chosen.contains(&key(result));
        let painter = ui.painter();
        let y = whole.bottom() - 0.5;
        painter.hline(whole.x_range(), y, theme.line());
        let rect = whole.with_max_y(whole.bottom() - 1.0);
        if is_on {
            let mark = rect.with_max_x(rect.left() + 2.0);
            painter.rect_filled(mark, 0.0, theme.text);
        }
        let end = at_end(ui, rect.shrink2(vec2(12.0, 0.0)), |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let more = Button::icon(Icon::Ellipsis, "More").size(Size::Small);
            menu(&more.show(ui)).show(|ui| items(ui, &mut act));
            let get = Button::new("Download").size(Size::Small);
            if get.show(ui).clicked() {
                act = Some(Act::Download);
            }
        });
        let center = rect.left_center() + vec2(20.0, 0.0);
        let square = Rect::from_center_size(center, Vec2::splat(28.0));
        if check_box(ui, square, is_on, &result.name) {
            act = Some(Act::Tick);
        }
        let painter = ui.painter();
        let at = pos2(center.x + 20.0, rect.center().y - 9.0);
        let width = end - 12.0 - at.x;
        let (name, font) = (&result.name, theme::medium(14.0));
        paint_middle(painter, at, name, font, theme.text, width);
        let color = match result.seeders {
            21.. => theme.good(),
            1.. => theme.warning(),
            _ => theme.word(0xbe_12_3c, 0xfd_a4_af),
        };
        let mut job = LayoutJob::default();
        let small = theme::sans(12.0);
        for (text, font, color) in [
            (result.seeders.to_string(), theme::medium(12.0), color),
            (
                format!("/{} seeding", result.leechers),
                small.clone(),
                theme.faint,
            ),
            (self.facts(result), small, theme.muted),
        ] {
            job.append(&text, 0.0, TextFormat::simple(font, color));
        }
        job.wrap = TextWrapping::truncate_at_width(width);
        let facts = painter.layout_job(job);
        let at = at + vec2(0.0, 19.0 - facts.size().y / 2.0);
        painter.galley(at, facts, theme.muted);
        context_menu(&row).show(|ui| items(ui, &mut act));
        let row = row.on_hover_cursor(CursorIcon::PointingHand);
        if row.hint(&result.name).clicked() {
            act = Some(Act::Tick);
        }
        act
    }

    /// What it is, each after a dot.
    fn facts(&self, result: &TorrentResult) -> String {
        let mut facts = Vec::new();
        if self.provider == torrents::ALL {
            facts.push(self.provider_name(&result.provider).to_owned());
        }
        facts.push(result.release_group.clone());
        facts.push(result.resolution.clone());
        match result.episode_number {
            _ if result.is_batch => facts.push("Batch".into()),
            Some(episode) => facts.push(format!("Ep {episode}")),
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
        facts.iter().map(|fact| format!(" · {fact}")).collect()
    }
}

fn key(result: &TorrentResult) -> String {
    let keys = [&result.info_hash, &result.link, &result.name];
    keys.into_iter()
        .find(|key| !key.is_empty())
        .cloned()
        .unwrap_or_default()
}
