//! KickAssAnime.

use serde::Deserialize;
use serde_json::{Map, Value, json};
use url::Url;

use super::{address, read_json, stream_of, with_query};
use crate::anilist::Media;
use crate::extensions::web;
use crate::providers::{
    Headers, OnlineAnime, OnlineEpisode, OnlineProvider, OnlineServer, OnlineSubtitle,
};
use crate::util::{Error, Result};

const SITE: &str = "https://kaa.al";

pub struct KickAssAnime;

fn headers() -> Headers {
    [("Referer".to_owned(), format!("{SITE}/"))].into()
}

impl OnlineProvider for KickAssAnime {
    fn id(&self) -> &str {
        "kaa"
    }

    fn name(&self) -> &str {
        "KickAssAnime"
    }

    fn supports_dub(&self) -> bool {
        true
    }

    fn servers(&self) -> Vec<String> {
        ["VidStreaming", "CatStream"].map(str::to_owned).into()
    }

    fn search(&self, _: &Media, text: &str, dub: bool) -> Result<Vec<OnlineAnime>> {
        let address = address(SITE, &["api", "fsearch"])?;
        let question = json!({ "query": text, "page": 1 });
        let mode = if dub { "dub" } else { "sub" };
        read_search(&web::post(&address, &headers(), &question)?, mode)
    }

    fn episodes(&self, _: &Media, anime: &str) -> Result<Vec<OnlineEpisode>> {
        let (show, mode) = anime.rsplit_once('/').unwrap_or((anime, "sub"));
        let languages = address(SITE, &["api", "show", show, "language"])?;
        let languages: Languages = read_json(&web::get(&languages, &headers())?)?;
        let language = languages.of(mode).ok_or_else(|| {
            let name = self.name();
            Error(format!("{name} doesn't have it {mode}bed."))
        })?;
        let list = address(SITE, &["api", "show", show, "episodes"])?;
        let page = |number: &str| -> Result<Page> {
            let query = [("ep", "1"), ("lang", language), ("page", number)];
            read_json(&web::get(&with_query(&list, &query)?, &headers())?)
        };
        let first = page("1")?;
        let mut episodes = first.result;
        for other in first.pages.iter().filter(|other| other.number != 1) {
            episodes.extend(page(&other.number.to_string())?.result);
        }
        let episodes = episodes.into_iter().map(|episode| episode.of(show));
        episodes.collect()
    }

    fn server(&self, episode: &OnlineEpisode, server: &str) -> Result<OnlineServer> {
        let servers: Servers = read_json(&web::get(&episode.url, &headers())?)?;
        let is_it = |found: &&Server| found.name.trim().eq_ignore_ascii_case(server);
        let found = servers.servers.iter().find(is_it);
        let player = &found
            .ok_or_else(|| Error(format!("It isn't on {server}.")))?
            .src;
        // The other page shows an advertisement first.
        let page = web::get(&player.replacen("/vast?", "/player?", 1), &headers())?;
        let (url, subtitles) = read_player(&String::from_utf8_lossy(&page))?;
        // Its videos are only given to that player.
        let site = Url::parse(player).map_err(|e| Error(format!("{player}: {e}")))?;
        let site = site.origin().ascii_serialization();
        let headers = [
            ("Origin", &*site),
            ("Referer", &format!("{site}/")),
            ("User-Agent", web::BROWSER),
        ];
        stream_of(server, url, &headers, subtitles)
    }
}

fn read_search(answer: &[u8], mode: &str) -> Result<Vec<OnlineAnime>> {
    #[derive(Deserialize)]
    struct Answer {
        #[serde(default)]
        result: Vec<Found>,
    }
    #[derive(Deserialize)]
    struct Found {
        slug: String,
        title: Option<String>,
        title_en: Option<String>,
    }
    let answer: Answer = read_json(answer)?;
    let found = answer.result.into_iter().map(|found| {
        let title = found.title_en.filter(|title| !title.is_empty());
        OnlineAnime {
            id: format!("{}/{mode}", found.slug),
            title: title.or(found.title).unwrap_or_default(),
            sub_or_dub: mode.to_owned(),
            ..OnlineAnime::default()
        }
    });
    Ok(found.collect())
}

#[derive(Deserialize)]
struct Languages {
    #[serde(default)]
    result: Vec<String>,
}

impl Languages {
    /// A dub is in English; what's subtitled is in the language it was made in.
    fn of(&self, mode: &str) -> Option<&str> {
        let has = |wanted: &&str| self.result.iter().any(|language| language == wanted);
        if mode == "dub" {
            return Some("en-US").filter(has);
        }
        let original = ["zh-CN", "ja-JP"].into_iter().find(has);
        original.or_else(|| self.result.first().map(String::as_str))
    }
}

#[derive(Deserialize)]
struct Page {
    #[serde(default)]
    pages: Vec<Number>,
    #[serde(default)]
    result: Vec<Episode>,
}

#[derive(Deserialize)]
struct Number {
    number: u32,
}

#[derive(Deserialize)]
struct Episode {
    slug: String,
    title: Option<String>,
    episode_number: f64,
    episode_string: String,
}

