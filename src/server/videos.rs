//! What's being played in browsers: each video gets a key, under which its
//! file, its tracks and what's made of them are asked for.

use std::collections::VecDeque;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tempfile::TempDir;

use super::keys::random_key;
use super::proxy;
use super::transcode::{self, Caps, How, Input, Method, Part, Plan, Probe};
use super::{Server, guard};
use crate::aniskip::{self, Skip};
use crate::backend::Backend;
use crate::history::Source;
use crate::online::Via;
use crate::player::tracker::Tracker;
use crate::player::tracks::{self, SubChoice, Track};
use crate::player::{Play, Request, TorrentPlay, TrackKind, delay_key};
use crate::playlists;
use crate::providers::TorrentResult;
use crate::settings::StreamMode;
use crate::torrents::stream::Streamer;
use crate::util::{Error, Result, unix_now};

/// How many videos are remembered: players that are paused come back to
/// theirs.
const KEEP: usize = 24;

/// How long what's in a stream may take to be found out: a torrent's parts
/// have to come first.
const PROBE_TIMEOUT: Duration = Duration::from_secs(90);

/// How long after a browser's last word a torrent goes on: a player that's
/// paused may say nothing.
const TORRENT_IDLE: Duration = Duration::from_secs(10 * 60);
const TORRENT_CHECK: Duration = Duration::from_secs(30);

/// Something to play, as the page asks for it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Wanted {
    Episode {
        id: i64,
        episode: i32,
    },
    Online {
        id: i64,
        episode: i32,
        provider: String,
        mode: StreamMode,
    },
    Torrent {
        id: i64,
        episode: i32,
        result: Box<TorrentResult>,
        #[serde(default)]
        episodes: Vec<i32>,
    },
    File {
        path: String,
    },
    Listed {
        playlist: String,
        index: usize,
    },
}

impl Wanted {
    pub fn into_play(self, backend: &Backend) -> Result<Play> {
        Ok(match self {
            Self::Episode { id, episode } => Play::Episode(id, episode),
            Self::Online {
                id,
                episode,
                provider,
                mode,
            } => Play::Online(id, episode, Via { provider, mode }),
            Self::Torrent {
                id,
                episode,
                result,
                episodes,
            } => {
                let torrent = TorrentPlay {
                    result: *result,
                    episodes,
                };
                Play::Torrent(id, episode, Box::new(torrent))
            }
            Self::File { path } => {
                // Only the library's files can be asked for.
                let files = backend.files();
                let file = files.find(Path::new(&path));
                let file = file.ok_or_else(|| Error::new("That file isn't in the library."))?;
                Play::File(file.path.clone())
            }
            Self::Listed { playlist, index } => {
                let list = playlists::all(&backend.db);
                let list = list.into_iter().find(|list| list.id == playlist);
                let list = list.ok_or_else(|| Error::new("The playlist is gone."))?;
                Play::Listed(Arc::new(list), index)
            }
        })
    }

    pub fn of(play: &Play) -> Self {
        match play {
            Play::Once(play, _) => Self::of(play),
            Play::Episode(id, episode) => Self::Episode {
                id: *id,
                episode: *episode,
            },
            Play::Online(id, episode, via) => Self::Online {
                id: *id,
                episode: *episode,
                provider: via.provider.clone(),
                mode: via.mode,
            },
            Play::Torrent(id, episode, torrent) => Self::Torrent {
                id: *id,
                episode: *episode,
                result: Box::new(torrent.result.clone()),
                episodes: torrent.episodes.clone(),
            },
            Play::File(path) => Self::File {
                path: path.to_string_lossy().into_owned(),
            },
            Play::Listed(list, index) => Self::Listed {
                playlist: list.id.clone(),
                index: *index,
            },
        }
    }
}

/// Where a video comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum From {
    File,
    /// A file on another computer at home.
    Shared,
    Torrent,
    /// `true` for a list of parts.
    Web(bool),
}

/// A video a browser plays.
pub struct Video {
    pub key: String,
    pub request: Request,
    pub from: From,
    /// The player is mpv itself: it reads the video as it is, and says what's
    /// in it.
    is_native: bool,
    /// The tracks it found.
    found: Mutex<Vec<Track>>,
    probe: OnceLock<Probe>,
    tracker: Mutex<Tracker>,
    /// Until they're asked for, none.
    fonts: Mutex<Option<Arc<Fonts>>>,
    /// When something of it was asked for last, and how many read it now.
    used: Mutex<Instant>,
    readers: AtomicUsize,
}

