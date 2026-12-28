//! Playing in an mpv with a window of its own, as the user has set it up.
//! Sabiko follows it through its socket: progress, tracks and skipping work
//! as in Sabiko's window.

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::{Value, json};

use super::recovery::{self, Cause, RECONNECT, Recovery, Remedy, Stop};
use super::request::{Request, prepare};
use super::tracker::Tracker;
use super::tracks::{self, SubChoice, Track, TrackKind, header_list, read_tracks};
use crate::aniskip::{self, Skip};
use crate::backend::{Backend, NoticeKind};
use crate::jobs::Task;
use crate::settings::Settings;
use crate::util::process::{Running, command, find_program};
use crate::util::socket::{self, Socket};
use crate::util::{Error, Result};

/// How long mpv gets until its socket is there.
const STARTS_WITHIN: Duration = Duration::from_secs(10);
/// Track changes this soon after a file is loaded are mpv's own, or Sabiko's.
const SETTLES_AFTER: Duration = Duration::from_millis(2500);
/// A track counts as chosen by hand once it stayed for this long.
const CHOSEN_AFTER: Duration = Duration::from_secs(1);

/// What's playing there.
#[derive(Debug, Clone)]
pub struct Now {
    pub request: Arc<Request>,
    pub position: f64,
    /// 0 until the file is loaded.
    pub duration: f64,
    pub paused: bool,
}

struct Playing {
    now: Now,
    commands: Socket,
}

/// The mpv that's running, if one is.
#[derive(Default)]
pub struct Outside {
    playing: Mutex<Option<Playing>>,
    /// How many times something was asked to be played there: only the last
    /// counts.
    asked: AtomicU64,
    /// Held by whoever plays: the one before gets to save where it stopped.
    turn: Mutex<()>,
    /// Why what was asked for last didn't play.
    trouble: Mutex<Option<String>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// How an mpv ended.
#[derive(Debug, Clone, PartialEq)]
enum End {
    /// It played all of the file.
    Finished,
    Closed,
    Stopped(Stop),
}

impl Outside {
    pub fn now(&self) -> Option<Now> {
        lock(&self.playing).as_ref().map(|p| p.now.clone())
    }

    pub fn trouble(&self) -> Option<String> {
        lock(&self.trouble).clone()
    }

    pub fn command(&self, command: Value) {
        if let Some(playing) = lock(&self.playing).as_mut() {
            send(&mut playing.commands, command);
        }
    }

    pub fn toggle_pause(&self) {
        self.command(json!(["cycle", "pause"]));
    }

    pub fn seek_by(&self, seconds: f64) {
        self.command(json!(["seek", seconds, "relative+exact"]));
    }

    pub fn stop(&self) {
        self.command(json!(["quit"]));
    }

