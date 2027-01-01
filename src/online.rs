//! Watching online: finding an anime with ani-cli or another source, its
//! episodes there, and their streams.

use std::cmp::Reverse;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use url::Url;

use crate::anicli::{self, Mapping, is_same_query};
use crate::anilist::{Media, MediaId};
use crate::backend::Backend;
use crate::db::Db;
use crate::providers::{Headers, OnlineEpisode, OnlineProvider, OnlineServer, OnlineSource};
use crate::settings::StreamMode;
use crate::sources;
use crate::util::text::similarity;
use crate::util::{Error, Result};

pub const ANI_CLI: &str = "ani-cli";

const KEEP_EPISODES: Duration = Duration::from_secs(3600);

/// Where to watch something, and in which language.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Via {
    /// [`ANI_CLI`], or another source's id.
    pub provider: String,
    pub mode: StreamMode,
}

/// One of the anime a provider has, for the user to choose from.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Choice {
    /// The provider's own name for it; empty for ani-cli's.
    id: String,
    pub title: String,
    /// 0 when it isn't said.
    pub episodes: i32,
    /// How ani-cli finds it again: what was searched for, and which result.
    query: String,
    index: usize,
}

/// What a provider has of an anime.
#[derive(Debug, Clone)]
pub struct Online {
    /// What it's called there; `None` when nothing's enough like it.
    pub title: Option<String>,
    /// Whether that may be another anime.
    pub is_unsure: bool,
    pub choices: Vec<Choice>,
    pub episodes: Vec<OnlineEpisode>,
}

/// An episode ready to play or download.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Stream {
    /// Its server and quality; empty when there's only one.
    pub name: String,
    pub url: String,
    pub referrer: String,
    pub headers: Headers,
    /// The address of the subtitles; empty when they're in the picture.
    pub subtitles: String,
}

/// What a part on another host than the stream's is asked with: what those
/// check, but nothing that's only for the first.
const FOR_ALL: [&str; 3] = ["referer", "origin", "user-agent"];

impl Stream {
    /// The headers something of it is asked for with.
    pub fn headers_for(&self, target: &Url) -> Vec<(&str, &str)> {
        let is_same = Url::parse(&self.url).is_ok_and(|url| url.origin() == target.origin());
        let own = self.headers.iter();
        let own = own.map(|(name, value)| (name.as_str(), value.as_str()));
        let has_referrer = self
            .headers
            .keys()
            .any(|k| k.eq_ignore_ascii_case("referer"));
        let referrer = (!self.referrer.is_empty() && !has_referrer)
            .then_some(("Referer", self.referrer.as_str()));
        own.chain(referrer)
            .filter(|(name, _)| {
                let name = name.to_lowercase();
                name != "host" && (is_same || FOR_ALL.contains(&name.as_str()))
            })
            .collect()
    }
}

/// Which of an extension's anime one of AniList's is.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Match {
    id: String,
    title: String,
    score: f64,
}

/// A match scoring less may well be another anime.
const GOOD_ENOUGH: f64 = 0.6;

/// Every provider's id and name.
pub fn providers(backend: &Backend) -> Vec<(String, String)> {
    let others = sources::online(backend);
    std::iter::once((ANI_CLI.to_owned(), ANI_CLI.to_owned()))
        .chain(
            others
                .iter()
                .map(|p| (p.id().to_owned(), p.name().to_owned())),
        )
        .collect()
}

/// Where an anime was last watched, or as in the settings.
pub fn via_for(backend: &Backend, id: MediaId) -> Via {
    let settings = backend.settings();
    let chosen: Option<String> = backend.db.get_kv(&provider_key(id));
    let provider = [
        chosen,
        Some(settings.online_stream.default_provider.clone()),
    ]
    .into_iter()
    .flatten()
    .find(|p| source(backend, p).is_ok())
    .unwrap_or_else(|| ANI_CLI.to_owned());
    let mode = backend.tracks.stream_mode(id);
    Via {
        provider,
        mode: mode.unwrap_or(settings.ani_cli.default_mode),
    }
}

/// Remembers where to watch an anime from now on.
pub fn save_via(backend: &Backend, id: MediaId, via: &Via) -> Result<()> {
    backend.db.set_kv(&provider_key(id), &via.provider)?;
    backend.tracks.save_stream_mode(id, via.mode)
}

fn provider_key(id: MediaId) -> String {
    format!("online-provider:{id}")
}

