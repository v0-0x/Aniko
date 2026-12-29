//! qBittorrent's Web API.

use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use serde::Deserialize;
use ureq::Body;
use ureq::http::{Response, StatusCode};

use super::{ClientError, Part, Result, State, Torrent, TorrentClient, address};
use crate::settings::TorrentClientConfig;
use crate::util::http::LOCAL;

const LOGIN_HELP: &str = "Enter your qBittorrent Web UI username and password in Settings › Streaming & torrents, or turn on “Bypass authentication for clients on localhost” in qBittorrent (Tools › Options › Web UI).";

pub struct Qbittorrent {
    config: TorrentClientConfig,
    session: Mutex<Session>,
}

#[derive(Default)]
struct Session {
    cookie: String,
    /// A login that failed isn't tried again until then: qBittorrent bans
    /// who fails a few times, and Sabiko asks every few seconds. Changed
    /// settings make a new client, so a right password works at once.
    refused: Option<(String, Instant)>,
}

/// What goes with a request.
#[derive(Clone, Copy)]
enum Form<'a> {
    None,
    Fields(&'a [(&'a str, &'a str)]),
    /// One with a file in it, as [`upload`] makes it.
    Upload(&'a [u8]),
}

const BOUNDARY: &str = "----sabiko-form-d4be1fa0c7";

/// A form with a .torrent file and fields.
fn upload(torrent: &[u8], fields: &[(&str, &str)]) -> Vec<u8> {
    let mut body = Vec::new();
    for (name, value) in fields {
        let head = format!("--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"{name}\"");
        body.extend_from_slice(format!("{head}\r\n\r\n{value}\r\n").as_bytes());
    }
    let head = format!(
        "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"torrents\"; \
         filename=\"a.torrent\"\r\nContent-Type: application/x-bittorrent\r\n\r\n"
    );
    body.extend_from_slice(head.as_bytes());
    body.extend_from_slice(torrent);
    body.extend_from_slice(format!("\r\n--{BOUNDARY}--\r\n").as_bytes());
    body
}

/// An answer that says no.
enum Failed {
    Client(ClientError),
    Status(StatusCode, String),
}

impl From<ClientError> for Failed {
    fn from(e: ClientError) -> Self {
        Self::Client(e)
    }
}

impl Qbittorrent {
    pub fn new(config: TorrentClientConfig) -> Self {
        Self {
            config,
            session: Mutex::default(),
        }
    }

    fn session(&self) -> MutexGuard<'_, Session> {
        self.session.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn url(&self, path: &str) -> String {
        format!("{}/api/v2/{path}", address(&self.config))
    }

    /// Sends a form, or asks for something when there's none.
    fn send(&self, path: &str, form: Form<'_>) -> Result<Response<Body>> {
        let (url, cookie) = (self.url(path), self.session().cookie.clone());
        // It takes requests only from its own pages.
        let referrer = address(&self.config);
        let sent = match form {
            Form::Fields(form) => LOCAL
                .post(url)
                .header("Referer", referrer)
                .header("Cookie", cookie)
                .send_form(form.iter().copied()),
            Form::Upload(body) => LOCAL
                .post(url)
                .header("Referer", referrer)
                .header("Cookie", cookie)
                .header(
                    "Content-Type",
                    format!("multipart/form-data; boundary={BOUNDARY}"),
                )
                .send(body),
            Form::None => LOCAL
                .get(url)
                .header("Referer", referrer)
                .header("Cookie", cookie)
                .call(),
        };
        sent.map_err(|_| {
            ClientError::Unreachable(format!(
                "qBittorrent isn't answering at {}. Is it running, with its Web UI on (Tools › Options › Web UI)?",
                address(&self.config)
            ))
        })
    }

    fn login(&self) -> Result<()> {
        let refuse = |text: String, wait: Duration| {
            self.session().refused = Some((text.clone(), Instant::now() + wait));
            Err(ClientError::Refused(text))
        };
        if let Some((text, until)) = &self.session().refused
            && Instant::now() < *until
        {
            return Err(ClientError::Refused(text.clone()));
        }
        let (name, password) = (&self.config.username, &self.config.password);
        if password.is_empty() {
            // It never takes an empty one: no use trying.
            let text = format!("qBittorrent asks for a password. {LOGIN_HELP}");
            return refuse(text, Duration::from_secs(60));
        }
        let form = [("username", name.as_str()), ("password", password)];
        let mut answer = self.send("auth/login", Form::Fields(&form))?;
        if answer.status() == StatusCode::FORBIDDEN {
            let text = "qBittorrent has blocked Aniko for a while after too many failed logins. Fix the password in Settings › Streaming & torrents, then restart qBittorrent to lift that.";
            return refuse(text.into(), Duration::from_secs(300));
        }
        let cookie = answer.headers().get("set-cookie");
        let cookie = cookie.and_then(|c| c.to_str().ok()?.split(';').next());
        let cookie = cookie.unwrap_or_default().to_owned();
        let is_no_content = answer.status() == StatusCode::NO_CONTENT;
        let text = answer.body_mut().read_to_string().unwrap_or_default();
        if !is_no_content && !text.contains("Ok") {
            let text = format!("qBittorrent rejected the username or password. {LOGIN_HELP}");
            return refuse(text, Duration::from_secs(600));
        }
        *self.session() = Session {
            cookie,
            refused: None,
        };
        Ok(())
    }

    /// Asks for something, first without logging in: qBittorrent can be set
    /// to let programs on the same computer in.
    fn ask(&self, path: &str, form: Form<'_>) -> Result<String, Failed> {
        let mut answer = self.send(path, form)?;
        if answer.status() == StatusCode::FORBIDDEN {
            self.login()?;
            answer = self.send(path, form)?;
        }
        let status = answer.status();
        let text = answer.body_mut().read_to_string();
        match status {
            StatusCode::FORBIDDEN => {
                let text = format!("qBittorrent refused Aniko. {LOGIN_HELP}");
                Err(ClientError::Refused(text).into())
            }
            status if status.is_success() => {
                text.map_err(|e| ClientError::Other(format!("qBittorrent: {e}")).into())
            }
            status => Err(Failed::Status(status, text.unwrap_or_default())),
        }
    }

    /// Has it leave out what isn't wanted of a torrent it was just given.
    fn choose_files(&self, part: &Part<'_>) -> Result<()> {
        #[derive(Deserialize)]
        struct Listed {
            index: Option<usize>,
            name: String,
        }
        let path = format!("torrents/files?hash={}", part.hash);
        let mut files: Vec<Listed> = Vec::new();
        // It takes a moment to have it.
        for _ in 0..20 {
            match self.ask(&path, Form::None) {
                Ok(list) => files = serde_json::from_str(&list).unwrap_or_default(),
                Err(Failed::Status(StatusCode::NOT_FOUND, _)) => {}
                Err(failed) => return Err(plain(failed)),
            }
            if !files.is_empty() {
                break;
            }
            thread::sleep(Duration::from_millis(500));
        }
        // It may have left out the torrent's own folder.
        let is_wanted = |listed: &Listed| {
            let mut wanted = part.files.iter().filter(|(_, is_wanted)| *is_wanted);
            wanted.any(|(file, _)| file.path.ends_with(&listed.name))
        };
        let unwanted = files
            .iter()
            .enumerate()
            .filter(|(_, file)| !is_wanted(file));
        let unwanted: Vec<String> = unwanted
            .map(|(at, file)| file.index.unwrap_or(at).to_string())
            .collect();
        if files.len() != part.files.len() || unwanted.len() == files.len() {
            let text = "qBittorrent lists other files than the torrent has.";
            return Err(ClientError::Other(text.into()));
        }
        let unwanted = unwanted.join("|");
        let form = [("hash", part.hash), ("id", &unwanted), ("priority", "0")];
        self.ask("torrents/filePrio", Form::Fields(&form))
            .map(drop)
            .map_err(plain)
    }

    /// Does something to a torrent, by the first of these names it knows.
    fn act(&self, names: &[&str], hash: &str, more: Option<(&str, &str)>) -> Result<()> {
        let mut form = vec![("hashes", hash)];
        form.extend(more);
        let mut result = Ok(());
        for name in names {
            result = match self.ask(&format!("torrents/{name}"), Form::Fields(&form)) {
                Err(Failed::Status(StatusCode::NOT_FOUND, _)) => not_known(name),
                other => return other.map(drop).map_err(plain),
            };
        }
        result
    }
}

fn not_known(name: &str) -> Result<()> {
    let text = format!("This version of qBittorrent can't {name} torrents.");
    Err(ClientError::Other(text))
}

fn plain(failed: Failed) -> ClientError {
    match failed {
        Failed::Client(e) => e,
        Failed::Status(status, text) => {
            ClientError::Other(format!("qBittorrent: {status} {}", text.trim()))
        }
    }
}

#[derive(Deserialize)]
#[serde(default)]
struct Info {
    hash: String,
    name: String,
    size: i64,
    progress: f32,
    dlspeed: i64,
    upspeed: i64,
    eta: i64,
    state: String,
    num_seeds: i64,
    num_leechs: i64,
    save_path: String,
    content_path: String,
    ratio: f64,
}

impl Default for Info {
    fn default() -> Self {
        Self {
            hash: String::new(),
            name: String::new(),
            size: 0,
            progress: 0.0,
            dlspeed: 0,
            upspeed: 0,
            eta: NO_END,
            state: String::new(),
            num_seeds: 0,
            num_leechs: 0,
            save_path: String::new(),
            content_path: String::new(),
            ratio: 0.0,
        }
    }
}

/// How many seconds it says when it doesn't know: 100 days.
const NO_END: i64 = 8_640_000;

impl From<Info> for Torrent {
    fn from(info: Info) -> Self {
        Self {
            state: state(&info.state),
            seconds_left: Some(info.eta).filter(|s| *s < NO_END),
            path: if info.content_path.is_empty() {
                info.save_path
            } else {
                info.content_path
            },
            hash: info.hash,
            name: info.name,
            size: info.size,
            progress: info.progress,
            down_speed: info.dlspeed,
            up_speed: info.upspeed,
            seeds: info.num_seeds,
            peers: info.num_leechs,
            ratio: info.ratio,
        }
    }
}

/// Version 5 calls paused torrents stopped.
fn state(name: &str) -> State {
    match name {
        "downloading" | "forcedDL" => State::Downloading,
        "metaDL" | "forcedMetaDL" => State::Metadata,
        "uploading" | "forcedUP" | "stalledUP" => State::Seeding,
        "pausedDL" | "stoppedDL" => State::Paused,
        "pausedUP" | "stoppedUP" => State::Completed,
        "stalledDL" => State::Stalled,
        "checkingDL" | "checkingUP" | "checkingResumeData" | "moving" => State::Checking,
        "error" | "missingFiles" => State::Error,
        _ => State::Queued,
    }
}

impl TorrentClient for Qbittorrent {
    fn version(&self) -> Result<String> {
        let version = self.ask("app/version", Form::None).map_err(plain)?;
        Ok(version.trim().to_owned())
    }

    fn list(&self) -> Result<Vec<Torrent>> {
        let path = "torrents/info?filter=all&sort=added_on&reverse=true";
        let list = self.ask(path, Form::None).map_err(plain)?;
        let list: Vec<Info> = serde_json::from_str(&list)
            .map_err(|e| ClientError::Other(format!("qBittorrent: {e}")))?;
        Ok(list.into_iter().map(Torrent::from).collect())
    }

    fn add(&self, links: &[String], folder: &str) -> Result<()> {
        let links = links.join("\n");
        let form = [
            ("urls", links.as_str()),
            ("savepath", folder),
            ("category", &self.config.category),
            ("tags", &self.config.tags),
        ];
        let form: Vec<_> = form.into_iter().filter(|(_, v)| !v.is_empty()).collect();
        match self.ask("torrents/add", Form::Fields(&form)) {
            // It has them all already.
            Err(Failed::Status(StatusCode::CONFLICT, _)) => Ok(()),
            other => other.map(drop).map_err(plain),
        }
    }

    // Version 5 renamed these two.
    fn pause(&self, hash: &str) -> Result<()> {
        self.act(&["stop", "pause"], hash, None)
    }

    fn resume(&self, hash: &str) -> Result<()> {
        self.act(&["start", "resume"], hash, None)
    }

    fn remove(&self, hash: &str, with_files: bool) -> Result<()> {
        let files = if with_files { "true" } else { "false" };
        self.act(&["delete"], hash, Some(("deleteFiles", files)))
    }

    fn add_some(&self, part: &Part<'_>, folder: &str) -> Result<()> {
        let fields = [
            ("savepath", folder),
            ("category", &self.config.category),
            ("tags", &self.config.tags),
            // Version 5's word, and the one before.
            ("stopped", "true"),
            ("paused", "true"),
        ];
        let fields: Vec<_> = fields.into_iter().filter(|(_, v)| !v.is_empty()).collect();
        let body = upload(part.torrent, &fields);
        self.ask("torrents/add", Form::Upload(&body))
            .map_err(plain)?;
        let chosen = self
            .choose_files(part)
            .and_then(|()| self.resume(part.hash));
        if chosen.is_err() {
            // It would wait there forever. Nothing's downloaded yet.
            let _ = self.remove(part.hash, false);
        }
        chosen
    }

    fn move_to(&self, hash: &str, folder: &str) -> Result<()> {
        self.act(&["setLocation"], hash, Some(("location", folder)))
    }
}