/// The fonts from a video, in files that go with it.
pub struct Fonts {
    pub dir: TempDir,
    pub names: Vec<String>,
}

/// Its file is being read for as long as this is there.
pub struct Reading(Arc<Video>);

impl Reading {
    pub fn of(video: &Arc<Video>) -> Self {
        video.readers.fetch_add(1, Ordering::Relaxed);
        Self(Arc::clone(video))
    }
}

impl Drop for Reading {
    fn drop(&mut self) {
        *lock(&self.0.used) = Instant::now();
        self.0.readers.fetch_sub(1, Ordering::Relaxed);
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What a player did.
#[derive(Debug, Deserialize)]
#[serde(default)]
pub struct Progress {
    position: f64,
    duration: f64,
    /// It stopped: the place is kept even if it was just now.
    is_stopped: bool,
    has_ended: bool,
}

impl Default for Progress {
    fn default() -> Self {
        Self {
            position: 0.0,
            duration: 0.0,
            is_stopped: true,
            has_ended: false,
        }
    }
}

/// What a player says later, as Sabiko wasn't there or doesn't know its video
/// any more.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Late {
    id: i64,
    episode: i32,
    position: f64,
    duration: f64,
    is_online: bool,
    /// How long ago that was, in seconds: its clock may be another.
    ago: i64,
}

impl Late {
    /// Does what it means for the list and the history, unless something
    /// newer is known.
    pub fn keep(&self, backend: &Arc<Backend>) -> Result<()> {
        let (position, duration) = (self.position.min(self.duration), self.duration);
        if self.episode <= 0 || duration <= 0.0 {
            return Ok(());
        }
        let source = if self.is_online {
            Source::Online
        } else {
            Source::Local
        };
        let episode = (self.id, self.episode);
        let at = unix_now().saturating_sub(self.ago.max(0));
        let saved = backend
            .history
            .save_late(episode, position, duration, source, at)?;
        let Some(entry) = saved else {
            return Ok(());
        };
        backend.sharing.watched(backend, &entry);
        let threshold = backend.settings().playback.completion_threshold;
        let due = Tracker::default().at(Instant::now(), position, duration, threshold);
        if due.finished {
            backend.finished_episode(self.id, self.episode);
        } else if due.started {
            backend.started_watching(self.id);
        }
        backend.changed();
        Ok(())
    }
}

/// The videos that were asked for last.
#[derive(Default)]
pub struct Videos(Mutex<VecDeque<Arc<Video>>>);

impl Videos {
    fn add(&self, request: Request, is_native: bool) -> Result<Arc<Video>> {
        let url = &request.stream.url;
        let from = if url.starts_with(crate::torrents::stream::PROTOCOL) {
            From::Torrent
        } else if request.is_shared() {
            From::Shared
        } else if url.starts_with("http") {
            From::Web(proxy::is_list(&request.stream)?)
        } else {
            From::File
        };
        let video = Arc::new(Video {
            key: random_key()?,
            request,
            from,
            is_native,
            found: Mutex::default(),
            probe: OnceLock::new(),
            tracker: Mutex::default(),
            fonts: Mutex::default(),
            used: Mutex::new(Instant::now()),
            readers: AtomicUsize::default(),
        });
        let mut videos = lock(&self.0);
        videos.push_back(Arc::clone(&video));
        while videos.len() > KEEP {
            videos.pop_front();
        }
        Ok(video)
    }

    pub fn get(&self, key: &str) -> Option<Arc<Video>> {
        let mut videos = lock(&self.0);
        let place = videos.iter().position(|video| video.key == key)?;
        let video = videos.remove(place)?;
        *lock(&video.used) = Instant::now();
        videos.push_back(Arc::clone(&video));
        Some(video)
    }

