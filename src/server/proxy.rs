//! Online streams, passed on to browsers: those can't send what the sites
//! ask for, and aren't let at most of them. Only what's on the internet is
//! passed on, never anything in the user's home.

use std::io::Read;
use std::sync::LazyLock;
use std::time::Duration;

use axum::body::Body;
use axum::http::header::{
    ACCEPT_RANGES, CONTENT_LENGTH, CONTENT_RANGE, CONTENT_TYPE, ETAG, HeaderName, LAST_MODIFIED,
};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use regex::{Captures, Regex};
use ureq::{Agent, ResponseExt};
use url::Url;

use super::body::{Chunks, pump};
use super::reply::{Answer, Failure};
use crate::extensions::public_agent;
use crate::online::Stream;
use crate::util::{Error, Result};

/// The most a playlist or subtitles may be.
const MAX_TEXT: u64 = 16 << 20;

/// How long a site may say nothing.
const PATIENCE: Duration = Duration::from_secs(30);

/// What a part on another host than the stream's is asked with: what those
/// check, but nothing that's only for the first.
const FOR_ALL: [&str; 3] = ["referer", "origin", "user-agent"];

/// Kinds of files that may be part of a stream. ffmpeg goes by their names.
const PARTS: [&str; 11] = [
    "ts", "m3u8", "m4s", "mp4", "m4a", "m4v", "aac", "mp3", "vtt", "key", "webm",
];

/// The name something on the web has below a stream's address.
pub fn name_of(url: &Url) -> String {
    let path = url.path();
    let extension = path.rsplit_once('.').map(|(_, e)| e.to_lowercase());
    // Some sites call them something else, for others not to find them.
    let extension = extension
        .filter(|e| PARTS.contains(&e.as_str()))
        .unwrap_or_else(|| "ts".to_owned());
    format!("{}.{extension}", URL_SAFE_NO_PAD.encode(url.as_str()))
}

/// What a name [`name_of`] gave stands for.
pub fn address_of(name: &str) -> Option<Url> {
    let (encoded, _) = name.rsplit_once('.')?;
    let url = URL_SAFE_NO_PAD.decode(encoded).ok()?;
    parse(std::str::from_utf8(&url).ok()?).ok()
}

pub fn parse(address: &str) -> Result<Url> {
    let url = Url::parse(address).map_err(|e| Error(format!("{address}: {e}")))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(Error(format!("{address} isn't on the web")));
    }
    Ok(url)
}

/// The headers something of a stream is asked for with.
fn headers_for<'a>(stream: &'a Stream, target: &Url) -> Vec<(&'a str, &'a str)> {
    let is_same = Url::parse(&stream.url).is_ok_and(|url| url.origin() == target.origin());
    let own = stream.headers.iter();
    let own = own.map(|(name, value)| (name.as_str(), value.as_str()));
    let has_referrer = stream
        .headers
        .keys()
        .any(|k| k.eq_ignore_ascii_case("referer"));
    let referrer = (!stream.referrer.is_empty() && !has_referrer)
        .then_some(("Referer", stream.referrer.as_str()));
    own.chain(referrer)
        .filter(|(name, _)| {
            let name = name.to_lowercase();
            name != "host" && (is_same || FOR_ALL.contains(&name.as_str()))
        })
        .collect()
}

struct Found {
    response: ureq::http::Response<ureq::Body>,
    /// Where it was in the end.
    url: Url,
}

fn ask(stream: &Stream, target: &Url, range: Option<&str>) -> Result<Found> {
    static AGENT: LazyLock<Agent> = LazyLock::new(public_agent);
    let headers = headers_for(stream, target)
        .into_iter()
        .chain(range.map(|range| ("Range", range)));
    let request = headers.fold(AGENT.get(target.as_str()), |request, (name, value)| {
        request.header(name, value)
    });
    let response = request
        .config()
        // A film takes as long as it takes.
        .timeout_global(None)
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_response(Some(PATIENCE))
        .timeout_per_read(Some(PATIENCE))
        .build()
        .call()
        .map_err(Error::from)?;
    let url = Url::parse(&response.get_uri().to_string()).unwrap_or_else(|_| target.clone());
    Ok(Found { response, url })
}

fn is_playlist(kind: &str, url: &Url) -> bool {
    kind.to_lowercase().contains("mpegurl") || url.path().to_lowercase().ends_with(".m3u8")
}

