//! An anime's page: what it is, its episodes, and what's like it.

mod details;
mod online;
mod torrents;

use std::sync::Arc;

use egui::{Label, Popup, RichText, Sense, Slider, vec2};
use lucide_icons::Icon;

use online::OnlineTab;
use torrents::TorrentsTab;

use crate::anilist::{EntryUpdate, Media, MediaId};
use crate::episodes::{self, Episodes};
use crate::jobs::Fetch;
use crate::player::Play;
use crate::ui::cards::{
    self, EPISODE_WIDTH, EpisodeAction, Offer, episode_card, format_name, status_menu,
};
use crate::ui::cx::{Cx, Page, Route};
use crate::ui::theme::{self, Theme};
use crate::ui::widgets::{
    BAR_HEIGHT, Look, PAGE_MARGIN, backdrop, button, choices, empty, grid, heading, icon_button,
    loading, menu_item, menu_label, paint_picture, tabs,
};
use crate::util::format::{count, countdown, plain_text, sentence};
use crate::views::{self, EntryView, EpisodeView};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    Library,
    Online,
    Torrents,
    Details,
}

pub struct EntryPage {
    id: MediaId,
    is_started: bool,
    media: Fetch<Arc<Media>>,
    episodes: Fetch<Episodes>,
    /// What's shown, and the backend's revision it was made from.
    view: Option<(u64, EntryView)>,
    /// The library's when there's something in it, until one is chosen.
    tab: Option<Tab>,
    online: OnlineTab,
    torrents: TorrentsTab,
    is_expanded: bool,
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
            view: None,
            tab: None,
            online: OnlineTab::default(),
            torrents: TorrentsTab::default(),
            is_expanded: false,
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

