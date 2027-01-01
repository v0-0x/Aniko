//! Requests of extensions. They look like Chrome's, down to how the
//! connection is made: many sites only answer browsers.

use std::collections::BTreeMap;
use std::sync::{Arc, LazyLock, OnceLock};
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use futures_util::StreamExt;
use percent_encoding::percent_decode_str;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::runtime::Runtime;
use url::Url;
use wreq::dns::{Name, Resolve, Resolving};
use wreq::redirect::Policy;
use wreq::tls::trust::CertStore;
use wreq::{Client, Method, Response};
use wreq_util::{Emulation, Platform, Profile};

use super::reach::{self, Reach};
use crate::util::http::check_online;
use crate::util::{Error, Result, trust};

const TIMEOUT: Duration = Duration::from_secs(35);
const MAX_BODY: usize = 64 << 20;
const MAX_REDIRECTS: usize = 10;

/// Where the requests of all extensions run; it's only started by the first.
static RUNTIME: LazyLock<Option<Runtime>> = LazyLock::new(|| {
    let mut runtime = tokio::runtime::Builder::new_multi_thread();
    runtime.worker_threads(2).thread_name("extension requests");
    runtime.enable_all().build().ok()
});

/// The certificates this computer trusts.
static TRUSTED: LazyLock<Option<CertStore>> =
    LazyLock::new(|| CertStore::from_der_certs(&trust::certificates()).ok());

pub fn runtime() -> Result<&'static Runtime> {
    let runtime = RUNTIME.as_ref();
    runtime.ok_or_else(|| Error::new("Requests can't be made on this computer."))
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Ask {
    pub url: String,
    pub method: String,
    pub headers: BTreeMap<String, String>,
    /// In seconds.
    pub timeout: Option<u64>,
    /// `manual` and `error` don't follow them.
    pub redirect: String,
    /// Not as Chrome does it.
    pub plain: bool,
}

/// An answer without its body.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Answer {
    status: u16,
    status_text: &'static str,
    method: String,
    url: String,
    redirected: bool,
    headers: BTreeMap<String, String>,
    raw_headers: BTreeMap<String, Vec<String>>,
    cookies: BTreeMap<String, String>,
    content_type: String,
}

/// What makes the requests of one extension: others don't see its cookies.
#[derive(Clone, Default)]
pub struct Fetcher(Arc<Clients>);

#[derive(Default)]
struct Clients {
    reach: Reach,
    as_chrome: OnceLock<Client>,
    plain: OnceLock<Client>,
}

impl Fetcher {
    pub fn new(reach: Reach) -> Self {
        Self(Arc::new(Clients {
            reach,
            ..Clients::default()
        }))
    }

    fn client(&self, is_plain: bool) -> Result<&Client> {
        let known = if is_plain {
            &self.0.plain
        } else {
            &self.0.as_chrome
        };
        if let Some(client) = known.get() {
            return Ok(client);
        }
        let client = client(is_plain).map_err(|e| Error(cause(&e)))?;
        Ok(known.get_or_init(|| client))
    }

    pub async fn fetch(&self, ask: Ask, body: Vec<u8>) -> Result<(Answer, Vec<u8>)> {
        let failed = |why: String| Error(format!("{}: {why}", ask.url));
        check_online()?;
        let url: Url = ask.url.parse().map_err(|_| not_an_address(&ask.url))?;
        let method: Method = ask
            .method
            .parse()
            .map_err(|_| Error(format!("{} isn't a kind of request", ask.method)))?;
        let names = ask.headers.keys().map(String::as_str);
        let reads = is_reading(&method)
            || Reach::is_question_for_anilist(&url, method.as_str(), names, &body);
        let reach = &self.0.reach;
        reach.check(&url, reads).map_err(|e| failed(e.0))?;

        let client = self.client(ask.plain)?;
        let mut request = client.request(method.clone(), url.as_str());
        // The host is the address's: another could lead to another site.
        let headers = ask.headers.iter();
        for (name, value) in headers.filter(|(name, _)| !name.eq_ignore_ascii_case("host")) {
            request = request.header(name, value);
        }
        let follows = !matches!(ask.redirect.as_str(), "manual" | "error");
        let request = request
            .body(body)
            .timeout(ask.timeout.map_or(TIMEOUT, Duration::from_secs))
            .redirect(redirects(follows, reach.clone(), is_reading(&method)));
        let response = request.send().await.map_err(|e| failed(cause(&e)))?;
        if ask.redirect == "error" && response.status().is_redirection() {
            return Err(failed("it leads elsewhere".to_owned()));
        }
        let answer = Answer::new(&response, &ask.url, &method);
        Ok((answer, read(response).await.map_err(failed)?))
    }
}