fn read_text(response: &mut ureq::http::Response<ureq::Body>) -> Result<String> {
    let body = response.body_mut().with_config().limit(MAX_TEXT);
    let bytes = body.read_to_vec().map_err(Error::from)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// Text that goes with a stream, like its subtitles.
pub fn text(stream: &Stream, address: &str) -> Result<String> {
    let mut found = ask(stream, &parse(address)?, None)?;
    let status = found.response.status();
    if !status.is_success() {
        return Err(Error(format!("The site answered {status}.")));
    }
    read_text(&mut found.response)
}

/// Whether a stream is a list of parts rather than one file.
pub fn is_list(stream: &Stream) -> Result<bool> {
    let url = parse(&stream.url)?;
    let path = url.path().to_lowercase();
    if path.ends_with(".m3u8") {
        return Ok(true);
    }
    if [".mp4", ".mkv", ".webm"].iter().any(|e| path.ends_with(e)) {
        return Ok(false);
    }
    let mut found = ask(stream, &url, Some("bytes=0-63"))?;
    let mut start = Vec::new();
    found
        .response
        .body_mut()
        .as_reader()
        .take(7)
        .read_to_end(&mut start)?;
    Ok(start == b"#EXTM3U")
}

/// Passes on a stream or one of its parts. `address` is where its parts are
/// asked for, and ends with a slash.
pub fn pass_on(
    stream: &Stream,
    target: &Url,
    headers: &HeaderMap,
    address: &str,
) -> Answer<Response> {
    let range = headers.get("range").and_then(|v| v.to_str().ok());
    let Found { mut response, url } =
        ask(stream, target, range).map_err(|e| Failure::new(StatusCode::BAD_GATEWAY, e.0))?;
    let status = response.status();
    let kind = response.headers().get("content-type");
    let kind = kind.and_then(|v| v.to_str().ok()).unwrap_or("").to_owned();
    let is_playlist = is_playlist(&kind, &url) || is_playlist(&kind, target);
    if !status.is_success() && (is_playlist || !status.is_redirection()) {
        let status = StatusCode::from_u16(status.as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
        return Err(Failure::new(status, format!("The site answered {status}.")));
    }
    if is_playlist {
        return Ok(playlist(&read_text(&mut response)?, &url, address));
    }
    // Some call their playlists something else.
    let mut passed = HeaderMap::new();
    let names: [HeaderName; 5] = [
        CONTENT_LENGTH,
        CONTENT_RANGE,
        ACCEPT_RANGES,
        LAST_MODIFIED,
        ETAG,
    ];
    for name in names {
        let value = response.headers().get(name.as_str());
        if let Some(value) = value.and_then(|v| v.as_bytes().try_into().ok()) {
            passed.insert(name, value);
        }
    }
    let mut body = response.into_body().into_reader();
    let mut start = Vec::new();
    body.by_ref().take(7).read_to_end(&mut start)?;
    if start == b"#EXTM3U" {
        let mut rest = String::new();
        body.take(MAX_TEXT).read_to_string(&mut rest)?;
        return Ok(playlist(&format!("#EXTM3U{rest}"), &url, address));
    }
    let kind = kind
        .parse()
        .unwrap_or(const { HeaderValue::from_static("") });
    passed.insert(CONTENT_TYPE, safe_kind(&kind));
    let (sender, chunks) = Chunks::new(|| {});
    std::thread::spawn(move || pump(start.chain(body), u64::MAX, &sender));
    let status = StatusCode::from_u16(status.as_u16()).unwrap_or(StatusCode::OK);
    Ok((status, passed, Body::from_stream(chunks)).into_response())
}

/// The kind of a file, unless a browser would take it for a page or program.
fn safe_kind(kind: &HeaderValue) -> HeaderValue {
    let text = kind.to_str().unwrap_or("").to_lowercase();
    let kind_only = text.split(';').next().unwrap_or("").trim();
    let is_media = ["video/", "audio/", "image/"]
        .iter()
        .any(|start| kind_only.starts_with(start));
    let is_safe = is_media && !kind_only.contains("svg") || kind_only == "text/vtt";
    if is_safe {
        kind.clone()
    } else {
        HeaderValue::from_static("application/octet-stream")
    }
}

fn playlist(text: &str, url: &Url, address: &str) -> Response {
    let kind = [(CONTENT_TYPE, "application/vnd.apple.mpegurl")];
    (kind, with_own_addresses(text, url, address)).into_response()
}

/// A playlist in which everything is asked for here.
fn with_own_addresses(text: &str, url: &Url, address: &str) -> String {
    static URI: LazyLock<Option<Regex>> =
        LazyLock::new(|| Regex::new(r#"URI=(?:"([^"]*)"|([^,"\s]+))"#).ok());
    let own = |reference: &str| match url.join(reference.trim()) {
        Ok(url) if matches!(url.scheme(), "http" | "https") => {
            format!("{address}{}", name_of(&url))
        }
        _ => String::new(),
    };
    let mut lines = String::new();
    // Some players end a line at a lone return too.
    for line in text.split(['\n', '\r']).filter(|l| !l.trim().is_empty()) {
        if !line.trim_start().starts_with('#') {
            lines.push_str(&own(line));
        } else if let Some(uri) = &*URI {
            let replace = |found: &Captures<'_>| {
                let quoted = found.get(1).or(found.get(2));
                format!("URI=\"{}\"", own(quoted.map_or("", |m| m.as_str())))
            };
            lines.push_str(&uri.replace_all(line, replace));
        }
        lines.push('\n');
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_lead_back() {
        let url = Url::parse("https://a.example/b/seg-1.ts?token=a.b/c").unwrap();
        let name = name_of(&url);
        assert!(name.ends_with(".ts") && !name.contains('/'));
        assert_eq!(address_of(&name), Some(url));
        let odd = Url::parse("https://a.example/seg-1.jpg").unwrap();
        assert!(name_of(&odd).ends_with(".ts"));
        for wrong in [
            "",
            "x",
            "%%.ts",
            &format!("{}.ts", URL_SAFE_NO_PAD.encode("file:///etc/passwd")),
        ] {
            assert_eq!(address_of(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn asks_for_a_playlists_parts_here() {
        let url = Url::parse("https://a.example/v/list.m3u8").unwrap();
        let text = "#EXTM3U\r\n#EXT-X-KEY:METHOD=AES-128,URI=\"k.key\",IV=0x1\n#EXT-X-MEDIA:TYPE=AUDIO,URI=/au/a.m3u8,NAME=\"x\"\n#EXTINF:4,\nseg.ts\n#EXTINF:4,\nhttps://b.example/s.ts\nfile:///etc/passwd\n";
        let own = |address: &str| format!("/p/{}", name_of(&Url::parse(address).unwrap()));
        let expected = format!(
            "#EXTM3U\n#EXT-X-KEY:METHOD=AES-128,URI=\"{}\",IV=0x1\n#EXT-X-MEDIA:TYPE=AUDIO,URI=\"{}\",NAME=\"x\"\n#EXTINF:4,\n{}\n#EXTINF:4,\n{}\n\n",
            own("https://a.example/v/k.key"),
            own("https://a.example/au/a.m3u8"),
            own("https://a.example/v/seg.ts"),
            own("https://b.example/s.ts"),
        );
        assert_eq!(with_own_addresses(text, &url, "/p/"), expected);
    }

    #[test]
    fn keeps_logins_from_other_hosts() {
        let headers = [("Cookie", "a"), ("Origin", "https://site"), ("Host", "x")];
        let stream = Stream {
            url: "https://a.example/v.m3u8".into(),
            referrer: "https://site/".into(),
            headers: headers
                .map(|(name, value)| (name.to_owned(), value.to_owned()))
                .into(),
            ..Stream::default()
        };
        let names = |address: &str| {
            let headers = headers_for(&stream, &Url::parse(address).unwrap());
            headers.iter().map(|(name, _)| *name).collect::<Vec<_>>()
        };
        assert_eq!(
            names("https://a.example/1.ts"),
            ["Cookie", "Origin", "Referer"]
        );
        assert_eq!(names("https://b.example/1.ts"), ["Origin", "Referer"]);
    }

    #[test]
    fn passes_on_no_pages() {
        let safe = |kind: &str| safe_kind(&kind.parse().unwrap());
        assert_eq!(safe("video/mp4"), "video/mp4");
        for kind in ["text/html", "image/svg+xml", "application/javascript", ""] {
            assert_eq!(safe(kind), "application/octet-stream", "{kind}");
        }
    }
}