fn source(backend: &Backend, id: &str) -> Result<Arc<dyn OnlineProvider>> {
    let mut providers = sources::online(backend).into_iter();
    providers
        .find(|p| p.id() == id)
        .ok_or_else(|| Error(format!("The extension “{id}” isn't installed or is off.")))
}

pub fn supports_dub(backend: &Backend, provider: &str) -> bool {
    provider == ANI_CLI || source(backend, provider).is_ok_and(|p| p.supports_dub())
}

/// Finds an anime and its episodes.
pub fn find(backend: &Backend, media: &Media, via: Via, refresh: bool) -> Result<Online> {
    if via.provider == ANI_CLI {
        return find_with_ani_cli(backend, media, via);
    }
    let provider = source(backend, &via.provider)?;
    let mut choices = Vec::new();
    let mut found = load_match(&backend.db, media.id, &via);
    // One chosen by hand stays.
    if found.is_none() || refresh && found.as_ref().is_some_and(|m| m.score < 1.0) {
        choices = search_titles(&*provider, media, via.mode)?;
        found = best_match(media, &choices);
        if let Some(found) = &found {
            save_match(&backend.db, media.id, &via, found)?;
        }
    }
    let episodes = match &found {
        Some(found) => episodes_of(&backend.db, &*provider, media, &found.id, refresh)?,
        None => Vec::new(),
    };
    Ok(Online {
        is_unsure: found.as_ref().is_some_and(|m| m.score < GOOD_ENOUGH),
        title: found.map(|m| m.title),
        choices,
        episodes,
    })
}

fn find_with_ani_cli(backend: &Backend, media: &Media, via: Via) -> Result<Online> {
    let settings = &backend.settings().ani_cli;
    let matched = backend
        .anicli
        .find(&backend.db, settings, media, via.mode)?;
    let episodes = match &matched.mapping {
        Some(m) => backend
            .anicli
            .episodes(settings, &m.query, m.index, via.mode)?
            .into_iter()
            .filter_map(|id| {
                Some(OnlineEpisode {
                    number: id.parse().ok()?,
                    id,
                    ..OnlineEpisode::default()
                })
            })
            .collect(),
        None => Vec::new(),
    };
    Ok(Online {
        title: matched.mapping.map(|m| m.title),
        is_unsure: false,
        choices: ani_cli_choices(&matched.query, matched.results),
        episodes,
    })
}

/// Whether ani-cli has an episode in a language: it lists those it hasn't,
/// too.
pub fn is_on_ani_cli(
    backend: &Backend,
    media: &Media,
    episode: &OnlineEpisode,
    mode: StreamMode,
) -> Result<bool> {
    let settings = &backend.settings().ani_cli;
    let matched = backend.anicli.find(&backend.db, settings, media, mode)?;
    let Some(m) = matched.mapping else {
        return Ok(false);
    };
    let stream = backend
        .anicli
        .resolve(settings, &m.query, m.index, &episode.id, mode);
    match stream {
        Ok(_) => Ok(true),
        Err(e) if e.0.to_lowercase().contains("no sources found") => Ok(false),
        Err(e) => Err(e),
    }
}

fn ani_cli_choices(query: &str, results: Vec<anicli::Found>) -> Vec<Choice> {
    let choice = |found: anicli::Found| Choice {
        id: String::new(),
        title: found.title,
        episodes: found.episodes,
        query: query.to_owned(),
        index: found.index,
    };
    results.into_iter().map(choice).collect()
}

/// What a provider finds for a text.
pub fn search(backend: &Backend, media: &Media, via: &Via, text: &str) -> Result<Vec<Choice>> {
    if via.provider == ANI_CLI {
        let settings = &backend.settings().ani_cli;
        let results = backend.anicli.search(settings, text, via.mode)?;
        return Ok(ani_cli_choices(text, results));
    }
    search_with(&*source(backend, &via.provider)?, media, via.mode, text)
}

fn search_with(
    provider: &dyn OnlineProvider,
    media: &Media,
    mode: StreamMode,
    text: &str,
) -> Result<Vec<Choice>> {
    let results = provider.search(media, text, mode == StreamMode::Dub)?;
    let choice = |found: crate::providers::OnlineAnime| Choice {
        id: found.id,
        title: found.title,
        ..Choice::default()
    };
    Ok(results.into_iter().map(choice).collect())
}