fn client(is_plain: bool) -> wreq::Result<Client> {
    let mut client = Client::builder()
        .cookie_store(true)
        .connect_timeout(Duration::from_secs(15))
        .dns_resolver(PublicOnly);
    if let Some(trusted) = &*TRUSTED {
        client = client.tls_cert_store(trusted.clone());
    }
    client = if is_plain {
        client.user_agent(BROWSER)
    } else {
        let chrome = Emulation::builder()
            .profile(Profile::Chrome149)
            .platform(Platform::Windows);
        client.emulation(chrome.build())
    };
    client.build()
}

pub const BROWSER: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/149.0.0.0 Safari/537.36";

fn is_reading(method: &Method) -> bool {
    matches!(*method, Method::GET | Method::HEAD)
}

/// Also what an address leads to has to be in reach.
fn redirects(follows: bool, reach: Reach, is_reading: bool) -> Policy {
    if !follows {
        return Policy::none();
    }
    Policy::custom(move |next| {
        if next.previous.len() > MAX_REDIRECTS {
            return next.error("it leads on and on");
        }
        // The others make it a request that reads.
        let keeps_method = matches!(next.status.as_u16(), 307 | 308);
        let checked = match next.uri.to_string().parse() {
            Ok(url) => reach.check(&url, is_reading || !keeps_method),
            Err(_) => Err(not_an_address(&next.uri.to_string())),
        };
        match checked {
            Ok(()) => next.follow(),
            Err(e) => next.error(e),
        }
    })
}

async fn read(response: Response) -> Result<Vec<u8>, String> {
    let mut body = Vec::new();
    let mut parts = response.bytes_stream();
    while let Some(part) = parts.next().await {
        let part = part.map_err(|e| cause(&e))?;
        if body.len() + part.len() > MAX_BODY {
            return Err("it's too large".to_owned());
        }
        body.extend_from_slice(&part);
    }
    Ok(body)
}

/// Why a request failed, without what it all led to.
fn cause(e: &wreq::Error) -> String {
    if e.is_timeout() {
        return "it took too long".to_owned();
    }
    let mut last: &dyn std::error::Error = e;
    while let Some(cause) = last.source() {
        last = cause;
    }
    last.to_string()
}

impl Answer {
    /// Which site didn't give what was asked for, and how it said so.
    fn refusal(&self) -> String {
        let site = Url::parse(&self.url).ok();
        let site = site.as_ref().and_then(Url::host_str).unwrap_or("the site");
        if self.headers.contains_key("Cf-Mitigated") {
            return format!("{site} wants to check that it's a person who asks");
        }
        format!("{site} answered {}", self.status)
    }

    fn new(response: &Response, asked: &str, method: &Method) -> Self {
        let mut raw_headers = BTreeMap::<String, Vec<String>>::new();
        for (name, value) in response.headers() {
            let value = String::from_utf8_lossy(value.as_bytes()).into_owned();
            raw_headers
                .entry(proper_name(name.as_str()))
                .or_default()
                .push(value);
        }
        let headers: BTreeMap<_, _> = raw_headers
            .iter()
            .map(|(name, values)| (name.clone(), values[0].clone()))
            .collect();
        let cookies = raw_headers.get("Set-Cookie").into_iter().flatten();
        let cookies = cookies
            .filter_map(|c| c.split(';').next()?.split_once('='))
            .map(|(name, value)| (name.trim().to_owned(), value.trim().to_owned()))
            .collect();
        let (status, url) = (response.status(), response.uri().to_string());
        Self {
            status: status.as_u16(),
            status_text: status.canonical_reason().unwrap_or(""),
            method: method.to_string(),
            redirected: url.trim_end_matches('/') != asked.trim_end_matches('/'),
            url,
            content_type: headers.get("Content-Type").cloned().unwrap_or_default(),
            headers,
            raw_headers,
            cookies,
        }
    }
}

/// A picture an extension gave the address of.
pub fn picture(url: &str, headers: &BTreeMap<String, String>) -> Result<Vec<u8>> {
    if let Some(data) = url.strip_prefix("data:") {
        return in_address(data).ok_or_else(|| Error::new("the picture can't be read"));
    }
    let mut headers = headers.clone();
    let accepts = "image/avif,image/webp,image/png,image/jpeg,image/*;q=0.8";
    headers.insert("Accept".to_owned(), accepts.to_owned());
    get(url, &headers)
}

