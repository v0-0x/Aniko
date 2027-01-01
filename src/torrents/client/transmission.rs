//! Transmission's RPC.

use std::sync::{Mutex, PoisonError};

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use serde::Deserialize;
use serde_json::{Value, json};
use ureq::http::StatusCode;

use super::{ClientError, Part, Result, State, Torrent, TorrentClient, address};
use crate::settings::TorrentClientConfig;
use crate::util::http::LOCAL;

const SESSION: &str = "X-Transmission-Session-Id";

pub struct Transmission {
    config: TorrentClientConfig,
    /// What it wants to see with each request; it says so when it's wrong.
    session: Mutex<String>,
}

/// Why a call failed: before it got to Transmission, or by what that said.
enum Failed {
    Client(ClientError),
    Result(String),
}

#[derive(Deserialize)]
struct Answer {
    result: String,
    #[serde(default)]
    arguments: Value,
}

impl Transmission {
    pub fn new(config: TorrentClientConfig) -> Self {
        Self {
            config,
            session: Mutex::default(),
        }
    }

    fn call(&self, method: &str, arguments: &Value) -> Result<Value, Failed> {
        let other = |text: String| Failed::Client(ClientError::Other(text));
        let url = format!("{}/transmission/rpc", address(&self.config));
        let mut session = self.session.lock().unwrap_or_else(PoisonError::into_inner);
        // The second time with the session it asked for.
        for _ in 0..2 {
            let mut request = LOCAL.post(&url).header(SESSION, session.as_str());
            if !self.config.username.is_empty() {
                let (name, password) = (&self.config.username, &self.config.password);
                request = request.header("Authorization", basic(name, password));
            }
            let body = json!({"method": method, "arguments": arguments});
            let mut answer = request.send_json(body).map_err(|_| {
                Failed::Client(ClientError::Unreachable(format!(
                    "Transmission isn't answering at {}. Is it running, with remote access on (Edit › Preferences › Remote)?",
                    address(&self.config)
                )))
            })?;
            match answer.status() {
                StatusCode::CONFLICT => {
                    let wanted = answer.headers().get(SESSION);
                    let wanted = wanted.and_then(|id| id.to_str().ok()).unwrap_or_default();
                    wanted.clone_into(&mut session);
                    continue;
                }
                StatusCode::UNAUTHORIZED => {
                    let text = "Transmission rejected the username or password. Check them in Settings › Streaming & torrents.";
                    return Err(Failed::Client(ClientError::Refused(text.into())));
                }
                status if !status.is_success() => {
                    return Err(other(format!("Transmission: {status}")));
                }
                _ => {}
            }
            let answer: Answer = answer
                .body_mut()
                .read_json()
                .map_err(|e| other(format!("Transmission: {e}")))?;
            return if answer.result == "success" {
                Ok(answer.arguments)
            } else {
                Err(Failed::Result(answer.result))
            };
        }
        Err(other("Transmission gives Aniko no session.".into()))
    }

    fn add_one(&self, mut arguments: Value, folder: &str) -> Result<(), Failed> {
        if !folder.is_empty() {
            arguments["download-dir"] = folder.into();
        }
        if !self.config.tags.is_empty() {
            let labels = self.config.tags.split(',').map(str::trim);
            arguments["labels"] = labels.collect::<Vec<_>>().into();
        }
        match self.call("torrent-add", &arguments) {
            // It has it already.
            Err(Failed::Result(text)) if text == "duplicate torrent" => Ok(()),
            answer => answer.map(drop),
        }
    }

    fn act(&self, method: &str, arguments: &Value) -> Result<()> {
        self.call(method, arguments).map(drop).map_err(plain)
    }
}

fn plain(failed: Failed) -> ClientError {
    match failed {
        Failed::Client(e) => e,
        Failed::Result(text) => ClientError::Other(format!("Transmission: {text}")),
    }
}

