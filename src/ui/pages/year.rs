//! A year of the user's anime: what was watched here, and what was completed
//! on their list.

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use chrono::{DateTime, Datelike, Local, NaiveDate};
use egui::{Align2, CursorIcon, Rect, Response, Role, Sense, Ui, WidgetInfo, pos2, vec2};

use super::content;
use super::media_head::out_of_ten;
use super::stats::episodes;
use crate::anilist::{Media, MediaId};
use crate::history::Watched;
use crate::jobs::Fetch;
use crate::stats::{self, BusyDay, Review, TOP_ANIME, Tally, completed_on};
use crate::ui::charts::{Bar, Tile, bars, is_wide, named_bars, tiles};
use crate::ui::cx::{Cx, Page, Route};
use crate::ui::theme::{self, Theme};
use crate::ui::widgets::{
    Look, back_word, button, choices, dropdown, empty, fit_text, heading_note, page_title_with,
    paint_in_line, paint_picture, words,
};
use crate::util::format::{duration, thousands};

/// Between the parts of the page.
const BETWEEN: f32 = 48.0;
/// Between two of them beside each other.
const BESIDE: f32 = 40.0;
/// How large a cover in a row is.
const COVER: egui::Vec2 = vec2(40.0, 56.0);

pub struct YearPage {
    year: i32,
    shown: Option<(u64, Review)>,
    /// Those that were watched and aren't on the list.
    others: Fetch<HashMap<MediaId, Arc<Media>>>,
}

impl YearPage {
    pub fn new(year: Option<i32>) -> Self {
        Self {
            year: year.unwrap_or_else(|| Local::now().year()),
            shown: None,
            others: Fetch::default(),
        }
    }

    fn update(&mut self, cx: &Cx<'_>) {
        self.others.poll();
        let revision = cx.backend.revision();
        if self.shown.as_ref().is_some_and(|(of, _)| *of == revision) {
            return;
        }
        let finished = cx.settings.playback.completion_threshold;
        let review = stats::year(&cx.backend.history.all(), self.year, finished);
        let shown = Review::new(review, cx.backend.anilist.list(), self.year);
        let watched = shown.review.anime.iter().take(TOP_ANIME).map(|(id, _)| *id);
        let ends = [&shown.review.first, &shown.review.last];
        let ends = ends.into_iter().flatten().map(|w| w.media_id);
        let busiest = shown.review.busiest.map(|day| day.anime);
        let wanted: BTreeSet<MediaId> = watched
            .chain(ends)
            .chain(busiest)
            .filter(|id| shown.list.find(*id).is_none())
            .collect();
        if !wanted.is_empty() {
            let wanted: Vec<_> = wanted.into_iter().collect();
            let look_up =
                move |b: &Arc<crate::backend::Backend>| Ok(b.anilist.media_batch(&wanted));
            self.others.start(cx.backend.run(look_up));
        }
        self.shown = Some((revision, shown));
    }

    fn choose(&mut self, year: i32) {
        self.year = year;
        self.shown = None;
    }
}

/// The year in a few numbers.
fn tiles_of(shown: &Review) -> Vec<Tile> {
    let mut tiles = Vec::new();
    let review = &shown.review;
    let hours = review.total.minutes / 60.0;
    let mut add = |value: String, label, detail: &str| {
        tiles.push(Tile {
            value,
            label,
            detail: detail.to_owned(),
        });
    };
    if !review.anime.is_empty() {
        add(short_hours(hours), "Hours watched", "In Aniko");
        let episodes = thousands(i64::from(review.total.episodes));
        add(episodes, "Episodes", "Finished in Aniko");
    }
    // Only a list that keeps the dates can say.
    if shown.has_dates {
        let completed = thousands(shown.completed as i64);
        add(completed, "Anime completed", "On your list");
    }
    if !review.anime.is_empty() {
        add(review.days.to_string(), "Days watched", "In Aniko");
    }
    tiles
}

/// Hours to a tenth, while they're few.
fn short_hours(hours: f64) -> String {
    if hours < 10.0 {
        format!("{}", (hours * 10.0).round() / 10.0)
    } else {
        thousands(hours.round() as i64)
    }
}

