//! Discover: what's popular now, soon and always, and what's like something
//! the user watched.

use std::sync::Arc;

use egui::{Align2, Rect, RichText, Sense, Ui, UiBuilder, Vec2, pos2, vec2};
use lucide_icons::Icon;

use super::hero;
use crate::anilist::{Discover, Media, MediaKind, MediaPage, SearchParams};
use crate::jobs::{Fetch, Task};
use crate::recommended::{self, Recommended};
use crate::searches::GENRES;
use crate::settings::Holiday;
use crate::ui::cards;
use crate::ui::cx::{Cx, Page, Route};
use crate::ui::holiday;
use crate::ui::plugins;
use crate::ui::theme::{self, Theme};
use crate::ui::widgets::{
    BAR_HEIGHT, Look, PAGE_MARGIN, backdrop, button, failed, fit_text, heading, heading_with,
    inside, loading, page_title, row,
};
use crate::util::Error;
use crate::util::format::{anime_season, sentence};

/// How far the rows reach up over the picture.
const OVERLAP: f32 = 56.0;

/// How many the picture goes through, and how long each is there.
const FEATURED: usize = 6;
const TURN: f64 = 9.0;

/// The rows of manga: a title, the search, and where it's from.
const MANGA: [(&str, &str, Option<&str>); 4] = [
    ("Trending now", "TRENDING_DESC", None),
    ("Popular manhwa", "POPULARITY_DESC", Some("KR")),
    ("All-time popular", "POPULARITY_DESC", None),
    ("Top rated", "SCORE_DESC", None),
];

#[derive(Default)]
pub struct DiscoverPage {
    kind: MediaKind,
    anime: Fetch<Discover>,
    /// Rows of [`MANGA`], asked for once they're shown.
    manga: [Fetch<MediaPage>; MANGA.len()],
    recommended: Option<Task<Option<Recommended>>>,
    because: Option<Recommended>,
    /// The holiday whose anime these are.
    holiday: Holiday,
    picks: Fetch<MediaPage>,
    featured: usize,
    /// When the next one is featured.
    turns_at: f64,
}

/// A row of the page: its title, what's in it, and the search it's from.
struct Row {
    title: String,
    media: Vec<Arc<Media>>,
    address: String,
}

impl DiscoverPage {
    fn load(&mut self, cx: &Cx<'_>) {
        match self.kind {
            MediaKind::Anime => {
                // What it was the last time, until it's there anew.
                if self.anime.get().is_none()
                    && let Some(known) = cx.backend.anilist.known_discover()
                {
                    self.anime.set(known);
                }
                self.anime.start(cx.backend.run(|b| b.anilist.discover()));
            }
            MediaKind::Manga => {
                for (fetch, (_, sort, country)) in self.manga.iter_mut().zip(MANGA) {
                    let params = SearchParams {
                        kind: MediaKind::Manga,
                        sort: vec![sort.to_owned()],
                        country: country.map(str::to_owned),
                        ..row_of()
                    };
                    fetch.start(cx.backend.run(move |b| b.anilist.search(&params)));
                }
            }
        }
    }

    fn poll(&mut self, cx: &Cx<'_>) {
        let is_idle = match self.kind {
            MediaKind::Anime => self.anime.is_idle(),
            MediaKind::Manga => self.manga[0].is_idle(),
        };
        if is_idle {
            self.load(cx);
        }
        self.anime.poll();
        for fetch in &mut self.manga {
            fetch.poll();
        }
        let find = || cx.backend.run(|b| recommended::row(b));
        let task = self.recommended.get_or_insert_with(find);
        if let Some(Some(row)) = task.take() {
            let shown = row.clone();
            cx.backend.run(move |b| recommended::prepare(b, &shown));
            self.because = Some(row);
        }

        let holiday = cx.settings.ui.holiday.now();
        if holiday != self.holiday {
            self.holiday = holiday;
            self.picks = Fetch::default();
            if let Some((_, params)) = holiday.picks() {
                let params = SearchParams {
                    per_page: 20,
                    page: 1,
                    is_adult: Some(false),
                    ..params
                };
                self.picks
                    .start(cx.backend.run(move |b| b.anilist.search(&params)));
            }
        }
        self.picks.poll();
    }