    /// Stops it for something else, and gives that a number.
    pub fn give_way(&self) -> u64 {
        let number = self.asked.fetch_add(1, Ordering::SeqCst) + 1;
        self.stop();
        number
    }
}

/// Plays something there, instead of what's playing there now, and then what
/// comes after it if the settings say so.
pub fn play(backend: &Arc<Backend>, request: Request) {
    let backend = Arc::clone(backend);
    *lock(&backend.outside.trouble) = None;
    thread::spawn(move || {
        let outside = &backend.outside;
        let failed = |why| failed(&backend, why);
        let number = outside.give_way();
        let _turn = lock(&outside.turn);
        let is_wanted = || outside.asked.load(Ordering::SeqCst) == number;
        let mut recovery = Recovery::default();
        let mut next = Some(request);
        while let Some(request) = next.take().map(Arc::new) {
            if !is_wanted() {
                return;
            }
            match run(&backend, &request) {
                Ok(End::Stopped(stop)) => {
                    next = go_on(&backend, &request, stop, &mut recovery, is_wanted);
                }
                Ok(End::Finished) => {
                    recovery = Recovery::default();
                    let after = request.next.as_ref();
                    let after = after.filter(|n| n.starts_by_itself(&backend.settings().playback));
                    let prepared = after.map(|after| prepare(&backend, &after.play));
                    match prepared.transpose() {
                        Ok(request) => next = request,
                        Err(e) => failed(e.to_string()),
                    }
                }
                Ok(End::Closed) => {}
                Err(e) => failed(e.to_string()),
            }
        }
        if is_wanted() {
            backend.forget_torrent();
        }
    });
}

/// Tells the user, also in a browser that waits for it.
fn failed(backend: &Backend, why: String) {
    *lock(&backend.outside.trouble) = Some(why.clone());
    backend.notify(NoticeKind::Error, why);
}

/// What may help when it stopped before its end, as in Sabiko's window. Waits
/// for as long as that takes, unless something else is played by then.
fn go_on(
    backend: &Backend,
    request: &Request,
    stop: Stop,
    recovery: &mut Recovery,
    is_wanted: impl Fn() -> bool,
) -> Option<Request> {
    match recovery.remedy(&stop, request) {
        Remedy::Again(wait) => {
            backend.notify(NoticeKind::Info, "Connection lost. Trying again in mpv…");
            let stopped = Instant::now();
            while stopped.elapsed() < wait && is_wanted() {
                thread::sleep(Duration::from_millis(50));
            }
            Some(request.at(request.stream.clone(), stop.at))
        }
        Remedy::OtherSource => {
            let source = request.next_source()?;
            Some(request.at(source.clone(), stop.at))
        }
        Remedy::GiveUp => {
            let text = match stop.cause {
                Cause::EndedEarly => stop.reason,
                _ => format!("mpv couldn't play it: {}", stop.reason),
            };
            failed(backend, text);
            None
        }
    }
}

/// The arguments mpv is started with.
fn arguments(
    settings: &Settings,
    request: &Request,
    url: &str,
    title: &str,
    socket: &Path,
) -> Vec<String> {
    let playback = &settings.playback;
    let mut arguments = vec![
        format!("--input-ipc-server={}", socket.display()),
        "--force-window=immediate".to_owned(),
        "--keep-open=no".to_owned(),
        "--idle=no".to_owned(),
        format!("--force-media-title={title}"),
        format!("--start={:.2}", request.start),
        format!("--alang={}", playback.preferred_audio_lang),
        format!("--slang={}", playback.preferred_sub_lang),
    ];
    let stream = &request.stream;
    if !stream.referrer.is_empty() {
        arguments.push(format!("--referrer={}", stream.referrer));
    }
    if !stream.headers.is_empty() {
        let headers = header_list(&stream.headers);
        arguments.push(format!("--http-header-fields={headers}"));
    }
    // What's here, or served from here, can't be cut off.
    if !request.is_here() && (request.torrent.is_none() || request.is_shared()) {
        let options = RECONNECT.split(',');
        arguments.extend(options.map(|option| format!("--stream-lavf-o-append={option}")));
    }
    let subtitles = request.other_subtitles();
    arguments.extend(subtitles.map(|file| format!("--sub-file={file}")));
    if settings.mpv.fullscreen {
        arguments.push("--fs".to_owned());
    }
    arguments.extend(settings.mpv.extra_args.split_whitespace().map(String::from));
    arguments.extend(["--".to_owned(), url.to_owned()]);
    arguments
}

fn send(socket: &mut Socket, command: Value) {
    let mut line = json!({ "command": command }).to_string();
    line.push('\n');
    // It fails when mpv has just been closed: nothing is left to tell then.
    let _ = socket.write_all(line.as_bytes());
}

/// Plays one thing, and returns once its window is closed.
fn run(backend: &Arc<Backend>, request: &Arc<Request>) -> Result<End> {
    let settings = backend.settings();
    let program = find_program(&settings.mpv.path).ok_or_else(|| {
        Error::new(
            "mpv wasn't found. Install it, or set where it is in Settings › Players & conversion.",
        )
    })?;
    let dir = tempfile::Builder::new().prefix("sabiko-mpv").tempdir()?;
    let socket = socket::address(dir.path());
    let title = title(request, &settings);
    let torrent = request.torrent.as_ref();
    let served = torrent.map(|_| backend.torrents.streamer.serve(&request.stream.url));
    let served = served.transpose()?;
    let url = match &served {
        Some(served) => served.address(),
        None => request.stream.url.clone(),
    };
    let mut command = command(program);
    command
        .args(arguments(&settings, request, &url, &title, &socket))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let mut mpv =
        Running::start(&mut command).map_err(|e| Error(format!("mpv couldn't be started: {e}")))?;
    let connection = connect(&mut mpv, &socket)?;
    let now = Now {
        position: request.start,
        duration: 0.0,
        paused: false,
        request: Arc::clone(request),
    };
    let commands = connection.try_clone()?;
    *lock(&backend.outside.playing) = Some(Playing { now, commands });
    backend.redraw();
    let end = Follower::new(backend, Arc::clone(request)).follow(connection);
    *lock(&backend.outside.playing) = None;
    backend.changed();
    // Its window is closed, or its socket is: either way it's over.
    let asked = Instant::now();
    mpv.wait(|| asked.elapsed() > Duration::from_secs(3))?;
    Ok(end)
}

fn title(request: &Request, settings: &Settings) -> String {
    let Some(media) = &request.media else {
        return request.title.clone();
    };
    let anime = media.title(settings.ui.title_language);
    match request.episode {
        0 => format!("{anime} · {}", request.title),
        episode => format!("{anime} · Episode {episode}"),
    }
}

fn connect(mpv: &mut Running, address: &Path) -> Result<Socket> {
    let started = Instant::now();
    loop {
        if let Ok(connection) = socket::connect(address, None) {
            return Ok(connection);
        }
        if let Some(status) = mpv.child().try_wait()? {
            return Err(Error(format!(
                "mpv ended right away ({status}). Are its extra arguments right?"
            )));
        }
        if started.elapsed() > STARTS_WITHIN {
            mpv.wait(|| true)?;
            return Err(Error::new("mpv didn't answer."));
        }
        thread::sleep(Duration::from_millis(50));
    }
}

/// Something mpv tells by itself.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Event {
    event: String,
    name: String,
    data: Value,
    reason: String,
    file_error: String,
}