    /// Whether a browser plays what's at an address, or asked for something
    /// of it this short a time ago.
    fn is_played(&self, address: &str, idle: Duration) -> bool {
        let videos = lock(&self.0);
        let mut of_it = videos.iter().filter(|video| video.path() == address);
        of_it.any(|video| {
            video.readers.load(Ordering::Relaxed) > 0 || lock(&video.used).elapsed() < idle
        })
    }
}

impl Video {
    pub fn path(&self) -> &str {
        &self.request.stream.url
    }

    /// What ffmpeg reads. What isn't a file, it asks this server for.
    pub fn input(&self, backend: &Backend) -> Input {
        if self.from == From::File {
            return Input::file(self.path());
        }
        let port = backend.server.address().map_or(0, |address| address.port());
        let key = backend.server.key();
        let header = key.map(|key| (guard::KEY.to_owned(), key.to_owned()));
        Input {
            address: format!("http://127.0.0.1:{port}/api/video/{}/file", self.key),
            headers: header.into_iter().collect(),
        }
    }

    pub fn probe(&self, backend: &Backend) -> Result<&Probe> {
        if let Some(probe) = self.probe.get() {
            return Ok(probe);
        }
        let settings = &backend.settings().transcode;
        let probe = match self.from {
            From::File => transcode::probe_file(&backend.db, settings, self.path()),
            _ => transcode::probe(settings, &self.input(backend), PROBE_TIMEOUT),
        }?;
        Ok(self.probe.get_or_init(|| probe))
    }

    /// How ffmpeg makes what the player asks for.
    pub fn plan(&self, backend: &Backend, how: &How, in_parts: bool) -> Result<Plan> {
        how.plan(
            &backend.settings().transcode,
            self.probe(backend)?,
            in_parts,
        )
    }

    /// Where the player starts when it asks for `at`, and how.
    pub fn start(&self, backend: &Backend, plan: Plan, at: f64) -> (f64, Plan) {
        let settings = &backend.settings().transcode;
        let clock = self.probe(backend).map_or(0.0, |probe| probe.clock);
        transcode::start(settings, plan, &self.input(backend), clock, at)
    }

    /// Its tracks with mpv's numbers: from 1, each kind on its own. Files
    /// next to it come after what's in it.
    fn tracks(&self, probe: Option<&Probe>) -> Vec<Track> {
        let track = |kind, id: usize, stream: &transcode::Stream| Track {
            id: id as i64 + 1,
            kind,
            lang: stream.lang.clone(),
            title: stream.title.clone(),
            codec: stream.codec.clone(),
            channels: stream.channels,
            forced: stream.is_forced,
            selected: stream.is_default,
        };
        let (audio, subtitles) = probe.map_or((&[][..], &[][..]), |p| (&*p.audio, &*p.subtitles));
        let audio = audio.iter().enumerate();
        let own = subtitles.iter().enumerate();
        let mut all: Vec<Track> = audio.map(|(i, s)| track(TrackKind::Audio, i, s)).collect();
        all.extend(own.map(|(i, s)| track(TrackKind::Sub, i, s)));
        for (index, (name, lang)) in self.others().into_iter().enumerate() {
            let extension = name.rsplit_once('.').map_or("", |(_, e)| e);
            all.push(Track {
                id: (subtitles.len() + index) as i64 + 1,
                kind: TrackKind::Sub,
                codec: extension.to_lowercase(),
                channels: 0,
                title: if lang.is_empty() { name } else { String::new() },
                lang,
                forced: false,
                selected: false,
            });
        }
        all
    }

    /// The names and languages of subtitles that aren't in it.
    fn others(&self) -> Vec<(String, String)> {
        if self.from == From::File {
            let files = transcode::external_subtitles(Path::new(self.path()));
            return files.into_iter().map(|f| (f.name, f.lang)).collect();
        }
        if self.from == From::Shared {
            let copies = self.request.subtitles.iter();
            let names = copies.filter_map(|path| path.file_name());
            return names
                .map(|name| (name.to_string_lossy().into_owned(), String::new()))
                .collect();
        }
        let url = &self.request.stream.subtitles;
        if url.is_empty() {
            return Vec::new();
        }
        let path = url.split(['?', '#']).next().unwrap_or("");
        let is_styled = path.ends_with(".ass") || path.ends_with(".ssa");
        let name = if is_styled {
            "online.ass"
        } else {
            "online.vtt"
        };
        vec![(name.to_owned(), "eng".to_owned())]
    }