impl Page for YearPage {
    fn show(&mut self, ui: &mut Ui, cx: &mut Cx<'_>) {
        self.update(cx);
        let Some((revision, shown)) = self.shown.take() else {
            return;
        };
        let none = HashMap::new();
        let others = self.others.get().unwrap_or(&none);
        let mut year = self.year;
        content(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            if back_word(ui, "Stats") {
                cx.open(Route::Stats);
            }
            page_title_with(ui, "Year in review", |ui| {
                pick_year(ui, &shown.years, &mut year);
            });
            ui.add_space(26.0);
            if shown.is_empty() {
                nothing(ui, self.year, shown.other, &mut year);
            } else {
                review(ui, cx, &shown, others, self.year);
            }
        });
        if year == self.year {
            self.shown = Some((revision, shown));
        } else {
            self.choose(year);
        }
    }
}

fn pick_year(ui: &mut Ui, years: &[i32], year: &mut i32) {
    const WIDTH: f32 = 96.0;
    if years.len() < 2 {
        let color = Theme::of(ui.ctx()).faint;
        words(ui, year.to_string(), theme::medium(12.0), color, 18.0);
        return;
    }
    let names: Vec<_> = years.iter().map(|year| (*year, year.to_string())).collect();
    if years.len() > 6 {
        ui.set_max_width(WIDTH);
        dropdown(ui, "year", year, &names);
        return;
    }
    let options: Vec<_> = names.iter().map(|(y, name)| (*y, name.as_str())).collect();
    choices(ui, year, &options);
}

fn nothing(ui: &mut Ui, shown: i32, other: Option<i32>, year: &mut i32) {
    let title = if shown == Local::now().year() {
        format!("Nothing in {shown} yet")
    } else {
        format!("Nothing in {shown}")
    };
    let text = match other {
        Some(_) => "",
        None => "What you watch in Aniko and complete on your list shows here.",
    };
    empty(ui, None, &title, text);
    if let Some(other) = other {
        ui.vertical_centered(|ui| {
            if button(ui, Look::Filled, None, &format!("See {other}")).clicked() {
                *year = other;
            }
        });
    }
}

fn review(
    ui: &mut Ui,
    cx: &mut Cx<'_>,
    shown: &Review,
    others: &HashMap<MediaId, Arc<Media>>,
    year: i32,
) {
    let Review { review, list, .. } = shown;
    let media = |id| {
        let listed = list.find(id).map(|e| Arc::clone(&e.media));
        listed.or_else(|| others.get(&id).cloned())
    };
    tiles(ui, &tiles_of(shown));
    let color = Theme::of(ui.ctx()).muted;
    if review.anime.is_empty() {
        ui.add_space(16.0);
        let text = format!("Nothing watched in Aniko in {year}.");
        words(ui, text, theme::sans(14.0), color, 20.0);
    }
    if review.total.minutes > 0.0 {
        ui.add_space(BETWEEN);
        section(ui, "Months", "Hours in Aniko");
        let months = review.months.iter().zip(1..);
        let months = months.filter_map(|(tally, month)| {
            let month = NaiveDate::from_ymd_opt(year, month, 1)?;
            Some(month_bar(month, tally))
        });
        bars(ui, &months.collect::<Vec<_>>());
    }
    let genres = |ui: &mut Ui| {
        section(ui, "Top genres", "Anime watched or completed");
        named_bars(ui, &shown.genres, 8.0, 12.0);
    };
    let has_genres = !shown.genres.is_empty();
    ui.add_space(BETWEEN);
    match &review.busiest {
        Some(day) => {
            let genres = has_genres.then_some(|ui: &mut Ui, _: &mut Cx<'_>| genres(ui));
            let binge = |ui: &mut Ui, cx: &mut Cx<'_>| {
                show_binge(ui, cx, day, media(day.anime));
            };
            side_by_side(ui, cx, genres, Some(binge));
        }
        None if has_genres => genres(ui),
        None => {}
    }
    if let (Some(first), Some(last)) = (&review.first, &review.last) {
        ui.add_space(BETWEEN);
        let end = |label: &'static str, watched: &Watched| {
            let (media, watched) = (media(watched.media_id), *watched);
            move |ui: &mut Ui, cx: &mut Cx<'_>| show_end(ui, cx, label, &watched, media)
        };
        if (first.media_id, first.episode) == (last.media_id, last.episode) {
            section(ui, "First and last", "In Aniko");
            end("First and last", first)(ui, cx);
        } else {
            section(ui, "First and last show", "In Aniko");
            side_by_side(ui, cx, Some(end("First", first)), Some(end("Last", last)));
        }
    }
    ui.add_space(BETWEEN);
    let watched = (!review.anime.is_empty()).then_some(|ui: &mut Ui, cx: &mut Cx<'_>| {
        heading_note(ui, "Most watched", "In Aniko");
        listed(ui, |ui| {
            for ((id, tally), rank) in review.anime.iter().take(TOP_ANIME).zip(1..) {
                let facts = if tally.episodes > 0 {
                    episodes(tally)
                } else {
                    String::new()
                };
                let time = duration(tally.minutes);
                anime_row(ui, cx, Some(rank), (*id, media(*id)), &facts, &time);
            }
        });
    });
    let scored = (!shown.scored.is_empty()).then_some(|ui: &mut Ui, cx: &mut Cx<'_>| {
        heading_note(ui, "Highest scored", "Your scores");
        listed(ui, |ui| {
            for (entry, rank) in shown.scored.iter().zip(1..) {
                let score = out_of_ten(entry.score);
                let facts = completed_on(entry, year);
                let anime = (entry.media_id, Some(Arc::clone(&entry.media)));
                anime_row(ui, cx, Some(rank), anime, &facts, &score);
            }
        });
    });
    side_by_side(ui, cx, watched, scored);
    if !review.anime.is_empty() {
        ui.add_space(BETWEEN);
        let color = Theme::of(ui.ctx()).faint;
        let note = "An episode counts on the day it was last watched.";
        words(ui, note, theme::sans(12.0), color, 16.0);
    }
}