struct Follower<'a> {
    backend: &'a Arc<Backend>,
    request: Arc<Request>,
    tracker: Tracker,
    position: f64,
    duration: f64,
    /// The file's kind, as mpv names it.
    format: String,
    tracks: Vec<Track>,
    loaded_at: Option<Instant>,
    /// The tracks to play were chosen.
    has_chosen: bool,
    /// A track changed by hand, unless it changes again.
    picked: Option<(TrackKind, Option<i64>, Instant)>,
    finding_skips: Option<Task<Vec<Skip>>>,
    skips: Vec<Skip>,
    skipped: Vec<f64>,
}

impl<'a> Follower<'a> {
    fn new(backend: &'a Arc<Backend>, request: Arc<Request>) -> Self {
        Self {
            backend,
            position: request.start,
            request,
            tracker: Tracker::default(),
            duration: 0.0,
            format: String::new(),
            tracks: Vec::new(),
            loaded_at: None,
            has_chosen: false,
            picked: None,
            finding_skips: None,
            skips: Vec::new(),
            skipped: Vec::new(),
        }
    }

    fn follow(mut self, mut connection: Socket) -> End {
        let watched = [
            "time-pos",
            "duration",
            "file-format",
            "pause",
            "track-list",
            "aid",
            "sid",
        ];
        for (id, name) in watched.iter().enumerate() {
            send(&mut connection, json!(["observe_property", id + 1, name]));
        }
        let mut end = End::Closed;
        for line in BufReader::new(connection).lines().map_while(Result::ok) {
            let Ok(event) = serde_json::from_str::<Event>(&line) else {
                continue;
            };
            match event.event.as_str() {
                "file-loaded" => self.loaded_at = Some(Instant::now()),
                "end-file" => {
                    // Its tracks are gone, which isn't a choice.
                    self.picked = None;
                    match event.reason.as_str() {
                        "eof" => end = self.over(),
                        "error" => end = End::Stopped(self.broke(event.file_error)),
                        _ => {}
                    }
                }
                "property-change" => self.changed(&event.name, &event.data),
                _ => {}
            }
        }
        self.ended(&end);
        end
    }

    /// There's nothing more of it.
    fn over(&self) -> End {
        let end = recovery::End {
            request: &self.request,
            position: self.position,
            duration: self.duration,
            format: &self.format,
        };
        if end.is_early() {
            End::Stopped(Stop {
                reason: end.reason().to_owned(),
                at: self.position,
                cause: Cause::EndedEarly,
            })
        } else {
            End::Finished
        }
    }

    fn broke(&self, reason: String) -> Stop {
        Stop {
            reason,
            at: self.position,
            cause: match self.duration > 0.0 {
                true => Cause::Broke,
                false => Cause::NeverStarted,
            },
        }
    }

