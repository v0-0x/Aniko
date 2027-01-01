//! Re:ANIME, by way of the server its extension uses: that one asks the site,
//! and passes the videos on.

use serde::Deserialize;

use super::{address, read_json, stream_of, title_of, with_query};
use crate::anilist::Media;
use crate::extensions::web;
use crate::providers::{
    Headers, OnlineAnime, OnlineEpisode, OnlineProvider, OnlineServer, OnlineSubtitle,
};
use crate::util::{Error, Result};

const SITE: &str = "https://reanime.sharky.systems";

pub struct Reanime;

fn headers() -> Headers {
    [("Accept".to_owned(), "application/json".to_owned())].into()
}

impl OnlineProvider for Reanime {
    fn id(&self) -> &str {
        "reanime"
    }

    fn name(&self) -> &str {
        "Reanime"
    }

    fn supports_dub(&self) -> bool {
        true
    }

    fn servers(&self) -> Vec<String> {
        ["HD-1", "HD-2"].map(str::to_owned).into()
    }

    /// It goes by AniList's numbers. The ids are written as by its extension.
    fn search(&self, media: &Media, _: &str, dub: bool) -> Result<Vec<OnlineAnime>> {
        let mode = if dub { "dub" } else { "sub" };
        let mal = media.id_mal.map_or_else(String::new, |id| id.to_string());
        let count = media.episodes.unwrap_or(0);
        Ok(vec![OnlineAnime {
            id: format!("ani:{}|mal:{mal}|eps:{count}|aud:{mode}", media.id),
            title: title_of(media).to_owned(),
            sub_or_dub: mode.to_owned(),
            ..OnlineAnime::default()
        }])
    }

    fn episodes(&self, _: &Media, anime: &str) -> Result<Vec<OnlineEpisode>> {
        let (media, mal, mode) = (part(anime, "ani"), part(anime, "mal"), part(anime, "aud"));
        let list = address(SITE, &["api", "episodes"])?;
        let query = [("anilistId", media), ("malId", mal), ("lang", mode)];
        let answer = web::get(&with_query(&list, &query)?, &headers())?;
        read_episodes(&answer, &format!("ani:{media}|mal:{mal}"), mode)
    }

    fn server(&self, episode: &OnlineEpisode, server: &str) -> Result<OnlineServer> {
        let [media, number, mode] = ["ani", "ep", "aud"].map(|name| part(&episode.id, name));
        let asked = address(SITE, &["api", "resolve", "ani", media, number, mode])?;
        let answer = web::get(&with_query(&asked, &[("server", server)])?, &headers())?;
        let (url, subtitles) = read_stream(&answer)?;
        stream_of(server, url, &[("User-Agent", web::BROWSER)], subtitles)
    }
}

/// A part of an id, such as `7` of `ani:7|ep:1`.
fn part<'a>(id: &'a str, name: &str) -> &'a str {
    let mut parts = id.split('|').filter_map(|part| part.split_once(':'));
    parts
        .find(|(key, _)| *key == name)
        .map_or("", |(_, value)| value)
}

fn read_episodes(answer: &[u8], anime: &str, mode: &str) -> Result<Vec<OnlineEpisode>> {
    #[derive(Deserialize)]
    struct Answer {
        #[serde(default)]
        episodes: Vec<Episode>,
    }
    #[derive(Deserialize)]
    struct Episode {
        number: f64,
        title: Option<String>,
    }
    let answer: Answer = read_json(answer)?;
    let episodes = answer.episodes.into_iter().map(|episode| OnlineEpisode {
        id: format!("{anime}|ep:{}|aud:{mode}", episode.number),
        number: episode.number,
        title: episode.title.unwrap_or_default(),
        ..OnlineEpisode::default()
    });
    Ok(episodes.collect())
}

fn read_stream(answer: &[u8]) -> Result<(String, Vec<OnlineSubtitle>)> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Answer {
        stream_url: Option<String>,
        #[serde(default)]
        subtitles: Vec<OnlineSubtitle>,
        error: Option<String>,
    }
    let answer: Answer = read_json(answer)?;
    let why = answer
        .error
        .unwrap_or_else(|| "Reanime doesn't have it.".to_owned());
    let url = answer.stream_url.filter(|url| !url.is_empty());
    Ok((url.ok_or(Error(why))?, answer.subtitles))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn goes_by_numbers() {
        let media = Media {
            id: 7,
            id_mal: Some(5),
            episodes: Some(3),
            ..Media::default()
        };
        let found = Reanime.search(&media, "", true).unwrap();
        assert_eq!(found[0].id, "ani:7|mal:5|eps:3|aud:dub");
        let answer = br#"{"ok": true, "episodes": [{"number": 2, "title": "Two", "url": "x"}]}"#;
        let episodes = read_episodes(answer, "ani:7|mal:5", "dub").unwrap();
        let id = &episodes[0].id;
        assert_eq!(id, "ani:7|mal:5|ep:2|aud:dub");
        assert_eq!(
            (part(id, "ep"), part(id, "aud"), part(id, "x")),
            ("2", "dub", "")
        );
    }

    #[test]
    fn reads_what_it_plays() {
        let answer = br#"{"ok": true, "streamUrl": "https://v.example/a.m3u8", "subtitles": [
            {"id": "en", "url": "https://v.example/a.vtt", "language": "English", "isDefault": true}]}"#;
        let (url, subtitles) = read_stream(answer).unwrap();
        assert_eq!(url, "https://v.example/a.m3u8");
        assert!(subtitles[0].is_default);
        let none = read_stream(br#"{"ok": false, "error": "no dub"}"#);
        assert_eq!(none.unwrap_err().0, "no dub");
    }
}