    /// The rows from AniList, or why there are none; `None` while it's asked.
    fn rows(&self) -> Option<Result<Vec<Row>, &Error>> {
        if self.kind == MediaKind::Anime {
            let Some(found) = self.anime.get() else {
                return self.anime.error().map(Err);
            };
            return Some(Ok(anime_rows(found)));
        }
        let first = &self.manga[0];
        if first.get().is_none() {
            return first.error().map(Err);
        }
        let row =
            |(fetch, (title, sort, country)): (&Fetch<MediaPage>, (&str, &str, Option<&str>))| {
                let country = country.map_or(String::new(), |c| format!("country={c}&"));
                Row {
                    title: title.to_owned(),
                    media: fetch
                        .get()
                        .map(|page| page.media.clone())
                        .unwrap_or_default(),
                    address: format!("{country}sort={sort}&type=MANGA"),
                }
            };
        Some(Ok(self.manga.iter().zip(MANGA).map(row).collect()))
    }

    fn is_loading(&self) -> bool {
        match self.kind {
            MediaKind::Anime => self.anime.is_loading(),
            MediaKind::Manga => self.manga[0].is_loading(),
        }
    }
}

fn row_of() -> SearchParams {
    SearchParams {
        is_adult: Some(false),
        page: 1,
        per_page: 20,
        ..SearchParams::default()
    }
}

fn anime_rows(found: &Discover) -> Vec<Row> {
    let row = |title: String, media: &[Arc<Media>], address: String| Row {
        title,
        media: media.to_vec(),
        address,
    };
    let sorted = |sort: &str| format!("sort={sort}");
    let ((now, year), (next, next_year)) = (anime_season(0), anime_season(3));
    let of = |season, year| format!("season={season}&sort=POPULARITY_DESC&year={year}");
    vec![
        row(
            "Trending now".to_owned(),
            &found.trending,
            sorted("TRENDING_DESC"),
        ),
        row(
            format!("Popular in {} {year}", sentence(now)),
            &found.this_season,
            of(now, year),
        ),
        row(
            format!("Coming in {} {next_year}", sentence(next)),
            &found.next_season,
            of(next, next_year),
        ),
        row(
            "All-time popular".to_owned(),
            &found.popular,
            sorted("POPULARITY_DESC"),
        ),
        row(
            "Top rated".to_owned(),
            &found.top_rated,
            sorted("SCORE_DESC"),
        ),
    ]
}

impl Page for DiscoverPage {
    fn show(&mut self, ui: &mut Ui, cx: &mut Cx<'_>) {
        self.poll(cx);
        let rows = self.rows().map(|rows| rows.map_err(ToString::to_string));
        let top = ui.max_rect().min;
        let featured: Vec<Arc<Media>> = match &rows {
            Some(Ok(rows)) => rows
                .first()
                .map(|row| featured(row, cx))
                .unwrap_or_default(),
            _ => Vec::new(),
        };
        if featured.is_empty() {
            ui.add_space(BAR_HEIGHT + 24.0);
        } else {
            self.show_featured(ui, cx, &featured);
        }
        let margin = egui::Margin {
            left: PAGE_MARGIN as i8,
            right: PAGE_MARGIN as i8,
            top: 0,
            bottom: 60,
        };
        egui::Frame::new().inner_margin(margin).show(ui, |ui| {
            if featured.is_empty() {
                page_title(ui, "Discover");
                ui.add_space(16.0);
            }
            plugins::slot(ui, cx, "after-discover-screen-header");
            match rows {
                None => loading(ui),
                Some(Err(why)) => {
                    let title = "Couldn't reach AniList";
                    if failed(ui, title, &why, self.is_loading()) {
                        self.load(cx);
                    }
                }
                Some(Ok(rows)) => self.show_rows(ui, cx, &rows),
            }
        });
        if cx.settings.manga.enabled {
            let right = top.x + ui.max_rect().width() - PAGE_MARGIN;
            let corner = pos2(right, top.y + BAR_HEIGHT + 12.0);
            self.kinds(ui, corner);
        }
    }
}

