//! Sabiko's side of what extensions can do: `host` in `prelude.js`.

use std::cell::RefCell;
use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE_NO_PAD};
use md5::Md5;
use rquickjs::function::Func;
use rquickjs::{
    Class, Ctx, Error as JsError, Exception, FromJs, IntoJs, Object, TypedArray, Value,
};
use serde_json::json;
use sha2::{Digest, Sha256};
use tokio::task::JoinSet;
use url::{Url, form_urlencoded, quirks};

use super::browser::Remote;
use super::cipher;
use super::document::Page;
use super::fetch::{self, Fetcher};
use super::reach::Reach;
use super::runtime::{Event, Log};
use super::storage::Storage;
use crate::library;
use crate::util::text::{normalize_title, similarity};

type JsResult<T> = rquickjs::Result<T>;

/// Timers by when they're due, the next one first.
pub type Timers = Rc<RefCell<BinaryHeap<Reverse<(Instant, u32)>>>>;

/// How calls to the extension ended, with their numbers.
pub type Ended = Rc<RefCell<Vec<(u32, Result<String, String>)>>>;

pub struct Host {
    pub log: Arc<Log>,
    /// Only when it may keep something.
    pub storage: Option<Storage>,
    pub reach: Reach,
    /// Whether it may have a browser do things.
    pub has_browser: bool,
    pub preferences: BTreeMap<String, String>,
    pub events: Sender<Event>,
}

impl Host {
    pub fn object<'js>(
        self,
        ctx: &Ctx<'js>,
        timers: Timers,
        ended: Ended,
    ) -> JsResult<Object<'js>> {
        let host = Object::new(ctx.clone())?;
        add_texts(&host)?;
        add_addresses(&host)?;
        add_crypto(&host)?;
        if let Some(storage) = self.storage {
            add_storage(&host, storage)?;
        }
        if self.has_browser {
            add_browser(&host, self.events.clone())?;
        }
        add_requests(&host, self.reach, self.events)?;
        let (log, preferences) = (self.log, self.preferences);
        host.set(
            "log",
            Func::from(move |level: String, text: String| log.add(&level, text)),
        )?;
        host.set(
            "preference",
            Func::from(move |name: String| {
                let value = preferences.get(&name).filter(|v| !v.is_empty());
                value.cloned()
            }),
        )?;
        // Nothing else of the extension runs meanwhile, as it expects.
        host.set(
            "sleep",
            Func::from(|ms: f64| std::thread::sleep(milliseconds(ms.min(30_000.0)))),
        )?;
        host.set(
            "timer",
            Func::from(move |id: u32, ms: f64| {
                let due = Instant::now() + milliseconds(ms);
                timers.borrow_mut().push(Reverse((due, id)));
            }),
        )?;
        let (done, failed) = (Rc::clone(&ended), ended);
        host.set(
            "done",
            Func::from(move |id: u32, result: String| done.borrow_mut().push((id, Ok(result)))),
        )?;
        host.set(
            "gaveUp",
            Func::from(move |id: u32, why: String| failed.borrow_mut().push((id, Err(why)))),
        )?;
        Ok(host)
    }
}

fn milliseconds(ms: f64) -> Duration {
    // As browsers do: a longer one doesn't fit their numbers.
    Duration::from_secs_f64(ms.clamp(0.0, f64::from(i32::MAX)) / 1000.0)
}

/// A `Uint8Array`, copied.
pub struct Bytes(pub Vec<u8>);

impl<'js> FromJs<'js> for Bytes {
    fn from_js(ctx: &Ctx<'js>, value: Value<'js>) -> JsResult<Self> {
        let array = TypedArray::<u8>::from_js(ctx, value)?;
        // SAFETY: nothing of the extension runs while it's copied.
        let bytes = array.as_raw().map(|raw| unsafe { raw.as_ref() }.to_vec());
        Ok(Self(bytes.unwrap_or_default()))
    }
}

