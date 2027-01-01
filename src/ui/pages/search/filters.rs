//! What a search can be narrowed to.

use chrono::Datelike;
use egui::{Sense, Ui, vec2};
use lucide_icons::Icon;

use super::words::{chosen_word, pick, word, words};
use crate::anilist::{MediaKind, Tag};
use crate::jobs::Fetch;
use crate::searches::{
    COUNTRIES, Choice, FIRST_YEAR, FORMATS, GENRES, MANGA_FORMATS, POPULAR_TAGS, Picks, Query,
    SCORES, SOURCES, STATUSES,
};
use crate::ui::cx::Cx;
use crate::ui::theme::{self, Theme};
use crate::ui::widgets::{Button, Look, Size, dropdown_of, icon_field, paragraph, text_field};

/// Above and below the filters, and between them.
const APART: f32 = 24.0;
/// How wide the window is for some of them to be next to each other.
const WIDE: f32 = 1024.0;

const MAX_FOUND: usize = 80;

fn formats(kind: MediaKind) -> &'static [Choice] {
    match kind {
        MediaKind::Anime => &FORMATS,
        MediaKind::Manga => &MANGA_FORMATS,
    }
}

fn statuses(kind: MediaKind) -> [Choice; STATUSES.len()] {
    STATUSES.map(|(value, name)| match (kind, value) {
        (MediaKind::Manga, "RELEASING") => (value, "Publishing"),
        _ => (value, name),
    })
}

/// What anime or manga can be made from: not from itself.
fn sources(kind: MediaKind) -> Vec<Choice> {
    let itself = match kind {
        MediaKind::Anime => "ANIME",
        MediaKind::Manga => "MANGA",
    };
    let others = SOURCES.into_iter().filter(|(value, _)| *value != itself);
    others.collect()
}

/// The years from `first` to the next one, the last first, after `None`.
pub fn years(first: i32) -> Vec<(Option<i32>, String)> {
    let years = (first..=chrono::Local::now().year() + 1).rev();
    let years = years.map(|year| (Some(year), year.to_string()));
    let any = (None, "Any year".to_owned());
    std::iter::once(any).chain(years).collect()
}

/// How AniList's category of tags is called here.
fn category(name: &str) -> String {
    let known = match name {
        "Cast-Main Cast" => "Main cast",
        "Cast-Traits" => "Characters",
        "Demographic" => "Audience",
        "Setting-Scene" => "Setting",
        "Setting-Time" => "Time",
        "Setting-Universe" => "World",
        "Technical" => "Style",
        "Sexual Content" => "Adult",
        other => {
            let other = other.strip_prefix("Theme-").unwrap_or(other);
            return other.replace('-', " · ");
        }
    };
    known.to_owned()
}

#[derive(Default)]
pub struct Filters {
    tags: Fetch<Vec<Tag>>,
    has_asked: bool,
    /// The tag that's looked for.
    find: String,
    shows_all: bool,
    /// What's typed for how many episodes there are at least and at most.
    counts: [String; 2],
    years: Vec<(Option<i32>, String)>,
}

impl Filters {
    /// What's typed is another query's.
    pub fn reset(&mut self, query: &Query) {
        let text = |n: Option<i32>| n.map(|n| n.to_string()).unwrap_or_default();
        self.counts = [text(query.min), text(query.max)];
    }

    pub fn show(&mut self, ui: &mut Ui, cx: &Cx<'_>, query: &mut Query) {
        if !std::mem::replace(&mut self.has_asked, true) {
            self.tags.start(cx.backend.run(|b| b.anilist.tags()));
        }
        self.tags.poll();
        let line = |ui: &Ui| {
            let (sides, y) = (ui.max_rect().x_range(), ui.cursor().top());
            let stroke = (1.0, Theme::of(ui.ctx()).strong);
            ui.painter().hline(sides, y, stroke);
        };
        line(ui);
        ui.add_space(APART);
        section(ui, "Genres", "Again to leave out", |ui| {
            words(ui, |ui| {
                for genre in GENRES {
                    pick(ui, &mut query.genres, genre, "");
                }
            });
        });
        ui.add_space(APART);
        self.show_tags(ui, cx, &mut query.tags);
        ui.add_space(APART);
        let kind = query.kind;
        two(
            ui,
            |ui| toggles(ui, "Format", &mut query.formats, formats(kind)),
            |ui| toggles(ui, "Status", &mut query.statuses, &statuses(kind)),
        );
        ui.add_space(APART);
        two(
            ui,
            |ui| countries(ui, &mut query.country),
            |ui| toggles(ui, "Source", &mut query.sources, &sources(kind)),
        );
        ui.add_space(APART);
        self.numbers(ui, cx, query);
        ui.add_space(APART);
        line(ui);
    }

