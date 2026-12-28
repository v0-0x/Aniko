//! Torrents played from here by devices that can't do it themselves, like a
//! TV with Aniko: one at a time, apart from what's played on this computer.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use super::lock;
use crate::server::random_key;
use crate::server::transcode::{Input, Probe, probe};
use crate::settings::TranscodeSettings;
use crate::torrents::serve::Served;
use crate::torrents::stream::{Reader, Status, Streamer, Wanted};
use crate::util::Result;

/// One that nobody read for this long is given up.
const IDLE: Duration = Duration::from_secs(20 * 60);

/// How long what's in it may take to be found out: its start has to come
/// from others first.
const PROBE_TIMEOUT: Duration = Duration::from_secs(90);

pub struct Streaming {
    streamer: Arc<Streamer>,
    /// Held while one is opened.
    opening: Mutex<()>,
    playing: Mutex<Option<Arc<Streamed>>>,
}

/// A torrent's file that a device plays.
pub struct Streamed {
    pub id: String,
    /// The only device that gets it.
    owner: String,
    pub name: String,
    pub size: u64,
    /// The streamer's address of it.
    url: String,
    streamer: Arc<Streamer>,
    /// For ffmpeg to read it.
    served: Served,
    probe: OnceLock<Probe>,
    used: Mutex<Instant>,
}

/// It's being read for as long as this is there.
pub struct Reading(Arc<Streamed>);

impl Drop for Reading {
    fn drop(&mut self) {
        self.0.touch();
    }
}

impl Streaming {
    pub fn new(dir: PathBuf) -> Self {
        Self {
            streamer: Arc::new(Streamer::new(dir)),
            opening: Mutex::default(),
            playing: Mutex::default(),
        }
    }

    /// Starts a torrent's episode for a device. What was played before ends,
    /// unless it's the same.
    pub fn open(&self, owner: &str, magnet: &str, episode: i32) -> Result<Arc<Streamed>> {
        let _one_at_a_time = lock(&self.opening);
        let wanted = Wanted {
            episode,
            ..Wanted::default()
        };
        let opened = self.streamer.open(|| Ok(magnet.to_owned()), &wanted)?;
        let mut playing = lock(&self.playing);
        let same = playing.as_ref();
        if let Some(same) = same.filter(|s| s.url == opened.url && s.owner == owner) {
            same.touch();
            return Ok(Arc::clone(same));
        }
        let streamed = Arc::new(Streamed {
            id: random_key()?,
            owner: owner.to_owned(),
            served: self.streamer.serve(&opened.url)?,
            streamer: Arc::clone(&self.streamer),
            name: opened.name,
            size: opened.size,
            url: opened.url,
            probe: OnceLock::new(),
            used: Mutex::new(Instant::now()),
        });
        *playing = Some(Arc::clone(&streamed));
        Ok(streamed)
    }

    /// What a device plays, if it's this.
    pub fn get(&self, id: &str, owner: &str) -> Option<Arc<Streamed>> {
        let playing = lock(&self.playing);
        let streamed = playing.as_ref()?;
        if streamed.id != id || streamed.owner != owner {
            return None;
        }
        streamed.touch();
        Some(Arc::clone(streamed))
    }

    /// A device got something made of what it plays.
    pub fn touch(&self, owner: &str) {
        let playing = lock(&self.playing);
        if let Some(streamed) = playing.as_ref().filter(|s| s.owner == owner) {
            streamed.touch();
        }
    }

    pub fn stop(&self) {
        *lock(&self.playing) = None;
        self.streamer.stop();
    }

    /// The device may be gone without having said so.
    pub fn forget_idle(&self) {
        let is_idle = lock(&self.playing).as_ref().is_some_and(|streamed| {
            Arc::strong_count(streamed) == 1 && lock(&streamed.used).elapsed() > IDLE
        });
        if is_idle {
            self.stop();
        }
    }
}

impl Streamed {
    fn touch(&self) {
        *lock(&self.used) = Instant::now();
    }

    /// Reads it from the start, as it comes. `None` when another took its
    /// place.
    pub fn read(self: &Arc<Self>) -> Option<(Reader, Reading)> {
        let reader = self.streamer.reader(&self.url)?;
        Some((reader, Reading(Arc::clone(self))))
    }

    pub fn status(&self) -> Status {
        self.streamer.status().unwrap_or_default()
    }

    pub fn input(&self) -> Input {
        Input::file(self.served.address())
    }

    pub fn probe(&self, settings: &TranscodeSettings) -> Result<Probe> {
        if let Some(known) = self.probe.get() {
            return Ok(known.clone());
        }
        let found = Probe {
            size: self.size,
            ..probe(settings, &self.input(), PROBE_TIMEOUT)?
        };
        Ok(self.probe.get_or_init(|| found).clone())
    }
}
