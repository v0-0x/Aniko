//! Torrents another computer plays for this device, which can't itself: the
//! one that its downloads go to.

use std::time::Duration;

use serde::Deserialize;
use serde_json::json;

use super::call::{Call, SHORTLY};
use super::playing::{Playable, TORRENT};
use super::{Sharing, lock};
use crate::backend::Backend;
use crate::library::Host;
use crate::torrents::stream::Status;
use crate::util::{Error, Result};

/// The other computer first has to find out what's in it.
const PATIENCE: Duration = Duration::from_secs(100);

/// The one that was started last.
pub(super) struct Playing {
    /// The computer that plays it.
    host: String,
    id: String,
}

#[derive(Deserialize)]
struct Started {
    path: String,
}

/// How it's doing there, in bytes and bytes per second.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Progress {
    size: u64,
    done: u64,
    speed: u64,
    peers: usize,
}

impl From<Progress> for Status {
    fn from(there: Progress) -> Self {
        Self {
            progress: (there.done as f64 / there.size.max(1) as f64).min(1.0) as f32,
            speed: there.speed,
            peers: there.peers,
        }
    }
}

impl Sharing {
    /// Has the other computer play a torrent's episode.
    pub fn play_torrent_there(&self, b: &Backend, magnet: &str, episode: i32) -> Result<Playable> {
        let host = self.download_host(b)?.ok_or_else(|| {
            Error::new(
                "This device doesn't play torrents itself, but the computer its downloads go to \
                 can. Choose one in Settings › Devices & network.",
            )
        })?;
        let wish = json!({"magnet": magnet, "episode": episode});
        let call = Call::post("/api/peer/torrents/stream", &wish).within(PATIENCE);
        let started: Started = call.json(b, &host)?;
        let id = started.path.strip_prefix(TORRENT).unwrap_or_default();
        if id.is_empty()
            || !id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
        {
            return Err(Error(format!("{} answered something else.", host.name)));
        }
        let playable = self.playable(b, &Host::path(&host.id, &started.path))?;
        *lock(&self.torrent_there) = Some(Playing {
            host: host.id,
            id: id.to_owned(),
        });
        Ok(playable)
    }

    /// How the torrent that's played there is doing.
    pub fn torrent_there(&self, b: &Backend) -> Option<Status> {
        let (host, path) = {
            let playing = lock(&self.torrent_there);
            let Playing { host, id } = playing.as_ref()?;
            (host.clone(), format!("/api/peer/torrentstream/{id}"))
        };
        let target = self.target_if(&host, |peer| peer.known.shares).ok()?;
        let progress: Progress = Call::get(&path).within(SHORTLY).json(b, &target).ok()?;
        Some(progress.into())
    }
}