/// What a provider finds for any of an anime's titles.
fn search_titles(
    provider: &dyn OnlineProvider,
    media: &Media,
    mode: StreamMode,
) -> Result<Vec<Choice>> {
    let mut titles = vec![media.title.romaji.trim(), media.title.english.trim()];
    titles.retain(|t| !t.is_empty());
    titles.dedup_by(|a, b| is_same_query(a, b));
    let mut found: Vec<Choice> = Vec::new();
    let mut failed = None;
    for title in titles {
        match search_with(provider, media, mode, title) {
            Ok(choices) => {
                for choice in choices {
                    if !found.iter().any(|c| c.id == choice.id) {
                        found.push(choice);
                    }
                }
            }
            Err(e) => failed = Some(e),
        }
    }
    match failed {
        Some(e) if found.is_empty() => Err(e),
        _ => Ok(found),
    }
}

fn best_match(media: &Media, choices: &[Choice]) -> Option<Match> {
    let score = |choice: &Choice| {
        let titles = media.all_titles().into_iter();
        titles
            .map(|title| similarity(title, &choice.title))
            // Only one chosen by hand is certain.
            .fold(0.0, f64::max)
            .min(0.99)
    };
    choices
        .iter()
        .map(|choice| Match {
            id: choice.id.clone(),
            title: choice.title.clone(),
            score: score(choice),
        })
        // The first of equals: providers put the likeliest first.
        .reduce(|best, m| if m.score > best.score { m } else { best })
}

fn episodes_of(
    db: &Db,
    provider: &dyn OnlineProvider,
    media: &Media,
    anime: &str,
    refresh: bool,
) -> Result<Vec<OnlineEpisode>> {
    let key = format!("online-episodes:{}:{anime}", provider.id());
    if !refresh && let Some(known) = db.cached(&key) {
        return Ok(known);
    }
    let mut episodes = provider.episodes(media, anime)?;
    episodes.sort_by(|a, b| a.number.total_cmp(&b.number));
    // Nothing may only be a site that's down for a moment.
    if !episodes.is_empty() {
        db.cache(&key, &episodes, KEEP_EPISODES);
    }
    Ok(episodes)
}

/// Makes one of a provider's anime the one to watch.
pub fn choose(backend: &Backend, id: MediaId, via: &Via, choice: &Choice) -> Result<()> {
    if via.provider == ANI_CLI {
        let mapping = Mapping {
            query: choice.query.clone(),
            index: choice.index,
            title: choice.title.clone(),
            score: 1.0,
            manual: true,
        };
        return anicli::save_mapping(&backend.db, id, via.mode, &mapping);
    }
    let chosen = Match {
        id: choice.id.clone(),
        title: choice.title.clone(),
        score: 1.0,
    };
    save_match(&backend.db, id, via, &chosen)
}

fn load_match(db: &Db, id: MediaId, via: &Via) -> Option<Match> {
    let raw: String = db
        .conn()
        .query_row(
            "SELECT value FROM stream_mappings WHERE provider = ?1 AND media_id = ?2 AND mode = ?3",
            rusqlite::params![via.provider, id, via.mode.as_str()],
            |r| r.get(0),
        )
        .ok()?;
    serde_json::from_str(&raw).ok()
}

fn save_match(db: &Db, id: MediaId, via: &Via, found: &Match) -> Result<()> {
    db.conn().execute(
        "INSERT OR REPLACE INTO stream_mappings(provider, media_id, mode, value)
         VALUES(?1, ?2, ?3, ?4)",
        rusqlite::params![
            via.provider,
            id,
            via.mode.as_str(),
            crate::db::to_json(found)
        ],
    )?;
    Ok(())
}

/// The streams of an episode, the one to play first, in the other language
/// when there's none in the one asked for. `quality` is as in ani-cli's
/// settings.
pub fn streams(
    backend: &Backend,
    media: &Media,
    episode: i32,
    via: &Via,
    quality: &str,
) -> Result<(Vec<Stream>, StreamMode)> {
    let wanted = streams_in(backend, media, episode, via, quality);
    if wanted.is_ok() {
        return wanted.map(|streams| (streams, via.mode));
    }
    let other = Via {
        mode: via.mode.other(),
        ..via.clone()
    };
    match streams_in(backend, media, episode, &other, quality) {
        Ok(streams) => Ok((streams, other.mode)),
        Err(_) => wanted.map(|streams| (streams, via.mode)),
    }
}

