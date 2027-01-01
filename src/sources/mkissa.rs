//! MKissa.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use data_encoding::{HEXLOWER, HEXLOWER_PERMISSIVE};
use hmac::{Hmac, Mac};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::{address, read_json, stream_of, title_of, with_query};
use crate::anilist::Media;
use crate::extensions::web;
use crate::providers::{
    Headers, OnlineAnime, OnlineEpisode, OnlineProvider, OnlineServer, OnlineSubtitle,
};
use crate::util::{Error, Result};

const SITE: &str = "https://mkissa.to";
const API: &str = "https://api.mkissa.net";
/// Where its own player is.
const PLAYER: &str = "https://filelotion.fyi";

pub struct MKissa;

fn headers() -> Headers {
    let headers = [
        ("Origin", SITE),
        ("Referer", &*format!("{SITE}/")),
        ("x-build-id", BUILD),
    ];
    headers.map(|(k, v)| (k.to_owned(), v.to_owned())).into()
}

fn referrer(address: &str) -> Headers {
    [("Referer".to_owned(), address.to_owned())].into()
}

impl OnlineProvider for MKissa {
    /// As its extension, which writes ids the same way.
    fn id(&self) -> &str {
        "aq-mkissa"
    }

    fn name(&self) -> &str {
        "MKissa"
    }

    fn supports_dub(&self) -> bool {
        true
    }

    fn servers(&self) -> Vec<String> {
        vec![self.name().to_owned()]
    }

    fn search(&self, media: &Media, text: &str, dub: bool) -> Result<Vec<OnlineAnime>> {
        const ONE: &str = "query($_id:String!){show(_id:$_id){_id name englishName aniListId malId availableEpisodes}}";
        const ALL: &str = "query($search:SearchInput,$limit:Int,$page:Int,$countryOrigin:VaildCountryOriginEnumType){shows(search:$search,limit:$limit,page:$page,countryOrigin:$countryOrigin){edges{_id name englishName aniListId malId availableEpisodes}}}";
        #[derive(Deserialize)]
        struct One {
            show: Option<Show>,
        }
        #[derive(Deserialize)]
        struct All {
            shows: Shows,
        }
        #[derive(Deserialize)]
        struct Shows {
            edges: Vec<Show>,
        }
        let mode = if dub { "dub" } else { "sub" };
        // Most go by AniList's number.
        let one = ask(ONE, &json!({ "_id": media.id.to_string() }), None);
        let one = one.and_then(read::<One>).ok().and_then(|one| one.show);
        if let Some(show) = one.filter(|show| show.is(media)) {
            return Ok(listed(vec![show], media, mode));
        }
        let question = json!({
            "search": { "query": text, "allowAdult": media.is_adult, "allowUnknown": false },
            "limit": 26,
            "page": 1,
            "countryOrigin": "ALL",
        });
        let all: All = read(ask(ALL, &question, None)?)?;
        Ok(listed(all.shows.edges, media, mode))
    }

    fn episodes(&self, _: &Media, anime: &str) -> Result<Vec<OnlineEpisode>> {
        const EPISODES: &str = "query($_id:String!){show(_id:$_id){_id availableEpisodesDetail}}";
        let (show, mode) = anime.rsplit_once('$').unwrap_or((anime, "sub"));
        let answer = ask(EPISODES, &json!({ "_id": show }), None)?;
        let list = answer["show"]["availableEpisodesDetail"][mode].as_array();
        let numbers = list.into_iter().flatten().filter_map(Value::as_str);
        let episodes = numbers.filter_map(|number| {
            Some(OnlineEpisode {
                id: format!("{anime}${number}"),
                number: number.parse().ok()?,
                ..OnlineEpisode::default()
            })
        });
        Ok(episodes.collect())
    }

