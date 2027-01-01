//! Finds an AniList anime among `ani-cli`'s search results.

use rusqlite::params;
use serde::{Deserialize, Serialize};

use super::driver::{AniCli, Found, is_same_query};
use crate::anilist::{Media, MediaId};
use crate::db::{Db, to_json};
use crate::settings::{AniCliSettings, StreamMode};
use crate::util::text::similarity;
use crate::util::{Error, Result};

const PROVIDER: &str = "ani-cli";

/// A match less alike than this is only suggested.
const GOOD_ENOUGH: f64 = 0.6;

/// The search result that is an anime: the one called `title` among those for
/// `query`. The list's order changes, so `index` is only where it was last.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Mapping {
    pub query: String,
    pub index: usize,
    pub title: String,
    pub score: f64,
    /// Picked by hand: never replaced by itself.
    pub manual: bool,
}

pub fn load_mapping(db: &Db, id: MediaId, mode: StreamMode) -> Option<Mapping> {
    let raw: String = db
        .conn()
        .query_row(
            "SELECT value FROM stream_mappings WHERE provider = ?1 AND media_id = ?2 AND mode = ?3",
            params![PROVIDER, id, mode.as_str()],
            |r| r.get(0),
        )
        .ok()?;
    serde_json::from_str(&raw).ok()
}

pub fn save_mapping(db: &Db, id: MediaId, mode: StreamMode, mapping: &Mapping) -> Result<()> {
    db.conn().execute(
        "INSERT OR REPLACE INTO stream_mappings(provider, media_id, mode, value)
         VALUES(?1, ?2, ?3, ?4)",
        params![PROVIDER, id, mode.as_str(), to_json(mapping)],
    )?;
    Ok(())
}

/// What `ani-cli` has for an anime.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Matched {
    /// `None` when nothing was found that's enough like it.
    pub mapping: Option<Mapping>,
    /// What was searched for, and all that was found.
    pub query: String,
    pub results: Vec<Found>,
}

impl AniCli {
    /// Finds an anime and remembers which result it is. A remembered one is
    /// looked up by its title every time, as it may have moved in the list.
    pub fn find(
        &self,
        db: &Db,
        settings: &AniCliSettings,
        media: &Media,
        mode: StreamMode,
    ) -> Result<Matched> {
        if let Some(stored) = load_mapping(db, media.id, mode) {
            let results = self.search(settings, &stored.query, mode)?;
            if let Some(found) = find_again(&stored, &results) {
                let mapping = Mapping {
                    index: found.index,
                    title: found.title.clone(),
                    ..stored.clone()
                };
                if mapping != stored {
                    save_mapping(db, media.id, mode, &mapping)?;
                }
                return Ok(Matched {
                    query: mapping.query.clone(),
                    mapping: Some(mapping),
                    results,
                });
            }
            if stored.manual {
                return Err(Error(format!(
                    "ani-cli no longer lists “{}”, which you picked for this anime. Pick it again.",
                    stored.title
                )));
            }
        }
        let matched = self.best_match(settings, media, mode)?;
        if let Some(mapping) = &matched.mapping {
            save_mapping(db, media.id, mode, mapping)?;
        }
        Ok(matched)
    }

    /// Searches for each of an anime's titles, until one finds it.
    fn best_match(
        &self,
        settings: &AniCliSettings,
        media: &Media,
        mode: StreamMode,
    ) -> Result<Matched> {
        let mut best = Matched::default();
        let mut best_score = 0.0;
        let mut failed = None;
        for query in queries(media) {
            let results = match self.search(settings, query, mode) {
                Ok(results) => results,
                Err(e) => {
                    failed = failed.or(Some(e));
                    continue;
                }
            };
            let scored = results
                .iter()
                .map(|r| (score(media, query, r, results.len()), r));
            let Some((score, found)) = scored.max_by(|a, b| a.0.total_cmp(&b.0)) else {
                continue;
            };
            if score > best_score {
                best_score = score;
                best = Matched {
                    mapping: (score >= GOOD_ENOUGH).then(|| Mapping {
                        query: query.to_owned(),
                        index: found.index,
                        title: found.title.clone(),
                        score,
                        manual: false,
                    }),
                    query: query.to_owned(),
                    results,
                };
            }
            if best_score >= 0.9 {
                break;
            }
        }
        match failed {
            Some(e) if best.results.is_empty() => Err(e),
            _ => Ok(best),
        }
    }
}

