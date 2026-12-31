//! Players that take an episode by AniList's or MyAnimeList's number: there's
//! no title to look for, and so no other anime to find by mistake.

use std::sync::LazyLock;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use regex::Regex;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::json;

use crate::anilist::Media;
use crate::extensions::web;
use crate::providers::{
    Headers, OnlineAnime, OnlineEpisode, OnlineProvider, OnlineServer, OnlineSource, OnlineSubtitle,
};
use crate::util::text::regex;
use crate::util::{Error, Result};

const MEGAVID: &str = "https://megavid.buzz/";
const ZOKO: &str = "https://zokoanime.video/";
const MEGAPLAY: &str = "https://megaplay.buzz/";
/// Reads what Megaplay only tells its own page.
const MEGAPLAY_READER: &str = "https://enc-dec.app/api/dec-megaplay";

pub struct Players;

impl OnlineProvider for Players {
    fn id(&self) -> &str {
        "aniko"
    }

    fn name(&self) -> &str {
        "Aniko"
    }

    fn supports_dub(&self) -> bool {
        true
    }

    /// The one that needs another site to be read comes last.
    fn servers(&self) -> Vec<String> {
        ["Megavid", "Zoko", "Megaplay"].map(str::to_owned).into()
    }

    fn search(&self, media: &Media, _: &str, dub: bool) -> Result<Vec<OnlineAnime>> {
        let mode = if dub { "dub" } else { "sub" };
        let title = [&media.title.romaji, &media.title.english]
            .into_iter()
            .find(|title| !title.is_empty());
        Ok(vec![OnlineAnime {
            id: format!("{}/{}/{mode}", media.id, media.id_mal.unwrap_or(0)),
            title: title.unwrap_or(&media.title.native).clone(),
            sub_or_dub: mode.to_owned(),
            ..OnlineAnime::default()
        }])
    }

    fn episodes(&self, media: &Media, anime: &str) -> Result<Vec<OnlineEpisode>> {
        let episode = |number| OnlineEpisode {
            id: format!("{anime}/{number}"),
            number: f64::from(number),
            ..OnlineEpisode::default()
        };
        Ok((1..=media.aired_episodes()).map(episode).collect())
    }

    fn server(&self, episode: &OnlineEpisode, server: &str) -> Result<OnlineServer> {
        let asked = Asked::read(&episode.id)?;
        let (site, video) = match server {
            "Megavid" => (MEGAVID, asked.first(megavid)),
            "Zoko" => (ZOKO, zoko(&asked)),
            _ => (MEGAPLAY, asked.first(megaplay)),
        };
        let video = video?;
        let headers = headers(site);
        // One that's gone would otherwise be played before those that work.
        if video.is_playlist() && !web::get(&video.url, &headers)?.starts_with(b"#EXTM3U") {
            return Err(Error(format!(
                "{server} answered something else than a video."
            )));
        }
        Ok(OnlineServer {
            server: server.to_owned(),
            headers,
            video_sources: vec![video.into()],
        })
    }
}

fn headers(site: &str) -> Headers {
    let headers = [("Referer", site), ("User-Agent", web::BROWSER)];
    headers.map(|(k, v)| (k.to_owned(), v.to_owned())).into()
}

/// An episode by its numbers.
struct Asked<'a> {
    anilist: &'a str,
    /// `0` when it isn't known.
    mal: &'a str,
    /// `sub` or `dub`.
    mode: &'a str,
    number: &'a str,
}

impl<'a> Asked<'a> {
    fn read(id: &'a str) -> Result<Self> {
        let parts: Vec<_> = id.split('/').collect();
        let [anilist, mal, mode, number] = parts[..] else {
            return Err(Error(format!("“{id}” isn't an episode.")));
        };
        Ok(Self {
            anilist,
            mal,
            mode,
            number,
        })
    }

    /// Where the episode is on sites that go by either number, AniList's first.
    fn places(&self) -> Vec<String> {
        let place = |kind, id| format!("{kind}/{id}/{}/{}", self.number, self.mode);
        let mut places = vec![place("ani", self.anilist)];
        if self.mal != "0" {
            places.push(place("mal", self.mal));
        }
        places
    }