    fn changed(&mut self, name: &str, value: &Value) {
        let number = value.as_f64();
        match name {
            // Without a value, the file has just ended.
            "time-pos" => self.position = number.unwrap_or(self.position),
            "duration" => self.duration = number.unwrap_or(self.duration),
            // Like the others, it's gone before the end is told.
            "file-format" => {
                if let Some(format) = value.as_str() {
                    self.format = format.to_owned();
                }
            }
            "track-list" if value.is_array() => self.tracks = read_tracks(&value.to_string()),
            "aid" => self.track_changed(TrackKind::Audio, value.as_i64()),
            "sid" => self.track_changed(TrackKind::Sub, value.as_i64()),
            _ => {}
        }
        let is_paused = (name == "pause").then_some(value == &Value::Bool(true));
        if let Some(playing) = lock(&self.backend.outside.playing).as_mut() {
            let now = &mut playing.now;
            // Its clock shows only seconds.
            let is_new = now.position.floor() != self.position.floor() || is_paused.is_some();
            now.position = self.position;
            now.duration = self.duration;
            now.paused = is_paused.unwrap_or(now.paused);
            if is_new {
                self.backend.redraw();
            }
        }
        if is_paused == Some(true) {
            self.save_position();
        }
        if self.loaded_at.is_some() && !self.has_chosen && !self.tracks.is_empty() {
            self.has_chosen = true;
            self.choose_tracks();
        }
        if name == "time-pos" {
            self.keep_choice();
            self.track_progress();
            self.skip();
        }
    }

    fn track_changed(&mut self, kind: TrackKind, id: Option<i64>) {
        let is_settled = self
            .loaded_at
            .is_some_and(|at| at.elapsed() > SETTLES_AFTER);
        if is_settled {
            self.picked = Some((kind, id, Instant::now()));
        }
    }

    fn command(&self, command: Value) {
        self.backend.outside.command(command);
    }

    fn choose_tracks(&self) {
        let choice = tracks::choose_for(self.backend, &self.request, &self.tracks);
        if let Some(id) = choice.audio {
            self.command(json!(["set_property", "aid", id]));
        }
        match choice.sub {
            Some(SubChoice::Track(id)) => self.command(json!(["set_property", "sid", id])),
            Some(SubChoice::Off) => self.command(json!(["set_property", "sid", "no"])),
            None => {}
        }
    }

    /// Remembers a track changed by hand for the anime's next episodes.
    fn keep_choice(&mut self) {
        let is_chosen = |(.., at): &mut (_, _, Instant)| at.elapsed() > CHOSEN_AFTER;
        let Some((kind, id, _)) = self.picked.take_if(is_chosen) else {
            return;
        };
        let Some(media) = &self.request.media else {
            return;
        };
        if self.backend.settings().playback.remember_tracks {
            let store = &self.backend.tracks;
            let prefs = store.get(media.id).with_choice(&self.tracks, kind, id);
            if let Err(e) = store.save(media.id, &prefs) {
                crate::log!("tracks: {e}");
            }
        }
    }

    fn track_progress(&mut self) {
        let Some((id, episode)) = self.request.tracked() else {
            return;
        };
        let threshold = self.backend.settings().playback.completion_threshold;
        let due = (self.tracker).at(Instant::now(), self.position, self.duration, threshold);
        if due.started {
            self.backend.started_watching(id);
        }
        if due.finished {
            self.backend.finished_episode(id, episode);
        }
        if due.save_position {
            self.save_position();
        }
    }

    fn save_position(&self) {
        if let Some(episode) = self.request.tracked()
            && self.duration > 0.0
        {
            let (at, length) = (self.position, self.duration);
            self.backend
                .save_position(episode, at, length, self.request.source);
        }
    }

    fn skip(&mut self) {
        let Some((_, episode)) = self.request.tracked() else {
            return;
        };
        if self.finding_skips.is_none() && self.duration > 0.0 {
            let mal_id = self.request.media.as_ref().and_then(|m| m.id_mal);
            let length = self.duration;
            self.finding_skips = Some(self.backend.run(move |b| {
                mal_id.map_or_else(Vec::new, |mal| aniskip::fetch(&b.db, mal, episode, length))
            }));
        }
        if let Some(skips) = self.finding_skips.as_ref().and_then(Task::take) {
            self.skips = skips;
        }
        let at = self.position;
        let settings = self.backend.settings();
        let due = self.skips.iter().find(|skip| {
            let is_playing = skip.start <= at && at < skip.end - 1.0;
            is_playing && skip.kind.is_automatic(&settings.playback)
        });
        if let Some(skip) = due.filter(|skip| !self.skipped.contains(&skip.start)) {
            self.command(json!(["seek", skip.end, "absolute+exact"]));
            let text = format!("Skipped {}", skip.kind.name().to_lowercase());
            self.command(json!(["show-text", text, 2000]));
            self.skipped.push(skip.start);
        }
    }

    fn ended(&mut self, end: &End) {
        if *end == End::Finished
            && let Some((id, episode)) = self.request.tracked()
        {
            self.position = self.duration;
            if self.tracker.ended() {
                self.backend.finished_episode(id, episode);
            }
        }
        self.save_position();
    }
}