    /// Subtitles by their number: as they're written if they're styled and
    /// that's wanted, otherwise as WebVTT. Of those in it, there may only be
    /// what's around `at` seconds by now.
    pub fn subtitles(
        &self,
        backend: &Backend,
        id: usize,
        is_styled: bool,
        at: f64,
    ) -> Result<Part> {
        let settings = &backend.settings().transcode;
        let index = id.checked_sub(1).ok_or_else(no_subtitles)?;
        let own = match self.from {
            // mpv has those that are in it.
            _ if self.is_native => 0,
            // Finding out would take longer than playing it.
            From::Web(_) if self.probe.get().is_none() => 0,
            _ => self.probe(backend)?.subtitles.len(),
        };
        if index < own {
            let track = transcode::Track::new(self.input(backend), index, is_styled);
            return backend.server.embedded.at(settings, track, at);
        }
        let others = self.others();
        let (name, _) = others.get(index - own).ok_or_else(no_subtitles)?;
        let text = match self.from {
            From::File => transcode::external_file(Path::new(self.path()), name)?,
            From::Shared => {
                let copy = self.request.subtitles.get(index - own);
                transcode::read_subtitles(copy.ok_or_else(no_subtitles)?)?
            }
            _ => proxy::text(&self.request.stream, &self.request.stream.subtitles)?,
        };
        let text = if is_styled {
            text
        } else {
            transcode::to_vtt(&text)
        };
        Ok(Part {
            text,
            from: 0.0,
            has_more: false,
        })
    }

    /// The fonts in it, for its subtitles.
    pub fn fonts(&self, backend: &Backend) -> Result<Arc<Fonts>> {
        let mut known = lock(&self.fonts);
        if let Some(fonts) = &*known {
            return Ok(Arc::clone(fonts));
        }
        let dir = backend.server.make_fonts_dir()?;
        let names = if self.probe(backend)?.has_fonts {
            let settings = &backend.settings().transcode;
            transcode::fonts(settings, &self.input(backend), dir.path())?
        } else {
            Vec::new()
        };
        let fonts = Arc::new(Fonts { dir, names });
        *known = Some(Arc::clone(&fonts));
        Ok(fonts)
    }

    /// The tracks to play, by what's remembered for the anime and preferred.
    pub fn choice(&self, backend: &Backend, tracks: &[Track]) -> tracks::Choice {
        tracks::choose_for(backend, &self.request, tracks)
    }

    /// Keeps the tracks mpv found, and says which to play.
    pub fn found(&self, backend: &Backend, tracks: Vec<Track>) -> Value {
        let choice = self.choice(backend, &tracks);
        // Without a wish it's the one mpv chose.
        let selected = |kind| {
            let mut of_kind = tracks.iter().filter(|track| track.kind == kind);
            of_kind.find(|track| track.selected).map(|track| track.id)
        };
        let sub = match choice.sub {
            Some(SubChoice::Track(id)) => Some(id),
            Some(SubChoice::Off) => None,
            None => selected(TrackKind::Sub),
        };
        let shown: Vec<Value> = tracks
            .iter()
            .map(|track| {
                let pictures = ["hdmv_pgs_subtitle", "dvd_subtitle", "dvb_subtitle"];
                describe_track(track, pictures.contains(&track.codec.as_str()))
            })
            .collect();
        let audio = choice.audio.or_else(|| selected(TrackKind::Audio));
        *lock(&self.found) = tracks;
        json!({"tracks": shown, "audio": audio, "sub": sub})
    }

    /// Remembers a track chosen by hand for the anime's next episodes.
    pub fn remember(&self, backend: &Backend, kind: TrackKind, id: Option<i64>) -> Result<()> {
        let Some(media) = &self.request.media else {
            return Ok(());
        };
        if !backend.settings().playback.remember_tracks {
            return Ok(());
        }
        let tracks = if self.is_native {
            lock(&self.found).clone()
        } else {
            self.tracks(self.probe.get())
        };
        let prefs = backend.tracks.get(media.id).with_choice(&tracks, kind, id);
        backend.tracks.save(media.id, &prefs)
    }