    /// Makes the view anew when something it's made from changed.
    fn update(&mut self, cx: &Cx<'_>) {
        if !self.is_started {
            self.is_started = true;
            self.start(cx, false);
        }
        let mut is_new = self.media.poll();
        is_new |= self.episodes.poll();
        let revision = cx.backend.revision();
        is_new |= self
            .view
            .as_ref()
            .is_none_or(|(made_from, _)| *made_from != revision);
        if is_new && let Some(media) = self.media.get() {
            let none = Episodes::default();
            let info = self.episodes.get().unwrap_or(&none);
            let view = views::entry(cx.backend, Arc::clone(media), info);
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
        let art = ui.max_rect().with_max_y(ui.max_rect().top() + 540.0);
        backdrop(ui, cx.images, view.media.banner(), art, 0.8);
        let margin = egui::Margin {
            left: PAGE_MARGIN as i8,
            right: PAGE_MARGIN as i8,
            top: BAR_HEIGHT as i8 + 60,
            bottom: 60,
        };
        egui::Frame::new().inner_margin(margin).show(ui, |ui| {
            self.head(ui, cx, view);
            ui.add_space(24.0);

            let here =
                view.episodes.iter().filter(|e| e.file.is_some()).count() + view.others.len();
            let first = if here > 0 { Tab::Library } else { Tab::Online };
            let mut tab = self.tab.unwrap_or(first);
            let library = (here > 0).then_some(here);
            let options = [
                (Tab::Library, "Library", library),
                (Tab::Online, "Watch online", None),
                (Tab::Torrents, "Torrents", None),
                (Tab::Details, "Details", None),
            ];
            tabs(ui, &mut tab, &options);
            if tab != self.tab.unwrap_or(first) {
                self.tab = Some(tab);
            }
            ui.add_space(12.0);
            match tab {
                Tab::Library => self.library_tab(ui, cx, view, here),
                Tab::Online => self.online.show(ui, cx, view),
                Tab::Torrents => self.torrents.show(ui, cx, view),
                Tab::Details => details::show(ui, cx, &view.media),
            }
        });
    }

    fn head(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>, view: &EntryView) {
        const COVER: egui::Vec2 = vec2(176.0, 264.0);
        let theme = Theme::of(ui.ctx());
        ui.horizontal_top(|ui| {
            let (cover, _) = ui.allocate_exact_size(COVER, Sense::hover());
            ui.painter().rect_filled(cover, 8.0, theme.surface);
            paint_picture(ui, cx.images, view.media.cover(), cover, 8.0, 1.0);
            ui.add_space(24.0);
            ui.vertical(|ui| {
                ui.set_max_width(ui.available_width().min(860.0));
                ui.spacing_mut().item_spacing.y = 10.0;
                self.about(ui, cx, &view.media);
                ui.add_space(6.0);
                self.actions(ui, cx, view);
            });
        });
    }

    /// The title and what kind of anime it is.
    fn about(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>, media: &Arc<Media>) {
        let theme = Theme::of(ui.ctx());
        let title = cx.title(media).to_owned();
        ui.add(Label::new(RichText::new(&title).font(theme::bold(40.0))).wrap());
        let others = [&media.title.romaji, &media.title.english];
        if let Some(other) = others.into_iter().find(|t| !t.is_empty() && **t != title) {
            ui.label(RichText::new(other).size(15.0).color(theme.ink(0.6)));
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            for (index, (fact, color)) in facts(media, theme).into_iter().enumerate() {
                if index > 0 {
                    ui.label(RichText::new("·").color(theme.ink(0.25)));
                }
                ui.label(RichText::new(fact).color(color));
            }
        });
        ui.horizontal_wrapped(|ui| {
            for genre in media.genres.iter().take(4) {
                let word = RichText::new(genre).size(13.0).color(theme.ink(0.6));
                let word = ui.add(Label::new(word).sense(Sense::click()));
                if word
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    cx.open(Route::Genre(genre.clone()));
                }
            }
        });
        self.description(ui, &plain_text(&media.description));
    }

    fn description(&mut self, ui: &mut egui::Ui, text: &str) {
        if text.is_empty() {
            return;
        }
        let theme = Theme::of(ui.ctx());
        let lines = if self.is_expanded { usize::MAX } else { 2 };
        let (font, color) = (theme::sans(14.5), theme.ink(0.72));
        let width = ui.available_width();
        let galley = crate::ui::widgets::fit_text(ui.painter(), text, font, color, width, lines);
        let is_cut = galley.elided;
        ui.label(galley);
        let label = if self.is_expanded {
            "Show less"
        } else {
            "Read more"
        };
        if is_cut || self.is_expanded {
            let word = RichText::new(label).font(theme::medium(13.5));
            let word = ui.add(Label::new(word).sense(Sense::click()));
            if word
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                self.is_expanded = !self.is_expanded;
            }
        }
    }

    /// Play, and the list's status, progress and score.
    fn actions(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>, view: &EntryView) {
        let media = &view.media;
        ui.horizontal_wrapped(|ui| {
            if let Some(next) = view
                .next_episode()
                .filter(|e| e.has_aired || e.file.is_some())
            {
                let verb = match &view.entry {
                    _ if next.progress > 0.0 => "Resume",
                    Some(entry) if entry.progress > 0 => "Continue",
                    _ => "Watch",
                };
                let label = format!("{verb} · Ep {}", next.number);
                if button(ui, Look::OnArt, Some(Icon::Play), &label).clicked() {
                    cx.play(Play::Episode(media.id, next.number));
                }
                ui.add_space(4.0);
            }
            let (symbol, label) = match &view.entry {
                Some(entry) => (Icon::ChevronDown, entry.status.label()),
                None => (Icon::Plus, "Add to list"),
            };
            let status = button(ui, Look::Word, Some(symbol), label);
            Popup::menu(&status).show(|ui| status_menu(ui, cx, media, view.entry.as_ref()));
            if let Some(entry) = &view.entry {
                progress_editor(ui, cx, media, entry.progress);
                score_editor(ui, cx, media, entry.score);
            }
            let more = icon_button(ui, Icon::Ellipsis, "More");
            Popup::menu(&more).show(|ui| {
                let open = |ui: &egui::Ui, url| ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                if menu_item(ui, Icon::ExternalLink, "View on AniList") {
                    open(ui, format!("https://anilist.co/anime/{}", media.id));
                }
                if let Some(id) = media.id_mal
                    && menu_item(ui, Icon::ExternalLink, "View on MyAnimeList")
                {
                    open(ui, format!("https://myanimelist.net/anime/{id}"));
                }
                if menu_item(ui, Icon::RefreshCw, "Refresh details") {
                    self.start(cx, true);
                }
            });
        });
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
            cx.backend.finished_episode(view.media.id, episode.number);
        }
        EpisodeAction::MarkWatched(false) => {
            set_progress(cx, view.media.id, episode.number - 1);
        }
        EpisodeAction::Download | EpisodeAction::FindTorrent => {}
    }
}

