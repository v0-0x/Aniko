//! Links files to AniList's anime by their titles.

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;
use std::sync::LazyLock;

use regex::Regex;

use super::{Kind, LocalFile};
use crate::anilist::{Media, MediaId};
use crate::util::text::{normalize_title, regex, sequel_markers, similarity_normalized};

/// Goes up when matching gets better: files matched automatically before are
/// then matched again, once.
pub const MATCHER_VERSION: u32 = 1;

/// A match on the user's own list this good is taken without a search.
const SURE: f64 = 0.92;

/// Prequels and sequels followed at most, to place an absolute number.
const MAX_SEASONS: usize = 8;

static SEASON: LazyLock<Regex> = LazyLock::new(|| {
    regex(r"(?i)\b(?:season|s)[\s._-]*0*\d{1,2}\b|\b\d{1,2}(?:st|nd|rd|th)\s+season\b")
});

/// Where the matcher finds anime.
pub trait Catalogue {
    /// The anime on the user's list.
    fn listed(&self) -> Vec<Arc<Media>>;
    /// Searches AniList; `None` when it can't be asked.
    fn search(&self, title: &str) -> Option<Vec<Arc<Media>>>;
    /// An anime with its relations.
    fn details(&self, id: MediaId) -> Option<Arc<Media>>;
}

pub struct Matcher<'a, C> {
    catalogue: &'a C,
    threshold: f64,
    /// The user's list, with the titles ready to compare.
    /// Whether anime that aren't listed are looked for.
    searches_all: bool,
    listed: Vec<Candidate>,
    searches: HashMap<String, Vec<Candidate>>,
    /// AniList couldn't be asked about everything: a later scan may do better.
    pub incomplete: bool,
}

#[derive(Clone)]
struct Candidate {
    media: Arc<Media>,
    titles: Vec<(String, BTreeSet<String>)>,
}

impl Candidate {
    fn new(media: Arc<Media>) -> Self {
        let titles = media
            .all_titles()
            .into_iter()
            .map(|t| (normalize_title(t), sequel_markers(t)))
            .collect();
        Self { media, titles }
    }
}

#[derive(Clone, Default)]
struct Match {
    media: Option<Arc<Media>>,
    score: f64,
    /// Its title differs from the file's in what tells seasons apart.
    other_season: bool,
}

/// Files whose names say the same about the anime.
#[derive(Clone, Default)]
struct Group {
    title: String,
    folder_title: String,
    season: i32,
    part: i32,
    year: i32,
    kind: Kind,
}

impl<'a, C: Catalogue> Matcher<'a, C> {
    pub fn new(catalogue: &'a C, threshold: f64, searches_all: bool) -> Self {
        Self {
            catalogue,
            threshold,
            searches_all,
            listed: catalogue.listed().into_iter().map(Candidate::new).collect(),
            searches: HashMap::new(),
            incomplete: false,
        }
    }

    /// Sets the anime and episode of every file. `progress` is told how many
    /// titles are done, out of how many, and the one that comes next.
    pub fn match_files(
        &mut self,
        files: &mut [LocalFile],
        mut progress: impl FnMut(usize, usize, &str),
    ) {
        let mut order: Vec<(Group, Vec<usize>)> = Vec::new();
        let mut by_name: HashMap<(String, String, i32, i32), usize> = HashMap::new();
        for (i, file) in files.iter().enumerate() {
            let p = &file.parsed;
            let key = (
                normalize_title(&p.title),
                normalize_title(&p.folder_title),
                p.season,
                p.part,
            );
            let group = *by_name.entry(key).or_insert_with(|| {
                let group = Group {
                    title: p.title.clone(),
                    folder_title: p.folder_title.clone(),
                    season: p.season,
                    part: p.part,
                    year: p.year,
                    kind: p.kind,
                };
                order.push((group, Vec::new()));
                order.len() - 1
            });
            order[group].1.push(i);
        }
        let total = order.len();
        for (done, (group, members)) in order.into_iter().enumerate() {
            progress(done, total, &group.title);
            let best = self.best_match(&group);
            for i in members {
                let file = &mut files[i];
                file.match_score = best.score;
                match best.media.as_ref().filter(|_| best.score >= self.threshold) {
                    Some(media) => self.assign(file, media),
                    None => (file.media_id, file.episode) = (0, 0),
                }
            }
        }
    }