impl Episode {
    fn of(self, show: &str) -> Result<OnlineEpisode> {
        let name = format!("ep-{}-{}", self.episode_string, self.slug);
        Ok(OnlineEpisode {
            url: address(SITE, &["api", "show", show, "episode", &name])?,
            id: self.slug,
            number: self.episode_number,
            title: self.title.unwrap_or_default(),
        })
    }
}

#[derive(Deserialize)]
struct Servers {
    #[serde(default)]
    servers: Vec<Server>,
}

#[derive(Deserialize)]
struct Server {
    name: String,
    src: String,
}

/// The player's page has what it plays as an attribute.
fn read_player(page: &str) -> Result<(String, Vec<OnlineSubtitle>)> {
    let page = dom_query::Document::from(page);
    let played = page.select("astro-island[props]").first().attr("props");
    let played = played.ok_or_else(|| Error::new("The player has nothing to play."))?;
    let played: Map<String, Value> = read_json(played.as_bytes())?;
    let played = unwrapped(&Value::Array(vec![0.into(), played.into()]));
    let text = |of: &Value, name: &str| of[name].as_str().unwrap_or_default().to_owned();
    let url = whole(&text(&played, "manifest"));
    if url.is_empty() {
        return Err(Error::new("The player has nothing to play."));
    }
    let subtitles = played["subtitles"].as_array().into_iter().flatten();
    let subtitles = subtitles.map(|subtitle| {
        let language = text(subtitle, "language");
        OnlineSubtitle {
            url: whole(&text(subtitle, "src")),
            language: text(subtitle, "name"),
            is_default: language == "en",
            id: language,
        }
    });
    Ok((url, subtitles.collect()))
}

/// What's in the pairs its page writes values as: `[0, value]`, and
/// `[1, [pair, pair]]` for a list.
fn unwrapped(pair: &Value) -> Value {
    match (&pair[0], &pair[1]) {
        (Value::Number(kind), Value::Array(list)) if kind.as_u64() == Some(1) => {
            list.iter().map(unwrapped).collect()
        }
        (_, Value::Object(fields)) => {
            let fields = fields.iter();
            fields.map(|(k, v)| (k.clone(), unwrapped(v))).collect()
        }
        (_, value) => value.clone(),
    }
}

/// Some of its addresses lack their start, or have a slash too many.
fn whole(url: &str) -> String {
    match url.trim_start_matches("https:").trim_start_matches('/') {
        rest if rest.is_empty() || rest.starts_with("http:") => rest.to_owned(),
        rest => format!("https://{rest}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_it_finds() {
        let answer = br#"{"result": [{"slug": "a-1", "title": "Ei", "title_en": "A"},
            {"slug": "b-2", "title": "Bi", "title_en": null}], "maxPage": 1}"#;
        let found = read_search(answer, "dub").unwrap();
        assert_eq!((&*found[0].id, &*found[0].title), ("a-1/dub", "A"));
        assert_eq!(found[1].title, "Bi");
    }

    #[test]
    fn picks_the_language() {
        let of = |all: &[&str], mode: &str| {
            let result = all.iter().map(|one| (*one).to_owned()).collect();
            Languages { result }.of(mode).map(str::to_owned)
        };
        assert_eq!(of(&["en-US", "ja-JP"], "sub").unwrap(), "ja-JP");
        assert_eq!(of(&["ja-JP", "zh-CN"], "sub").unwrap(), "zh-CN");
        assert_eq!(of(&["ja-JP", "en-US"], "dub").unwrap(), "en-US");
        assert_eq!(of(&["ja-JP"], "dub"), None);
    }

    #[test]
    fn reads_episodes() {
        let answer = br#"{"pages": [{"number": 1, "from": "1", "to": "100"}], "result": [
            {"slug": "ab12", "title": null, "episode_number": 1.5, "episode_string": "1-5"}]}"#;
        let page: Page = read_json(answer).unwrap();
        assert_eq!(page.pages[0].number, 1);
        let episode = page.result.into_iter().next().unwrap().of("a-1").unwrap();
        assert_eq!(episode.number, 1.5);
        let url = "https://kaa.al/api/show/a-1/episode/ep-1-5-ab12";
        assert_eq!(episode.url, url);
    }

    #[test]
    fn reads_the_player() {
        let page = r#"<astro-island uid="x" props="{&quot;manifest&quot;:[0,&quot;//hls.example/a.m3u8&quot;],&quot;subtitles&quot;:[1,[[0,{&quot;language&quot;:[0,&quot;en&quot;],&quot;name&quot;:[0,&quot;English&quot;],&quot;src&quot;:[0,&quot;https:///s.example/a.vtt&quot;]}]]]}"></astro-island>"#;
        let (url, subtitles) = read_player(page).unwrap();
        assert_eq!(url, "https://hls.example/a.m3u8");
        assert_eq!(subtitles[0].url, "https://s.example/a.vtt");
        assert!(subtitles[0].is_default && subtitles[0].language == "English");
        assert!(read_player("<html>").is_err());
        let empty = r#"<astro-island props="{}"></astro-island>"#;
        assert!(read_player(empty).is_err());
    }
}
