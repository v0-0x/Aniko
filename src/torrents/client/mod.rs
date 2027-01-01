//! The program that downloads torrents: qBittorrent or Transmission, through
//! its web interface.

mod qbittorrent;
mod transmission;

use std::fmt;

use serde::{Deserialize, Serialize};

use self::qbittorrent::Qbittorrent;
use self::transmission::Transmission;
use super::files::File;
use crate::settings::{Settings, TorrentClientConfig, TorrentClientKind};

/// A torrent as its client has it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Torrent {
    pub hash: String,
    pub name: String,
    pub size: i64,
    /// 0 to 1.
    pub progress: f32,
    /// Bytes per second.
    pub down_speed: i64,
    pub up_speed: i64,
    pub seconds_left: Option<i64>,
    pub state: State,
    pub seeds: i64,
    pub peers: i64,
    /// Its file, or its folder of them.
    pub path: String,
    pub ratio: f64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    #[default]
    Queued,
    /// Still finding out what's in it.
    Metadata,
    Downloading,
    /// Downloading, but nobody sends anything.
    Stalled,
    Checking,
    Paused,
    Seeding,
    Completed,
    Error,
}

impl State {
    /// Whether it's still to be downloaded, and not paused.
    pub fn is_active(self) -> bool {
        matches!(
            self,
            Self::Queued | Self::Metadata | Self::Downloading | Self::Stalled
        )
    }

    pub fn is_paused(self) -> bool {
        matches!(self, Self::Paused | Self::Completed)
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Queued => "Queued",
            Self::Metadata => "Metadata",
            Self::Downloading => "Downloading",
            Self::Stalled => "Stalled",
            Self::Checking => "Checking",
            Self::Paused => "Paused",
            Self::Seeding => "Seeding",
            Self::Completed => "Completed",
            Self::Error => "Error",
        }
    }
}

/// Why a client couldn't do something.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClientError {
    /// It doesn't answer: it isn't running, or its web interface is off.
    Unreachable(String),
    /// It runs, but doesn't take the login from the settings.
    Refused(String),
    Other(String),
}

impl fmt::Display for ClientError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (Self::Unreachable(text) | Self::Refused(text) | Self::Other(text)) = self;
        f.write_str(text)
    }
}

impl From<ClientError> for crate::util::Error {
    fn from(e: ClientError) -> Self {
        Self::new(e.to_string())
    }
}

type Result<T, E = ClientError> = std::result::Result<T, E>;

pub trait TorrentClient: Send + Sync {
    fn version(&self) -> Result<String>;
    fn list(&self) -> Result<Vec<Torrent>>;
    /// Adds magnet links or links to .torrent files. Those it has already
    /// are fine too.
    fn add(&self, links: &[String], folder: &str) -> Result<()>;
    fn pause(&self, hash: &str) -> Result<()>;
    fn resume(&self, hash: &str) -> Result<()>;
    fn remove(&self, hash: &str, with_files: bool) -> Result<()>;

    /// Adds a torrent, and has only some of its files downloaded.
    fn add_some(&self, _part: &Part<'_>, _folder: &str) -> Result<()> {
        Err(cannot("choose a torrent's files"))
    }

    /// Moves a torrent's files to another folder, from where it goes on with
    /// them. It may take a while after this is done.
    fn move_to(&self, _hash: &str, _folder: &str) -> Result<()> {
        Err(cannot("move torrents"))
    }
}

/// What's wanted of a torrent.
pub struct Part<'a> {
    pub hash: &'a str,
    /// Its .torrent file.
    pub torrent: &'a [u8],
    /// All of its files, and whether each is wanted.
    pub files: &'a [(File, bool)],
}

fn cannot(what: &str) -> ClientError {
    ClientError::Other(format!("This torrent client can't {what}."))
}

/// Whether something is one torrent's hash. Clients also take words that stand
/// for all they have.
pub fn is_hash(text: &str) -> bool {
    matches!(text.len(), 40 | 64) && text.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Why a torrent can't be followed.
pub fn no_hash(name: &str) -> ClientError {
    ClientError::Other(format!("{name}: its provider doesn't say its hash"))
}

/// The client the settings say, with how it's reached.
pub fn chosen(settings: &Settings) -> Option<(TorrentClientKind, &TorrentClientConfig)> {
    let config = match settings.torrent.default_client {
        TorrentClientKind::Qbittorrent => &settings.qbittorrent,
        TorrentClientKind::Transmission => &settings.transmission,
        TorrentClientKind::None => return None,
    };
    Some((settings.torrent.default_client, config))
}

pub fn connect(kind: TorrentClientKind, config: TorrentClientConfig) -> Box<dyn TorrentClient> {
    match kind {
        TorrentClientKind::Transmission => Box::new(Transmission::new(config)),
        _ => Box::new(Qbittorrent::new(config)),
    }
}

fn address(config: &TorrentClientConfig) -> String {
    let scheme = if config.use_https { "https" } else { "http" };
    let host = config.host.trim();
    let host = host.split_once("://").map_or(host, |(_, host)| host);
    let host = host.trim_end_matches('/');
    if config.port > 0 && !host.contains(':') {
        format!("{scheme}://{host}:{}", config.port)
    } else {
        format!("{scheme}://{host}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_a_hash_from_a_word_for_all() {
        assert!(is_hash(&"a1".repeat(20)) && is_hash(&"A1".repeat(32)));
        for odd in [
            "all",
            "",
            "recently-active",
            &"a1".repeat(21),
            &"g1".repeat(20),
        ] {
            assert!(!is_hash(odd), "{odd}");
        }
    }

    #[test]
    fn makes_the_address() {
        let config = |host: &str, port, use_https| TorrentClientConfig {
            host: host.into(),
            port,
            use_https,
            ..TorrentClientConfig::default()
        };
        for (config, expected) in [
            (config("127.0.0.1", 8081, false), "http://127.0.0.1:8081"),
            (config(" http://nas/ ", 80, false), "http://nas:80"),
            (config("nas:1234", 8081, true), "https://nas:1234"),
            (config("nas", 0, true), "https://nas"),
        ] {
            assert_eq!(address(&config), expected);
        }
    }
}