impl<'js> IntoJs<'js> for Bytes {
    fn into_js(self, ctx: &Ctx<'js>) -> JsResult<Value<'js>> {
        TypedArray::new(ctx.clone(), self.0).map(TypedArray::into_value)
    }
}

fn add_texts(host: &Object<'_>) -> JsResult<()> {
    host.set("utf8", Func::from(|text: String| Bytes(text.into_bytes())))?;
    host.set(
        "text",
        Func::from(|bytes: Bytes| String::from_utf8_lossy(&bytes.0).into_owned()),
    )?;
    host.set(
        "base64",
        Func::from(|bytes: Bytes| STANDARD.encode(bytes.0)),
    )?;
    host.set("fromBase64", Func::from(|text: String| from_base64(&text)))?;
    host.set(
        "normalizeTitle",
        Func::from(|title: String| normalize_title(&title)),
    )?;
    host.set(
        "similarity",
        Func::from(|a: String, b: String| similarity(&a, &b)),
    )?;
    host.set("parseName", Func::from(|name: String| parse_name(&name)))?;
    host.set("parseHtml", Func::from(parse_html))
}

fn parse_html(ctx: Ctx<'_>, html: String) -> JsResult<Class<'_, Page>> {
    Class::instance(ctx, Page::new(&html))
}

fn from_base64(text: &str) -> Option<Bytes> {
    let text: String = text.split_whitespace().collect();
    let text = text.trim_end_matches('=');
    let known = STANDARD_NO_PAD.decode(text);
    let known = known.or_else(|_| URL_SAFE_NO_PAD.decode(text));
    known.ok().map(Bytes)
}

/// What a release's name says, in the shape of the library Seanime uses.
fn parse_name(name: &str) -> String {
    let release = library::parse_release(name);
    let list = |number: Option<i32>| -> Vec<String> { number.iter().map(i32::to_string).collect() };
    json!({
        "title": release.title,
        "formatted_title": release.title,
        "season_number": list(release.season),
        "episode_number": list(release.episode),
        "release_group": release.release_group,
        "video_resolution": release.resolution,
        "file_name": name,
    })
    .to_string()
}

fn add_addresses(host: &Object<'_>) -> JsResult<()> {
    let parse = |address: String, base: Option<String>| {
        let base = base.map(|base| Url::parse(&base)).transpose().ok()?;
        let url = Url::options().base_url(base.as_ref()).parse(&address);
        url.ok().map(|url| url_parts(&url))
    };
    host.set("parseUrl", Func::from(parse))?;
    host.set("changeUrl", Func::from(change_url))?;
    host.set(
        "parseQuery",
        Func::from(|query: String| {
            let pairs = form_urlencoded::parse(query.as_bytes());
            pairs
                .map(|(name, value)| vec![name.into_owned(), value.into_owned()])
                .collect::<Vec<_>>()
        }),
    )?;
    host.set(
        "formatQuery",
        Func::from(|pairs: Vec<Vec<String>>| {
            let mut query = form_urlencoded::Serializer::new(String::new());
            for pair in &pairs {
                if let [name, value] = pair.as_slice() {
                    query.append_pair(name, value);
                }
            }
            query.finish()
        }),
    )
}

fn url_parts(url: &Url) -> BTreeMap<&'static str, String> {
    BTreeMap::from([
        ("href", quirks::href(url).to_owned()),
        ("origin", quirks::origin(url)),
        ("protocol", quirks::protocol(url).to_owned()),
        ("username", quirks::username(url).to_owned()),
        ("password", quirks::password(url).to_owned()),
        ("host", quirks::host(url).to_owned()),
        ("hostname", quirks::hostname(url).to_owned()),
        ("port", quirks::port(url).to_owned()),
        ("pathname", quirks::pathname(url).to_owned()),
        ("search", quirks::search(url).to_owned()),
        ("hash", quirks::hash(url).to_owned()),
    ])
}

/// An address with one of its parts set, as browsers do it: what doesn't fit
/// changes nothing.
fn change_url(href: String, part: String, value: String) -> Option<BTreeMap<&'static str, String>> {
    let mut url = Url::parse(&href).ok()?;
    match part.as_str() {
        "href" => url = Url::parse(&value).ok()?,
        "protocol" => drop(quirks::set_protocol(&mut url, &value)),
        "username" => drop(quirks::set_username(&mut url, &value)),
        "password" => drop(quirks::set_password(&mut url, &value)),
        "host" => drop(quirks::set_host(&mut url, &value)),
        "hostname" => drop(quirks::set_hostname(&mut url, &value)),
        "port" => drop(quirks::set_port(&mut url, &value)),
        "pathname" => quirks::set_pathname(&mut url, &value),
        "search" => quirks::set_search(&mut url, &value),
        "hash" => quirks::set_hash(&mut url, &value),
        _ => {}
    }
    Some(url_parts(&url))
}

