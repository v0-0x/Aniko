//! Extensions as the sources of torrents, streams and manga they are.

use std::sync::{Arc, OnceLock};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::Extension;
use crate::anilist::Media;
use crate::providers::{
    Chapter, ChapterPage, FoundManga, MangaProvider, OnlineAnime, OnlineEpisode, OnlineProvider,
    OnlineServer, TorrentProvider, TorrentQuery, TorrentResult,
};
use crate::torrents::{release, search};
use crate::util::{Error, Result};

pub struct Provider {
    extension: Arc<Extension>,
    id: String,
    /// What it says about itself, once it was asked.
    settings: OnceLock<Settings>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Settings {
    can_smart_search: bool,
    episode_servers: Vec<String>,
    supports_dub: bool,
}

impl Provider {
    pub fn new(extension: Arc<Extension>) -> Self {
        let id = &extension.manifest.id;
        // Two are built in under these names.
        let id = match id.as_str() {
            "nyaa" | "animetosho" => format!("{id}-ext"),
            _ => id.clone(),
        };
        Self {
            extension,
            id,
            settings: OnceLock::new(),
        }
    }

    fn call<T: DeserializeOwned>(&self, method: &'static str, args: &impl Serialize) -> Result<T> {
        let runtime = self.extension.runtime()?;
        let result = runtime.call(method, args);
        result.map_err(|e| Error(format!("{}: {e}", self.extension.manifest.name)))
    }

    /// A list; an extension that found nothing may say so with a `null`.
    fn list<T: DeserializeOwned>(
        &self,
        method: &'static str,
        args: &impl Serialize,
    ) -> Result<Vec<T>> {
        let list: Option<Vec<T>> = self.call(method, args)?;
        Ok(list.unwrap_or_default())
    }

    fn settings(&self) -> &Settings {
        self.settings.get_or_init(|| {
            let mut settings: Settings = self.call("getSettings", &json!([])).unwrap_or_default();
            if settings.episode_servers.is_empty() {
                settings.episode_servers = vec!["default".to_owned()];
            }
            settings
        })
    }

    fn torrents(&self, method: &'static str, query: &Value) -> Result<Vec<TorrentResult>> {
        let found: Vec<FoundTorrent> = self.list(method, &[query])?;
        let results = found.into_iter().map(|found| {
            let mut result = TorrentResult {
                provider: self.id.clone(),
                ..found.into()
            };
            release::describe(&mut result);
            result
        });
        Ok(results.collect())
    }
}

/// A torrent the way extensions write it: numbers may have a fraction.
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct FoundTorrent {
    name: String,
    date: String,
    size: f64,
    seeders: f64,
    leechers: f64,
    download_count: f64,
    link: String,
    download_url: String,
    magnet_link: String,
    info_hash: String,
    resolution: String,
    is_batch: bool,
    episode_number: Option<f64>,
    release_group: String,
    is_best_release: bool,
    confirmed: bool,
}

impl From<FoundTorrent> for TorrentResult {
    fn from(found: FoundTorrent) -> Self {
        Self {
            name: found.name,
            date: found.date,
            size: found.size as i64,
            seeders: found.seeders as i32,
            leechers: found.leechers as i32,
            download_count: found.download_count as i32,
            link: found.link,
            download_url: found.download_url,
            magnet_link: found.magnet_link,
            info_hash: found.info_hash,
            resolution: found.resolution,
            is_batch: found.is_batch,
            episode_number: found.episode_number.map(|n| n as i32),
            release_group: found.release_group,
            is_best_release: found.is_best_release,
            confirmed: found.confirmed,
            ..Self::default()
        }
    }
}

/// An anime in the shape extensions are given it.
fn media_json(media: Option<&Media>) -> Value {
    let or = |text: &str, other: &str| if text.is_empty() { other } else { text }.to_owned();
    let Some(media) = media else {
        return json!({
            "id": 0, "status": "NOT_YET_RELEASED", "format": "TV", "episodeCount": -1,
            "absoluteSeasonOffset": 0, "synonyms": [], "isAdult": false,
        });
    };
    let episodes = Some(media.total_episodes()).filter(|n| *n > 0);
    let mut shape = json!({
        "id": media.id,
        "status": or(&media.status, "NOT_YET_RELEASED"),
        "format": or(&media.format, "TV"),
        "romajiTitle": media.title.romaji,
        "episodeCount": episodes.unwrap_or(-1),
        "absoluteSeasonOffset": 0,
        "synonyms": media.synonyms,
        "isAdult": media.is_adult,
    });
    if let Some(id) = media.id_mal {
        shape["idMal"] = id.into();
    }
    if !media.title.english.is_empty() {
        shape["englishTitle"] = media.title.english.clone().into();
    }
    let started = &media.start_date;
    if let Some(year) = started.year {
        shape["startDate"] = json!({ "year": year, "month": started.month, "day": started.day });
    }
    shape
}

impl TorrentProvider for Provider {
    fn id(&self) -> &str {
        &self.id
    }