/// The `Authorization` header for a name and password.
fn basic(name: &str, password: &str) -> String {
    const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut encoded = String::from("Basic ");
    for chunk in format!("{name}:{password}").as_bytes().chunks(3) {
        let byte = |i: usize| u32::from(chunk.get(i).copied().unwrap_or(0));
        let bits = byte(0) << 16 | byte(1) << 8 | byte(2);
        for digit in 0..4 {
            if digit <= chunk.len() {
                let index = bits >> (18 - 6 * digit) & 63;
                encoded.push(char::from(DIGITS[index as usize]));
            } else {
                encoded.push('=');
            }
        }
    }
    encoded
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Info {
    hash_string: String,
    name: String,
    total_size: i64,
    percent_done: f32,
    rate_download: i64,
    rate_upload: i64,
    eta: i64,
    status: i32,
    error: i32,
    peers_sending_to_us: i64,
    peers_getting_from_us: i64,
    download_dir: String,
    upload_ratio: f64,
    added_date: i64,
}

const FIELDS: [&str; 14] = [
    "hashString",
    "name",
    "totalSize",
    "percentDone",
    "rateDownload",
    "rateUpload",
    "eta",
    "status",
    "error",
    "peersSendingToUs",
    "peersGettingFromUs",
    "downloadDir",
    "uploadRatio",
    "addedDate",
];

impl Info {
    fn state(&self) -> State {
        // 1 and 2 are a tracker's trouble, which others make up for; 3 is
        // one here, which stops it.
        if self.error == 3 {
            return State::Error;
        }
        match self.status {
            0 if self.percent_done >= 1.0 => State::Completed,
            0 => State::Paused,
            1 | 2 => State::Checking,
            4 if self.rate_download == 0 => State::Stalled,
            4 => State::Downloading,
            6 => State::Seeding,
            _ => State::Queued,
        }
    }
}

impl From<Info> for Torrent {
    fn from(info: Info) -> Self {
        Self {
            state: info.state(),
            path: format!("{}/{}", info.download_dir, info.name),
            seconds_left: Some(info.eta).filter(|s| *s >= 0),
            hash: info.hash_string,
            name: info.name,
            size: info.total_size,
            progress: info.percent_done,
            down_speed: info.rate_download,
            up_speed: info.rate_upload,
            seeds: info.peers_sending_to_us,
            peers: info.peers_getting_from_us,
            // Below zero when there's none.
            ratio: info.upload_ratio.max(0.0),
        }
    }
}

impl TorrentClient for Transmission {
    fn version(&self) -> Result<String> {
        let arguments = json!({"fields": ["version"]});
        let answer = self.call("session-get", &arguments).map_err(plain)?;
        Ok(answer["version"].as_str().unwrap_or_default().to_owned())
    }

    fn list(&self) -> Result<Vec<Torrent>> {
        let arguments = json!({"fields": FIELDS});
        let mut answer = self.call("torrent-get", &arguments).map_err(plain)?;
        let mut list: Vec<Info> = serde_json::from_value(answer["torrents"].take())
            .map_err(|e| ClientError::Other(format!("Transmission: {e}")))?;
        list.sort_by_key(|info| std::cmp::Reverse(info.added_date));
        Ok(list.into_iter().map(Torrent::from).collect())
    }

    /// One that's rejected doesn't keep the others from being added.
    fn add(&self, links: &[String], folder: &str) -> Result<()> {
        let mut result = Ok(());
        for link in links {
            match self.add_one(json!({"filename": link}), folder) {
                Ok(()) => {}
                Err(failed @ Failed::Result(_)) => result = result.and(Err(plain(failed))),
                Err(failed) => return Err(plain(failed)),
            }
        }
        result
    }

    fn pause(&self, hash: &str) -> Result<()> {
        self.act("torrent-stop", &json!({"ids": [hash]}))
    }

    fn resume(&self, hash: &str) -> Result<()> {
        self.act("torrent-start", &json!({"ids": [hash]}))
    }

    fn remove(&self, hash: &str, with_files: bool) -> Result<()> {
        let arguments = json!({"ids": [hash], "delete-local-data": with_files});
        self.act("torrent-remove", &arguments)
    }

    fn add_some(&self, part: &Part<'_>, folder: &str) -> Result<()> {
        let files = part.files.iter().enumerate();
        let unwanted = files.filter(|(_, (_, is_wanted))| !is_wanted);
        let unwanted: Vec<usize> = unwanted.map(|(index, _)| index).collect();
        let torrent = BASE64_STANDARD.encode(part.torrent);
        let arguments = json!({"metainfo": torrent, "files-unwanted": unwanted});
        self.add_one(arguments, folder).map_err(plain)
    }

    fn move_to(&self, hash: &str, folder: &str) -> Result<()> {
        let arguments = json!({"ids": [hash], "location": folder, "move": true});
        self.act("torrent-set-location", &arguments)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_logins() {
        assert_eq!(basic("user", "pass"), "Basic dXNlcjpwYXNz");
        assert_eq!(basic("a", ""), "Basic YTo=");
        assert_eq!(basic("a", "bc"), "Basic YTpiYw==");
    }

    #[test]
    fn knows_how_a_torrent_is_doing() {
        let state = |status, rate_download, percent_done, error| {
            let info = Info {
                status,
                rate_download,
                percent_done,
                error,
                ..Info::default()
            };
            info.state()
        };
        assert_eq!(state(4, 100, 0.5, 1), State::Downloading);
        assert_eq!(state(4, 0, 0.5, 0), State::Stalled);
        assert_eq!(state(0, 0, 1.0, 0), State::Completed);
        assert_eq!(state(6, 0, 1.0, 3), State::Error);
    }
}