    fn first(&self, look: impl Fn(&str) -> Result<Video>) -> Result<Video> {
        let mut last = Error::new("It isn't there.");
        for place in self.places() {
            match look(&place) {
                Ok(video) => return Ok(video),
                Err(e) => last = e,
            }
        }
        Err(last)
    }
}

struct Video {
    url: String,
    subtitles: Vec<Track>,
}

impl Video {
    fn is_playlist(&self) -> bool {
        self.url.contains(".m3u8")
    }
}

impl From<Video> for OnlineSource {
    fn from(video: Video) -> Self {
        let kind = if video.is_playlist() { "m3u8" } else { "mp4" };
        let subtitles = video.subtitles.into_iter();
        Self {
            kind: kind.to_owned(),
            url: video.url,
            quality: "auto".to_owned(),
            subtitles: subtitles
                // The others are the pictures shown above the time.
                .filter(|track| track.kind.is_empty() || track.kind == "captions")
                .map(|track| OnlineSubtitle {
                    id: track.file.clone(),
                    url: track.file,
                    language: track.label,
                    is_default: track.default,
                })
                .collect(),
            ..Self::default()
        }
    }
}

#[derive(Deserialize)]
struct Track {
    #[serde(alias = "src")]
    file: String,
    #[serde(default)]
    label: String,
    #[serde(default)]
    kind: String,
    #[serde(default)]
    default: bool,
}

fn read_json<T: DeserializeOwned>(answer: &[u8]) -> Result<T> {
    serde_json::from_slice(answer).map_err(|e| Error(format!("Its answer can't be read: {e}.")))
}

fn megavid(place: &str) -> Result<Video> {
    let address = format!("{MEGAVID}{place}/source?axsv=loli");
    read_megavid(&web::get(&address, &headers(MEGAVID))?)
}

fn read_megavid(answer: &[u8]) -> Result<Video> {
    #[derive(Deserialize)]
    struct Answer {
        #[serde(default)]
        source: String,
        #[serde(default)]
        tracks: Vec<Track>,
    }
    let answer: Answer = read_json(answer)?;
    if answer.source.is_empty() {
        return Err(Error::new("Megavid doesn't have it."));
    }
    Ok(Video {
        url: answer.source,
        subtitles: answer.tracks,
    })
}

fn zoko(asked: &Asked<'_>) -> Result<Video> {
    if asked.mal == "0" {
        return Err(Error::new("MyAnimeList's number of it isn't known."));
    }
    let Asked {
        mal, mode, number, ..
    } = asked;
    let address = format!("{ZOKO}stream/mal/{mal}/{number}/{mode}");
    let page = web::get(&address, &headers(ZOKO))?;
    read_zoko(&String::from_utf8_lossy(&page))
}