    fn name(&self) -> &str {
        &self.extension.manifest.name
    }

    fn search(&self, text: &str) -> Result<Vec<TorrentResult>> {
        let query = json!({ "media": media_json(None), "query": text });
        self.torrents("search", &query)
    }

    fn smart_search(&self, query: &TorrentQuery) -> Result<Vec<TorrentResult>> {
        let media = media_json(query.media.as_deref());
        if !query.text.is_empty() || !self.settings().can_smart_search {
            let text = match &query.media {
                Some(media) if query.text.is_empty() => {
                    let title = &media.title.romaji;
                    match query.episode {
                        1.. if !query.batch => format!("{title} {:02}", query.episode),
                        _ => title.clone(),
                    }
                }
                _ => query.text.clone(),
            };
            return self.torrents("search", &json!({ "media": media, "query": text }));
        }
        let query = json!({
            "media": media,
            "query": "",
            "batch": query.batch,
            "episodeNumber": query.episode,
            "resolution": query.resolution,
            "anidbAID": query.anidb_anime,
            "anidbEID": query.anidb_episode,
            "bestReleases": false,
        });
        self.torrents("smartSearch", &query)
    }

    fn magnet(&self, result: &TorrentResult) -> Result<String> {
        if !result.magnet_link.is_empty() {
            return Ok(result.magnet_link.clone());
        }
        let is_there = |text: &String| !text.is_empty();
        let asked = self.call::<Option<String>>("getTorrentMagnetLink", &[result]);
        if let Some(magnet) = asked.as_ref().ok().cloned().flatten().filter(is_there) {
            return Ok(magnet);
        }
        if result.has_magnet() {
            return Ok(search::magnet_of(result));
        }
        let hash = self.call::<Option<String>>("getTorrentInfoHash", &[result]);
        if let Some(hash) = hash.ok().flatten().filter(is_there) {
            return Ok(search::magnet_from_hash(&hash, &result.name));
        }
        if !result.download_url.is_empty() {
            return Ok(result.download_url.clone());
        }
        let name = &self.extension.manifest.name;
        Err(asked
            .err()
            .unwrap_or_else(|| Error(format!("{name} has no magnet link for it."))))
    }
}

impl OnlineProvider for Provider {
    fn id(&self) -> &str {
        &self.id
    }

    fn name(&self) -> &str {
        &self.extension.manifest.name
    }

    fn supports_dub(&self) -> bool {
        self.settings().supports_dub
    }

    fn servers(&self) -> Vec<String> {
        self.settings().episode_servers.clone()
    }

    fn search(&self, media: &Media, text: &str, dub: bool) -> Result<Vec<OnlineAnime>> {
        let mut query = json!({ "media": media_json(Some(media)), "query": text, "dub": dub });
        if let Some(year) = media.year() {
            query["year"] = year.into();
        }
        self.list("search", &[query])
    }

    fn episodes(&self, _: &Media, anime: &str) -> Result<Vec<OnlineEpisode>> {
        self.list("findEpisodes", &[anime])
    }

    fn server(&self, episode: &OnlineEpisode, server: &str) -> Result<OnlineServer> {
        let mut episode = json!(episode);
        episode["provider"] = self.id.clone().into();
        self.call("findEpisodeServer", &(episode, server))
    }
}

impl MangaProvider for Provider {
    fn id(&self) -> &str {
        &self.id
    }

    fn name(&self) -> &str {
        &self.extension.manifest.name
    }

    fn search(&self, text: &str, year: i32) -> Result<Vec<FoundManga>> {
        self.list("search", &[json!({ "query": text, "year": year })])
    }

    fn chapters(&self, manga: &str) -> Result<Vec<Chapter>> {
        self.list("findChapters", &[manga])
    }

