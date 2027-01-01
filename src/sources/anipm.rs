//! AniPM.

use serde::Deserialize;
use serde_json::Value;
use url::Url;

use super::{address, read_json, stream_of, with_query};
use crate::anilist::Media;
use crate::extensions::web;
use crate::providers::{
    Headers, OnlineAnime, OnlineEpisode, OnlineProvider, OnlineServer, OnlineSubtitle,
};
use crate::util::{Error, Result};

const SITE: &str = "https://anipm.pk";

/// Its servers, and what each adds to the name of a channel.
const SERVERS: [(&str, &str); 3] = [
    ("AniPM", ""),
    ("Crunchyroll", "cr"),
    ("Subtitles in the picture", "hard"),
];

pub struct AniPm;

fn headers() -> Headers {
    let headers = [
        ("Referer", &*format!("{SITE}/")),
        ("Accept", "application/json"),
    ];
    headers.map(|(k, v)| (k.to_owned(), v.to_owned())).into()
}

impl OnlineProvider for AniPm {
    fn id(&self) -> &str {
        "anipm"
    }

    fn name(&self) -> &str {
        "AniPM"
    }

    fn supports_dub(&self) -> bool {
        true
    }

    fn servers(&self) -> Vec<String> {
        SERVERS.map(|(name, _)| name.to_owned()).into()
    }

    fn search(&self, media: &Media, text: &str, dub: bool) -> Result<Vec<OnlineAnime>> {
        let address = address(SITE, &["api", "anime", "search"])?;
        let answer = web::get(&with_query(&address, &[("q", text)])?, &headers())?;
        read_search(&answer, media, if dub { "dub" } else { "sub" })
    }

    fn episodes(&self, _: &Media, anime: &str) -> Result<Vec<OnlineEpisode>> {
        let [route, media, mode, source] = parts(anime)?;
        let kind = if source == "settlar" { "series" } else { "ani" };
        let address = address(SITE, &["api", "anime", kind, route])?;
        let answer = web::get(&with_query(&address, &[("routes", "e4")])?, &headers())?;
        let series: Series = read_json(&answer)?;
        Ok(series.episodes(route, media, mode, source))
    }

    /// Three times it says where to ask next, and then what to play.
    fn server(&self, episode: &OnlineEpisode, server: &str) -> Result<OnlineServer> {
        let [id, _, number, source, mode] = parts(&episode.id)?;
        let known = SERVERS.iter().find(|(name, _)| *name == server);
        let (_, channel) = known.ok_or_else(|| Error(format!("There's no {server}.")))?;
        let channel = format!("{mode}{channel}");

        let start = address(SITE, &["api", "anime", "playback-bootstrap", source, id])?;
        let start = with_query(&start, &[("ep", number), ("lang", mode)])?;
        let start: Start = read_json(&web::get(&start, &headers())?)?;
        let selection = start.selection.ok_or_else(|| {
            let name = self.name();
            Error(format!("{name} doesn't have it {mode}bed."))
        })?;

        let session = address(SITE, &["api", "anime", "settlar", "session"])?;
        let query = [
            ("selection", &*selection),
            ("provider", "anipm"),
            ("ep", number),
            ("channel", &channel),
            ("telemetry", "0"),
        ];
        let session: Session = read_json(&web::get(&with_query(&session, &query)?, &headers())?)?;

        let (played, site) = player(&session.embed_url)?;
        let asking = [
            ("Referer", &*session.embed_url),
            ("Accept", "application/json"),
            ("Sec-Fetch-Site", "same-origin"),
            ("Sec-Fetch-Mode", "cors"),
            ("Sec-Fetch-Dest", "empty"),
        ];
        let asking = asking.map(|(k, v)| (k.to_owned(), v.to_owned())).into();
        let played: Played = read_json(&web::get(&played, &asking)?)?;
        let subtitles = played.subtitles.into_iter().map(Subtitle::into);
        let headers = [
            ("Origin", &*site),
            ("Referer", &format!("{site}/")),
            ("User-Agent", web::BROWSER),
        ];
        stream_of(server, played.source, &headers, subtitles.collect())
    }
}

/// What's in an id of its anime or episodes.
fn parts<const N: usize>(id: &str) -> Result<[&str; N]> {
    let parts: Vec<_> = id.split('|').collect();
    let parts = parts.try_into();
    parts.map_err(|_| Error(format!("“{id}” isn't one of AniPM's.")))
}

/// Where its player asks what to play, and the site that's on.
fn player(embed: &str) -> Result<(String, String)> {
    let embed = Url::parse(embed).map_err(|e| Error(format!("AniPM's player: {e}")))?;
    let pass = embed.query_pairs().find(|(name, _)| name == "t");
    let (_, pass) = pass.ok_or_else(|| Error::new("AniPM's player has nothing to play."))?;
    let site = embed.origin().ascii_serialization();
    let played = address(&site, &["api", "embed", "session"])?;
    Ok((with_query(&played, &[("t", &pass)])?, site))
}

/// A number or a text, as text.
fn text(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()).filter(|text| !text.is_empty()),
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    }
}