    fn best_match(&mut self, group: &Group) -> Match {
        let queries = queries(group);
        let mut best = best_of(&queries, &self.listed, group);
        if queries.is_empty() || !self.searches_all || best.score >= SURE && !best.other_season {
            return best;
        }
        // The two most specific ways to ask.
        let mut answered = true;
        let mut found = Vec::new();
        for query in queries.iter().take(2) {
            match self.search(&query.text) {
                Some(candidates) => found.extend(candidates),
                None => answered = false,
            }
        }
        let searched = best_of(&queries, &found, group);
        if searched.score > best.score + 0.02 {
            best = searched;
        }
        // Without AniList's answer, another season on the user's list may
        // only be the best for lack of the right one. Taking it would mark
        // the wrong season watched: rather try again next scan.
        if !answered && best.other_season {
            best.media = None;
        }
        best
    }

    fn search(&mut self, title: &str) -> Option<Vec<Candidate>> {
        let key = normalize_title(title);
        if let Some(found) = self.searches.get(&key) {
            return Some(found.clone());
        }
        let Some(found) = self.catalogue.search(title) else {
            self.incomplete = true;
            return None;
        };
        let found: Vec<Candidate> = found.into_iter().map(Candidate::new).collect();
        self.searches.insert(key, found.clone());
        Some(found)
    }

    /// Sets a file's anime and its episode in it.
    fn assign(&self, file: &mut LocalFile, media: &Arc<Media>) {
        file.media_id = media.id;
        let total = media.total_episodes();
        file.episode = match file.parsed.episode {
            _ if file.kind == Kind::Extra => 0,
            // Movies and other single episodes have no number.
            ..0 if media.is_movie() || total == 1 => 1,
            ..=0 => 0,
            episode => episode,
        };
        if file.parsed.episode == 0 && file.kind == Kind::Main {
            file.kind = Kind::Special;
        }
        if file.kind == Kind::Main
            && total > 0
            && file.episode > total
            && let Some((id, episode)) = self.resolve_absolute(media, file.episode)
        {
            (file.media_id, file.episode) = (id, episode);
        }
    }

    /// The season an episode numbered across seasons is in, and its number
    /// there: "One Piece - 1050", "Jujutsu Kaisen - 30".
    fn resolve_absolute(&self, media: &Arc<Media>, episode: i32) -> Option<(MediaId, i32)> {
        // The numbering may go on from the seasons before this one…
        let mut before = 0;
        let mut season = self.catalogue.details(media.id);
        for _ in 0..MAX_SEASONS {
            let Some(prequel) = season.as_deref().and_then(|m| related(m, "PREQUEL")) else {
                break;
            };
            before += prequel.total_episodes();
            season = self.catalogue.details(prequel.id);
        }
        if before > 0 && (1..=media.total_episodes()).contains(&(episode - before)) {
            return Some((media.id, episode - before));
        }
        // …or into the ones after it.
        let mut left = episode;
        let mut season = Arc::clone(media);
        for _ in 0..MAX_SEASONS {
            let total = season.total_episodes();
            if total == 0 || left <= total {
                return Some((season.id, left));
            }
            left -= total;
            let details = self.catalogue.details(season.id)?;
            season = related(&details, "SEQUEL")?;
        }
        None
    }
}

fn related(media: &Media, relation: &str) -> Option<Arc<Media>> {
    media
        .relations
        .edges
        .iter()
        .filter(|e| e.relation_type == relation)
        .filter_map(|e| e.node.as_ref())
        .find(|m| matches!(m.format.as_str(), "TV" | "TV_SHORT" | "ONA"))
        .cloned()
}

/// A way the anime may be called, and how much an equal title is worth.
struct Query {
    text: String,
    normalized: String,
    weight: f64,
}

fn queries(group: &Group) -> Vec<Query> {
    let mut bases: Vec<String> = Vec::new();
    for title in [&group.title, &group.folder_title] {
        let title = SEASON.replace_all(title, "");
        let title = title.trim_matches([' ', '-', ':']);
        if !title.is_empty() && !bases.iter().any(|b| b.eq_ignore_ascii_case(title)) {
            bases.push(title.to_owned());
        }
    }
    let mut queries = Vec::new();
    let mut add = |text: String, weight| {
        queries.push(Query {
            normalized: normalize_title(&text),
            text,
            weight,
        });
    };
    for base in bases {
        let (season, part) = (group.season, group.part);
        if season > 1 {
            add(format!("{base} Season {season}"), 1.0);
            add(format!("{base} {season}"), 0.97);
            if let Some(numeral) = roman(season) {
                add(format!("{base} {numeral}"), 0.95);
            }
            if part > 0 {
                add(format!("{base} Season {season} Part {part}"), 1.0);
            }
            add(base, 0.8);
        } else {
            if part > 0 {
                add(format!("{base} Part {part}"), 1.0);
            }
            add(base, 1.0);
        }
    }
    queries
}

