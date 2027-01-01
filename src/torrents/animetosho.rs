//! AnimeTosho, which knows each torrent's anime and episode by their AniDB ids.
//! The first site of that name ended in 2026: this is the one that goes on.

use serde::Deserialize;
use url::form_urlencoded::byte_serialize;

use super::release::describe;
use super::search::{fitting, magnet_of, search_all, sorted, with_resolution};
use crate::providers::{TorrentProvider, TorrentQuery, TorrentResult};
use crate::util::{Result, http};

pub struct AnimeTosho;

pub const FEED: &str = "https://feed.animetosho.net/json?";

#[derive(Default, Deserialize)]
#[serde(default)]
struct Item {
    title: String,
    link: String,
    torrent_url: Option<String>,
    magnet_uri: Option<String>,
    info_hash: Option<String>,
    seeders: Option<i32>,
    leechers: Option<i32>,
    total_size: Option<i64>,
    timestamp: Option<i64>,
    num_files: Option<i32>,
}

impl TorrentProvider for AnimeTosho {
    fn id(&self) -> &str {
        "animetosho"
    }

    fn name(&self) -> &str {
        "AnimeTosho"
    }

    fn search(&self, text: &str) -> Result<Vec<TorrentResult>> {
        let text: String = byte_serialize(whole_words(text).as_bytes()).collect();
        fetch(&format!("qx=1&q={text}"))
    }

    fn smart_search(&self, query: &TorrentQuery) -> Result<Vec<TorrentResult>> {
        let has_ids = query.text.is_empty();
        if has_ids && query.anidb_episode > 0 && !query.batch {
            let found = fetch(&format!("eid={}", query.anidb_episode)).unwrap_or_default();
            let found = with_resolution(found, &query.resolution);
            if !found.is_empty() {
                return Ok(sorted(found));
            }
        }
        // The anime's own feed has only its newest releases: older episodes
        // and batches need a search as well.
        let mut by_id = Vec::new();
        if has_ids && query.anidb_anime > 0 {
            let found = fetch(&format!("aid={}", query.anidb_anime)).unwrap_or_default();
            by_id = with_resolution(fitting(found, query), &query.resolution);
            if has_answer(&by_id, query) {
                return Ok(sorted(by_id));
            }
        }
        match search_all(query, |text| self.search(text)) {
            Ok(mut found) => {
                found.append(&mut by_id);
                Ok(sorted(found))
            }
            Err(_) if !by_id.is_empty() => Ok(sorted(by_id)),
            Err(e) => Err(e),
        }
    }

    fn magnet(&self, result: &TorrentResult) -> Result<String> {
        Ok(magnet_of(result))
    }
}

/// The search only finds whole words, and releases say `1080p`.
fn whole_words(text: &str) -> String {
    let words = text.split(' ').map(|word| match word {
        "2160" | "1080" | "720" | "480" => format!("{word}p"),
        _ => word.to_owned(),
    });
    words.collect::<Vec<_>>().join(" ")
}

/// Whether what's asked for is there: the episode itself, or anything at all.
fn has_answer(results: &[TorrentResult], query: &TorrentQuery) -> bool {
    let is_movie = query.media.as_ref().is_none_or(|m| m.is_movie());
    if query.batch || query.episode <= 0 || is_movie {
        return !results.is_empty();
    }
    let is_episode = |r: &TorrentResult| r.episode_number == Some(query.episode) && !r.is_batch;
    results.iter().any(is_episode)
}

fn fetch(parameters: &str) -> Result<Vec<TorrentResult>> {
    let items: Vec<Item> = http::get_json(&format!("{FEED}{parameters}"))?;
    Ok(items.into_iter().map(read_item).collect())
}

fn read_item(item: Item) -> TorrentResult {
    let date = item
        .timestamp
        .filter(|t| *t > 0)
        .and_then(|t| chrono::DateTime::from_timestamp(t, 0));
    let mut result = TorrentResult {
        provider: "animetosho".into(),
        name: item.title,
        link: item.link,
        download_url: item.torrent_url.unwrap_or_default(),
        magnet_link: item.magnet_uri.unwrap_or_default(),
        info_hash: item.info_hash.unwrap_or_default(),
        // A huge number is how it says that it doesn't know.
        seeders: item.seeders.filter(|n| *n <= 30_000).unwrap_or(0),
        leechers: item.leechers.filter(|n| *n <= 30_000).unwrap_or(0),
        size: item.total_size.unwrap_or(0),
        date: date.map_or(String::new(), |d| d.to_rfc3339()),
        ..TorrentResult::default()
    };
    describe(&mut result);
    // An episode can come with other files: only without a number are
    // several files several episodes.
    result.is_batch |= item.num_files.unwrap_or(0) > 1 && result.episode_number.is_none();
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asks_for_resolutions_as_releases_write_them() {
        assert_eq!(whole_words("A Show 1080 batch"), "A Show 1080p batch");
        assert_eq!(whole_words("Mob Psycho 100 720p"), "Mob Psycho 100 720p");
    }

    #[test]
    fn reads_an_item() {
        let raw = r#"{"title": "[Group] Show [BD 1080p]", "link": "https://x", "torrent_url": null,
            "magnet_uri": "magnet:?xt=urn:btih:aa", "seeders": 99999, "leechers": null,
            "total_size": 5, "timestamp": 1700000000, "num_files": 12}"#;
        let result = read_item(serde_json::from_str(raw).unwrap());
        assert_eq!((result.seeders, result.size), (0, 5));
        assert_eq!(result.published(), Some(1_700_000_000));
        assert!(result.is_batch);
    }
}
