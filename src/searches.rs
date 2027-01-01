//! Searches of AniList: what they ask for, and those that are kept.

use serde::{Deserialize, Serialize};
use url::form_urlencoded::{Serializer, parse};

use crate::anilist::{MediaKind, SearchParams};
use crate::db::Db;
use crate::util::Result;
use crate::util::format::sentence;

const KEY: &str = "searches";
const MAX_SAVED: usize = 40;
const MAX_RECENT: usize = 12;

/// AniList's word for something, and how it's shown.
pub type Choice = (&'static str, &'static str);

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
pub const FORMATS: [Choice; 7] = [
    ("TV", "TV"),
    ("MOVIE", "Movie"),
    ("OVA", "OVA"),
    ("ONA", "ONA"),
    ("SPECIAL", "Special"),
    ("TV_SHORT", "TV short"),
    ("MUSIC", "Music"),
];
pub const MANGA_FORMATS: [Choice; 3] = [
    ("MANGA", "Manga"),
    ("NOVEL", "Light novel"),
    ("ONE_SHOT", "One shot"),
];
pub const STATUSES: [Choice; 5] = [
    ("RELEASING", "Airing"),
    ("FINISHED", "Finished"),
    ("NOT_YET_RELEASED", "Upcoming"),
    ("HIATUS", "On hiatus"),
    ("CANCELLED", "Cancelled"),
];
pub const COUNTRIES: [Choice; 4] = [
    ("JP", "Japan"),
    ("KR", "Korea"),
    ("CN", "China"),
    ("TW", "Taiwan"),
];
pub const SOURCES: [Choice; 9] = [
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
pub const SCORES: [i32; 7] = [50, 60, 70, 75, 80, 85, 90];
/// AniList's first anime is from before this, but only a few are.
pub const FIRST_YEAR: i32 = 1940;

/// The tags that are asked for the most: shown before one is looked for.
pub const POPULAR_TAGS: [&str; 56] = [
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

/// Things that are wanted, and things that aren't.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Picks {
    pub wanted: Vec<String>,
    pub unwanted: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pick {
    Off,
    Wanted,
    Unwanted,
}

impl Picks {
    pub fn of(&self, name: &str) -> Pick {
        let has = |names: &[String]| names.iter().any(|n| n == name);
        if has(&self.wanted) {
            Pick::Wanted
        } else if has(&self.unwanted) {
            Pick::Unwanted
        } else {
            Pick::Off
        }
    }

    /// From off to wanted, to unwanted, to off.
    pub fn step(&mut self, name: &str) {
        let was = self.of(name);
        self.wanted.retain(|n| n != name);
        self.unwanted.retain(|n| n != name);
        match was {
            Pick::Off => self.wanted.push(name.to_owned()),
            Pick::Wanted => self.unwanted.push(name.to_owned()),
            Pick::Unwanted => {}
        }
    }

    pub fn all(&self) -> impl Iterator<Item = &String> {
        self.wanted.iter().chain(&self.unwanted)
    }
}

/// What's asked for. Values are AniList's own words.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Query {
    pub kind: MediaKind,
    pub text: String,
    pub season: Option<String>,
    pub year: Option<i32>,
    pub sort: Option<String>,
    pub genres: Picks,
    pub tags: Picks,
    pub formats: Vec<String>,
    pub statuses: Vec<String>,
    pub country: Option<String>,
    pub sources: Vec<String>,
    pub from: Option<i32>,
    pub to: Option<i32>,
    /// At least this score, in percent.
    pub score: Option<i32>,
    /// How many episodes or chapters it has at least, and at most.
    pub min: Option<i32>,
    pub max: Option<i32>,
    /// Only what's on the user's list, or only what isn't.
    pub on_list: Option<bool>,
}

impl Query {
    /// Whether it looks for something, rather than show what's trending.
    pub fn is_searching(&self) -> bool {
        self.text.trim().chars().count() >= 2 || self.filter_count() > 0
    }

    /// How many filters are set.
    pub fn filter_count(&self) -> usize {
        self.detail_count() + usize::from(self.season.is_some()) + usize::from(self.year.is_some())
    }

    /// The same without the season and the year.
    pub fn detail_count(&self) -> usize {
        let numbers = [self.from, self.to, self.score, self.min, self.max];
        self.genres.all().count()
            + self.tags.all().count()
            + self.formats.len()
            + self.statuses.len()
            + self.sources.len()
            + numbers.iter().flatten().count()
            + usize::from(self.country.is_some())
            + usize::from(self.on_list.is_some())
    }

    pub fn clear_filters(&mut self) {
        *self = Self {
            kind: self.kind,
            text: std::mem::take(&mut self.text),
            sort: self.sort.take(),
            ..Self::default()
        };
    }

    pub fn params(&self, hide_adult: bool, page: u32) -> SearchParams {
        let text = self.text.trim();
        let sort = match &self.sort {
            Some(sort) => vec![sort.clone()],
            None if text.is_empty() => vec!["TRENDING_DESC".into(), "POPULARITY_DESC".into()],
            None => vec!["SEARCH_MATCH".into()],
        };
        let is_manga = self.kind == MediaKind::Manga;
        // AniList's limits are always exclusive.
        let above = self.min.map(|n| n - 1);
        let below = self.max.map(|n| n + 1);
        SearchParams {
            kind: self.kind,
            search: (!text.is_empty()).then(|| text.to_owned()),
            genres: self.genres.wanted.clone(),
            genres_not: self.genres.unwanted.clone(),
            tags: self.tags.wanted.clone(),
            tags_not: self.tags.unwanted.clone(),
            season: self.season.clone(),
            season_year: self.year,
            formats: self.formats.clone(),
            statuses: self.statuses.clone(),
            country: self.country.clone(),
            sources: self.sources.clone(),
            // Its dates are numbers, 2026 without a month being 20260000.
            start_after: self.from.map(|year| year * 10_000 - 1),
            start_before: self.to.map(|year| (year + 1) * 10_000),
            score_above: self.score.map(|score| score - 1),
            episodes_above: above.filter(|_| !is_manga),
            episodes_below: below.filter(|_| !is_manga),
            chapters_above: above.filter(|_| is_manga),
            chapters_below: below.filter(|_| is_manga),
            on_list: self.on_list,
            sort,
            is_adult: hide_adult.then_some(false),
            page,
            per_page: 40,
            ..SearchParams::default()
        }
    }

    /// As it's kept, the way Aniko writes it in its address bar. The same
    /// search always looks the same.
    pub fn address(&self) -> String {
        let number = |n: Option<i32>| n.map(|n| n.to_string());
        let on_list = self.on_list.map(|on| if on { "on" } else { "off" });
        let is_manga = self.kind == MediaKind::Manga;
        let one = [
            ("q", Some(self.text.trim().to_owned())),
            ("type", is_manga.then(|| "MANGA".to_owned())),
            ("season", self.season.clone()),
            ("year", number(self.year)),
            ("sort", self.sort.clone()),
            ("country", self.country.clone()),
            ("from", number(self.from)),
            ("to", number(self.to)),
            ("score", number(self.score)),
            ("min", number(self.min)),
            ("max", number(self.max)),
            ("list", on_list.map(str::to_owned)),
        ];
        let many = [
            ("genre", &self.genres.wanted),
            ("xgenre", &self.genres.unwanted),
            ("tag", &self.tags.wanted),
            ("xtag", &self.tags.unwanted),
            ("format", &self.formats),
            ("status", &self.statuses),
            ("source", &self.sources),
        ];
        let one = one.into_iter().filter_map(|(key, v)| Some((key, v?)));
        let many = many
            .into_iter()
            .flat_map(|(key, all)| all.iter().map(move |v| (key, v.clone())));
        let mut all: Vec<_> = one.chain(many).filter(|(_, v)| !v.is_empty()).collect();
        all.sort();
        Serializer::new(String::new()).extend_pairs(all).finish()
    }

    pub fn from_address(address: &str) -> Self {
        let mut query = Self::default();
        for (key, value) in parse(address.trim_start_matches('?').as_bytes()) {
            let value = value.into_owned();
            let number = value.parse().ok().filter(|n| *n > 0);
            match &*key {
                "q" => query.text = value,
                "type" if value == "MANGA" => query.kind = MediaKind::Manga,
                "season" => query.season = Some(value),
                "year" => query.year = number,
                "sort" => query.sort = Some(value),
                "country" => query.country = Some(value),
                "from" => query.from = number,
                "to" => query.to = number,
                "score" => query.score = number,
                "min" => query.min = number,
                "max" => query.max = number,
                "list" => query.on_list = Some(value == "on"),
                "genre" => query.genres.wanted.push(value),
                "xgenre" => query.genres.unwanted.push(value),
                "tag" => query.tags.wanted.push(value),
                "xtag" => query.tags.unwanted.push(value),
                "format" => query.formats.push(value),
                "status" => query.statuses.push(value),
                "source" => query.sources.push(value),
                _ => {}
            }
        }
        query
    }

    /// What it's called: the title that's looked for, and what narrows it.
    pub fn name(&self) -> String {
        let is_manga = self.kind == MediaKind::Manga;
        let mut parts = Vec::new();
        let text = self.text.trim();
        if !text.is_empty() {
            parts.push(text.to_owned());
        }
        if is_manga {
            parts.push("Manga".to_owned());
        }
        parts.extend(self.genres.wanted.iter().cloned());
        parts.extend(self.tags.wanted.iter().cloned());
        let words = [&self.formats, &self.statuses];
        parts.extend(words.into_iter().flatten().map(|word| wording(word)));
        parts.extend(self.country.iter().cloned());
        parts.extend(self.sources.iter().map(|word| wording(word)));
        let unwanted = self.genres.unwanted.iter().chain(&self.tags.unwanted);
        parts.extend(unwanted.map(|name| format!("no {name}")));
        let season = self.season.as_deref().map(sentence);
        let when: Vec<_> = season
            .into_iter()
            .chain(self.year.map(|y| y.to_string()))
            .collect();
        if !when.is_empty() {
            parts.push(when.join(" "));
        }
        let or_nothing = |n: Option<i32>| n.map(|n| n.to_string()).unwrap_or_default();
        if self.from.is_some() || self.to.is_some() {
            parts.push(format!("{}–{}", or_nothing(self.from), or_nothing(self.to)));
        }
        parts.extend(self.score.map(|score| format!("{score}%+")));
        if self.min.is_some() || self.max.is_some() {
            let unit = if is_manga { "ch." } else { "ep." };
            let min = self.min.unwrap_or(0);
            parts.push(format!("{min}–{} {unit}", or_nothing(self.max)));
        }
        parts.extend(self.on_list.map(|on| {
            let name = if on { "On my list" } else { "Not on my list" };
            name.to_owned()
        }));
        if let Some(sort) = &self.sort {
            parts.push(sentence(sort.trim_end_matches("_DESC")));
        }
        if parts.is_empty() {
            return "Everything".to_owned();
        }
        parts.join(" · ")
    }
}

/// One of AniList's words, as it's shown.
fn wording(word: &str) -> String {
    match word {
        "TV" | "OVA" | "ONA" => word.to_owned(),
        "TV_SHORT" => "TV short".to_owned(),
        word => sentence(word),
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Saved {
    pub id: String,
    pub name: String,
    pub query: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Recent {
    pub query: String,
    pub at: i64,
}

/// The searches that are kept, as Aniko keeps them too.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Kept {
    pub saved: Vec<Saved>,
    pub recent: Vec<Recent>,
}

impl Kept {
    pub fn load(db: &Db) -> Self {
        db.get_kv(KEY).unwrap_or_default()
    }

    pub fn save(&self, db: &Db) -> Result<()> {
        db.set_kv(KEY, self)
    }

    pub fn has(&self, query: &str) -> bool {
        self.saved.iter().any(|s| s.query == query)
    }

    /// Saves a search, or doesn't any more.
    pub fn toggle(&mut self, query: &Query, now: i64) {
        let address = query.address();
        if self.has(&address) {
            self.saved.retain(|s| s.query != address);
        } else if self.saved.len() < MAX_SAVED {
            self.saved.push(Saved {
                id: format!("{now:x}-{}", self.saved.len()),
                name: query.name(),
                query: address,
            });
        }
    }

    /// Puts a search before the others that were made. The one it was typed
    /// from isn't kept.
    pub fn add_recent(&mut self, query: &Query, now: i64) {
        let is_typed_from = |older: &Recent| {
            let older = Query::from_address(&older.query);
            let text = |q: &Query| q.text.trim().to_lowercase();
            let is_start = !older.text.is_empty() && text(query).starts_with(&text(&older));
            is_start
                && older.address()
                    == Query {
                        text: older.text.clone(),
                        ..query.clone()
                    }
                    .address()
        };
        self.recent.retain(|r| !is_typed_from(r));
        let query = query.address();
        self.recent.retain(|r| r.query != query);
        self.recent.insert(0, Recent { query, at: now });
        self.recent.truncate(MAX_RECENT);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ADDRESS: &str =
        "genre=Action&list=off&min=10&q=one+piece&score=80&tag=Band&type=MANGA&xtag=Gore&year=2020";

    #[test]
    fn addresses_go_both_ways() {
        let query = Query::from_address(ADDRESS);
        assert_eq!(query.kind, MediaKind::Manga);
        assert_eq!(query.tags.of("Gore"), Pick::Unwanted);
        assert_eq!(query.address(), ADDRESS);
        assert_eq!(query.filter_count(), 7);
        assert_eq!(
            query.name(),
            "one piece · Manga · Action · Band · no Gore · 2020 · 80%+ · 10– ch. · Not on my list"
        );
    }

    #[test]
    fn limits_are_exclusive() {
        let mut query = Query::from_address("min=12&max=13&from=2015&to=2020&score=75");
        let params = query.params(true, 1);
        assert_eq!(params.episodes_above, Some(11));
        assert_eq!(params.episodes_below, Some(14));
        assert_eq!(params.chapters_above, None);
        assert_eq!(params.start_after, Some(20_149_999));
        assert_eq!(params.start_before, Some(20_210_000));
        assert_eq!(params.score_above, Some(74));
        query.clear_filters();
        assert!(!query.is_searching());
    }

    #[test]
    fn picks_go_round() {
        let mut picks = Picks::default();
        for pick in [Pick::Wanted, Pick::Unwanted, Pick::Off] {
            picks.step("Action");
            assert_eq!(picks.of("Action"), pick);
        }
    }

    #[test]
    fn keeps_the_last_ones() {
        let mut kept = Kept::default();
        for query in ["q=fri", "q=frieren", "genre=Action", "q=frieren"] {
            kept.add_recent(&Query::from_address(query), 1);
        }
        let recent: Vec<_> = kept.recent.iter().map(|r| &*r.query).collect();
        assert_eq!(recent, ["q=frieren", "genre=Action"]);
        let query = Query::from_address("genre=Action");
        kept.toggle(&query, 1);
        assert!(kept.has("genre=Action"));
        assert_eq!(kept.saved[0].name, "Action");
        kept.toggle(&query, 2);
        assert!(kept.saved.is_empty());
    }
}