/// What's at an address, asked for as a browser does.
pub fn get(url: &str, headers: &BTreeMap<String, String>) -> Result<Vec<u8>> {
    send("GET", url, headers.clone(), Vec::new())
}

/// What a site answers to something it's sent.
pub fn post(url: &str, headers: &BTreeMap<String, String>, body: &Value) -> Result<Vec<u8>> {
    let mut headers = headers.clone();
    headers.insert("Content-Type".to_owned(), "application/json".to_owned());
    send("POST", url, headers, body.to_string().into_bytes())
}

fn send(
    method: &str,
    url: &str,
    headers: BTreeMap<String, String>,
    body: Vec<u8>,
) -> Result<Vec<u8>> {
    static FETCHER: LazyLock<Fetcher> = LazyLock::new(Fetcher::default);
    let ask = Ask {
        url: url.to_owned(),
        method: method.to_owned(),
        headers,
        ..Ask::default()
    };
    let (answer, bytes) = runtime()?.block_on(FETCHER.fetch(ask, body))?;
    match answer.status {
        // The second is for a part of it.
        200 | 206 => Ok(bytes),
        _ => Err(Error(answer.refusal())),
    }
}

/// What a `data:` address has in itself.
fn in_address(data: &str) -> Option<Vec<u8>> {
    let (kind, data) = data.split_once(',')?;
    let data: Vec<u8> = percent_decode_str(data).collect();
    if !kind.ends_with(";base64") {
        return Some(data);
    }
    let data: Vec<u8> = data
        .into_iter()
        .filter(|b| !b.is_ascii_whitespace())
        .collect();
    STANDARD.decode(data).ok()
}

fn not_an_address(url: &str) -> Error {
    Error(format!("“{url}” isn't an address"))
}

/// `content-type` the way it's usually written, as extensions look for it.
fn proper_name(name: &str) -> String {
    let parts = name.split('-').map(|part| {
        let (first, rest) = part.split_at(part.len().min(1));
        first.to_uppercase() + rest
    });
    parts.collect::<Vec<_>>().join("-")
}

/// Looks up names as usual, but only finds public addresses. The user's proxy
/// may be here; behind one, names are looked up there.
struct PublicOnly;

impl Resolve for PublicOnly {
    fn resolve(&self, name: Name) -> Resolving {
        Box::pin(async move {
            let name = name.as_str();
            let found = tokio::net::lookup_host((name, 0)).await?;
            let proxy = ureq::Proxy::try_from_env();
            if proxy.is_some_and(|proxy| proxy.host() == name) {
                return Ok(Box::new(found.collect::<Vec<_>>().into_iter()) as _);
            }
            Ok(Box::new(reach::public(found)?.into_iter()) as _)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_headers_as_usual() {
        assert_eq!(proper_name("content-type"), "Content-Type");
        assert_eq!(proper_name("x-ratelimit--a"), "X-Ratelimit--A");
    }

    #[test]
    fn tells_which_site_refused() {
        let mut answer = Answer {
            status: 403,
            status_text: "Forbidden",
            method: "GET".into(),
            url: "https://a.example/b".into(),
            redirected: false,
            headers: BTreeMap::new(),
            raw_headers: BTreeMap::new(),
            cookies: BTreeMap::new(),
            content_type: String::new(),
        };
        assert_eq!(answer.refusal(), "a.example answered 403");
        let sign = ("Cf-Mitigated".to_owned(), "challenge".to_owned());
        answer.headers.extend([sign]);
        assert!(answer.refusal().contains("a person"));
    }

    #[test]
    fn reads_pictures_in_addresses() {
        let read = |url| picture(url, &BTreeMap::new()).ok();
        assert_eq!(read("data:image/png;base64,aGk="), Some(b"hi".to_vec()));
        let svg = read("data:image/svg+xml;utf8,%3Csvg/>");
        assert_eq!(svg, Some(b"<svg/>".to_vec()));
        assert_eq!(read("data:nothing"), None);
    }

    #[test]
    fn stays_out_of_the_home() {
        let ask = Ask {
            url: "http://127.0.0.1:1/".to_owned(),
            method: "GET".to_owned(),
            ..Ask::default()
        };
        let fetch = Fetcher::default();
        let answer = runtime().unwrap().block_on(fetch.fetch(ask, Vec::new()));
        assert!(
            answer
                .unwrap_err()
                .0
                .contains("may only reach the internet")
        );
    }
}