fn set_progress(cx: &Cx<'_>, media_id: MediaId, progress: i32) {
    cx.backend.update_entry(EntryUpdate {
        media_id,
        progress: Some(progress.max(0)),
        ..EntryUpdate::default()
    });
}

/// The score, format, season and so on, in their colours.
fn facts(media: &Media, theme: Theme) -> Vec<(String, egui::Color32)> {
    let plain = theme.ink(0.78);
    let mut facts = Vec::new();
    if let Some(score) = media.average_score {
        let color = match score {
            75.. => theme.good(),
            60..75 => theme.text,
            _ => theme.muted,
        };
        facts.push((format!("{score}%"), color));
    }
    facts.push((format_name(&media.format), plain));
    if let Some(year) = media.year() {
        let season = sentence(&media.season);
        facts.push((format!("{season} {year}").trim().to_owned(), plain));
    }
    if media.total_episodes() > 0 {
        facts.push((count(media.total_episodes() as usize, "episode"), plain));
    }
    if let Some(next) = &media.next_airing_episode {
        let left = countdown(next.airing_at - chrono::Utc::now().timestamp());
        facts.push((format!("Ep {} in {left}", next.episode), theme.accent));
    }
    let status = match media.status.as_str() {
        "RELEASING" => ("Airing".to_owned(), theme.good()),
        "NOT_YET_RELEASED" => ("Not out yet".to_owned(), theme.muted),
        other => (sentence(other), theme.muted),
    };
    facts.push(status);
    facts.retain(|(fact, _)| !fact.is_empty());
    facts
}

/// − 7 / 24 +
fn progress_editor(ui: &mut egui::Ui, cx: &Cx<'_>, media: &Media, progress: i32) {
    let total = media.episodes.unwrap_or(0);
    let can_lower = progress > 0;
    let lower = |ui: &mut egui::Ui| icon_button(ui, Icon::Minus, "One episode less").clicked();
    if ui.add_enabled_ui(can_lower, lower).inner {
        set_progress(cx, media.id, progress - 1);
    }
    let of = if total > 0 {
        total.to_string()
    } else {
        "?".to_owned()
    };
    ui.label(RichText::new(format!("{progress} / {of}")).font(theme::medium(13.5)));
    let can_raise = total == 0 || progress < total;
    let raise = |ui: &mut egui::Ui| icon_button(ui, Icon::Plus, "One episode more").clicked();
    if ui.add_enabled_ui(can_raise, raise).inner {
        cx.backend.finished_episode(media.id, progress + 1);
    }
}

fn score_editor(ui: &mut egui::Ui, cx: &Cx<'_>, media: &Media, score: f64) {
    let label = if score > 0.0 {
        format!("{:.1}", score / 10.0)
    } else {
        "Score".to_owned()
    };
    let star = button(ui, Look::Word, Some(Icon::Star), &label);
    let id = ui.scope_id().with("score");
    Popup::menu(&star)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            // Kept here while it's being dragged: only the result is saved.
            let mut value = ui.data(|d| d.get_temp(id)).unwrap_or(score / 10.0);
            menu_label(ui, "Your score, 0 for none");
            let slider = ui.add(Slider::new(&mut value, 0.0..=10.0).step_by(0.5));
            ui.data_mut(|d| d.insert_temp(id, value));
            if slider.drag_stopped() || (slider.changed() && !slider.dragged()) {
                cx.backend.update_entry(EntryUpdate {
                    media_id: media.id,
                    score: Some(value * 10.0),
                    ..EntryUpdate::default()
                });
            }
        });
}
