//! Anikoto. What it has is on Megaplay's player, which takes an anime by its
//! number: the site is only searched for what the player doesn't know that way.

use std::collections::HashSet;
use std::sync::LazyLock;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use dom_query::Document;
use regex::Regex;
use serde::Deserialize;
use url::Url;

use super::{Track, address, captions, read_json, stream_of, title_of, with_query};
use crate::anilist::Media;
use crate::extensions::{cipher, web};
use crate::providers::{
    Headers, OnlineAnime, OnlineEpisode, OnlineProvider, OnlineServer, OnlineSubtitle,
};
use crate::util::text::regex;
use crate::util::{Error, Result};

const SITE: &str = "https://anikototv.to";
const PLAYER: &str = "https://megaplay.buzz";

/// Its servers, and where the player is for an anime it knows by number. What
/// comes after the address is which computers the video is from.
const SERVERS: [(&str, &str, &str); 4] = [
    ("Vidstream-2", PLAYER, ""),
    ("HD-2", PLAYER, "?s=bcdn"),
    ("VidPlay", "https://vidtube.site", ""),
    ("HD-1", PLAYER, "?s=tcdn"),
];

pub struct Anikoto;

fn headers() -> Headers {
    let headers = [
        ("Referer", &*format!("{SITE}/")),
        ("X-Requested-With", "XMLHttpRequest"),
    ];
    headers.map(|(k, v)| (k.to_owned(), v.to_owned())).into()
}

fn referrer(address: &str) -> Headers {
    [("Referer".to_owned(), address.to_owned())].into()
}

fn page(address: &str, from: &str) -> Result<String> {
    let page = web::get(address, &referrer(from))?;
    Ok(String::from_utf8_lossy(&page).into_owned())
}

impl OnlineProvider for Anikoto {
    fn id(&self) -> &str {
        "anikoto"
    }

    fn name(&self) -> &str {
        "Anikoto"
    }

    fn supports_dub(&self) -> bool {
        true
    }

    fn servers(&self) -> Vec<String> {
        SERVERS.map(|(name, ..)| name.to_owned()).into()
    }

    fn search(&self, media: &Media, text: &str, dub: bool) -> Result<Vec<OnlineAnime>> {
        let mode = if dub { "dub" } else { "sub" };
        let numbers = [("ani", Some(media.id)), ("mal", media.id_mal)];
        for (kind, number) in numbers {
            let Some(number) = number.filter(|number| *number > 0) else {
                continue;
            };
            if is_on_player(kind, &number.to_string(), 1, mode).unwrap_or(false) {
                return Ok(vec![OnlineAnime {
                    id: format!("{kind}|{mode}|{number}"),
                    title: title_of(media).to_owned(),
                    sub_or_dub: mode.to_owned(),
                    ..OnlineAnime::default()
                }]);
            }
        }
        let filter = with_query(&address(SITE, &["filter"])?, &[("keyword", text)])?;
        Ok(read_search(&page(&filter, &format!("{SITE}/"))?, mode))
    }

    fn episodes(&self, media: &Media, anime: &str) -> Result<Vec<OnlineEpisode>> {
        let [kind, mode, id] = parts(anime)?;
        if kind != "site" {
            let is_there = |number| is_on_player(kind, id, number, mode);
            let last = last_there(media.aired_episodes(), is_there)?;
            let episode = |number| OnlineEpisode {
                id: format!("{kind}|{mode}|{id}/{number}"),
                number: f64::from(number),
                ..OnlineEpisode::default()
            };
            return Ok((1..=last).map(episode).collect());
        }
        let watch = page(&address(SITE, &["watch", id])?, &format!("{SITE}/"))?;
        let number = id_in(&watch).ok_or_else(|| Error::new("Anikoto doesn't have it."))?;
        let list = address(SITE, &["ajax", "episode", "list", &number])?;
        let list: Listed = read_json(&web::get(&list, &headers())?)?;
        Ok(read_episodes(&list.result, mode))
    }