fn streams_in(
    backend: &Backend,
    media: &Media,
    episode: i32,
    via: &Via,
    quality: &str,
) -> Result<Vec<Stream>> {
    if via.provider == ANI_CLI {
        let stream = ani_cli_stream(backend, media, episode, via.mode, quality)?;
        return Ok(vec![stream]);
    }
    let provider = source(backend, &via.provider)?;
    if via.mode == StreamMode::Dub && !provider.supports_dub() {
        return Err(Error(format!("{} has no dubs.", provider.name())));
    }
    let online = find(backend, media, via.clone(), false)?;
    let found = online
        .episodes
        .iter()
        .find(|e| e.number == f64::from(episode))
        .ok_or_else(|| {
            Error(format!(
                "{} doesn't have episode {episode}.",
                provider.name()
            ))
        })?;
    let names = provider.servers();
    // All at once: some take long, or don't answer.
    let servers: Vec<_> = thread::scope(|scope| {
        let provider = &provider;
        let ask = |name| scope.spawn(move || provider.server(found, name));
        let asked: Vec<_> = names.iter().map(String::as_str).map(ask).collect();
        asked.into_iter().map(|server| server.join()).collect()
    });
    let mut failed = None;
    let mut answered = Vec::new();
    for server in servers {
        match server {
            Ok(Ok(server)) => answered.push(server),
            Ok(Err(e)) => failed = Some(e),
            Err(_) => failed = Some(Error::new("A server's answer couldn't be read.")),
        }
    }
    let streams = streams_of(&answered, quality);
    if !streams.is_empty() {
        return Ok(streams);
    }
    let reason = failed.map_or_else(String::new, |e| format!(" {e}"));
    let name = provider.name();
    Err(Error(format!(
        "{name} has no stream of episode {episode}.{reason}"
    )))
}

/// All that servers have: first what's the closest to the quality asked for
/// on the first server with anything, then the rest, the best first.
fn streams_of(servers: &[OnlineServer], quality: &str) -> Vec<Stream> {
    let all = servers
        .iter()
        .flat_map(|server| server.video_sources.iter().map(move |s| (server, s)));
    let mut all: Vec<_> = all.filter(|(_, s)| is_web_address(&s.url)).collect();
    let first = servers
        .iter()
        .find_map(|server| pick_source(&server.video_sources, quality));
    all.sort_by_key(|(_, source)| {
        let is_first = first.is_some_and(|first| std::ptr::eq(first, *source));
        (!is_first, Reverse(height(source)))
    });
    all.into_iter()
        .map(|(server, source)| as_stream(server, source))
        .collect()
}

fn ani_cli_stream(
    backend: &Backend,
    media: &Media,
    episode: i32,
    mode: StreamMode,
    quality: &str,
) -> Result<Stream> {
    let mut settings = backend.settings().ani_cli.clone();
    settings.quality = quality.to_owned();
    let matched = backend.anicli.find(&backend.db, &settings, media, mode)?;
    let mapping = matched.mapping.ok_or_else(|| {
        Error::new("ani-cli has nothing that's clearly this anime. Pick it under Watch online.")
    })?;
    let episode = episode.to_string();
    let stream =
        backend
            .anicli
            .resolve(&settings, &mapping.query, mapping.index, &episode, mode)?;
    Ok(Stream {
        name: String::new(),
        url: stream.url,
        referrer: stream.referrer,
        headers: Headers::new(),
        subtitles: stream.subtitles,
    })
}

/// What an extension gives to play goes to other programs: only addresses on
/// the web do, nothing else those programs would take.
fn is_web_address(url: &str) -> bool {
    url.starts_with("https://") || url.starts_with("http://")
}

/// How many lines its picture has, if it says so.
fn height(source: &OnlineSource) -> Option<u32> {
    let digits: String = source
        .quality
        .chars()
        .skip_while(|c| !c.is_ascii_digit())
        .take_while(char::is_ascii_digit)
        .collect();
    digits.parse().ok()
}

