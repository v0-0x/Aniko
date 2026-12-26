//! What a search can be narrowed to.

use chrono::Datelike;
use egui::{ComboBox, RichText, Ui, vec2};
use lucide_icons::Icon;

use crate::anilist::{MediaKind, Tag};
use crate::jobs::Fetch;
use crate::searches::{Pick, Picks, Query};
use crate::ui::cx::Cx;
use crate::ui::theme::{self, Theme};
use crate::ui::widgets::{Look, button, muted, text_field};

/// AniList's word for something, and how it's shown.
type Choice = (&'static str, &'static str);

pub const GENRES: [&str; 18] = [
    "Action",
    "Adventure",
    "Comedy",
    "Drama",
    "Ecchi",
    "Fantasy",
    "Horror",
    "Mahou Shoujo",
    "Mecha",
    "Music",
    "Mystery",
    "Psychological",
    "Romance",
    "Sci-Fi",
    "Slice of Life",
    "Sports",
    "Supernatural",
    "Thriller",
];
const FORMATS: [Choice; 7] = [
    ("TV", "TV"),
    ("MOVIE", "Movie"),
    ("OVA", "OVA"),
    ("ONA", "ONA"),
    ("SPECIAL", "Special"),
    ("TV_SHORT", "TV short"),
    ("MUSIC", "Music"),
];
const MANGA_FORMATS: [Choice; 3] = [
    ("MANGA", "Manga"),
    ("NOVEL", "Light novel"),
    ("ONE_SHOT", "One shot"),
];
const STATUSES: [Choice; 5] = [
    ("RELEASING", "Airing"),
    ("FINISHED", "Finished"),
    ("NOT_YET_RELEASED", "Upcoming"),
    ("HIATUS", "On hiatus"),
    ("CANCELLED", "Cancelled"),
];
const COUNTRIES: [Choice; 4] = [
    ("JP", "Japan"),
    ("KR", "Korea"),
    ("CN", "China"),
    ("TW", "Taiwan"),
];
const SOURCES: [Choice; 9] = [
    ("ORIGINAL", "Original"),
    ("MANGA", "Manga"),
    ("LIGHT_NOVEL", "Light novel"),
    ("WEB_NOVEL", "Web novel"),
    ("NOVEL", "Novel"),
    ("VISUAL_NOVEL", "Visual novel"),
    ("VIDEO_GAME", "Video game"),
    ("ANIME", "Anime"),
    ("OTHER", "Other"),
];
const SCORES: [i32; 7] = [50, 60, 70, 75, 80, 85, 90];
/// AniList's first anime is from before this, but only a few are.
const FIRST_YEAR: i32 = 1940;

/// The tags that are asked for the most: shown before one is looked for.
const POPULAR_TAGS: [&str; 56] = [
    "Isekai",
    "School",
    "Shounen",
    "Seinen",
    "Shoujo",
    "Josei",
    "Female Harem",
    "Male Harem",
    "Martial Arts",
    "Military",
    "Historical",
    "Time Loop",
    "Reincarnation",
    "Super Power",
    "Magic",
    "Demons",
    "Gods",
    "Vampire",
    "Dragons",
    "Mythology",
    "Urban Fantasy",
    "Space",
    "Cyberpunk",
    "Post-Apocalyptic",
    "Dystopian",
    "Survival",
    "Death Game",
    "Revenge",
    "Crime",
    "Detective",
    "Politics",
    "Tragedy",
    "Coming of Age",
    "Found Family",
    "Iyashikei",
    "Episodic",
    "Parody",
    "Gore",
    "Anti-Hero",
    "Female Protagonist",
    "Villainess",
    "Boys' Love",
    "Yuri",
    "Love Triangle",
    "Office Lady",
    "Work",
    "Idol",
    "Band",
    "Food",
    "Video Games",
    "Swordplay",
    "Dungeon",
    "Cultivation",
    "Zombie",
    "Ninja",
    "Delinquents",
];
const MAX_FOUND: usize = 80;