impl DiscoverPage {
    fn kinds(&mut self, ui: &mut Ui, corner: egui::Pos2) {
        let rect = Align2::RIGHT_TOP.anchor_size(corner, vec2(200.0, 36.0));
        inside(ui, "kinds", rect, |ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                for (kind, name) in [(MediaKind::Manga, "Manga"), (MediaKind::Anime, "Anime")] {
                    let look = if self.kind == kind {
                        Look::Chosen
                    } else {
                        Look::Word
                    };
                    if button(ui, look, None, name).clicked() && self.kind != kind {
                        self.kind = kind;
                        self.featured = 0;
                    }
                }
            });
        });
    }

    fn show_rows(&mut self, ui: &mut Ui, cx: &mut Cx<'_>, rows: &[Row]) {
        if self.kind == MediaKind::Anime {
            // From the user's own list, so it comes first.
            if let Some(row) = &self.because {
                let title = format!("Because you watched {}", cx.title(&row.because));
                if heading_with(ui, &title, "Anime page") {
                    cx.open_media(&row.because);
                }
                posters(ui, cx, &title, &row.media);
            }
            self.holiday_row(ui, cx);
        }
        if rows.iter().all(|row| row.media.is_empty()) {
            let why = "AniList returned nothing. Check your connection.";
            let title = "Nothing to discover right now";
            if failed(ui, title, why, self.is_loading()) {
                self.load(cx);
            }
        }
        for row in rows.iter().filter(|row| !row.media.is_empty()) {
            if heading_with(ui, &row.title, "See all") {
                cx.open(Route::Find(row.address.clone()));
            }
            posters(ui, cx, &row.title, &row.media);
        }
        heading(ui, "Genres", None);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(4.0);
            for genre in GENRES {
                if button(ui, Look::Word, None, genre).clicked() {
                    cx.open(Route::Genre(self.kind, genre.to_owned()));
                }
            }
        });
    }

    fn holiday_row(&self, ui: &mut Ui, cx: &mut Cx<'_>) {
        let (Some((title, params)), Some(found)) = (self.holiday.picks(), self.picks.get()) else {
            return;
        };
        if found.media.is_empty() {
            return;
        }
        ui.horizontal(|ui| {
            let (icon, _) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::hover());
            let painter = ui.painter();
            holiday::icon::paint(painter, icon.center(), 24.0, 0.0, self.holiday);
            ui.vertical(|ui| {
                if heading_with(ui, title, "See all") {
                    let pick = |key: &str, of: &[String]| {
                        of.first()
                            .map(|name| format!("{key}={name}&sort=POPULARITY_DESC"))
                    };
                    let address = pick("genre", &params.genres);
                    let address = address.or_else(|| pick("tag", &params.tags));
                    cx.open(Route::Find(address.unwrap_or_default()));
                }
            });
        });
        posters(ui, cx, title, &found.media);
    }

    /// One of the trending ones over its picture; another every few seconds
    /// unless it's pointed at.
    fn show_featured(&mut self, ui: &mut Ui, cx: &mut Cx<'_>, all: &[Arc<Media>]) {
        let height = (ui.ctx().content_rect().height() * 0.62).clamp(400.0, 640.0);
        let size = vec2(ui.available_width(), height);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        ui.add_space(-OVERLAP - ui.spacing().item_spacing.y);

        let now = ui.input(|i| i.time);
        let is_held = ui.rect_contains_pointer(rect) || ui.memory(|m| m.focused().is_some());
        if self.turns_at == 0.0 || is_held {
            self.turns_at = now + TURN;
        } else if now >= self.turns_at {
            self.featured += 1;
            self.turns_at = now + TURN;
        }
        self.featured %= all.len();
        if all.len() > 1 && ui.input(|i| i.focused) {
            let left = std::time::Duration::from_secs_f64(self.turns_at - now);
            ui.ctx().request_repaint_after(left);
        }
        let media = &all[self.featured];
        // What it was before is still there while the next fades in.
        backdrop(ui, cx.images, media.banner(), rect, 1.0);

        let right = rect.right() - PAGE_MARGIN;
        let bottom = rect.bottom() - OVERLAP - 40.0;
        let left = rect.left() + PAGE_MARGIN;
        let words = Rect::from_min_max(
            pos2(left, rect.top()),
            pos2((left + 768.0).min(right - 220.0), bottom),
        );
        let builder = UiBuilder::new()
            .id_salt("words")
            .max_rect(words)
            .layout(egui::Layout::bottom_up(egui::Align::Min));
        featured_words(&mut ui.new_child(builder), cx, media, self.featured + 1);
        if all.len() > 1 {
            hero::arrows(
                ui,
                &mut self.featured,
                all.len(),
                pos2(right, bottom - 18.0),
            );
        }
    }
}