/// The source of the quality asked for, or the best one not above it.
fn pick_source<'a>(sources: &'a [OnlineSource], quality: &str) -> Option<&'a OnlineSource> {
    let playable = || sources.iter().filter(|s| is_web_address(&s.url));
    let known = || playable().filter_map(|s| Some((height(s)?, s)));
    // One without a height ("auto") adapts by itself: as good as the best.
    let adaptive = playable().find(|s| height(s).is_none());
    match quality.parse::<u32>() {
        Ok(wanted) => known()
            .filter(|(h, _)| *h <= wanted)
            .max_by_key(|(h, _)| *h)
            .map(|(_, s)| s)
            .or(adaptive)
            .or_else(|| known().min_by_key(|(h, _)| *h).map(|(_, s)| s)),
        Err(_) if quality == "worst" => {
            known().min_by_key(|(h, _)| *h).map(|(_, s)| s).or(adaptive)
        }
        Err(_) => adaptive.or_else(|| known().max_by_key(|(h, _)| *h).map(|(_, s)| s)),
    }
}

fn as_stream(server: &OnlineServer, source: &OnlineSource) -> Stream {
    let mut headers = server.headers.clone();
    let referrer_key = headers
        .keys()
        .find(|k| k.eq_ignore_ascii_case("referer"))
        .cloned();
    let referrer = referrer_key
        .and_then(|k| headers.remove(&k))
        .unwrap_or_default();
    let subtitles = || source.subtitles.iter().filter(|s| is_web_address(&s.url));
    let chosen = subtitles()
        .find(|s| s.language.to_lowercase().starts_with("en"))
        .or_else(|| subtitles().find(|s| s.is_default))
        .or_else(|| subtitles().next());
    let name = [&server.server, &source.quality, &source.label];
    let name = name.map(|part| part.trim()).into_iter();
    let name: Vec<_> = name.filter(|part| !part.is_empty()).collect();
    Stream {
        name: name.join(" · "),
        url: source.url.clone(),
        referrer,
        headers,
        subtitles: chosen.map(|s| s.url.clone()).unwrap_or_default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source(url: &str, quality: &str) -> OnlineSource {
        OnlineSource {
            url: url.into(),
            quality: quality.into(),
            ..OnlineSource::default()
        }
    }

    #[test]
    fn ani_cli_comes_first() {
        let backend = Backend::open_in(tempfile::tempdir().unwrap().path()).unwrap();
        let all = providers(&backend);
        assert_eq!(all[0].0, ANI_CLI);
        assert!(all.len() > 1);
        assert_eq!(via_for(&backend, 1).provider, ANI_CLI);
        // Also when the one picked for an anime is gone.
        backend.db.set_kv(&provider_key(1), &"gone").unwrap();
        assert_eq!(via_for(&backend, 1).provider, ANI_CLI);
    }

    #[test]
    fn picks_the_quality_asked_for() {
        let sources = [
            source("file:///etc/passwd", "4320p"),
            source("https://a/480", "480p"),
            source("https://a/1080", "1080p"),
            source("https://a/720", "720p"),
        ];
        let pick = |quality| pick_source(&sources, quality).unwrap().url.as_str();
        assert_eq!(pick("best"), "https://a/1080");
        assert_eq!(pick("720"), "https://a/720");
        assert_eq!(pick("900"), "https://a/720");
        assert_eq!(pick("360"), "https://a/480");
        assert_eq!(pick("worst"), "https://a/480");
        assert_eq!(pick_source(&sources[..1], "best"), None);
    }

    #[test]
    fn splits_off_the_referrer() {
        let headers = [("Referer", "https://a/"), ("Origin", "https://b")];
        let server = OnlineServer {
            headers: headers.map(|(k, v)| (k.to_owned(), v.to_owned())).into(),
            ..OnlineServer::default()
        };
        let stream = as_stream(&server, &source("https://a/x", ""));
        assert_eq!(stream.referrer, "https://a/");
        assert_eq!(stream.headers.len(), 1);
    }

    #[test]
    fn gives_every_source_the_one_to_play_first() {
        let server = |name: &str, video_sources| OnlineServer {
            server: name.into(),
            video_sources,
            ..OnlineServer::default()
        };
        let servers = [
            server("Down", vec![source("ftp://a", "2160p")]),
            server(
                "One",
                vec![
                    source("https://a/480", "480p"),
                    source("https://a/720", "720p"),
                ],
            ),
            server("Two", vec![source("https://b/1080", "1080p")]),
        ];
        let names = |quality| -> Vec<String> {
            let streams = streams_of(&servers, quality);
            streams.into_iter().map(|s| s.name).collect()
        };
        assert_eq!(names("best"), ["One · 720p", "Two · 1080p", "One · 480p"]);
        assert_eq!(names("480"), ["One · 480p", "Two · 1080p", "One · 720p"]);
        assert!(streams_of(&servers[..1], "best").is_empty());
    }
}