fn formats(kind: MediaKind) -> &'static [Choice] {
    match kind {
        MediaKind::Anime => &FORMATS,
        MediaKind::Manga => &MANGA_FORMATS,
    }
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
        ui.spacing_mut().item_spacing.y = 4.0;
        section(ui, "Genres", "Click again to leave one out");
        words(ui, |ui| {
            for genre in GENRES {
                pick(ui, &mut query.genres, genre, "");
            }
        });
        self.show_tags(ui, cx, &mut query.tags);
        section(ui, "Format", "");
        toggles(ui, &mut query.formats, formats(query.kind));
        section(ui, "Status", "");
        toggles(ui, &mut query.statuses, &STATUSES);
        section(ui, "Country", "");
        words(ui, |ui| {
            for (country, name) in COUNTRIES {
                let is_on = query.country.as_deref() == Some(country);
                if word(ui, is_on, name) {
                    query.country = (!is_on).then(|| country.to_owned());
                }
            }
        });
        section(ui, "Made from", "");
        toggles(ui, &mut query.sources, &SOURCES);
        section(ui, "Years, score and length", "");
        self.numbers(ui, cx, query);
        ui.add_space(10.0);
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
        section(ui, "Tags", &count);
        ui.horizontal(|ui| {
            text_field(ui, &mut self.find, "Find a tag", 220.0);
            if self.find.is_empty() && !tags.is_empty() {
                let label = if self.shows_all {
                    "Fewer tags"
                } else {
                    "All tags"
                };
                if button(ui, Look::Word, None, label).clicked() {
                    self.shows_all = !self.shows_all;
                }
            }
        });
        let find = self.find.trim().to_lowercase();
        if !find.is_empty() {
            let found = tags
                .iter()
                .filter(|t| t.name.to_lowercase().contains(&find));
            let mut found = found.take(MAX_FOUND).peekable();
            if found.peek().is_none() {
                muted(ui, "No tag is called that.");
            }
            words(ui, |ui| {
                for tag in found {
                    pick(ui, picks, &tag.name, &tag.description);
                }
            });
            return;
        }
        // Those picked are first, wherever they are in the list.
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
        if !self.shows_all {
            return;
        }
        // In AniList's order; one category's aren't always together.
        let mut categories: Vec<(&str, Vec<&Tag>)> = Vec::new();
        for tag in tags {
            match categories.iter_mut().find(|(c, _)| *c == tag.category) {
                Some((_, tags)) => tags.push(tag),
                None => categories.push((&tag.category, vec![tag])),
            }
        }
        for (name, tags) in categories {
            section(ui, &category(name), "");
            words(ui, |ui| {
                for tag in tags {
                    pick(ui, picks, &tag.name, &tag.description);
                }
            });
        }
    }

    fn numbers(&mut self, ui: &mut Ui, cx: &Cx<'_>, query: &mut Query) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            let years = (FIRST_YEAR..=chrono::Local::now().year() + 1).rev();
            let years = years.map(|year| (year.to_string(), year));
            one_of(ui, "From any year", &mut query.from, years.clone());
            one_of(ui, "To any year", &mut query.to, years);
            let scores = SCORES.map(|score| (format!("{score}% or more"), score));
            one_of(ui, "Any score", &mut query.score, scores);
            if cx.backend.anilist.viewer().is_some() {
                let lists = [("Not on my list", false), ("Only my list", true)];
                let lists = lists.map(|(name, on)| (name.to_owned(), on));
                one_of(ui, "Everything", &mut query.on_list, lists);
            }
            let unit = match query.kind {
                MediaKind::Anime => "episodes",
                MediaKind::Manga => "chapters",
            };
            let [min, max] = &mut self.counts;
            count(ui, "Min", min, &mut query.min);
            muted(ui, "to");
            count(ui, "Max", max, &mut query.max);
            muted(ui, unit);
        });
    }
}

fn section(ui: &mut Ui, name: &str, hint: &str) {
    ui.add_space(10.0);
    let theme = Theme::of(ui.ctx());
    ui.horizontal(|ui| {
        let name = RichText::new(name).font(theme::medium(12.5));
        ui.label(name.color(theme.muted));
        ui.label(RichText::new(hint).size(12.0).color(theme.faint));
    });
}

fn words(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(2.0, 0.0);
        add(ui);
    });
}

fn word(ui: &mut Ui, is_on: bool, name: &str) -> bool {
    let look = if is_on { Look::Chosen } else { Look::Word };
    button(ui, look, None, name).clicked()
}

/// Something that can be wanted, or left out.
fn pick(ui: &mut Ui, picks: &mut Picks, name: &str, description: &str) {
    let (look, symbol) = match picks.of(name) {
        Pick::Off => (Look::Word, None),
        Pick::Wanted => (Look::Chosen, None),
        Pick::Unwanted => (Look::Chosen, Some(Icon::Ban)),
    };
    let mut button = button(ui, look, symbol, name);
    if !description.is_empty() {
        button = button.on_hover_text(description);
    }
    if button.clicked() {
        picks.step(name);
    }
}

fn toggles(ui: &mut Ui, chosen: &mut Vec<String>, options: &[Choice]) {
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
}

/// A menu to choose one of `options`, or any.
pub fn one_of<T: PartialEq + Clone>(
    ui: &mut Ui,
    any: &str,
    chosen: &mut Option<T>,
    options: impl IntoIterator<Item = (String, T)> + Clone,
) {
    let is_chosen = |(_, value): &(String, T)| Some(value) == chosen.as_ref();
    let name = options.clone().into_iter().find(is_chosen);
    ComboBox::from_id_salt(any)
        .selected_text(name.map_or(any.to_owned(), |(name, _)| name))
        .height(420.0)
        .show_ui(ui, |ui| {
            ui.selectable_value(chosen, None, any);
            for (name, value) in options {
                ui.selectable_value(chosen, Some(value), name);
            }
        });
}

/// A number that's typed. Without a digit, there's none.
fn count(ui: &mut Ui, hint: &str, text: &mut String, value: &mut Option<i32>) {
    if text_field(ui, text, hint, 52.0).changed() {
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
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(2.0, 0.0);
        let mut chip = |name: &str| button(ui, Look::Word, Some(Icon::X), name).clicked();
        for picks in [&mut query.genres, &mut query.tags] {
            picks.wanted.retain(|name| !chip(name));
            picks.unwanted.retain(|name| !chip(&format!("Not {name}")));
        }
        let formats = formats(query.kind);
        query.formats.retain(|f| !chip(&name(formats, f)));
        query.statuses.retain(|s| !chip(&name(&STATUSES, s)));
        query.country.take_if(|c| chip(&name(&COUNTRIES, c)));
        query.sources.retain(|s| !chip(&name(&SOURCES, s)));
        query.from.take_if(|year| chip(&format!("From {year}")));
        query.to.take_if(|year| chip(&format!("To {year}")));
        query.score.take_if(|score| chip(&format!("{score}%+")));
        query.min.take_if(|n| chip(&format!("At least {n} long")));
        query.max.take_if(|n| chip(&format!("At most {n} long")));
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
