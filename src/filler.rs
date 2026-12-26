//! Which episodes only fill time, or tell again what happened, from Anime
//! Filler List and MyAnimeList.

use std::sync::{LazyLock, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::anilist::{Media, MediaId};
use crate::db::Db;
use crate::util::{Error, Result, http};

const DAY: Duration = Duration::from_secs(24 * 3600);

/// How long not to ask again about an anime after that failed.
const RETRY_AFTER: Duration = Duration::from_secs(900);

/// Between two requests to Jikan, which allows 60 a minute.
const PAUSE: Duration = Duration::from_millis(1100);

/// How often one of Jikan's pages is asked for: it's often too busy.
const TRIES: u32 = 3;

/// A hundred episodes each: more than any anime has.
const MAX_PAGES: usize = 40;

/// Episodes by number.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Filler {
    pub filler: Vec<i32>,
    pub recap: Vec<i32>,
}

fn cache_key(id: MediaId) -> String {
    format!("filler:{id}")
}

/// What's known here, without asking anyone.
pub fn known(db: &Db, id: MediaId) -> Filler {
    db.cached_stale(&cache_key(id)).unwrap_or_default()
}

/// Looks an anime's up, unless what's known is recent.
pub fn fetch(db: &Db, media: &Media) -> Filler {
    let key = cache_key(media.id);
    if let Some(filler) = db.cached(&key) {
        return filler;
    }
    let missed = format!("filler-miss:{}", media.id);
    let Some(mal_id) = media
        .id_mal
        .filter(|_| db.cached::<bool>(&missed).is_none())
    else {
        return known(db, media.id);
    };
    let titles = [&media.title.english, &media.title.romaji];
    let titles = titles.into_iter().chain(&media.synonyms);
    let found = from_filler_list(titles.map(String::as_str));
    match found.map_or_else(|| from_jikan(mal_id), Ok) {
        Ok(filler) => {
            let is_airing = matches!(&*media.status, "RELEASING" | "NOT_YET_RELEASED");
            db.cache(&key, &filler, if is_airing { DAY } else { 7 * DAY });
            filler
        }
        Err(e) => {
            crate::log!("filler: {e}");
            db.cache(&missed, &true, RETRY_AFTER);
            known(db, media.id)
        }
    }
}

// --- Anime Filler List -------------------------------------------------------

/// One page for each long show, found by any of its names.
fn from_filler_list<'a>(titles: impl Iterator<Item = &'a str>) -> Option<Filler> {
    let mut slugs: Vec<String> = Vec::new();
    for slug in titles.map(slug) {
        if !slug.is_empty() && !slugs.contains(&slug) && slugs.len() < 4 {
            slugs.push(slug);
        }
    }
    slugs.iter().find_map(|slug| {
        let url = format!("https://www.animefillerlist.com/shows/{slug}");
        let page = http::get_bytes(&url).ok()?;
        read_filler_list(&String::from_utf8_lossy(&page))
    })
}

/// "Naruto: Shippuden" is `naruto-shippuden` there.
fn slug(title: &str) -> String {
    let words: Vec<_> = title
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect();
    words.join("-").to_lowercase()
}

fn read_filler_list(page: &str) -> Option<Filler> {
    static ROW: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"<div class="filler"><span class="Label">[^<]*</span><span class="Episodes">(.*?)</span></div>"#)
            .expect("a valid pattern")
    });
    static RANGE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r">\s*([0-9]{1,5})(?:\s*-\s*([0-9]{1,5}))?\s*</a>").expect("a valid pattern")
    });
    let row = ROW.captures(page)?.get(1)?.as_str();
    let mut filler = Vec::new();
    for range in RANGE.captures_iter(row) {
        let from: i32 = range[1].parse().ok()?;
        let to = range
            .get(2)
            .map_or(Some(from), |to| to.as_str().parse().ok())?;
        filler.extend(from..=to);
    }
    (!filler.is_empty()).then(|| Filler {
        filler,
        recap: Vec::new(),
    })
}

// --- MyAnimeList, through Jikan ------------------------------------------------

#[derive(Default, Deserialize)]
#[serde(default)]
struct Page {
    data: Vec<Episode>,
    pagination: Pagination,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Episode {
    mal_id: i32,
    filler: bool,
    recap: bool,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Pagination {
    has_next_page: bool,
}

fn from_jikan(mal_id: i64) -> Result<Filler> {
    let mut found = Filler::default();
    for page in 1..=MAX_PAGES {
        let url = format!("https://api.jikan.moe/v4/anime/{mal_id}/episodes?page={page}");
        let page = ask_jikan(&url)?;
        for episode in page.data.iter().filter(|e| e.mal_id > 0) {
            if episode.filler {
                found.filler.push(episode.mal_id);
            }
            if episode.recap {
                found.recap.push(episode.mal_id);
            }
        }
        if !page.pagination.has_next_page {
            break;
        }
    }
    Ok(found)
}

/// One request at a time, with a pause after each, whoever asks.
fn ask_jikan(url: &str) -> Result<Page> {
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    let mut error = Error::new("Jikan didn't answer");
    for attempt in 0..TRIES {
        thread::sleep(PAUSE * 2 * attempt);
        let mut last = LAST.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(last) = *last {
            thread::sleep(PAUSE.saturating_sub(last.elapsed()));
        }
        let answer = http::get_json(url);
        *last = Some(Instant::now());
        match answer {
            Ok(page) => return Ok(page),
            Err(e) => error = e,
        }
    }
    Err(error)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_ranges() {
        let page = r##"<div class="manga_canon"><span class="Label">Canon</span><span class="Episodes"><a href="#">1-25</a></span></div>
<div class="filler"><span class="Label">Filler Episodes:</span><span class="Episodes"><a href="#26">26</a>, <a href="#97">97-99</a></span></div>"##;
        assert_eq!(read_filler_list(page).unwrap().filler, [26, 97, 98, 99]);
        assert_eq!(read_filler_list("<html>"), None);
        assert_eq!(slug("Naruto: Shippuden"), "naruto-shippuden");
    }
}