    fn show_tags(&mut self, ui: &mut Ui, cx: &Cx<'_>, picks: &mut Picks) {
        let hides_adult = cx.settings.ui.hide_adult;
        let all = self.tags.get().map_or(&[][..], Vec::as_slice);
        let tags: Vec<&Tag> = all
            .iter()
            .filter(|t| !(hides_adult && t.is_adult))
            .collect();
        let count = match tags.len() {
            0 => String::new(),
            count => format!("{count} in all"),
        };
        section(ui, "Tags", &count, |ui| {
            find_tag(ui, &mut self.find, &mut self.shows_all, !tags.is_empty());
            ui.add_space(12.0);
            let find = self.find.trim().to_lowercase();
            if find.is_empty() {
                popular_tags(ui, &tags, picks);
                if self.shows_all {
                    all_tags(ui, &tags, picks);
                }
                return;
            }
            let found = tags
                .iter()
                .filter(|t| t.name.to_lowercase().contains(&find));
            let mut found = found.take(MAX_FOUND).peekable();
            if found.peek().is_none() {
                let color = Theme::of(ui.ctx()).muted;
                let text = "No tag called that.";
                paragraph(ui, text, theme::sans(14.0), color, 20.0, 1);
                return;
            }
            words(ui, |ui| {
                for tag in found {
                    pick(ui, picks, &tag.name, &tag.description);
                }
            });
        });
    }

    fn numbers(&mut self, ui: &mut Ui, cx: &Cx<'_>, query: &mut Query) {
        if self.years.is_empty() {
            self.years = years(FIRST_YEAR);
        }
        let mut scores = vec![(None, "Any score".to_owned())];
        scores.extend(SCORES.map(|score| (Some(score), format!("{score}% or more"))));
        let is_logged_in = cx.backend.anilist.viewer().is_some();
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.x = 16.0;
            ui.columns(4, |columns| {
                let select = |ui: &mut Ui, name, chosen: &mut Option<i32>, options: &[_]| {
                    section(ui, name, "", |ui| {
                        dropdown_of(ui, name, ui.available_width(), chosen, options);
                    });
                };
                select(&mut columns[0], "From", &mut query.from, &self.years);
                select(&mut columns[1], "To", &mut query.to, &self.years);
                select(&mut columns[2], "Score", &mut query.score, &scores);
                if is_logged_in {
                    let options = [
                        (None, "Everything"),
                        (Some(false), "Not on my list"),
                        (Some(true), "Only my list"),
                    ];
                    section(&mut columns[3], "Your list", "", |ui| {
                        let width = ui.available_width();
                        dropdown_of(ui, "list", width, &mut query.on_list, &options);
                    });
                }
            });
        });
        ui.add_space(APART);
        let unit = match query.kind {
            MediaKind::Anime => "Episodes",
            MediaKind::Manga => "Chapters",
        };
        section(ui, unit, "Known counts only", |ui| {
            let [min, max] = &mut self.counts;
            ui.horizontal(|ui| {
                count(ui, "Min", min, &mut query.min);
                let color = Theme::of(ui.ctx()).faint;
                paragraph(ui, "–", theme::sans(14.0), color, 20.0, 1);
                count(ui, "Max", max, &mut query.max);
            });
        });
    }
}

fn find_tag(ui: &mut Ui, find: &mut String, shows_all: &mut bool, has_tags: bool) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 16.0;
        icon_field(ui, Icon::Search, find, "Find a tag…", 320.0);
        if find.is_empty() && has_tags {
            let arrow = if *shows_all {
                Icon::ChevronUp
            } else {
                Icon::ChevronDown
            };
            let all = Button::new("All tags").look(Look::Quiet).then(arrow);
            if all.size(Size::Small).show(ui).clicked() {
                *shows_all = !*shows_all;
            }
        }
    });
}

/// Those most asked for, after the ones that are picked.
fn popular_tags(ui: &mut Ui, tags: &[&Tag], picks: &mut Picks) {
    let mut shown: Vec<String> = picks.all().cloned().collect();
    for name in POPULAR_TAGS {
        let is_known = tags.is_empty() || tags.iter().any(|t| t.name == name);
        if is_known && !shown.iter().any(|s| s == name) {
            shown.push(name.to_owned());
        }
    }
    words(ui, |ui| {
        for name in shown {
            let tag = tags.iter().find(|t| t.name == name);
            pick(ui, picks, &name, tag.map_or("", |t| &t.description));
        }
    });
}