/// The page has what it plays scrambled, with a word that's always the same.
fn read_zoko(page: &str) -> Result<Video> {
    const WORD: &[u8] = b"otaku-embed-v1";
    static PLAYED: LazyLock<Regex> =
        LazyLock::new(|| regex(r#"window\.__P\s*=\s*["']([^"']+)["']"#));
    #[derive(Deserialize)]
    struct Played {
        src: String,
        #[serde(default)]
        subtitles: Vec<Track>,
    }
    let played = PLAYED.captures(page);
    let played = played.ok_or_else(|| Error::new("Zoko doesn't have it."))?;
    let mut played = STANDARD
        .decode(&played[1])
        .map_err(|_| Error::new("Zoko's page can't be read."))?;
    for (byte, key) in played.iter_mut().zip(WORD.iter().cycle()) {
        *byte ^= key;
    }
    let played: Played = read_json(&played)?;
    Ok(Video {
        url: played.src,
        subtitles: played.subtitles,
    })
}

fn megaplay(place: &str) -> Result<Video> {
    #[derive(Deserialize)]
    struct Sources {
        enc: String,
        #[serde(default)]
        tracks: Vec<Track>,
    }
    #[derive(Deserialize)]
    struct Answer {
        result: File,
    }
    #[derive(Deserialize)]
    struct File {
        file: String,
    }
    let address = format!("{MEGAPLAY}stream/{place}");
    let page = web::get(&address, &headers(MEGAPLAY))?;
    let id = megaplay_id(&String::from_utf8_lossy(&page))
        .ok_or_else(|| Error::new("Megaplay doesn't have it."))?;
    let sources = format!("{MEGAPLAY}stream/getSources?id={id}&platform=OTHER");
    let sources: Sources = read_json(&web::get(&sources, &headers(&address))?)?;
    let question = json!({ "text": sources.enc });
    let answer: Answer = read_json(&web::post(MEGAPLAY_READER, &headers(MEGAPLAY), &question)?)?;
    Ok(Video {
        url: answer.result.file,
        subtitles: sources.tracks,
    })
}

fn megaplay_id(page: &str) -> Option<String> {
    static ID: LazyLock<Regex> = LazyLock::new(|| {
        regex(r#"(?i)<title>\s*File\s+#?(\d+)\s*-\s*MegaPlay|\sdata-id=["'](\d+)["']"#)
    });
    let found = ID.captures(page)?;
    let id = found.get(1).or_else(|| found.get(2))?;
    Some(id.as_str().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn goes_by_numbers() {
        let mut media = Media {
            id: 21,
            episodes: Some(2),
            status: "FINISHED".into(),
            ..Media::default()
        };
        let places = |media: &Media| {
            let anime = Players.search(media, "", true).unwrap().remove(0);
            let episodes = Players.episodes(media, &anime.id).unwrap();
            assert_eq!(episodes.len(), 2);
            Asked::read(&episodes[1].id).unwrap().places()
        };
        assert_eq!(places(&media), ["ani/21/2/dub"]);
        media.id_mal = Some(5);
        assert_eq!(places(&media), ["ani/21/2/dub", "mal/5/2/dub"]);
        assert!(Asked::read("21").is_err());
    }

    #[test]
    fn reads_megavids_answer() {
        let answer = br#"{"status": "ok", "source": "https://v.example/a.m3u8", "tracks": [
            {"kind": "captions", "file": "https://v.example/en.vtt", "label": "English", "default": true},
            {"kind": "thumbnails", "file": "https://v.example/small.vtt"}]}"#;
        let source: OnlineSource = read_megavid(answer).unwrap().into();
        assert_eq!(
            (&*source.url, &*source.kind),
            ("https://v.example/a.m3u8", "m3u8")
        );
        assert_eq!(source.subtitles.len(), 1);
        assert!(source.subtitles[0].is_default && source.subtitles[0].language == "English");
        assert!(read_megavid(br#"{"status": "error"}"#).is_err());
        assert!(read_megavid(b"<html>").is_err());
    }

    #[test]
    fn reads_zokos_page() {
        let played = r#"{"src": "https://z.example/a.m3u8", "subtitles": [{"src": "https://z.example/a.vtt", "label": "English", "lang": "en"}]}"#;
        let word = b"otaku-embed-v1".iter().cycle();
        let scrambled: Vec<u8> = played.bytes().zip(word).map(|(a, b)| a ^ b).collect();
        let page = format!(
            "<script>window.__P = \"{}\";</script>",
            STANDARD.encode(scrambled)
        );
        let video = read_zoko(&page).unwrap();
        assert_eq!(video.url, "https://z.example/a.m3u8");
        assert_eq!(video.subtitles[0].file, "https://z.example/a.vtt");
        assert!(read_zoko("<html>").is_err());
    }

    #[test]
    fn finds_megaplays_number() {
        let id = |page| megaplay_id(page);
        assert_eq!(id("<title>File 123 - MegaPlay</title>").unwrap(), "123");
        let player = r#"<div id="megaplay-player" class="x" data-id="45"></div>"#;
        assert_eq!(id(player).unwrap(), "45");
        assert_eq!(id("<title>404</title>"), None);
    }
}