/// Two parts beside each other, if there's room and both are there.
fn side_by_side(
    ui: &mut Ui,
    cx: &mut Cx<'_>,
    left: Option<impl FnOnce(&mut egui::Ui, &mut Cx<'_>)>,
    right: Option<impl FnOnce(&mut egui::Ui, &mut Cx<'_>)>,
) {
    match (left, right) {
        (Some(left), Some(right)) if is_wide(ui) => {
            ui.scope(|ui| {
                ui.spacing_mut().item_spacing.x = BESIDE;
                ui.columns(2, |columns| {
                    left(&mut columns[0], cx);
                    right(&mut columns[1], cx);
                });
            });
        }
        (left, right) => {
            let has_both = left.is_some() && right.is_some();
            if let Some(left) = left {
                left(ui, cx);
            }
            if has_both {
                ui.add_space(BETWEEN);
            }
            if let Some(right) = right {
                right(ui, cx);
            }
        }
    }
}

fn month_bar(month: NaiveDate, tally: &Tally) -> Bar {
    Bar {
        label: month.format("%b").to_string().chars().take(1).collect(),
        height: tally.minutes,
        peak: match tally.minutes.round() {
            under if under < 60.0 => format!("{under:.0} min"),
            over => format!("{} h", short_hours(over / 60.0)),
        },
        value: duration(tally.minutes),
        detail: format!("{} · {}", month.format("%B"), episodes(tally)),
    }
}

/// A part's title, and what it counts.
fn section(ui: &mut Ui, title: &str, note: &str) {
    heading_note(ui, title, note);
    ui.add_space(8.0);
}

/// Rows of anime with a hairline between them.
fn listed(ui: &mut Ui, show: impl FnOnce(&mut Ui)) {
    ui.spacing_mut().item_spacing.y = 1.0;
    show(ui);
    ui.spacing_mut().item_spacing.y = 0.0;
}

fn show_binge(ui: &mut Ui, cx: &mut Cx<'_>, day: &BusyDay, media: Option<Arc<Media>>) {
    section(ui, "Longest binge", "Busiest day");
    let theme = Theme::of(ui.ctx());
    let date = day.date.format("%A, %B %-d").to_string();
    words(ui, date, theme::bold(24.0), theme.text, 32.0);
    let mut facts = Vec::new();
    if day.total.episodes > 0 {
        facts.push(episodes(&day.total));
    }
    facts.push(duration(day.total.minutes));
    ui.add_space(4.0);
    let facts = facts.join(" · ");
    words(ui, facts, theme::sans(14.0), theme.muted, 20.0);
    ui.add_space(16.0);
    let line = ui.max_rect().x_range();
    ui.painter().hline(line, ui.cursor().top(), theme.line());
    ui.add_space(1.0);
    let anime = (day.anime, media);
    anime_row(ui, cx, None, anime, "Watched most that day", "");
}

/// An anime's cover, or its place, and what the anime is called.
fn show_cover(
    ui: &Ui,
    cx: &mut Cx<'_>,
    (id, media): (MediaId, Option<&Media>),
    rect: Rect,
) -> String {
    let theme = Theme::of(ui.ctx());
    ui.painter().rect_filled(rect, theme::RADIUS, theme.surface);
    let Some(media) = media else {
        return format!("Anime {id}");
    };
    paint_picture(ui, cx.images, media.cover(), rect, theme::RADIUS, 1.0);
    cx.title(media).to_owned()
}

/// What leads to an anime's page.
fn leads_to(cx: &mut Cx<'_>, response: Response, id: MediaId, name: &str) {
    response.widget_info(|| WidgetInfo::labeled(Role::Link, true, name));
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    if response.clicked() {
        cx.open(Route::Anime(id));
    }
}

/// The first or the last episode of the year, with its anime's cover.
fn show_end(
    ui: &mut Ui,
    cx: &mut Cx<'_>,
    label: &str,
    watched: &Watched,
    media: Option<Arc<Media>>,
) {
    const COVER: egui::Vec2 = vec2(112.0, 168.0);
    const BESIDE: f32 = 16.0;
    let theme = Theme::of(ui.ctx());
    let size = vec2(ui.available_width(), COVER.y);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let cover = Rect::from_min_size(rect.min, COVER);
    let id = watched.media_id;
    let name = show_cover(ui, cx, (id, media.as_deref()), cover);
    let day = DateTime::from_timestamp(watched.updated_at, 0).unwrap_or_default();
    let day = day.with_timezone(&Local).format("%B %-d").to_string();
    let hover = ui.ctx().animate_bool(response.id, response.hovered());
    let width = rect.right() - cover.right() - BESIDE;
    let painter = ui.painter();
    let color = theme.text.gamma_multiply(0.9 + 0.1 * hover);
    let title = fit_text(painter, &name, theme::medium(17.0), color, width, 2);
    let height = 72.0 + title.size().y;
    let mut at = pos2(cover.right() + BESIDE, rect.center().y - height / 2.0);
    let line = |at, height, text: &str, font, color| {
        paint_in_line(painter, at, height, text, font, color, width);
    };
    line(at, 18.0, label, theme::medium(12.0), theme.faint);
    at.y += 25.0;
    let below = title.size().y + 7.0;
    painter.galley(at, title, color);
    at.y += below;
    let episode = format!("Episode {}", watched.episode);
    line(at, 20.0, &episode, theme::sans(14.0), theme.muted);
    at.y += 20.0;
    line(at, 20.0, &day, theme::sans(14.0), theme.faint);
    leads_to(cx, response, id, &name);
}

/// An anime that leads to its page, with its place and a value at the row's
/// ends.
fn anime_row(
    ui: &mut Ui,
    cx: &mut Cx<'_>,
    rank: Option<usize>,
    (id, media): (MediaId, Option<Arc<Media>>),
    facts: &str,
    value: &str,
) {
    const RANK: f32 = 20.0;
    const GAP: f32 = 12.0;
    let theme = Theme::of(ui.ctx());
    let size = vec2(ui.available_width(), COVER.y + 16.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let hover = ui.ctx().animate_bool(response.id, response.hovered());
    ui.painter().rect_filled(rect, 0.0, theme.ink(0.05 * hover));
    let mut left = rect.left();
    let small = theme::sans(12.0);
    if let Some(rank) = rank {
        if rank > 1 {
            ui.painter()
                .hline(rect.x_range(), rect.top() - 0.5, theme.line());
        }
        let at = pos2(left + RANK, rect.center().y);
        ui.painter()
            .text(at, Align2::RIGHT_CENTER, rank, small.clone(), theme.faint);
        left += RANK + GAP;
    }
    let cover = Rect::from_min_size(pos2(left, rect.top() + 8.0), COVER);
    let name = show_cover(ui, cx, (id, media.as_deref()), cover);
    let painter = ui.painter();
    let mut right = rect.right();
    if !value.is_empty() {
        let at = rect.right_center() - vec2(4.0, 0.0);
        let value = painter.text(at, Align2::RIGHT_CENTER, value, small.clone(), theme.muted);
        right = value.left() - GAP;
    }
    let left = cover.right() + GAP;
    let width = right - left;
    let height = if facts.is_empty() { 20.0 } else { 36.0 };
    let at = pos2(left, rect.center().y - height / 2.0);
    let font = theme::medium(13.5);
    paint_in_line(painter, at, 20.0, &name, font, theme.text, width);
    let at = at + vec2(0.0, 20.0);
    paint_in_line(painter, at, 16.0, facts, small, theme.muted, width);
    leads_to(cx, response, id, &name);
}