fn read_search(answer: &[u8], media: &Media, mode: &str) -> Result<Vec<OnlineAnime>> {
    #[derive(Deserialize)]
    struct Answer {
        #[serde(default)]
        items: Vec<Found>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Found {
        #[serde(default)]
        route_id: Value,
        #[serde(default)]
        slug: Value,
        #[serde(default)]
        id: Value,
        title: Option<String>,
        native: Option<String>,
        #[serde(default)]
        source: String,
    }
    let answer: Answer = read_json(answer)?;
    let found = answer.items.into_iter().filter_map(|found| {
        let named = || Some(format!("{}-{}", text(&found.slug)?, text(&found.id)?));
        let route = text(&found.route_id).or_else(named)?;
        Some(OnlineAnime {
            id: format!("{route}|{}|{mode}|{}", media.id, found.source),
            title: found.title.or(found.native).unwrap_or(route),
            sub_or_dub: mode.to_owned(),
            ..OnlineAnime::default()
        })
    });
    Ok(found.collect())
}

#[derive(Deserialize)]
struct Series {
    #[serde(default)]
    id: Value,
    #[serde(default)]
    sid: Value,
    #[serde(default)]
    episodes: Vec<Episode>,
}

#[derive(Deserialize)]
struct Episode {
    #[serde(default)]
    number: Value,
    title: Option<String>,
    sub: Option<Value>,
    dub: Option<Value>,
}

impl Series {
    fn episodes(self, route: &str, media: &str, mode: &str, source: &str) -> Vec<OnlineEpisode> {
        let id = text(&self.id).or_else(|| text(&self.sid));
        let id = id.as_deref().unwrap_or(route);
        // It says so of one that's only dubbed, but not always of subtitled ones.
        let is_there = |episode: &Episode| match mode {
            "dub" => !matches!(episode.dub, None | Some(Value::Null | Value::Bool(false))),
            _ => episode.sub != Some(Value::Bool(false)),
        };
        let episodes = self.episodes.into_iter().filter(is_there);
        let episodes = episodes.filter_map(|episode| {
            let number = text(&episode.number)?;
            Some(OnlineEpisode {
                id: format!("{id}|{media}|{number}|{source}|{mode}"),
                number: number.parse().ok()?,
                title: episode.title.unwrap_or_default(),
                ..OnlineEpisode::default()
            })
        });
        episodes.collect()
    }
}

#[derive(Deserialize)]
struct Start {
    #[serde(rename = "settlarSelection")]
    selection: Option<String>,
}

#[derive(Deserialize)]
struct Session {
    #[serde(rename = "embedUrl")]
    embed_url: String,
}

#[derive(Deserialize)]
struct Played {
    source: String,
    #[serde(default)]
    subtitles: Vec<Subtitle>,
}

#[derive(Deserialize)]
struct Subtitle {
    url: String,
    label: Option<String>,
    srclang: Option<String>,
    #[serde(default)]
    default: bool,
}

impl From<Subtitle> for OnlineSubtitle {
    fn from(subtitle: Subtitle) -> Self {
        let code = subtitle.srclang.unwrap_or_default();
        Self {
            url: subtitle.url,
            language: subtitle.label.unwrap_or_else(|| code.clone()),
            id: code,
            is_default: subtitle.default,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_it_finds() {
        let answer = br#"{"items": [{"routeId": "a-1", "title": "A", "source": "settlar"},
            {"slug": "b", "id": 2, "native": "B", "source": "x"}, {"title": "C"}]}"#;
        let media = Media {
            id: 7,
            ..Media::default()
        };
        let found = read_search(answer, &media, "sub").unwrap();
        let ids: Vec<_> = found.iter().map(|found| found.id.as_str()).collect();
        assert_eq!(ids, ["a-1|7|sub|settlar", "b-2|7|sub|x"]);
        assert_eq!(found[1].title, "B");
        assert_eq!(parts(ids[0]).unwrap(), ["a-1", "7", "sub", "settlar"]);
        assert!(parts::<5>(ids[0]).is_err());
    }

    #[test]
    fn lists_what_there_is_in_a_language() {
        let answer =
            br#"{"id": 9, "episodes": [{"number": 1, "sub": true, "dub": true, "title": "One"},
            {"number": "2.5"}, {"number": 3, "sub": false, "dub": true}, {"number": null}]}"#;
        let list = |mode| {
            let series: Series = read_json(answer).unwrap();
            let episodes = series.episodes("a-1", "7", mode, "settlar");
            episodes.into_iter().map(|e| e.id).collect::<Vec<_>>()
        };
        assert_eq!(list("sub"), ["9|7|1|settlar|sub", "9|7|2.5|settlar|sub"]);
        assert_eq!(list("dub"), ["9|7|1|settlar|dub", "9|7|3|settlar|dub"]);
    }

    #[test]
    fn knows_where_its_player_asks() {
        let (played, site) = player("https://e.example/p/1?x=1&t=a%2Bb#z").unwrap();
        assert_eq!(played, "https://e.example/api/embed/session?t=a%2Bb");
        assert_eq!(site, "https://e.example");
        assert!(player("https://e.example/p/1").is_err());
    }
}