fn all_tags(ui: &mut Ui, tags: &[&Tag], picks: &mut Picks) {
    // In AniList's order; one category's aren't always together.
    let mut categories: Vec<(&str, Vec<&Tag>)> = Vec::new();
    for tag in tags {
        match categories.iter_mut().find(|(c, _)| *c == tag.category) {
            Some((_, tags)) => tags.push(tag),
            None => categories.push((&tag.category, vec![tag])),
        }
    }
    for (name, tags) in categories {
        ui.add_space(20.0);
        section(ui, &category(name), "", |ui| {
            words(ui, |ui| {
                for tag in tags {
                    pick(ui, picks, &tag.name, &tag.description);
                }
            });
        });
    }
}

fn countries(ui: &mut Ui, chosen: &mut Option<String>) {
    section(ui, "Country", "", |ui| {
        words(ui, |ui| {
            for (country, name) in COUNTRIES {
                let is_on = chosen.as_deref() == Some(country);
                if word(ui, is_on, name) {
                    *chosen = (!is_on).then(|| country.to_owned());
                }
            }
        });
    });
}

/// Next to each other where there's room, else below each other.
fn two(ui: &mut Ui, first: impl FnOnce(&mut Ui), second: impl FnOnce(&mut Ui)) {
    if ui.ctx().content_rect().width() < WIDE {
        first(ui);
        ui.add_space(APART);
        second(ui);
        return;
    }
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.x = 40.0;
        ui.columns(2, |columns| {
            first(&mut columns[0]);
            second(&mut columns[1]);
        });
    });
}

/// A part of the filters under its name.
fn section(ui: &mut Ui, name: &str, hint: &str, add: impl FnOnce(&mut Ui)) {
    const HEIGHT: f32 = 16.0;
    let theme = Theme::of(ui.ctx());
    let size = vec2(ui.available_width(), HEIGHT);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let mut at = rect.left_center();
    let left = egui::Align2::LEFT_CENTER;
    for (text, font) in [(name, theme::medium(12.0)), (hint, theme::sans(12.0))] {
        let place = ui.painter().text(at, left, text, font, theme.faint);
        at.x = place.right() + 12.0;
    }
    ui.add_space(8.0);
    ui.spacing_mut().item_spacing.x = 8.0;
    add(ui);
}

/// Any of several.
fn toggles(ui: &mut Ui, name: &str, chosen: &mut Vec<String>, options: &[Choice]) {
    section(ui, name, "", |ui| {
        words(ui, |ui| {
            for (value, name) in options {
                let is_on = chosen.iter().any(|c| c == value);
                if word(ui, is_on, name) {
                    if is_on {
                        chosen.retain(|c| c != value);
                    } else {
                        chosen.push((*value).to_owned());
                    }
                }
            }
        });
    });
}

/// A number that's typed. Without a digit, there's none.
fn count(ui: &mut Ui, hint: &str, text: &mut String, value: &mut Option<i32>) {
    if text_field(ui, text, hint, 96.0).changed() {
        text.retain(|c| c.is_ascii_digit());
        text.truncate(5);
        *value = text.parse().ok().filter(|n| *n > 0);
    }
}

/// A search's filters as words, each taken off with a click.
pub fn chosen(ui: &mut Ui, query: &mut Query) {
    let name = |options: &[Choice], value: &str| {
        let known = options.iter().find(|(v, _)| *v == value);
        known.map_or(value, |(_, name)| name).to_owned()
    };
    let (statuses, sources) = (statuses(query.kind), sources(query.kind));
    let unit = match query.kind {
        MediaKind::Anime => "episodes",
        MediaKind::Manga => "chapters",
    };
    ui.spacing_mut().interact_size.y = 28.0;
    words(ui, |ui| {
        for picks in [&mut query.genres, &mut query.tags] {
            picks.wanted.retain(|name| !chosen_word(ui, name, false));
            picks
                .unwanted
                .retain(|name| !chosen_word(ui, &format!("Not {name}"), true));
        }
        let mut chip = |name: &str| chosen_word(ui, name, false);
        let formats = formats(query.kind);
        query.formats.retain(|f| !chip(&name(formats, f)));
        query.statuses.retain(|s| !chip(&name(&statuses, s)));
        query.country.take_if(|c| chip(&name(&COUNTRIES, c)));
        query.sources.retain(|s| !chip(&name(&sources, s)));
        query.from.take_if(|year| chip(&format!("From {year}")));
        query.to.take_if(|year| chip(&format!("To {year}")));
        query.score.take_if(|score| chip(&format!("{score}%+")));
        query.min.take_if(|n| chip(&format!("{n}+ {unit}")));
        query.max.take_if(|n| chip(&format!("Up to {n} {unit}")));
        query
            .on_list
            .take_if(|on| chip(if *on { "On my list" } else { "Not on my list" }));
    });
}

/// Leaves out the formats that the other kind has.
pub fn keep_formats(query: &mut Query) {
    let formats = formats(query.kind);
    query
        .formats
        .retain(|f| formats.iter().any(|(value, _)| value == f));
}