    /// The first of an episode's links that has something to play.
    fn server(&self, episode: &OnlineEpisode, server: &str) -> Result<OnlineServer> {
        const LINKS: &str = "query($showId:String!,$translationType:VaildTranslationTypeEnumType!,$episodeString:String!){episode(showId:$showId,translationType:$translationType,episodeString:$episodeString){episodeString sourceUrls show{_id}}}";
        let parts: Vec<_> = episode.id.split('$').collect();
        let [show, mode, number] = parts[..] else {
            return Err(Error(format!("“{}” isn't an episode.", episode.id)));
        };
        let question = json!({
            "showId": show, "translationType": mode, "episodeString": number,
        });
        let answer = ask(LINKS, &question, Some(&Pass::get()?))?;
        let mut failed = Error::new("MKissa only has it on players that Aniko can't use.");
        for link in links(&answer["episode"]["sourceUrls"]) {
            match link.play(server) {
                Ok(found) => return Ok(found),
                Err(e) => failed = e,
            }
        }
        Err(failed)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Show {
    #[serde(rename = "_id")]
    id: String,
    name: Option<String>,
    english_name: Option<String>,
    /// These are numbers or texts.
    #[serde(default)]
    ani_list_id: Value,
    #[serde(default)]
    mal_id: Value,
    #[serde(default)]
    available_episodes: Value,
}

impl Show {
    fn is(&self, media: &Media) -> bool {
        let is = |known: &Value, id: i64| match known {
            Value::String(text) => *text == id.to_string(),
            known => known.as_i64() == Some(id),
        };
        is(&self.ani_list_id, media.id) || media.id_mal.is_some_and(|id| is(&self.mal_id, id))
    }
}

/// Only the anime itself when it's among them.
fn listed(mut shows: Vec<Show>, media: &Media, mode: &str) -> Vec<OnlineAnime> {
    let is_known = shows.iter().any(|show| show.is(media));
    shows.retain(|show| {
        let count = show.available_episodes[mode].as_f64().unwrap_or(0.0);
        count > 0.0 && (!is_known || show.is(media))
    });
    let anime = shows.into_iter().map(|show| {
        let title = match is_known {
            true => Some(title_of(media).to_owned()),
            false => show.name.or(show.english_name),
        };
        OnlineAnime {
            id: format!("{}${mode}", show.id),
            title: title.unwrap_or_default(),
            sub_or_dub: mode.to_owned(),
            ..OnlineAnime::default()
        }
    });
    anime.collect()
}

// --- its links ----------------------------------------------------------------

#[derive(Debug, PartialEq)]
enum Link {
    /// What its own player asks for.
    Own(String),
    /// A video as it is.
    File(String),
    Mp4Upload(String),
    Ok(String),
}

/// Those Aniko can play, the best first.
fn links(all: &Value) -> Vec<Link> {
    let all = all.as_array().into_iter().flatten();
    let all = all.filter_map(|link| Link::read(link["sourceUrl"].as_str()?));
    let mut all: Vec<_> = all.collect();
    all.sort_by_key(|link| match link {
        Link::Own(_) => 0,
        Link::File(_) => 1,
        Link::Mp4Upload(_) => 2,
        Link::Ok(_) => 3,
    });
    all
}

impl Link {
    fn read(link: &str) -> Option<Self> {
        if let Some(hidden) = link.strip_prefix("--") {
            let mut path = HEXLOWER_PERMISSIVE.decode(hidden.as_bytes()).ok()?;
            path.iter_mut().for_each(|byte| *byte ^= 56);
            let path = String::from_utf8(path).ok()?;
            let id = path.strip_prefix("/apivtwo/clock?id=")?;
            return Some(Self::Own(id.to_owned()));
        }
        let address = url::Url::parse(link).ok()?;
        let host = address.host_str()?.trim_start_matches("www.");
        let link = link.to_owned();
        match host {
            "tools.fast4speed.rsvp" => Some(Self::File(link)),
            "mp4upload.com" => Some(Self::Mp4Upload(link)),
            "ok.ru" => Some(Self::Ok(link)),
            _ => None,
        }
    }

    fn play(&self, server: &str) -> Result<OnlineServer> {
        let nothing = || Error::new("The player has nothing to play.");
        let page = |link: &str| -> Result<String> {
            let page = web::get(link, &referrer(&format!("{SITE}/")))?;
            Ok(String::from_utf8_lossy(&page).into_owned())
        };
        let browser = ("User-Agent", web::BROWSER);
        match self {
            Self::Own(id) => {
                // The id is already as it's to be in an address.
                let list = format!("{PLAYER}/apivtwo/clock.json?id={id}");
                let list = web::get(&list, &referrer(&format!("{PLAYER}/player.html")))?;
                let (url, subtitles) = read_own(&list)?.ok_or_else(nothing)?;
                stream_of(server, url, &[browser], subtitles)
            }
            Self::File(link) => {
                let site = format!("{SITE}/");
                // Whether it's there shows with its first few bytes.
                let mut asking = referrer(&site);
                asking.insert("Range".to_owned(), "bytes=0-15".to_owned());
                web::get(link, &asking)?;
                let headers = [("Referer", &*site), browser];
                stream_of(server, link.clone(), &headers, Vec::new())
            }
            Self::Mp4Upload(link) => {
                let link = link.replacen("://mp4upload.com", "://www.mp4upload.com", 1);
                let url = read_mp4upload(&page(&link)?).ok_or_else(nothing)?;
                let headers = [("Referer", "https://www.mp4upload.com/"), browser];
                stream_of(server, url, &headers, Vec::new())
            }
            Self::Ok(link) => {
                let url = read_ok(&page(link)?).ok_or_else(nothing)?;
                let headers = [("Referer", "https://ok.ru/"), browser];
                stream_of(server, url, &headers, Vec::new())
            }
        }
    }
}

fn read_own(answer: &[u8]) -> Result<Option<(String, Vec<OnlineSubtitle>)>> {
    #[derive(Deserialize)]
    struct Answer {
        #[serde(default)]
        links: Vec<Video>,
    }
    #[derive(Deserialize)]
    struct Video {
        link: String,
        #[serde(default)]
        subtitles: Vec<Subtitle>,
    }
    #[derive(Deserialize)]
    struct Subtitle {
        src: String,
        lang: Option<String>,
        label: Option<String>,
        /// `true`, or the word `default`.
        #[serde(default)]
        default: Value,
    }
    let answer: Answer = read_json(answer)?;
    let video = answer
        .links
        .into_iter()
        .find(|video| video.link.starts_with("http"));
    Ok(video.map(|video| {
        let subtitles = video.subtitles.into_iter().map(|subtitle| {
            let code = subtitle.lang.unwrap_or_else(|| "en".to_owned());
            OnlineSubtitle {
                url: subtitle.src,
                language: subtitle.label.unwrap_or_else(|| code.clone()),
                id: code,
                is_default: subtitle.default == true || subtitle.default == "default",
            }
        });
        (video.link, subtitles.collect())
    }))
}

fn read_mp4upload(page: &str) -> Option<String> {
    let found = page.split("src:").skip(1).filter_map(|after| {
        let url = after.trim_start().strip_prefix('"')?.split('"').next()?;
        Some(url).filter(|url| url.starts_with("http") && url.contains(".mp4"))
    });
    found.map(str::to_owned).next()
}

fn read_ok(page: &str) -> Option<String> {
    let page = dom_query::Document::from(page);
    let options = page.select("[data-options]").first().attr("data-options")?;
    let options: Value = serde_json::from_str(&options).ok()?;
    let played: Value = match &options["flashvars"]["metadata"] {
        Value::String(text) => serde_json::from_str(text).ok()?,
        played => played.clone(),
    };
    let urls = ["ondemandHls", "hlsManifestUrl"];
    let url = urls.iter().find_map(|name| played[*name].as_str())?;
    Some(url.to_owned())
}

// --- asking -------------------------------------------------------------------

// What its site has in its own code. It only takes questions for links from
// those that know it, and changes it now and then.
const BUILD: &str = "194";
const LANE: &str = "k7";
const PREFIX: &str = "5QBMvTG:";
const MASK: &str = "bf361698a6d16452c45e4275a207fcf4cca67dd1b1b4ca397cdd5e5375ddf400";
const EPOCH: Duration = Duration::from_secs(3650 * 86400);

/// What it takes to ask for links, and to read the answer.
struct Pass {
    epoch: u64,
    key: [u8; 32],
}

impl Pass {
    fn get() -> Result<Self> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Answer {
            epoch: Option<u64>,
            part_b: String,
        }
        let epoch = now().as_secs() / EPOCH.as_secs();
        let address = address(API, &["client-crypto", "v1", "bootstrap"])?;
        let address = with_query(&address, &[("buildId", BUILD), ("k", LANE)])?;
        let mut asking = headers();
        asking.insert("x-aa-boot".to_owned(), word(epoch)?);
        let answer: Answer = read_json(&web::get(&address, &asking)?)?;
        let key = STANDARD.decode(&answer.part_b).ok();
        let key = key.and_then(|key| <[u8; 32]>::try_from(key.get(..32)?).ok());
        let mut key = key.ok_or_else(changed)?;
        for (byte, mask) in key.iter_mut().zip(mask()?) {
            *byte ^= mask;
        }
        let epoch = answer.epoch.unwrap_or(epoch);
        Ok(Self { epoch, key })
    }

    /// Goes with a question, whose hash is `question`.
    fn seal(&self, question: &str, now: Duration) -> Result<String> {
        const STEP: u128 = 300_000;
        let time = u64::try_from(now.as_millis() / STEP * STEP).map_err(|_| changed())?;
        let start = format!("{}:{BUILD}:{question}:{time}:{LANE}", self.epoch);
        let start = Sha256::digest(start);
        let start: [u8; 12] = start[..12].try_into().map_err(|_| changed())?;
        // In this order: it's compared as text.
        let said = format!(
            r#"{{"v":1,"ts":{time},"epoch":{},"buildId":"{BUILD}","qh":"{question}","k":"{LANE}"}}"#,
            self.epoch
        );
        let sealed = self.cipher().encrypt(&Nonce::from(start), said.as_bytes());
        let sealed = sealed.map_err(|_| changed())?;
        Ok(STANDARD.encode([&[1], &start[..], &sealed].concat()))
    }

    fn open(&self, sealed: &str) -> Result<Value> {
        let sealed = STANDARD.decode(sealed).map_err(|_| changed())?;
        let Some(([1], rest)) = sealed.split_first_chunk::<1>() else {
            return Err(changed());
        };
        let (start, rest) = rest.split_first_chunk::<12>().ok_or_else(changed)?;
        let text = self.cipher().decrypt(&Nonce::from(*start), rest);
        read_json(&text.map_err(|_| changed())?)
    }

    fn cipher(&self) -> Aes256Gcm {
        Aes256Gcm::new(&self.key.into())
    }
}

fn now() -> Duration {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
}

fn mask() -> Result<Vec<u8>> {
    HEXLOWER.decode(MASK.as_bytes()).map_err(|_| changed())
}

/// Shows that it's asked by someone who knows its code.
fn word(epoch: u64) -> Result<String> {
    let of = |key: &[u8], text: &str| -> Result<Vec<u8>> {
        let mut made = Hmac::<Sha256>::new_from_slice(key).map_err(|_| changed())?;
        made.update(text.as_bytes());
        Ok(made.finalize().into_bytes().to_vec())
    };
    let key = of(&mask()?, &format!("{PREFIX}{BUILD}"))?;
    let said = format!("{LANE}/mkissa/{epoch}/{BUILD}/mkissa.to");
    Ok(HEXLOWER.encode(&of(&key, &said)?))
}

fn changed() -> Error {
    Error::new("MKissa has changed: it needs a newer version of Aniko.")
}

fn read<T: serde::de::DeserializeOwned>(answer: Value) -> Result<T> {
    serde_json::from_value(answer).map_err(|e| Error(format!("MKissa's answer: {e}.")))
}

/// Asks its site. Only questions for links need a pass.
fn ask(question: &str, about: &Value, pass: Option<&Pass>) -> Result<Value> {
    let hash = HEXLOWER.encode(&Sha256::digest(question));
    let mut more = json!({ "persistedQuery": { "version": 1, "sha256Hash": hash } });
    if let Some(pass) = pass {
        more["k"] = LANE.into();
        more["aaReq"] = pass.seal(&hash, now())?.into();
    }
    let body = json!({ "query": question, "variables": about, "extensions": more });
    let answer = web::post(&address(API, &["api"])?, &headers(), &body)?;
    read_answer(read_json(&answer)?, pass)
}

fn read_answer(mut answer: Value, pass: Option<&Pass>) -> Result<Value> {
    let problem = answer["errors"][0]["message"].as_str().unwrap_or_default();
    if problem.contains("CAPTCHA") {
        return Err(Error::new(
            "MKissa wants to check that it's a person who asks. Try it again later.",
        ));
    }
    if problem.starts_with("AA_CRYPTO") {
        return Err(changed());
    }
    if let (Some(pass), Some(sealed)) = (pass, answer["data"]["tobeparsed"].as_str()) {
        return pass.open(sealed);
    }
    let has_any = |data: &Value| {
        let fields = data.as_object().into_iter().flatten();
        fields.into_iter().any(|(_, value)| !value.is_null())
    };
    if !problem.is_empty() && !has_any(&answer["data"]) {
        return Err(Error(format!("MKissa: {problem}")));
    }
    Ok(answer["data"].take())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pass() -> Pass {
        Pass {
            epoch: 5,
            key: [7; 32],
        }
    }

    #[test]
    fn lists_only_the_anime_itself() {
        let media = Media {
            id: 7,
            id_mal: Some(5),
            title: crate::anilist::Title {
                romaji: "Ei".into(),
                ..Default::default()
            },
            ..Media::default()
        };
        let shows = || -> Vec<Show> {
            read(json!([
                {"_id": "a", "name": "Ei 2", "aniListId": "8", "availableEpisodes": {"sub": 2, "dub": 0}},
                {"_id": "b", "name": "A", "aniListId": null, "malId": 5, "availableEpisodes": {"sub": 1, "dub": 0}},
            ]))
            .unwrap()
        };
        let found = listed(shows(), &media, "sub");
        assert_eq!(
            (found.len(), &*found[0].id, &*found[0].title),
            (1, "b$sub", "Ei")
        );
        assert!(listed(shows(), &media, "dub").is_empty());
        let other = Media::default();
        let found = listed(shows(), &other, "sub");
        assert_eq!((found.len(), &*found[0].title), (2, "Ei 2"));
    }

    #[test]
    fn reads_its_links() {
        let hidden: Vec<u8> = b"/apivtwo/clock?id=ab1".iter().map(|b| b ^ 56).collect();
        let all = json!([
            {"sourceUrl": "https://ok.ru/videoembed/1"},
            {"sourceUrl": "https://other.example/1"},
            {"sourceUrl": "https://tools.fast4speed.rsvp//media9/videos/a/sub/1"},
            {"sourceUrl": format!("--{}", HEXLOWER.encode(&hidden))},
        ]);
        let all = links(&all);
        assert_eq!(all[0], Link::Own("ab1".into()));
        assert!(matches!(&all[1..], [Link::File(_), Link::Ok(_)]));
        assert!(links(&Value::Null).is_empty());
    }

    #[test]
    fn reads_players() {
        let own = br#"{"links": [{"link": "https://v.example/a.m3u8", "hls": true, "subtitles": [
            {"lang": "en", "label": "English", "src": "https://v.example/a.vtt", "default": "default"}]}]}"#;
        let (url, subtitles) = read_own(own).unwrap().unwrap();
        assert_eq!(url, "https://v.example/a.m3u8");
        assert!(subtitles[0].is_default && subtitles[0].language == "English");
        assert!(read_own(br#"{"links": []}"#).unwrap().is_none());

        let page = r#"player.src({ type: "video/mp4", src: "https://v.example/b.mp4" });"#;
        assert_eq!(read_mp4upload(page).unwrap(), "https://v.example/b.mp4");
        assert_eq!(read_mp4upload("File was deleted"), None);

        let page = r#"<div data-options="{&quot;flashvars&quot;:{&quot;metadata&quot;:&quot;{\&quot;hlsManifestUrl\&quot;:\&quot;https://v.example/c.m3u8\&quot;}&quot;}}"></div>"#;
        assert_eq!(read_ok(page).unwrap(), "https://v.example/c.m3u8");
        assert_eq!(read_ok("<html>"), None);
    }

    #[test]
    fn seals_and_opens() {
        let pass = pass();
        let sealed = pass.seal("ab", Duration::from_millis(600_001)).unwrap();
        let text = pass.open(&sealed).unwrap();
        assert_eq!(text["ts"], 600_000);
        assert_eq!((&text["qh"], &text["epoch"]), (&json!("ab"), &json!(5)));
        assert_eq!(
            word(5).unwrap(),
            "f823b5b8dd263c3fa0a5b0cde60925668683f2917e656bea9640936be3bfc64d"
        );
        assert!(pass.open("AAAA").is_err());
    }

    #[test]
    fn reads_answers() {
        let pass = pass();
        let sealed = pass.seal("ab", Duration::ZERO).unwrap();
        let answer = json!({ "data": { "tobeparsed": sealed } });
        assert_eq!(read_answer(answer, Some(&pass)).unwrap()["qh"], "ab");
        let problem = |message: &str| {
            let answer = json!({ "errors": [{ "message": message }], "data": { "show": null } });
            read_answer(answer, None).unwrap_err().0
        };
        assert!(problem("NEED_CAPTCHA").contains("a person"));
        assert!(problem("AA_CRYPTO_STALE").contains("newer version"));
        assert_eq!(problem("No"), "MKissa: No");
        let fine = json!({ "errors": [{ "message": "x" }], "data": { "show": 1 } });
        assert_eq!(read_answer(fine, None).unwrap()["show"], 1);
    }
}