    pub fn skips(&self, backend: &Backend, length: f64) -> Vec<Skip> {
        let mal_id = self.request.media.as_ref().and_then(|m| m.id_mal);
        match (mal_id, self.request.tracked()) {
            (Some(mal_id), Some((_, episode))) if length > 0.0 => {
                aniskip::fetch(&backend.db, mal_id, episode, length)
            }
            _ => Vec::new(),
        }
    }

    /// Does what playing this far means for the list and the history.
    pub fn progressed(&self, backend: &Arc<Backend>, progress: &Progress) -> Result<()> {
        let Some((id, episode)) = self.request.tracked() else {
            return Ok(());
        };
        let (position, duration) = (progress.position, progress.duration);
        if !position.is_finite() || !duration.is_finite() || duration <= 0.0 {
            return Ok(());
        }
        let threshold = backend.settings().playback.completion_threshold;
        let mut tracker = lock(&self.tracker);
        let due = tracker.at(Instant::now(), position, duration, threshold);
        let has_ended = progress.has_ended && tracker.ended();
        drop(tracker);
        if due.started {
            backend.started_watching(id);
        }
        if due.finished || has_ended {
            backend.finished_episode(id, episode);
        }
        if due.save_position || progress.is_stopped || progress.has_ended {
            let position = if progress.has_ended {
                duration
            } else {
                position.min(duration)
            };
            let source = self.request.source;
            backend.save_position((id, episode), position, duration, source);
        }
        if progress.is_stopped || progress.has_ended {
            backend.changed();
        }
        Ok(())
    }

    /// Everything the player needs to know.
    pub fn describe(&self, backend: &Backend, caps: &str) -> Value {
        let settings = backend.settings();
        let request = &self.request;
        // What's online is played without looking into it first: that would
        // be another wait, and mostly for nothing.
        let probed = match self.from {
            From::Web(_) => None,
            _ if self.is_native => None,
            _ => Some(self.probe(backend)),
        };
        let (probe, trouble) = match probed {
            Some(Ok(probe)) => (Some(probe), None),
            Some(Err(e)) => (None, Some(e.0)),
            None => (None, None),
        };
        let tracks = self.tracks(probe);
        let choice = self.choice(backend, &tracks);
        let audio = choice
            .audio
            .map_or(0, |id| usize::try_from(id - 1).unwrap_or(0));
        let (method, reason) = match probe {
            Some(probe) => {
                let mode = settings.transcode.mode;
                let (method, why) = transcode::decide(probe, mode, audio, &Caps::parse(caps));
                (method, why)
            }
            None => (Method::Direct, trouble.unwrap_or_default()),
        };
        let own_subtitles = probe.map_or(&[][..], |p| &*p.subtitles);
        let tracks: Vec<Value> = tracks
            .iter()
            .map(|track| {
                let own = usize::try_from(track.id - 1).ok();
                let own = own.and_then(|i| own_subtitles.get(i));
                describe_track(track, own.is_some_and(transcode::Stream::is_picture))
            })
            .collect();
        let sub = match choice.sub {
            Some(SubChoice::Track(id)) => Some(id),
            _ => None,
        };
        let media = request.media.as_ref();
        let delay = media.and_then(|m| backend.db.get_kv::<f64>(&delay_key(m.id)));
        let language = settings.ui.title_language;
        json!({
            "key": self.key,
            "media": media.map(|m| json!({
                "id": m.id,
                "title": m.title(language),
                "cover": m.cover(),
            })),
            "episode": request.episode,
            "title": request.title,
            "start": request.start,
            "from": match self.from {
                From::File => "file",
                From::Shared => "shared",
                From::Torrent => "torrent",
                From::Web(true) => "list",
                From::Web(false) => "web",
            },
            "sources": request.sources.iter().map(|s| &s.name).collect::<Vec<_>>(),
            "source": request.sources.iter().position(|s| *s == request.stream),
            "provider": request.via.provider,
            "mode": request.via.mode,
            "method": method,
            "reason": reason,
            "duration": probe.map_or(0.0, |p| p.duration),
            "video": probe.and_then(|p| p.video.first()).map(|v| json!({
                "format": v.format(), "width": v.width, "height": v.height,
            })),
            "hasFonts": probe.is_some_and(|p| p.has_fonts),
            "tracks": tracks,
            "audio": choice.audio,
            "sub": sub,
            "delay": delay.unwrap_or(0.0),
            "previous": request.previous.as_ref().map(Wanted::of),
            "next": request.next.as_ref().map(|next| json!({
                "play": Wanted::of(&next.play),
                "title": next.title,
                "detail": next.detail,
                "image": next.image,
            })),
        })
    }
}

fn describe_track(track: &Track, is_picture: bool) -> Value {
    let is_sub = track.kind == TrackKind::Sub;
    json!({
        "id": track.id,
        "kind": track.kind,
        "label": track.label(),
        "lang": track.lang,
        "isPicture": is_sub && is_picture,
        "isStyled": is_sub && matches!(track.codec.as_str(), "ass" | "ssa"),
    })
}

fn no_subtitles() -> Error {
    Error::new("The video doesn't have these subtitles.")
}

impl Server {
    /// Gives a video that's to be played a key.
    pub fn open_video(
        &self,
        backend: &Arc<Backend>,
        request: Request,
        is_native: bool,
    ) -> Result<Arc<Video>> {
        let video = self.videos.add(request, is_native)?;
        if video.from == From::Torrent {
            end_unused(backend, video.path().to_owned());
        }
        Ok(video)
    }