    fn server(&self, episode: &OnlineEpisode, server: &str) -> Result<OnlineServer> {
        let [kind, mode, id] = parts(&episode.id)?;
        let player = if kind == "site" {
            let list = address(SITE, &["ajax", "server", "list"])?;
            let list = web::get(&with_query(&list, &[("servers", id)])?, &headers())?;
            let list: Listed = read_json(&list)?;
            let link = read_server(&list.result, mode, server);
            let link = link.ok_or_else(|| Error(format!("It isn't on {server}.")))?;
            let asked = address(SITE, &["ajax", "server"])?;
            let asked = web::get(&with_query(&asked, &[("get", &link)])?, &headers())?;
            read_json::<Linked>(&asked)?.result.url
        } else {
            let known = SERVERS.iter().find(|(name, ..)| *name == server);
            let (_, player, which) = known.ok_or_else(|| Error(format!("There's no {server}.")))?;
            format!("{player}/stream/{kind}/{id}/{mode}{which}")
        };
        play(server, &player)
    }
}

/// Where an anime or episode is, its language, and its id there.
fn parts(id: &str) -> Result<[&str; 3]> {
    let parts: Vec<_> = id.splitn(3, '|').collect();
    let parts = parts.try_into();
    parts.map_err(|_| Error(format!("“{id}” isn't one of Anikoto's.")))
}

fn is_on_player(kind: &str, id: &str, number: i32, mode: &str) -> Result<bool> {
    let player = format!("{PLAYER}/stream/{kind}/{id}/{number}/{mode}");
    Ok(id_in(&page(&player, &format!("{SITE}/"))?).is_some())
}

/// The last episode that's there: dubs are behind.
fn last_there(aired: i32, is_there: impl Fn(i32) -> Result<bool>) -> Result<i32> {
    if aired <= 1 || is_there(aired)? {
        return Ok(aired);
    }
    let (mut there, mut missing) = (1, aired);
    while missing - there > 1 {
        let middle = there.midpoint(missing);
        if is_there(middle)? {
            there = middle;
        } else {
            missing = middle;
        }
    }
    Ok(there)
}

/// The number a page gives what it's about.
fn id_in(page: &str) -> Option<String> {
    let page = Document::from(page);
    let places = [
        "#watch-main",
        "#megaplay-player",
        "[id*=player][data-id]",
        "[data-id]",
    ];
    let ids = places.iter().filter_map(|place| {
        let id = page.select(place).first().attr("data-id")?;
        Some(id.to_string()).filter(|id| !id.is_empty())
    });
    ids.into_iter().next()
}

#[derive(Deserialize)]
struct Listed {
    result: String,
}

#[derive(Deserialize)]
struct Linked {
    result: Link,
}

#[derive(Deserialize)]
struct Link {
    url: String,
}

fn read_search(page: &str, mode: &str) -> Vec<OnlineAnime> {
    let page = Document::from(page);
    let mut known = HashSet::new();
    let found = page.select("div.item");
    let found = found.iter().filter_map(|item| {
        let link = item.select("a.name.d-title").first();
        let address = link.attr("href")?;
        let (_, slug) = address.split_once("/watch/")?;
        let slug = slug.split(['/', '?', '#']).next()?.to_owned();
        if mode == "dub" && !item.select(".ep-status.dub").exists() {
            return None;
        }
        Some(OnlineAnime {
            id: format!("site|{mode}|{slug}"),
            title: link.text().trim().to_owned(),
            sub_or_dub: mode.to_owned(),
            ..OnlineAnime::default()
        })
    });
    found
        .filter(|found| known.insert(found.id.clone()))
        .collect()
}

fn read_episodes(list: &str, mode: &str) -> Vec<OnlineEpisode> {
    let list = Document::from(list);
    let links = list.select("a[data-ids]");
    let episodes = links.iter().filter_map(|link| {
        // It says which languages there are.
        if link.attr_or(&format!("data-{mode}"), "1").as_ref() == "0" {
            return None;
        }
        Some(OnlineEpisode {
            id: format!("site|{mode}|{}", link.attr("data-ids")?),
            number: link.attr("data-num")?.parse().ok()?,
            title: link.select("span.d-title").first().text().trim().to_owned(),
            ..OnlineEpisode::default()
        })
    });
    episodes.collect()
}