fn queries(media: &Media) -> Vec<&str> {
    let (english, romaji) = (media.title.english.trim(), media.title.romaji.trim());
    let mut queries = vec![english, romaji];
    queries.retain(|q| !q.is_empty());
    queries.dedup_by(|a, b| is_same_query(a, b));
    queries
}

fn score(media: &Media, query: &str, found: &Found, count: usize) -> f64 {
    let alike = media
        .all_titles()
        .into_iter()
        .map(|title| similarity(title, &found.title))
        .fold(0.0, f64::max);
    // The query stands in for the title of a single result.
    let alike = if count == 1 && is_same_title(&found.title, query) {
        alike.max(0.9)
    } else {
        alike
    };
    let total = media.total_episodes();
    if total > 0 && found.episodes == total {
        alike + 0.05
    } else {
        alike
    }
}

fn find_again<'a>(stored: &Mapping, results: &'a [Found]) -> Option<&'a Found> {
    let same: Vec<&Found> = results
        .iter()
        .filter(|r| is_same_title(&r.title, &stored.title))
        .collect();
    match (same.as_slice(), results) {
        ([only], _) => Some(only),
        // The query stood in for its title when it was the only result.
        ([], [only])
            if is_same_title(&stored.title, &stored.query)
                && similarity(&only.title, &stored.title) >= GOOD_ENOUGH =>
        {
            Some(only)
        }
        // Only their places tell these apart.
        (several, _) => several.iter().find(|r| r.index == stored.index).copied(),
    }
}

/// Ignores case and spacing, and nothing else: "Gintama", "Gintama'" and
/// "Gintama." are three different anime.
fn is_same_title(a: &str, b: &str) -> bool {
    let words = |s: &str| {
        s.to_lowercase()
            .split_whitespace()
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    words(a) == words(b)
}

#[cfg(all(test, unix))]
mod tests {
    use super::super::driver::tests::stand_in;
    use super::*;

    fn anime(english: &str) -> Media {
        serde_json::from_value(serde_json::json!({
            "id": 1, "episodes": 25, "title": {"english": english}
        }))
        .unwrap()
    }

    #[test]
    fn finds_the_right_season_wherever_it_is() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::in_memory();
        let r2 = anime("Code Geass: Lelouch of the Rebellion R2");
        let first = "Code Geass: Lelouch of the Rebellion\t25";
        let second = "Code Geass: Lelouch of the Rebellion R2\t25";
        let another = "Code Geass: Lelouch of the Rebellion R2 Recap\t1";

        let (cli, settings) = stand_in(dir.path(), &[first, second, another]);
        let find = |cli: &AniCli| cli.find(&db, &settings, &r2, StreamMode::Sub);
        let mapping = find(&cli).unwrap().mapping.unwrap();
        assert_eq!(mapping.index, 1);

        // The list's order changed.
        let (cli, _) = stand_in(dir.path(), &[another, first, second]);
        assert_eq!(find(&cli).unwrap().mapping.unwrap().index, 2);
        assert_eq!(load_mapping(&db, 1, StreamMode::Sub).unwrap().index, 2);

        // One picked by hand is never swapped for another.
        let by_hand = Mapping {
            title: "Something else".into(),
            manual: true,
            ..load_mapping(&db, 1, StreamMode::Sub).unwrap()
        };
        save_mapping(&db, 1, StreamMode::Sub, &by_hand).unwrap();
        assert!(find(&cli).unwrap_err().0.contains("Pick it again"));
    }

    #[test]
    fn doesnt_take_just_anything() {
        let dir = tempfile::tempdir().unwrap();
        let (cli, settings) = stand_in(
            dir.path(),
            &["Mushishi Special\t1", "Mushishi Zoku Shou\t20"],
        );
        let db = Db::in_memory();
        let matched = cli
            .find(&db, &settings, &anime("Mushi"), StreamMode::Sub)
            .unwrap();
        assert!(matched.mapping.is_none());
        assert_eq!(matched.results.len(), 2);
    }
}