    /// The video a key is for.
    pub fn video(&self, key: &str) -> Option<Arc<Video>> {
        self.videos.get(key)
    }

    /// Whether a file is played, or was this short a time ago.
    pub fn plays_file(&self, path: &Path, idle: Duration) -> bool {
        self.videos.is_played(&path.to_string_lossy(), idle)
    }

    /// Whether a browser plays the torrent that's downloaded.
    pub fn plays_torrent(&self, streamer: &Streamer) -> bool {
        let videos: Vec<_> = lock(&self.videos.0).iter().cloned().collect();
        videos.iter().any(|video| {
            let path = video.path();
            streamer.plays(path).is_some() && self.videos.is_played(path, TORRENT_IDLE)
        })
    }
}

/// Stops a torrent once no browser plays it any more, nor anything else:
/// browsers don't say when they're closed.
fn end_unused(backend: &Arc<Backend>, address: String) {
    let backend = Arc::downgrade(backend);
    thread::spawn(move || {
        loop {
            thread::sleep(TORRENT_CHECK);
            let Some(b) = backend.upgrade() else { return };
            match b.torrents.streamer.plays(&address) {
                // Another took its place.
                None => return,
                Some(is_read) if is_read || b.server.videos.is_played(&address, TORRENT_IDLE) => {}
                Some(_) => return b.torrents.streamer.stop(),
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::Source;
    use crate::online::Stream;

    #[test]
    fn asks_for_what_can_be_played() {
        let json = r#"{"kind":"online","id":5,"episode":2,"provider":"ani-cli","mode":"dub"}"#;
        let wanted: Wanted = serde_json::from_str(json).unwrap();
        assert_eq!(serde_json::to_string(&wanted).unwrap(), json);
        let Wanted::Online { provider, mode, .. } = wanted.clone() else {
            panic!("{wanted:?}");
        };
        let via = Via { provider, mode };
        assert_eq!(Wanted::of(&Play::Online(5, 2, via)), wanted);
    }

    fn request(address: &str) -> Request {
        Request {
            media: None,
            episode: 0,
            title: String::new(),
            source: Source::Online,
            stream: Stream {
                url: address.to_owned(),
                ..Stream::default()
            },
            sources: Vec::new(),
            subtitles: Vec::new(),
            start: 0.0,
            via: Via {
                provider: String::new(),
                mode: StreamMode::Sub,
            },
            torrent: None,
            previous: None,
            next: None,
            is_elsewhere: false,
        }
    }

    #[test]
    fn knows_what_browsers_play() {
        let videos = Videos::default();
        let address = "torrent://ab/1";
        let video = videos.add(request(address), false).unwrap();
        assert!(video.from == From::Torrent && videos.is_played(address, TORRENT_IDLE));
        assert!(!videos.is_played("torrent://ab/2", TORRENT_IDLE));
        assert!(!videos.is_played(address, Duration::ZERO));
        // A paused player's request stays open, and says nothing.
        let reading = Reading::of(&video);
        assert!(videos.is_played(address, Duration::ZERO));
        drop(reading);
        assert!(!videos.is_played(address, Duration::ZERO));
    }
}
