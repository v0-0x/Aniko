//! Nyaa, through its RSS feed.

use roxmltree::{Document, Node};
use url::form_urlencoded::byte_serialize;

use super::release::describe;
use super::search::{magnet_from_hash, magnet_of, search_all, sorted};
use crate::providers::{TorrentProvider, TorrentQuery, TorrentResult};
use crate::util::{Error, Result, http};

pub struct Nyaa;

/// Anime of any language, all of them rather than only trusted ones.
const FEED: &str = "https://nyaa.si/?page=rss&c=1_0&f=0&q=";

impl TorrentProvider for Nyaa {
    fn id(&self) -> &str {
        "nyaa"
    }

    fn name(&self) -> &str {
        "Nyaa"
    }

    fn search(&self, text: &str) -> Result<Vec<TorrentResult>> {
        let text: String = byte_serialize(text.as_bytes()).collect();
        let feed = http::get_bytes(&format!("{FEED}{text}"))?;
        read_feed(&String::from_utf8_lossy(&feed))
    }

    fn smart_search(&self, query: &TorrentQuery) -> Result<Vec<TorrentResult>> {
        search_all(query, |text| self.search(text)).map(sorted)
    }

    fn magnet(&self, result: &TorrentResult) -> Result<String> {
        Ok(magnet_of(result))
    }
}

fn read_feed(feed: &str) -> Result<Vec<TorrentResult>> {
    let document = Document::parse(feed)
        .map_err(|e| Error::new(format!("Nyaa answered something that isn't a feed: {e}")))?;
    let items = document.descendants().filter(|n| n.has_tag_name("item"));
    Ok(items.map(read_item).collect())
}

fn read_item(item: Node<'_, '_>) -> TorrentResult {
    // Nyaa's own tags are in a namespace, the feed's aren't.
    let text = |name: &str| {
        let tag = item.children().find(|n| n.tag_name().name() == name);
        tag.and_then(|n| n.text()).unwrap_or("").trim().to_owned()
    };
    let number = |name| text(name).parse().unwrap_or(0);
    let mut result = TorrentResult {
        provider: "nyaa".into(),
        name: text("title"),
        link: text("guid"),
        download_url: text("link"),
        info_hash: text("infoHash"),
        seeders: number("seeders"),
        leechers: number("leechers"),
        download_count: number("downloads"),
        size: read_size(&text("size")),
        date: text("pubDate"),
        trusted: text("trusted") == "Yes",
        remake: text("remake") == "Yes",
        ..TorrentResult::default()
    };
    if !result.info_hash.is_empty() {
        result.magnet_link = magnet_from_hash(&result.info_hash, &result.name);
    }
    describe(&mut result);
    result
}

/// `1.4 GiB` in bytes; 0 when it can't be read.
pub fn read_size(text: &str) -> i64 {
    let mut parts = text.split_whitespace();
    let Some(number) = parts.next().and_then(|n| n.parse::<f64>().ok()) else {
        return 0;
    };
    let unit = parts.next().and_then(|u| u.chars().next());
    let power = match unit.map(|c| c.to_ascii_uppercase()) {
        Some('K') => 1,
        Some('M') => 2,
        Some('G') => 3,
        Some('T') => 4,
        _ => 0,
    };
    (number * 1024_f64.powi(power)) as i64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_feed() {
        let feed = r#"<rss xmlns:atom="http://www.w3.org/2005/Atom" xmlns:nyaa="https://nyaa.si/xmlns/nyaa" version="2.0"><channel>
            <title>Nyaa</title>
            <item>
                <title>[SubsPlease] Frieren - 28 (1080p) [ABCDEF01].mkv</title>
                <link>https://nyaa.si/download/1.torrent</link>
                <guid isPermaLink="true">https://nyaa.si/view/1</guid>
                <pubDate>Fri, 22 Mar 2024 15:31:55 -0000</pubDate>
                <nyaa:seeders>120</nyaa:seeders><nyaa:leechers>4</nyaa:leechers>
                <nyaa:downloads>9000</nyaa:downloads>
                <nyaa:infoHash>aa11</nyaa:infoHash>
                <nyaa:size>1.4 GiB</nyaa:size>
                <nyaa:trusted>Yes</nyaa:trusted><nyaa:remake>No</nyaa:remake>
                <description><![CDATA[<a href="x">x</a>]]></description>
            </item></channel></rss>"#;
        let results = read_feed(feed).unwrap();
        let [result] = results.as_slice() else {
            panic!("{results:?}");
        };
        assert_eq!(result.link, "https://nyaa.si/view/1");
        assert_eq!(result.episode_number, Some(28));
        assert_eq!((result.seeders, result.leechers), (120, 4));
        assert_eq!(result.size, 1_503_238_553);
        assert!(result.trusted && !result.remake);
        assert!(result.magnet_link.starts_with("magnet:?xt=urn:btih:aa11&"));
        assert_eq!(result.published(), Some(1_711_121_515));
        assert!(read_feed("<html><p>Maintenance").is_err());
    }
}
