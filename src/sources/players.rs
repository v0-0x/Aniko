//! Players that take an episode by AniList's or MyAnimeList's number: there's
//! no title to look for, and so no other anime to find by mistake.

use std::sync::LazyLock;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use regex::Regex;
use serde::Deserialize;

use super::{read_json, stream_of};
use crate::anilist::Media;
use crate::extensions::web;
use crate::providers::{
    Headers, OnlineAnime, OnlineEpisode, OnlineProvider, OnlineServer, OnlineSubtitle,
};
use crate::util::text::regex;
use crate::util::{Error, Result};

const MEGAVID: &str = "https://megavid.buzz/";
const ZOKO: &str = "https://zokoanime.video/";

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

    fn servers(&self) -> Vec<String> {
        ["Zoko", "Megavid"].map(str::to_owned).into()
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
            "Zoko" => (ZOKO, zoko(&asked)),
            _ => (MEGAVID, megavid(&asked)),
        };
        let video = video?;
        let headers = [("Referer", site), ("User-Agent", web::BROWSER)];
        let subtitles = video.subtitles.into_iter();
        // The others are the pictures shown above the time.
        let subtitles = subtitles.filter(|t| t.kind.is_empty() || t.kind == "captions");
        stream_of(
            server,
            video.url,
            &headers,
            subtitles.map(Track::into).collect(),
        )
    }
}

fn referrer(site: &str) -> Headers {
    [("Referer".to_owned(), site.to_owned())].into()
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
}

struct Video {
    url: String,
    subtitles: Vec<Track>,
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

impl From<Track> for OnlineSubtitle {
    fn from(track: Track) -> Self {
        Self {
            id: track.file.clone(),
            url: track.file,
            language: track.label,
            is_default: track.default,
        }
    }
}

/// It goes by either number.
fn megavid(asked: &Asked<'_>) -> Result<Video> {
    let Asked { mode, number, .. } = asked;
    let look = |kind: &str, id: &str| {
        let address = format!("{MEGAVID}{kind}/{id}/{number}/{mode}/source?axsv=loli");
        read_megavid(&web::get(&address, &referrer(MEGAVID))?)
    };
    match look("ani", asked.anilist) {
        Err(_) if asked.mal != "0" => look("mal", asked.mal),
        video => video,
    }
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
    let page = web::get(&address, &referrer(ZOKO))?;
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
        let last = |media: &Media| {
            let anime = Players.search(media, "", true).unwrap().remove(0);
            let mut episodes = Players.episodes(media, &anime.id).unwrap();
            assert_eq!(episodes.len(), 2);
            episodes.remove(1).id
        };
        assert_eq!(last(&media), "21/0/dub/2");
        media.id_mal = Some(5);
        let id = last(&media);
        let asked = Asked::read(&id).unwrap();
        let numbers = (asked.anilist, asked.mal, asked.mode, asked.number);
        assert_eq!(numbers, ("21", "5", "dub", "2"));
        assert!(Asked::read("21").is_err());
    }

    #[test]
    fn reads_megavids_answer() {
        let answer = br#"{"status": "ok", "source": "https://v.example/a.m3u8", "tracks": [
            {"kind": "captions", "file": "https://v.example/en.vtt", "label": "English", "default": true},
            {"kind": "thumbnails", "file": "https://v.example/small.vtt"}]}"#;
        let video = read_megavid(answer).unwrap();
        assert_eq!(video.url, "https://v.example/a.m3u8");
        assert_eq!(video.subtitles[0].label, "English");
        assert!(video.subtitles[0].default && video.subtitles[1].kind == "thumbnails");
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
}