/// The first of a row that have a picture for it.
fn featured(row: &Row, cx: &Cx<'_>) -> Vec<Arc<Media>> {
    let has_picture = |media: &&Arc<Media>| !media.banner_image.is_empty();
    let media = row.media.iter().filter(has_picture);
    let media = media.filter(|media| is_shown(media, cx));
    media.take(FEATURED).cloned().collect()
}

/// What it says over the picture, from the bottom up.
fn featured_words(ui: &mut Ui, cx: &mut Cx<'_>, media: &Media, place: usize) {
    let theme = Theme::of(ui.ctx());
    ui.spacing_mut().item_spacing.y = 0.0;
    ui.horizontal(|ui| {
        let (icon, label) = match media.kind() {
            MediaKind::Anime => (Icon::Play, "Watch now"),
            MediaKind::Manga => (Icon::BookOpen, "Read"),
        };
        if button(ui, Look::OnArt, Some(icon), label).clicked() {
            cx.open_media(media);
        }
        let is_anime = media.kind() == MediaKind::Anime;
        if is_anime && button(ui, Look::Word, None, "Details").clicked() {
            cx.open(Route::AnimeDetails(media.id));
        }
    });
    ui.add_space(16.0);
    let season = media
        .year()
        .map(|year| format!("{} {year}", sentence(&media.season)));
    let facts = [
        media.average_score.map(|score| format!("{score}%")),
        Some(cards::format_name(&media.format)),
        season.map(|season| season.trim().to_owned()),
        Some(
            media
                .genres
                .iter()
                .take(3)
                .cloned()
                .collect::<Vec<_>>()
                .join(", "),
        ),
    ];
    let facts: Vec<String> = facts
        .into_iter()
        .flatten()
        .filter(|f| !f.is_empty())
        .collect();
    ui.label(
        RichText::new(facts.join(" · "))
            .size(15.0)
            .color(theme.ink(0.8)),
    );
    ui.add_space(8.0);
    let (font, width) = (theme::bold(42.0), ui.available_width());
    let title = fit_text(ui.painter(), cx.title(media), font, theme.text, width, 2);
    let (rect, _) = ui.allocate_exact_size(title.size(), Sense::hover());
    ui.painter().galley(rect.min, title, theme.text);
    ui.add_space(6.0);
    let place = RichText::new(format!("Trending #{place}")).font(theme::medium(12.0));
    ui.label(place.color(theme.ink(0.65)));
}

/// A titled row of anime or manga, unless it's empty.
pub fn media_row(ui: &mut Ui, cx: &mut Cx<'_>, name: &str, media: &[Arc<Media>]) {
    if media.iter().any(|media| is_shown(media, cx)) {
        heading(ui, name, None);
        posters(ui, cx, name, media);
    }
}

/// Whether the user doesn't mind seeing it.
fn is_shown(media: &Media, cx: &Cx<'_>) -> bool {
    !(media.is_adult && cx.settings.ui.hide_adult)
}

fn posters(ui: &mut Ui, cx: &mut Cx<'_>, name: &str, media: &[Arc<Media>]) {
    let shown: Vec<_> = media.iter().filter(|media| is_shown(media, cx)).collect();
    let width = cards::poster_width(&cx.settings.ui);
    let size = vec2(width, cards::poster_height(width));
    let picture = width * 1.5;
    row(ui, name, shown.len(), size, picture, |ui, index, rect| {
        cards::found_poster(ui, cx, shown[index], rect);
    });
    ui.add_space(26.0);
}
