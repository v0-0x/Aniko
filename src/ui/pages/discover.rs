//! Discover: what's popular now, soon and always, and what's like something
//! the user watched.

use std::sync::Arc;

use egui::{CursorIcon, Frame, Rect, Response, Sense, StrokeKind, Ui, Vec2, pos2, vec2};
use lucide_icons::Icon;

use super::hero::{self, Hero};
use crate::anilist::{Discover, Media, MediaKind, MediaPage};
use crate::discover::{
    MANGA, MangaRow, Row, anime_rows, for_row, manga_row, manga_search, picks_address,
};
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
    Button, Look, PAGE_MARGIN, button, empty, failed, focus_line, heading, heading_to,
    heading_with, paint_waiting, row, wide_chip, word_row,
};
use crate::util::Error;
use crate::util::format::sentence;

/// How far the rows reach up over the picture, and how far its words are off
/// its bottom.
const OVERLAP: f32 = 56.0;
const WORDS_UP: f32 = 96.0;

/// The space between the rows, and above them where there's no picture.
const APART: f32 = 40.0;
const TOP: f32 = 80.0;

/// How many the picture goes through, and how long each is there.
const FEATURED: usize = 6;
const TURN: f64 = 9.0;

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
    hero: Hero,
    /// When the next one is featured.
    turns_at: f64,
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
                for (fetch, row) in self.manga.iter_mut().zip(MANGA) {
                    let params = manga_search(row);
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
                let params = for_row(params);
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
        let row = |(fetch, row): (&Fetch<MediaPage>, MangaRow)| {
            let media = fetch.get().map(|page| page.media.clone());
            manga_row(row, media.unwrap_or_default())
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

impl Page for DiscoverPage {
    fn show(&mut self, ui: &mut Ui, cx: &mut Cx<'_>) {
        self.poll(cx);
        ui.spacing_mut().item_spacing.y = 0.0;
        let rows = self.rows().map(|rows| rows.map_err(ToString::to_string));
        let featured: Vec<Arc<Media>> = match &rows {
            Some(Ok(rows)) => rows
                .first()
                .map(|row| featured(row, cx))
                .unwrap_or_default(),
            _ => Vec::new(),
        };
        let top = ui.max_rect().min;
        if !featured.is_empty() {
            self.show_featured(ui, cx, &featured);
        } else if rows.is_none() {
            let rect = Hero::allocate(ui);
            paint_waiting(ui, rect, 0);
            ui.add_space(-OVERLAP);
        } else {
            ui.add_space(TOP);
        }
        let margin = egui::Margin {
            left: PAGE_MARGIN as i8,
            right: PAGE_MARGIN as i8,
            top: 0,
            bottom: 96,
        };
        Frame::new().inner_margin(margin).show(ui, |ui| {
            plugins::slot(ui, cx, "after-discover-screen-header");
            match rows {
                None => waiting(ui),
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
            let head = Rect::from_min_size(top, vec2(ui.max_rect().width(), 0.0));
            self.kinds(ui, head);
        }
    }
}

/// While AniList is asked: where everything will be.
fn waiting(ui: &mut Ui) {
    let size = vec2(cards::ROW_WIDTH, cards::poster_height(cards::ROW_WIDTH));
    for title in ["Trending now", "Popular this season", "Coming next season"] {
        heading(ui, title, None);
        let whole = vec2(ui.available_width(), size.y);
        let (area, _) = ui.allocate_exact_size(whole, Sense::hover());
        let step = size.x + 16.0;
        for index in 0..(area.width() / step).ceil() as usize {
            let at = area.min + vec2(index as f32 * step, 0.0);
            cards::waiting_poster(ui, Rect::from_min_size(at, size));
        }
        ui.add_space(APART);
    }
}

impl DiscoverPage {
    /// Anime or manga, in the page's corner.
    fn kinds(&mut self, ui: &mut Ui, head: Rect) {
        hero::tools(ui, head, "kinds", 4.0, |ui| {
            for (kind, name) in [(MediaKind::Manga, "Manga"), (MediaKind::Anime, "Anime")] {
                if wide_chip(ui, self.kind == kind, name) {
                    self.kind = kind;
                    self.featured = 0;
                }
            }
        });
    }

    fn show_rows(&mut self, ui: &mut Ui, cx: &mut Cx<'_>, rows: &[Row]) {
        if self.kind == MediaKind::Anime {
            // From the user's own list, so it comes first.
            if let Some(row) = &self.because {
                let name = cx.title(&row.because).to_owned();
                if heading_to(ui, "Because you watched", &name) {
                    cx.open_media(&row.because);
                }
                posters(ui, cx, "because", &row.media);
                ui.add_space(APART);
            }
            self.holiday_row(ui, cx);
        }
        if rows.iter().all(|row| row.media.is_empty()) {
            self.nothing(ui, cx);
        }
        for row in rows.iter().filter(|row| !row.media.is_empty()) {
            if heading_with(ui, &row.title, "See all") {
                cx.open(Route::Find(row.address.clone()));
            }
            posters(ui, cx, &row.title, &row.media);
            ui.add_space(APART);
        }
        heading(ui, "Genres", None);
        word_row(ui, "genres", 36.0, 8.0, |ui| {
            for genre in GENRES {
                if genre_link(ui, genre).clicked() {
                    cx.open(Route::Genre(self.kind, genre.to_owned()));
                }
            }
        });
    }

    fn nothing(&mut self, ui: &mut Ui, cx: &Cx<'_>) {
        let why = "AniList returned nothing. Check your connection.";
        empty(ui, Icon::Compass, "Nothing to discover right now", why);
        let again = Button::new("Try again").with(Icon::RefreshCw);
        let again = again.loading(self.is_loading());
        if ui.vertical_centered(|ui| again.show(ui)).inner.clicked() {
            self.load(cx);
        }
        ui.add_space(APART);
    }

    fn holiday_row(&self, ui: &mut Ui, cx: &mut Cx<'_>) {
        let (Some((title, params)), Some(found)) = (self.holiday.picks(), self.picks.get()) else {
            return;
        };
        if found.media.is_empty() {
            return;
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            let (icon, _) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::hover());
            let painter = ui.painter();
            holiday::icon::paint(painter, icon.center(), 24.0, 0.0, self.holiday);
            ui.vertical(|ui| {
                if heading_with(ui, title, "See all") {
                    cx.open(Route::Find(picks_address(&params)));
                }
            });
        });
        posters(ui, cx, title, &found.media);
        ui.add_space(APART);
    }

    /// One of the trending ones over its picture; another every few seconds
    /// unless it's pointed at.
    fn show_featured(&mut self, ui: &mut Ui, cx: &mut Cx<'_>, all: &[Arc<Media>]) {
        let rect = Hero::allocate(ui);
        // The rows below go up over it.
        ui.add_space(-OVERLAP);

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
        self.hero.show(ui, cx.images, media.banner(), rect);
        let bottom = rect.bottom() - WORDS_UP;
        let place = self.featured + 1;
        self.hero
            .words(ui, rect, bottom, |ui| featured_words(ui, cx, media, place));
        if all.len() > 1 {
            let right = pos2(rect.right() - PAGE_MARGIN, bottom - 16.0);
            hero::arrows(ui, &mut self.featured, all.len(), right);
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
    hero::buttons(ui, |ui| {
        let open = match media.kind() {
            MediaKind::Anime => Button::new("Watch now").solid(Icon::Play),
            MediaKind::Manga => Button::new("Read").with(Icon::BookOpen),
        };
        if open.look(Look::OnArt).show(ui).clicked() {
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
    hero::facts(ui, &[(&facts.join(" · "), 0.8)]);
    ui.add_space(8.0);
    hero::title(ui, cx.title(media), false);
    ui.add_space(6.0);
    hero::label(ui, &format!("Trending #{place}"));
}

/// One of the genres, which leads to what's of it.
fn genre_link(ui: &mut Ui, genre: &str) -> Response {
    let theme = Theme::of(ui.ctx());
    let painter = ui.painter();
    let text = painter.layout_no_wrap(genre.to_owned(), theme::medium(13.0), theme.text);
    let size = vec2(text.size().x + 34.0, 36.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, true, genre));
    let hover = ui.ctx().animate_bool(response.id, response.hovered());
    let (ground, line) = (theme.ink(0.07 * hover), theme.over_art(0.1));
    let painter = ui.painter();
    painter.rect(rect, 10, ground, (1.0, line), StrokeKind::Inside);
    let color = theme.ink(0.8 + 0.2 * hover);
    painter.galley(rect.center() - text.size() / 2.0, text, color);
    focus_line(painter, &response);
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// A titled row of anime or manga, unless it's empty.
pub fn media_row(ui: &mut Ui, cx: &mut Cx<'_>, name: &str, media: &[Arc<Media>]) {
    if media.iter().any(|media| is_shown(media, cx)) {
        heading(ui, name, None);
        posters(ui, cx, name, media);
        ui.add_space(26.0);
    }
}

/// Whether the user doesn't mind seeing it.
fn is_shown(media: &Media, cx: &Cx<'_>) -> bool {
    !(media.is_adult && cx.settings.ui.hide_adult)
}

fn posters(ui: &mut Ui, cx: &mut Cx<'_>, name: &str, media: &[Arc<Media>]) {
    let shown: Vec<_> = media.iter().filter(|media| is_shown(media, cx)).collect();
    let size = vec2(cards::ROW_WIDTH, cards::poster_height(cards::ROW_WIDTH));
    ui.add_space(4.0);
    row(ui, name, shown.len(), size, |ui, index, rect| {
        cards::found_poster(ui, cx, shown[index], rect);
    });
    ui.add_space(12.0);
}