fn roman(n: i32) -> Option<&'static str> {
    const NUMERALS: [&str; 9] = ["II", "III", "IV", "V", "VI", "VII", "VIII", "IX", "X"];
    NUMERALS.get(usize::try_from(n - 2).ok()?).copied()
}

fn best_of(queries: &[Query], candidates: &[Candidate], group: &Group) -> Match {
    let markers = [&group.title, &group.folder_title]
        .into_iter()
        .flat_map(|t| sequel_markers(&SEASON.replace_all(t, "")))
        .collect();
    let season = (group.season > 1).then(|| group.season.to_string());
    let mut best = Match::default();
    for candidate in candidates {
        let (mut score, mut other_season) = (0.0, false);
        for (title, title_markers) in &candidate.titles {
            let penalty = marker_penalty(&markers, season.as_ref(), title_markers);
            for query in queries {
                let s = similarity_normalized(&query.normalized, title) * query.weight - penalty;
                if s > score {
                    (score, other_season) = (s, penalty > 0.0);
                }
            }
        }
        if score > 0.0 {
            score += bonus(&candidate.media, group);
        }
        if score > best.score {
            best = Match {
                media: Some(Arc::clone(&candidate.media)),
                score,
                other_season,
            };
        }
    }
    best.score = best.score.min(1.0);
    best
}

/// Small nudges between titles that are about as alike.
fn bonus(media: &Media, group: &Group) -> f64 {
    let year = match media.year() {
        Some(year) if group.year == year => 0.05,
        Some(year) if group.year > 0 && (year - group.year).abs() > 1 => -0.05,
        _ => 0.0,
    };
    let format = match (group.kind, media.format.as_str()) {
        (Kind::Special, "OVA" | "SPECIAL" | "ONA") => 0.02,
        (Kind::Main, "TV" | "TV_SHORT") => 0.01,
        _ => 0.0,
    };
    year + format
}