fn add_crypto(host: &Object<'_>) -> JsResult<()> {
    host.set(
        "sha256",
        Func::from(|bytes: Bytes| Bytes(Sha256::digest(bytes.0).to_vec())),
    )?;
    host.set(
        "md5",
        Func::from(|bytes: Bytes| Bytes(Md5::digest(bytes.0).to_vec())),
    )?;
    host.set(
        "randomBytes",
        Func::from(|ctx: Ctx<'_>, count: usize| {
            let mut bytes = vec![0; count.min(1 << 16)];
            match getrandom::fill(&mut bytes) {
                Ok(()) => Ok(Bytes(bytes)),
                Err(e) => Err(thrown(&ctx, &e.to_string())),
            }
        }),
    )?;
    let encrypt = |ctx: Ctx<'_>, text: Bytes, key: Bytes, iv: Bytes| {
        let done = cipher::encrypt(&text.0, &key.0, &iv.0);
        done.map(Bytes).map_err(|e| thrown(&ctx, &e.0))
    };
    host.set("encrypt", Func::from(encrypt))?;
    let decrypt = |ctx: Ctx<'_>, bytes: Bytes, key: Bytes, iv: Bytes| {
        let done = cipher::decrypt(&bytes.0, &key.0, &iv.0);
        done.map(Bytes).map_err(|e| thrown(&ctx, &e.0))
    };
    host.set("decrypt", Func::from(decrypt))
}

fn thrown(ctx: &Ctx<'_>, message: &str) -> JsError {
    Exception::throw_message(ctx, message)
}

fn add_requests(host: &Object<'_>, reach: Reach, events: Sender<Event>) -> JsResult<()> {
    let fetcher = Fetcher::new(reach);
    // Dropped with the extension, which ends them.
    let running = RefCell::new(JoinSet::new());
    let start = move |ctx: Ctx<'_>, id: u32, ask: String, body: Option<Bytes>| {
        let ask = serde_json::from_str(&ask).map_err(|e| thrown(&ctx, &e.to_string()))?;
        let (fetcher, events) = (fetcher.clone(), events.clone());
        let body = body.map(|b| b.0).unwrap_or_default();
        let runtime = fetch::runtime().map_err(|e| thrown(&ctx, &e.0))?;
        let mut running = running.borrow_mut();
        while running.try_join_next().is_some() {}
        let request = async move {
            let answer = fetcher.fetch(ask, body).await;
            // Nobody listens anymore once the extension was stopped.
            let _ = events.send(Event::Answered(id, answer.map(Box::new)));
        };
        running.spawn_on(request, runtime.handle());
        Ok::<_, JsError>(())
    };
    host.set("fetch", Func::from(start))
}

fn add_browser(host: &Object<'_>, events: Sender<Event>) -> JsResult<()> {
    // Its pages close with the extension.
    let remote = Arc::<Remote>::default();
    let browse = move |ctx: Ctx<'_>, id: u32, order: String| {
        let order = serde_json::from_str(&order).map_err(|e| thrown(&ctx, &e.to_string()))?;
        let (remote, events) = (Arc::clone(&remote), events.clone());
        let work = move || {
            let listener = events.clone();
            let answer = remote.carry_out(order, move |tab, method, params| {
                let event = json!({ "method": method, "params": params });
                let _ = listener.send(Event::InBrowser(tab, event.to_string()));
            });
            // Nobody listens anymore once the extension was stopped.
            let _ = events.send(Event::Browsed(id, answer));
        };
        let thread = std::thread::Builder::new().name("browse".to_owned());
        let started = thread.spawn(work);
        started.map(drop).map_err(|e| thrown(&ctx, &e.to_string()))
    };
    host.set("browse", Func::from(browse))
}

fn add_storage(host: &Object<'_>, storage: Storage) -> JsResult<()> {
    let storage = Rc::new(storage);
    let of = Rc::clone(&storage);
    host.set("stored", Func::from(move |key: String| of.get(&key)))?;
    let of = Rc::clone(&storage);
    let store = move |ctx: Ctx<'_>, key: String, json: Option<String>| {
        of.set(&key, json.as_deref())
            .map_err(|e| thrown(&ctx, &e.0))
    };
    host.set("store", Func::from(store))?;
    let of = Rc::clone(&storage);
    host.set("storedKeys", Func::from(move || of.keys()))?;
    let clear = move |ctx: Ctx<'_>| storage.clear().map_err(|e| thrown(&ctx, &e.0));
    host.set("clearStored", Func::from(clear))
}