/// What a server of an episode goes by. Subtitles may also be in the picture.
fn read_server(list: &str, mode: &str, server: &str) -> Option<String> {
    let list = Document::from(list);
    let kinds: &[&str] = if mode == "dub" {
        &["dub"]
    } else {
        &["sub", "hsub"]
    };
    kinds.iter().find_map(|kind| {
        let all = list.select(&format!(".type[data-type={kind}] [data-link-id]"));
        let found = all.iter().find(|one| one.text().trim() == server)?;
        Some(found.attr("data-link-id")?.to_string())
    })
}

/// What a page of the player has.
fn play(server: &str, player: &str) -> Result<OnlineServer> {
    let address_of = Url::parse(player).map_err(|e| Error(format!("{player}: {e}")))?;
    let site = address_of.origin().ascii_serialization();
    let id = id_in(&page(player, &format!("{SITE}/"))?);
    let id = id.ok_or_else(|| Error(format!("It isn't on {server}.")))?;

    let mut query = vec![("id", &*id)];
    let which = address_of.query_pairs().find(|(name, _)| name == "s");
    if let Some((_, which)) = &which {
        query.push(("s", which));
    }
    let mut asking = headers();
    asking.insert("Referer".to_owned(), player.to_owned());
    let ask = |name: &str| -> Result<(String, Vec<Track>)> {
        let sources = with_query(&address(&site, &["stream", name])?, &query)?;
        read_sources(&web::get(&sources, &asking)?)
    };
    let (url, tracks) = ask("getSourcesNew").or_else(|_| ask("getSources"))?;

    let referrer = format!("{site}/");
    let mut headers = vec![("Referer", &*referrer), ("User-Agent", web::BROWSER)];
    if server != "VidPlay" {
        headers.push(("Origin", &site));
    }
    let subtitles: Vec<OnlineSubtitle> = captions(tracks);
    let found = stream_of(server, url.clone(), &headers, subtitles.clone());
    // All of it is there as well, even what's gone from where it says.
    match moved(&url, "ncdn.imgnex.top") {
        Some(moved) => found.or_else(|e| {
            let there = stream_of(server, moved, &headers, subtitles);
            there.map_err(|_| e)
        }),
        None => found,
    }
}

/// The same address on another host, if it isn't there already.
fn moved(address: &str, host: &str) -> Option<String> {
    let mut address = Url::parse(address).ok()?;
    if address.host_str()? == host {
        return None;
    }
    address.set_host(Some(host)).ok()?;
    Some(address.into())
}

fn read_sources(answer: &[u8]) -> Result<(String, Vec<Track>)> {
    #[derive(Deserialize)]
    struct Answer {
        sources: Option<Files>,
        enc: Option<String>,
        #[serde(default)]
        tracks: Vec<Track>,
    }
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Files {
        One(File),
        Many(Vec<File>),
    }
    let answer: Answer = read_json(answer)?;
    let file = match (answer.sources, answer.enc) {
        (Some(Files::One(file)), _) => Some(file),
        (Some(Files::Many(files)), _) => files.into_iter().next(),
        (None, Some(hidden)) => Some(unhide(&hidden)?),
        (None, None) => None,
    };
    let file = file.ok_or_else(|| Error::new("The player has nothing to play."))?;
    Ok((file.file, answer.tracks))
}

#[derive(Deserialize)]
struct File {
    file: String,
}

