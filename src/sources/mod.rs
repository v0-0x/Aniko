//! The sites Aniko watches and reads from by itself. ani-cli and extensions
//! come next to them.

mod anikoto;
mod anipm;
mod kickassanime;
mod mangabats;
mod mangafreak;
mod mkissa;
mod players;
mod reanime;

use std::sync::Arc;

use serde::Deserialize;
use serde::de::DeserializeOwned;
use url::Url;

use self::anikoto::Anikoto;
use self::anipm::AniPm;
use self::kickassanime::KickAssAnime;
use self::mangabats::MangaBats;
use self::mangafreak::MangaFreak;
use self::mkissa::MKissa;
use self::players::Players;
use self::reanime::Reanime;
use crate::anilist::Media;
use crate::backend::Backend;
use crate::extensions::web;
use crate::providers::{
    Headers, MangaProvider, OnlineProvider, OnlineServer, OnlineSource, OnlineSubtitle,
};
use crate::util::{Error, Result};

/// All there are for watching but ani-cli. An extension that's on takes the
/// place of the source of its id: they know their manga by the same names.
pub fn online(backend: &Backend) -> Vec<Arc<dyn OnlineProvider>> {
    let others = backend.extensions.online_providers();
    let own: [Arc<dyn OnlineProvider>; 6] = [
        Arc::new(Players),
        Arc::new(KickAssAnime),
        Arc::new(AniPm),
        Arc::new(Anikoto),
        Arc::new(MKissa),
        // It goes by way of a server that isn't the site's: last.
        Arc::new(Reanime),
    ];
    let is_replaced =
        |source: &Arc<dyn OnlineProvider>| others.iter().any(|p| p.id() == source.id());
    let mut all: Vec<_> = own
        .into_iter()
        .filter(|source| !is_replaced(source))
        .collect();
    all.extend(others);
    all
}

/// All there are for reading. What was installed by hand comes first.
pub fn manga(backend: &Backend) -> Vec<Arc<dyn MangaProvider>> {
    let mut all = backend.extensions.manga_providers();
    let own: [Arc<dyn MangaProvider>; 2] = [Arc::new(MangaBats), Arc::new(MangaFreak)];
    for source in own {
        if all.iter().all(|p| p.id() != source.id()) {
            all.push(source);
        }
    }
    all
}

/// An address on a site, whatever is in the names it's made of.
fn address(site: &str, parts: &[&str]) -> Result<String> {
    let mut url = Url::parse(site).map_err(|e| Error(format!("{site}: {e}")))?;
    if let Ok(mut path) = url.path_segments_mut() {
        path.pop_if_empty().extend(parts);
    }
    Ok(url.into())
}

fn with_query(address: &str, query: &[(&str, &str)]) -> Result<String> {
    let url = Url::parse_with_params(address, query);
    Ok(url.map_err(|e| Error(format!("{address}: {e}")))?.into())
}

fn read_json<T: DeserializeOwned>(answer: &[u8]) -> Result<T> {
    serde_json::from_slice(answer).map_err(|e| Error(format!("The answer can't be read: {e}.")))
}

/// What those that go by number call an anime.
fn title_of(media: &Media) -> &str {
    let titles = [&media.title.romaji, &media.title.english];
    let title = titles.into_iter().find(|title| !title.is_empty());
    title.unwrap_or(&media.title.native)
}

/// Subtitles as most players list them.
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

/// The others are the pictures shown above the time.
fn captions(tracks: Vec<Track>) -> Vec<OnlineSubtitle> {
    let kinds = ["", "captions", "subtitles"];
    let tracks = tracks.into_iter();
    let tracks = tracks.filter(|track| kinds.contains(&&*track.kind));
    let subtitles = tracks.map(|track| OnlineSubtitle {
        id: track.file.clone(),
        url: track.file,
        language: track.label,
        is_default: track.default,
    });
    subtitles.collect()
}

/// What a server has to play, once it's sure that it's there: one that's gone
/// would otherwise be played before those that work.
fn stream_of(
    server: &str,
    url: String,
    headers: &[(&str, &str)],
    mut subtitles: Vec<OnlineSubtitle>,
) -> Result<OnlineServer> {
    // Of several in a language, the others are often only for signs.
    subtitles.sort_by_key(|subtitle| !subtitle.is_default);
    let headers = headers.iter();
    let headers: Headers = headers
        .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
        .collect();
    let is_playlist = url.contains(".m3u8");
    if is_playlist && !web::get(&url, &headers)?.starts_with(b"#EXTM3U") {
        return Err(Error(format!(
            "{server} answered something else than a video."
        )));
    }
    Ok(OnlineServer {
        server: server.to_owned(),
        headers,
        video_sources: vec![OnlineSource {
            url,
            kind: if is_playlist { "m3u8" } else { "mp4" }.to_owned(),
            quality: "auto".to_owned(),
            subtitles,
            ..OnlineSource::default()
        }],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn makes_addresses() {
        let made = address("https://a.example", &["Find", "Who? Me/You"]).unwrap();
        assert_eq!(made, "https://a.example/Find/Who%3F%20Me%2FYou");
        let asked = with_query("https://a.example/x", &[("q", "a & b")]).unwrap();
        assert_eq!(asked, "https://a.example/x?q=a+%26+b");
    }
}