/// Lowers the score of a title whose sequel markers aren't the file's: a file
/// named after a sequel isn't the first season, and one named after the first
/// season is less likely a sequel. A season the name gives as such ("S2") is
/// already in the queries.
fn marker_penalty(
    file: &BTreeSet<String>,
    season: Option<&String>,
    title: &BTreeSet<String>,
) -> f64 {
    if file.iter().any(|m| !title.contains(m)) {
        0.5
    } else if title.iter().any(|m| !file.contains(m) && Some(m) != season) {
        0.1
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::super::Parsed;
    use super::*;

    #[derive(Default)]
    struct Fake {
        listed: Vec<Arc<Media>>,
        found: Option<Vec<Arc<Media>>>,
        details: Vec<Arc<Media>>,
    }

    impl Catalogue for Fake {
        fn listed(&self) -> Vec<Arc<Media>> {
            self.listed.clone()
        }
        fn search(&self, _title: &str) -> Option<Vec<Arc<Media>>> {
            self.found.clone()
        }
        fn details(&self, id: MediaId) -> Option<Arc<Media>> {
            self.details.iter().find(|m| m.id == id).cloned()
        }
    }

    fn anime(id: MediaId, romaji: &str, english: &str) -> Arc<Media> {
        serde_json::from_value(serde_json::json!({
            "id": id, "format": "TV", "title": {"romaji": romaji, "english": english}
        }))
        .unwrap()
    }

    fn named(title: &str, folder: &str, season: i32) -> Group {
        Group {
            title: title.into(),
            folder_title: folder.into(),
            season,
            ..Group::default()
        }
    }

    fn pick(group: &Group, listed: &[&Arc<Media>]) -> (MediaId, f64) {
        let candidates: Vec<_> = listed
            .iter()
            .map(|m| Candidate::new(Arc::clone(m)))
            .collect();
        let best = best_of(&queries(group), &candidates, group);
        (best.media.map_or(0, |m| m.id), best.score)
    }

    #[test]
    fn sequels_match_their_own_entry() {
        let s1 = anime(
            1,
            "Code Geass: Hangyaku no Lelouch",
            "Code Geass: Lelouch of the Rebellion",
        );
        let r2 = anime(
            2,
            "Code Geass: Hangyaku no Lelouch R2",
            "Code Geass: Lelouch of the Rebellion R2",
        );
        let r2_files = named(
            "Code Geass Hangyaku no Lelouch R2",
            "Code Geass Hangyaku no Lelouch R2",
            0,
        );
        assert!(pick(&r2_files, &[&s1]).1 < 0.5);
        let (id, score) = pick(&r2_files, &[&s1, &r2]);
        assert!(id == 2 && score >= SURE);

        let s1_files = named(
            "Code Geass - Lelouch of the Rebellion",
            "Code Geass Lelouch of the Rebellion",
            0,
        );
        assert_eq!(pick(&s1_files, &[&s1, &r2]).0, 1);
        assert!(pick(&s1_files, &[&r2]).1 < SURE);

        let gate = anime(3, "Steins;Gate", "");
        let zero = anime(4, "Steins;Gate 0", "");
        assert_eq!(
            pick(&named("Steins Gate 0", "Steins Gate 0", 0), &[&gate, &zero]).0,
            4
        );

        let mob = anime(5, "Mob Psycho 100", "");
        let mob2 = anime(6, "Mob Psycho 100 II", "");
        assert_eq!(
            pick(&named("Mob Psycho 100 II", "", 0), &[&mob, &mob2]).0,
            6
        );

        let love = anime(
            7,
            "Kaguya-sama wa Kokurasetai: Tensai-tachi no Renai Zunousen",
            "Kaguya-sama: Love is War",
        );
        let love2 = anime(
            8,
            "Kaguya-sama wa Kokurasetai? Tensai-tachi no Renai Zunousen",
            "Kaguya-sama: Love is War Season 2",
        );
        let files = named("Kaguya-sama Love is War", "Kaguya-sama Love is War", 2);
        assert_eq!(pick(&files, &[&love, &love2]).0, 8);
    }

    #[test]
    fn another_season_is_never_taken_for_lack_of_the_right_one() {
        let s1 = anime(1, "Code Geass: Hangyaku no Lelouch", "");
        let r2 = anime(2, "Code Geass: Hangyaku no Lelouch R2", "");
        let group = named("Code Geass - Hangyaku no Lelouch", "Code Geass", 0);

        let online = Fake {
            listed: vec![r2.clone()],
            found: Some(vec![s1, r2.clone()]),
            ..Fake::default()
        };
        let best = Matcher::new(&online, 0.5, true).best_match(&group);
        assert_eq!(best.media.unwrap().id, 1);

        let offline = Fake {
            listed: vec![r2],
            ..Fake::default()
        };
        let mut matcher = Matcher::new(&offline, 0.5, true);
        assert!(matcher.best_match(&group).media.is_none());
        assert!(matcher.incomplete);
        let r2_files = named("Code Geass Hangyaku no Lelouch R2", "Code Geass R2", 0);
        assert_eq!(matcher.best_match(&r2_files).media.unwrap().id, 2);
    }

    #[test]
    fn absolute_numbers_find_their_season() {
        let node = |id: MediaId, episodes: i32| serde_json::json!({"id": id, "format": "TV", "episodes": episodes, "title": {"romaji": "Jujutsu"}});
        let with_relation = |id, episodes, relation: &str, other| -> Arc<Media> {
            let mut media = node(id, episodes);
            media["relations"] =
                serde_json::json!({"edges": [{"relationType": relation, "node": other}]});
            serde_json::from_value(media).unwrap()
        };
        let first = with_relation(1, 24, "SEQUEL", node(2, 23));
        let second = with_relation(2, 23, "PREQUEL", node(1, 24));
        let fake = Fake {
            details: vec![first.clone(), second.clone()],
            ..Fake::default()
        };
        let matcher = Matcher::new(&fake, 0.5, true);
        assert_eq!(matcher.resolve_absolute(&first, 30), Some((2, 6)));
        assert_eq!(matcher.resolve_absolute(&second, 30), Some((2, 6)));
    }

    #[test]
    fn groups_files_and_numbers_movies() {
        let movie: Arc<Media> = serde_json::from_value(serde_json::json!({
            "id": 9, "format": "MOVIE", "episodes": 1, "title": {"english": "Your Name."}
        }))
        .unwrap();
        let fake = Fake {
            listed: vec![movie],
            ..Fake::default()
        };
        let mut files = vec![LocalFile {
            parsed: Parsed {
                title: "Your Name".into(),
                episode: -1,
                ..Parsed::default()
            },
            ..LocalFile::default()
        }];
        let mut titles = Vec::new();
        Matcher::new(&fake, 0.5, true).match_files(&mut files, |_, _, t| titles.push(t.to_owned()));
        assert_eq!((files[0].media_id, files[0].episode), (9, 1));
        assert_eq!(titles, ["Your Name"]);
    }
}