    fn pages(&self, chapter: &str) -> Result<Vec<ChapterPage>> {
        self.list("findChapterPages", &[chapter])
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpListener;

    use super::*;
    use crate::db::Db;
    use crate::extensions::manifest::{Manifest, SavedConfig};
    use crate::extensions::runtime::Log;

    fn provider(kind: &str, code: &str) -> Provider {
        let manifest: Manifest = serde_json::from_value(json!({
            "id": "test", "name": "Test", "version": "1", "type": kind, "language": "typescript",
            "userConfig": { "version": 1, "fields": [{ "name": "api", "default": "https://a.example" }] },
        }))
        .unwrap();
        Provider::new(Arc::new(Extension {
            manifest,
            is_on: true,
            config: SavedConfig::default(),
            code: code.to_owned(),
            installed_at: 0,
            db: Arc::new(Db::in_memory()),
            log: Arc::<Log>::default(),
            state: crate::extensions::extension::State::default(),
        }))
    }

    /// What some code comes to, as text.
    fn eval(code: &str) -> String {
        let code = format!(
            "class Provider {{ async search(): Promise<any> {{
                const run = async () => {{ {code} }}
                return [{{ id: String(await run()) }}]
            }} }}"
        );
        let provider = provider("manga-provider", &code);
        let found = MangaProvider::search(&provider, "", 0);
        found.map_or_else(|e| e.0, |mut found| found.remove(0).id)
    }

    #[test]
    fn finds_torrents() {
        let provider = provider(
            "anime-torrent-provider",
            r#"class Provider {
                api = "{{api}}"
                getSettings(): AnimeProviderSettings { return { canSmartSearch: true } }
                async search(o: Options) { return null }
                async smartSearch(o: Options): Promise<AnimeTorrent[]> {
                    await new Promise(resolve => setTimeout(resolve, 5))
                    return [{ name: `[Group] ${o.media.romajiTitle} - 0${o.episodeNumber} (1080p)`,
                        link: this.api, size: 1.5, seeders: 3, episodeNumber: null, infoHash: null }]
                }
                async getTorrentMagnetLink(t: AnimeTorrent) { throw new Error("none") }
                async getTorrentInfoHash(t: AnimeTorrent) { return "abc" + t.seeders }
            }"#,
        );
        let mut media = Media::default();
        media.title.romaji = "Show".into();
        let query = TorrentQuery {
            media: Some(Arc::new(media)),
            episode: 5,
            ..TorrentQuery::default()
        };
        let found = provider.smart_search(&query).unwrap();
        assert_eq!(found[0].link, "https://a.example");
        assert_eq!((found[0].episode_number, found[0].seeders), (Some(5), 3));
        assert_eq!(found[0].release_group, "Group");
        let magnet = provider.magnet(&found[0]).unwrap();
        assert!(magnet.starts_with("magnet:?xt=urn:btih:abc3&"));
        assert_eq!(TorrentProvider::search(&provider, "x"), Ok(Vec::new()));
    }

    #[test]
    fn tells_why_it_failed() {
        assert_eq!(
            eval("throw new Error('no such anime')"),
            "Test: no such anime"
        );
        assert_eq!(eval("null.x"), "Test: cannot read property 'x' of null");
        let provider = provider("manga-provider", "class Provider {}");
        let failed = provider.pages("1").unwrap_err();
        assert_eq!(failed.0, "Test: the provider has no findChapterPages()");
        assert_eq!(provider.extension.log_lines().len(), 1);
    }

    #[test]
    fn has_what_extensions_use() {
        for (code, expected) in [
            // Bytes and encodings.
            ("return btoa('hé') + atob('aGk=')", "aOk=hi"),
            (
                "return Buffer.from('aGk', 'base64').toString('hex')",
                "6869",
            ),
            ("return $toString($toBytes('añ'))", "añ"),
            // Addresses.
            (
                "const u = new URL('../b?x=1#y', 'https://a.example/c/d'); u.searchParams.set('z', 'a b'); return u",
                "https://a.example/b?x=1&z=a+b#y",
            ),
            (
                "const u = new URL('https://a.example:8080/c'); u.pathname = '/d'; return u.host + u.href",
                "a.example:8080https://a.example:8080/d",
            ),
            (
                "return new URLSearchParams({ q: 'a&b', n: 1 })",
                "q=a%26b&n=1",
            ),
            ("return URL.canParse('nothing')", "false"),
            // What's kept.
            (
                "$store.set('a', { b: 1 }); $store.get('a').b = 2; return $store.get('a').b",
                "1",
            ),
            (
                "$storage.set('a', [1, 2]); return $storage.get('a').length + $storage.keys().join() + $storage.has('b')",
                "2afalse",
            ),
            (
                "return $getUserPreference('api') + $getUserPreference('b')",
                "https://a.exampleundefined",
            ),
            // Names.
            (
                "return $habari.parse('[G] Show - 03 [720p].mkv').episode_number[0]",
                "3",
            ),
            (
                "return $scannerUtils.buildSeasonQuery('A', 2)",
                "(A S02 | A Season 2 | A 2nd Season)",
            ),
            (
                "return $scannerUtils.extractPartNumber('Show 2nd Cour')",
                "2",
            ),
            (
                "return $scannerUtils.findBestMatch('frieren', ['bleach', 'Frieren'])",
                "Frieren",
            ),
            // Timers.
            (
                "let n = 0; await new Promise(r => { const t = setInterval(() => { if (++n === 3) { clearInterval(t); r() } }, 1) }); return n",
                "3",
            ),
        ] {
            assert_eq!(eval(code), expected, "{code}");
        }
    }

    #[test]
    fn looks_through_pages() {
        let page = r#"<div id=a class=x><a href=/1 data-n=1>One</a> and <a href=/2>Two <b>!</b></a></div><p>End</p>"#;
        for (code, expected) in [
            ("return $('a').length()", "2"),
            (
                "return $('a').attr('href') + $('a').attr('nope')",
                "/1undefined",
            ),
            (
                "return $('a').map((i, a) => i + a.text()).join()",
                "0One,1Two !",
            ),
            ("return $('#a').children().last().html()", "Two <b>!</b>"),
            ("return $('b').closest('div').attr('id')", "a"),
            ("return $('b').parents('.x').length()", "1"),
            ("return $('a').first().next().text()", "Two !"),
            (
                "return $('#a').next('p').text() + $('#a').next('i').length()",
                "End0",
            ),
            ("return $('a').eq(1).siblings().attr('data-n')", "1"),
            (
                "return $('a').first().data('n') + $('a').first().data()['data-n']",
                "11",
            ),
            (
                "let s = ''; $('a').each((i, a) => { s += a.attr('href'); return false }); return s",
                "/1",
            ),
            (
                "return $('a').filter((i, a) => a.is('[data-n]')).length() + $('a').not('[data-n]').text()",
                "1Two !",
            ),
            ("return new Doc(html).find('p').text()", "End"),
            ("return $('i').html()", "null"),
            ("return $('a').find('b').end().length()", "2"),
        ] {
            let code = format!("const html = `{page}`; const $ = LoadDoc(html); {code}");
            assert_eq!(eval(&code), expected, "{code}");
        }
        assert!(eval("return LoadDoc('<a>')('a[')").contains("not a CSS selector"));
    }

    #[test]
    fn has_a_part_of_crypto_js() {
        for (code, expected) in [
            // What OpenSSL makes: `openssl enc -aes-256-cbc -md md5 -a -S 0102030405060708 -k secret`.
            (
                "return CryptoJS.AES.decrypt('U2FsdGVkX18BAgMEBQYHCOMykzIc+Cju7NdQ6k1UyaE=', 'secret').toString(CryptoJS.enc.Utf8)",
                "OPENSSL",
            ),
            (
                "const key = CryptoJS.enc.Utf8.parse('0123456789abcdef'); const e = CryptoJS.AES.encrypt('hello', key, { iv: key }); return CryptoJS.AES.decrypt(e, key, { iv: key }).toString(CryptoJS.enc.Utf8)",
                "hello",
            ),
            (
                "return CryptoJS.AES.decrypt(CryptoJS.AES.encrypt('hi', 'pw').toString(), 'pw').toString(CryptoJS.enc.Utf8)",
                "hi",
            ),
            (
                "return CryptoJS.enc.Hex.stringify(CryptoJS.enc.Base64.parse('AQI='))",
                "0102",
            ),
            (
                "return CryptoJS.enc.Utf16.stringify(CryptoJS.enc.Utf16.parse('añ'))",
                "añ",
            ),
        ] {
            assert_eq!(eval(code), expected, "{code}");
        }
    }

    #[test]
    fn cant_reach_programs_here() {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = server.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for stream in server.incoming() {
                let mut stream = stream.unwrap();
                let _ = stream.read(&mut [0; 1000]);
                let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 6\r\n\r\nsecret");
            }
        });
        let answer = eval(&format!(
            "return (await fetch('http://127.0.0.1:{port}/')).text()"
        ));
        assert!(answer.contains("only reach the internet"), "{answer}");
        assert!(eval("return require('fs')").contains("Cannot find module"));
    }
}