/// The player hides what it plays with words that are in its own code.
fn unhide(hidden: &str) -> Result<File> {
    const KEY: &[u8; 16] = b"i?LMTAx0Q6,:}50U";
    const START: &[u8; 16] = b"W0;27ToaUpl_P%'c";
    static OTHER: LazyLock<Regex> = LazyLock::new(|| regex("[+/=]"));
    let hidden = OTHER.replace_all(hidden, |found: &regex::Captures<'_>| match &found[0] {
        "+" => "-",
        "/" => "_",
        _ => "",
    });
    let hidden = URL_SAFE_NO_PAD.decode(hidden.as_bytes());
    let hidden = hidden.map_err(|_| Error::new("The player's answer can't be read."))?;
    // The rest of the key is empty.
    let mut key = [0; 32];
    key[..KEY.len()].copy_from_slice(KEY);
    read_json(&cipher::decrypt(&hidden, &key, START)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_last_episode() {
        let last = |aired, there| last_there(aired, |n| Ok(n <= there)).unwrap();
        assert_eq!(last(12, 12), 12);
        assert_eq!(last(12, 7), 7);
        assert_eq!(last(1000, 1), 1);
        assert_eq!(last(1, 1), 1);
        assert_eq!(last(0, 0), 0);
        assert!(last_there(5, |_| Err(Error::new("down"))).is_err());
    }

    #[test]
    fn reads_its_pages() {
        let page = r#"<div class="item"><a class="name d-title" href="https://a.example/watch/one-1/ep-2">One</a>
            <span class="ep-status sub">2</span></div><div class="item">
            <a class="name d-title" href="/watch/two-2">Two</a><span class="ep-status dub">1</span></div>"#;
        let found = read_search(page, "sub");
        assert_eq!((found.len(), &*found[0].id), (2, "site|sub|one-1"));
        let found = read_search(page, "dub");
        assert_eq!((found.len(), &*found[0].title), (1, "Two"));

        let list = r#"<a data-num="1" data-ids="a/b|c" data-dub="0"><span class="d-title">First</span></a>
            <a data-num="2" data-ids="d" data-dub="1"></a>"#;
        let episodes = read_episodes(list, "sub");
        assert_eq!((episodes.len(), &*episodes[0].title), (2, "First"));
        assert_eq!(parts(&episodes[0].id).unwrap(), ["site", "sub", "a/b|c"]);
        assert_eq!(read_episodes(list, "dub")[0].number, 2.0);

        let list = r#"<div class="servers"><div class="type" data-type="hsub"><li data-link-id="x">HD-2</li></div>
            <div class="type" data-type="dub"><li data-link-id="y"> HD-2 </li></div></div>"#;
        assert_eq!(read_server(list, "sub", "HD-2").unwrap(), "x");
        assert_eq!(read_server(list, "dub", "HD-2").unwrap(), "y");
        assert_eq!(read_server(list, "dub", "HD-1"), None);

        let player = r#"<div data-id=""></div><div id="megaplay-player" data-id="77"></div>"#;
        assert_eq!(id_in(player).unwrap(), "77");
        assert_eq!(id_in("<title>Error</title>"), None);
    }

    #[test]
    fn reads_what_the_player_has() {
        let url = "https://v.example/anime/a.m3u8";
        let open = format!(r#"{{"sources": {{"file": "{url}"}}, "tracks": [{{"file": "x"}}]}}"#);
        let (file, tracks) = read_sources(open.as_bytes()).unwrap();
        assert_eq!((&*file, tracks.len()), (url, 1));
        let many = format!(r#"{{"sources": [{{"file": "{url}"}}]}}"#);
        assert_eq!(read_sources(many.as_bytes()).unwrap().0, url);

        let mut key = [0; 32];
        key[..16].copy_from_slice(b"i?LMTAx0Q6,:}50U");
        let text = format!(r#"{{"file": "{url}"}}"#);
        let hidden = cipher::encrypt(text.as_bytes(), &key, b"W0;27ToaUpl_P%'c").unwrap();
        let hidden = base64::engine::general_purpose::STANDARD.encode(hidden);
        let answer = format!(r#"{{"enc": "{hidden}"}}"#);
        assert_eq!(read_sources(answer.as_bytes()).unwrap().0, url);
        assert!(read_sources(b"{}").is_err());

        let elsewhere = moved(url, "b.example").unwrap();
        assert_eq!(elsewhere, "https://b.example/anime/a.m3u8");
        assert_eq!(moved(&elsewhere, "b.example"), None);
    }
}
