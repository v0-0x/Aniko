//! What to ask a torrent site for an episode, and which of its answers fit.

use std::cmp::Reverse;
use std::collections::HashSet;

use url::form_urlencoded;

use super::release::plain_resolution;
use crate::providers::{TorrentQuery, TorrentResult};
use crate::util::{Error, Result};

/// Public trackers, for torrents known only by their hash.
const TRACKERS: [&str; 5] = [
    "http://nyaa.tracker.wf:7777/announce",
    "udp://open.stealth.si:80/announce",
    "udp://tracker.opentrackr.org:1337/announce",
    "udp://exodus.desync.com:6969/announce",
    "udp://tracker.torrent.eu.org:451/announce",
];

pub fn magnet_from_hash(hash: &str, name: &str) -> String {
    let mut link = form_urlencoded::Serializer::new(format!("magnet:?xt=urn:btih:{hash}"));
    link.append_pair("dn", name);
    for tracker in TRACKERS {
        link.append_pair("tr", tracker);
    }
    link.finish()
}

/// The magnet link of a result, or the .torrent file it links to.
pub fn magnet_of(result: &TorrentResult) -> String {
    if !result.magnet_link.is_empty() {
        result.magnet_link.clone()
    } else if !result.info_hash.is_empty() {
        magnet_from_hash(&result.info_hash, &result.name)
    } else {
        result.download_url.clone()
    }
}

/// What to search for: what was typed, or each of the anime's titles with
/// what's wanted of it.
pub fn texts(query: &TorrentQuery) -> Vec<String> {
    if !query.text.is_empty() {
        return vec![query.text.clone()];
    }
    let Some(media) = &query.media else {
        return Vec::new();
    };
    let mut texts: Vec<String> = Vec::new();
    for title in [&media.title.romaji, &media.title.english] {
        let mut text = search_words(title);
        if text.is_empty() {
            continue;
        }
        if query.batch {
            text += " batch";
        } else if query.episode > 0 && !media.is_movie() {
            text += &format!(" {:02}", query.episode);
        }
        if !query.resolution.is_empty() {
            text += &format!(" {}", query.resolution);
        }
        if !texts.iter().any(|t| t.eq_ignore_ascii_case(&text)) {
            texts.push(text);
        }
    }
    texts
}

/// A title as search words. Nyaa takes some signs badly, and reads "-word" as
/// "without word".
pub fn search_words(title: &str) -> String {
    let title = title.replace([':', '!', '?', '"', '(', ')'], "");
    let words = title.split_whitespace().map(|w| w.trim_start_matches('-'));
    words
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Asks for each of the query's texts; an error only when none got an answer.
pub fn search_all(
    query: &TorrentQuery,
    search: impl Fn(&str) -> Result<Vec<TorrentResult>>,
) -> Result<Vec<TorrentResult>> {
    let (mut results, mut error) = (Vec::new(), None);
    for text in texts(query) {
        match search(&text) {
            Ok(found) => results.extend(found),
            Err(e) => error = Some(e),
        }
    }
    match error {
        Some(e) if results.is_empty() => Err::<_, Error>(e),
        _ => Ok(fitting(results, query)),
    }
}

/// Without those that are clearly for another episode.
pub fn fitting(mut results: Vec<TorrentResult>, query: &TorrentQuery) -> Vec<TorrentResult> {
    if !query.text.is_empty() {
        return results;
    }
    let is_movie = query.media.as_ref().is_some_and(|m| m.is_movie());
    results.retain(|r| {
        if query.batch {
            r.is_batch || is_movie
        } else {
            let is_other = r.episode_number.is_some_and(|n| n != query.episode);
            r.is_batch || query.episode <= 0 || !is_other
        }
    });
    results
}

pub fn with_resolution(mut results: Vec<TorrentResult>, resolution: &str) -> Vec<TorrentResult> {
    let wanted = plain_resolution(resolution);
    results.retain(|r| wanted.is_empty() || r.resolution == wanted);
    results
}

/// Each once, those most people have first.
pub fn sorted(mut results: Vec<TorrentResult>) -> Vec<TorrentResult> {
    let mut seen = HashSet::new();
    results.retain(|r| {
        let key = match r.info_hash.as_str() {
            "" => r.link.clone(),
            hash => hash.to_lowercase(),
        };
        seen.insert(key)
    });
    results.sort_by_key(|r| Reverse(r.seeders));
    results
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::anilist::Media;

    fn query(episode: i32, batch: bool) -> TorrentQuery {
        let mut media = Media::default();
        media.title.romaji = "Ore dake Level Up na Ken: Season 2 -Arise from the Shadow-".into();
        media.title.english = "Solo Leveling Season 2".into();
        TorrentQuery {
            media: Some(Arc::new(media)),
            episode,
            batch,
            resolution: "1080".into(),
            ..TorrentQuery::default()
        }
    }

    fn result(name: &str, episode: Option<i32>, is_batch: bool, seeders: i32) -> TorrentResult {
        TorrentResult {
            name: name.into(),
            info_hash: name.into(),
            episode_number: episode,
            is_batch,
            seeders,
            ..TorrentResult::default()
        }
    }

    #[test]
    fn asks_for_the_episode() {
        assert_eq!(
            texts(&query(3, false)),
            [
                "Ore dake Level Up na Ken Season 2 Arise from the Shadow- 03 1080",
                "Solo Leveling Season 2 03 1080"
            ]
        );
        assert!(texts(&query(3, true))[1].ends_with("batch 1080"));
        let typed = TorrentQuery {
            text: "anything".into(),
            ..query(3, false)
        };
        assert_eq!(texts(&typed), ["anything"]);
    }

    #[test]
    fn keeps_what_fits() {
        let found = vec![
            result("a", Some(3), false, 1),
            result("b", Some(4), false, 9),
            result("c", None, true, 5),
            result("A", Some(3), false, 1),
        ];
        let names = |query: &TorrentQuery| -> Vec<String> {
            sorted(fitting(found.clone(), query))
                .into_iter()
                .map(|r| r.name)
                .collect()
        };
        assert_eq!(names(&query(3, false)), ["c", "a"]);
        assert_eq!(names(&query(3, true)), ["c"]);
        assert_eq!(names(&query(0, false)), ["b", "c", "a"]);
    }

    #[test]
    fn makes_magnet_links() {
        let link = magnet_from_hash("abc", "A & B");
        assert!(link.starts_with("magnet:?xt=urn:btih:abc&dn=A+%26+B&tr=http%3A%2F%2F"));
    }
}
