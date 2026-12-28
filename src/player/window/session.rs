//! What's playing, and everything that can be done with it.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use egui::TextureId;
use serde::Deserialize;

use super::mpv::{self, Event, Format, Mpv, Value};
use super::render::{Graphics, Renderer};
use crate::aniskip::{self, Skip, SkipKind};
use crate::backend::Backend;
use crate::jobs::Task;
use crate::paths;
use crate::player::Source;
use crate::player::recovery::{Cause, End, RECONNECT, Stop};
use crate::player::request::Request;
use crate::player::tracker::Tracker;
use crate::player::tracks::{
    self, SubChoice, Track, TrackKind, delay_key, header_list, read_tracks, read_waiting_tracks,
};
use crate::settings::{SubtitleBackground, SubtitlePosition, SubtitleStyle};
use crate::theme;
use crate::torrents::stream;
use crate::util::Result;

/// The folder with the font of subtitles, which mpv reads from a file.
fn own_fonts() -> Result<String> {
    let folder = paths::cache_dir().join("fonts");
    let font = folder.join("Subtitles.ttf");
    if !font.exists() {
        fs::create_dir_all(&folder)?;
        fs::write(&font, theme::SUBTITLES)?;
    }
    Ok(folder.to_string_lossy().into_owned())
}

/// How playing something ended by itself.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    Finished,
    Stopped(Stop),
}

/// A part of the file with a name.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Chapter {
    #[serde(default)]
    pub title: String,
    #[serde(rename = "time")]
    pub start: f64,
}

/// How a picture of another shape than its window is shown.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Fit {
    #[default]
    Whole,
    /// Without bars, cut off at two sides.
    Fill,
    Stretch,
}

/// Where playing it is at.
#[derive(Debug, Default)]
pub struct State {
    pub position: f64,
    /// 0 until the file is loaded.
    pub duration: f64,
    pub paused: bool,
    /// Waiting for the network, or a jump to finish.
    pub waiting: bool,
    /// Up to where it's downloaded, in seconds.
    pub buffered: f64,
    pub speed: f64,
    /// In percent; above 100 it's boosted.
    pub volume: f64,
    pub muted: bool,
    /// How many seconds later than they say subtitles show.
    pub subtitle_delay: f64,
    pub audio_delay: f64,
    pub fit: Fit,
    /// The file's own, if it has any.
    pub chapters: Vec<Chapter>,
    pub tracks: Vec<Track>,
    /// The openings and so on there are to skip.
    pub skips: Vec<Skip>,
}

impl State {
    pub fn is_loaded(&self) -> bool {
        self.duration > 0.0
    }

    /// The part to skip that's playing now.
    pub fn current_skip(&self) -> Option<Skip> {
        let at = self.position;
        let is_playing = |s: &&Skip| s.start <= at && at < s.end - 1.0;
        self.skips.iter().find(is_playing).copied()
    }

    pub fn shows_subtitles(&self) -> bool {
        let mut tracks = self.tracks.iter();
        tracks.any(|t| t.kind == TrackKind::Sub && t.selected)
    }

    pub fn chapter_at(&self, time: f64) -> Option<&Chapter> {
        self.chapters.iter().rfind(|c| c.start <= time)
    }
}

struct Playing {
    request: Arc<Request>,
    /// Until then, what mpv tells of may still be the file before.
    is_loaded: bool,
    tracker: Tracker,
    finding_skips: Option<Task<Vec<Skip>>>,
    /// Where the skips done by themselves start: going back to an opening
    /// shows it.
    skipped: Vec<f64>,
    /// The subtitles to go back to when they're turned on again.
    last_subtitles: Option<i64>,
    /// How many of its subtitle files mpv still has to open. None show until
    /// then, unless some are picked by hand.
    adding: usize,
    /// The file's kind, as mpv names it.
    format: String,
}

/// The player: made once, when something is first played, and kept.
pub struct Player {
    // In this order: drawing has to end before mpv does.
    renderer: Renderer,
    pub(super) mpv: Mpv,
    pub(super) backend: Arc<Backend>,
    playing: Option<Playing>,
    /// The number of what's playing, for mpv's answers.
    number: u64,
    pub(super) state: State,
    /// What was skipped just now, until it was told.
    said: Option<SkipKind>,
    /// Where the picture mpv was asked for goes.
    pub(super) screenshot: Option<PathBuf>,
}

impl Player {
    pub fn new(backend: Arc<Backend>, graphics: &Graphics, ui: &egui::Context) -> Result<Self> {
        let settings = backend.settings();
        let volume = loudness(settings.playback.volume).to_string();
        let hardware = if settings.playback.hardware_decoding {
            "auto-safe"
        } else {
            "no"
        };
        let fonts = own_fonts().unwrap_or_else(|e| {
            crate::log!("subtitles: {e}");
            String::new()
        });
        let options = [
            ("vo", "libmpv"),
            ("hwdec", hardware),
            ("volume", &volume),
            ("volume-max", "150"),
            // It's this window that shows and controls everything.
            ("config", "no"),
            ("terminal", "no"),
            ("osc", "no"),
            ("osd-level", "0"),
            ("input-default-bindings", "no"),
            ("input-vo-keyboard", "no"),
            ("ytdl", "no"),
            ("idle", "yes"),
            ("audio-client-name", "sabiko"),
            // Without a sound card, videos still play.
            ("audio-fallback-to-null", "yes"),
            // Subtitle files next to the video, named like it.
            ("sub-auto", "fuzzy"),
            ("sub-font-provider", "auto"),
            // Sabiko's own, for those that name none.
            ("sub-font", "Inter Subtitles"),
            ("sub-bold", "yes"),
            ("sub-fonts-dir", &fonts),
            // Enough to jump back and forth in a stream without waiting.
            ("cache", "auto"),
            ("demuxer-max-bytes", "128MiB"),
            ("demuxer-max-back-bytes", "48MiB"),
            ("network-timeout", "20"),
            ("stream-lavf-o", RECONNECT),
        ];
        let wake = {
            let ui = ui.clone();
            move || ui.request_repaint()
        };
        // Like `scale=bilinear,hwdec=no`: to find out what's wrong with a picture.
        let extra = std::env::var("SABIKO_MPV_OPTIONS").unwrap_or_default();
        let extra = extra.split(',').filter_map(|option| option.split_once('='));
        let options: Vec<_> = options.into_iter().chain(extra).collect();
        let mut mpv = Mpv::new(&options, Box::new(wake.clone()))?;
        for (name, format) in [
            ("time-pos", Format::Number),
            ("duration", Format::Number),
            ("pause", Format::Flag),
            ("paused-for-cache", Format::Flag),
            ("seeking", Format::Flag),
            ("demuxer-cache-time", Format::Number),
            ("speed", Format::Number),
            ("mute", Format::Flag),
            ("track-list", Format::Text),
            ("chapter-list", Format::Text),
        ] {
            mpv.observe(name, format);
        }
        let torrents = Arc::clone(&backend.torrents.streamer);
        let open = move |url: &str| {
            let reader = torrents.reader(url)?;
            Some(Box::new(reader) as Box<dyn Source>)
        };
        mpv.add_protocol(stream::PROTOCOL, Box::new(open))?;
        Ok(Self {
            renderer: Renderer::new(&mpv, graphics, Box::new(wake))?,
            mpv,
            backend,
            playing: None,
            number: mpv::FIRST_ASKED,
            said: None,
            state: State {
                speed: 1.0,
                volume: settings.playback.volume,
                ..State::default()
            },
            screenshot: None,
        })
    }

    pub fn state(&self) -> &State {
        &self.state
    }

    /// What's playing, if anything is.
    pub fn request(&self) -> Option<&Arc<Request>> {
        self.playing.as_ref().map(|p| &p.request)
    }

    pub fn play(&mut self, request: Request) {
        self.stop();
        // What there's still to tell of the file before isn't about this one.
        self.update();
        self.number += 1;
        self.state.waiting = true;
        self.mpv.set("start", &format!("{:.3}", request.start));
        self.mpv.set("referrer", &request.stream.referrer);
        self.mpv
            .set("http-header-fields", &header_list(&request.stream.headers));
        self.mpv.set("force-media-title", &request.title);
        // By itself it's only used for what comes from the web.
        let is_torrent = request.torrent.is_some();
        self.mpv
            .set("cache", if is_torrent { "yes" } else { "auto" });
        // The file's own subtitles wait for those in other files.
        let has_more = request.other_subtitles().next().is_some();
        self.mpv.set("sid", if has_more { "no" } else { "auto" });
        self.mpv.set_flag("pause", false);
        self.mpv.command(&["loadfile", &request.stream.url]);
        self.playing = Some(Playing {
            request: Arc::new(request),
            is_loaded: false,
            tracker: Tracker::default(),
            finding_skips: None,
            skipped: Vec::new(),
            last_subtitles: None,
            adding: 0,
            format: String::new(),
        });
    }

    /// Stops playing, and remembers where.
    pub fn stop(&mut self) {
        if self.playing.is_none() {
            return;
        }
        self.save_position();
        self.save_volume();
        self.mpv.command(&["stop"]);
        self.forget_file();
    }

    /// Stops downloading what was played from a torrent.
    pub fn forget_torrent(&self) {
        self.backend.run(|b| b.torrents.streamer.stop());
    }

    /// Nothing of a file may stay: its position would count for the next.
    fn forget_file(&mut self) {
        self.playing = None;
        self.state = State {
            speed: self.state.speed,
            volume: self.state.volume,
            muted: self.state.muted,
            fit: self.state.fit,
            ..State::default()
        };
        self.backend.changed();
    }

    // --- controls -----------------------------------------------------------

    pub fn toggle_pause(&mut self) {
        self.set_paused(!self.state.paused);
    }

    pub fn set_paused(&mut self, paused: bool) {
        self.state.paused = paused;
        self.mpv.set_flag("pause", paused);
        self.save_position();
    }

    /// Jumps to a time. Meanwhile that's where the state says it is.
    pub fn seek(&mut self, to: f64) {
        if !self.state.is_loaded() {
            return;
        }
        let to = to.clamp(0.0, (self.state.duration - 0.5).max(0.0));
        self.state.position = to;
        self.mpv
            .command(&["seek", &format!("{to:.3}"), "absolute+exact"]);
    }

    /// Plays it from the beginning, and skips again what it skips by itself.
    pub fn start_over(&mut self) {
        self.seek(0.0);
        if let Some(playing) = &mut self.playing {
            playing.skipped.clear();
        }
    }

    pub fn seek_by(&mut self, seconds: f64) {
        self.seek(self.state.position + seconds);
    }

    /// Ends a skippable part right away.
    pub fn skip(&mut self, skip: Skip) {
        self.seek(skip.end);
    }

    pub fn step_frame(&mut self, back: bool) {
        self.mpv.command(&[if back {
            "frame-back-step"
        } else {
            "frame-step"
        }]);
    }

    /// In percent, up to what the settings allow.
    pub fn set_volume(&mut self, volume: f64) {
        let max = self.backend.settings().playback.max_volume();
        self.state.volume = volume.clamp(0.0, max);
        self.mpv.set_number("volume", loudness(self.state.volume));
        if self.state.muted && volume > 0.0 {
            self.toggle_mute();
        }
    }

    pub fn toggle_mute(&mut self) {
        self.state.muted = !self.state.muted;
        self.mpv.set_flag("mute", self.state.muted);
    }

    pub fn set_speed(&mut self, speed: f64) {
        self.state.speed = speed.clamp(0.25, 4.0);
        self.mpv.set_number("speed", self.state.speed);
    }

    /// Shows the subtitles so many seconds later, or earlier when negative,
    /// from now on with this anime: a release is usually off throughout.
    pub fn delay_subtitles(&mut self, seconds: f64) {
        let seconds = (seconds * 10.0).round() / 10.0;
        self.state.subtitle_delay = seconds;
        self.mpv.set_number("sub-delay", seconds);
        if let Some((id, _)) = self.request().and_then(|r| r.tracked())
            && let Err(e) = self.backend.db.set_kv(&delay_key(id), &seconds)
        {
            crate::log!("subtitles: {e}");
        }
    }

    /// Plays the sound so many seconds later, until another file is opened.
    pub fn delay_audio(&mut self, seconds: f64) {
        self.state.audio_delay = (seconds * 10.0).round() / 10.0;
        self.mpv.set_number("audio-delay", self.state.audio_delay);
    }

    pub fn set_fit(&mut self, fit: Fit) {
        self.state.fit = fit;
        self.mpv.set_flag("keepaspect", fit != Fit::Stretch);
        let filled = if fit == Fit::Fill { 1.0 } else { 0.0 };
        self.mpv.set_number("panscan", filled);
    }

    /// Has subtitles look like that in a picture of that size, `covered` from
    /// its bottom by the controls. Those with a look of their own keep it.
    pub fn style_subtitles(&self, style: SubtitleStyle, size: egui::Vec2, covered: f32) {
        /// mpv's sizes are for a picture this high.
        const HEIGHT: f32 = 720.0;
        /// A font's size there is its height, from the highest to the lowest.
        const TALL: f32 = 1.21;
        const LINE: f32 = 1.35;
        let letters = (size.x * 0.024).clamp(16.0, 34.0);
        let line = letters * LINE * style.size.scale() as f32;
        let lowest = match style.position {
            SubtitlePosition::Bottom => line,
            SubtitlePosition::Raised => 3.0 * line,
        };
        // Whole lines, so that it doesn't look like another place.
        let above = lowest.max((covered / line).floor() * line) + 0.1 * line;
        let scale = HEIGHT / size.y.max(1.0);
        let mpv = &self.mpv;
        mpv.set_number("sub-scale", style.size.scale());
        mpv.set_number("sub-font-size", f64::from(letters * TALL * scale));
        // Also those with a place of their own go out of the way.
        let lifted = 100.0 * covered / size.y.max(1.0);
        mpv.set_number("sub-pos", f64::from(100.0 - lifted));
        let margin = ((above - covered) * scale).max(0.0);
        // Only whole ones.
        mpv.set("sub-margin-y", &format!("{margin:.0}"));
        let (ground, border, outline) = match style.background {
            SubtitleBackground::None => ("#00000000", "outline-and-shadow", 2.5),
            SubtitleBackground::Box => ("#8C000000", "background-box", 0.0),
            SubtitleBackground::Solid => ("#EB000000", "background-box", 0.0),
        };
        mpv.set("sub-back-color", ground);
        // Before mpv 0.39 there's no such option, and the ground is enough.
        mpv.set("sub-border-style", border);
        mpv.set_number("sub-border-size", outline);
    }

    /// Shows subtitles from a file of the user's own.
    pub fn add_subtitles(&mut self, file: &Path) {
        self.pick_subtitles();
        self.mpv
            .command(&["sub-add", &file.to_string_lossy(), "select"]);
    }

    /// Switches a track by hand, which its anime's next episodes follow.
    /// `None` turns subtitles off.
    pub fn choose_track(&mut self, kind: TrackKind, id: Option<i64>) {
        if kind == TrackKind::Sub {
            self.pick_subtitles();
        }
        self.select(kind, id);
        let Some(playing) = &self.playing else {
            return;
        };
        let (Some(media), true) = (
            &playing.request.media,
            self.backend.settings().playback.remember_tracks,
        ) else {
            return;
        };
        let store = &self.backend.tracks;
        let prefs = store
            .get(media.id)
            .with_choice(&self.state.tracks, kind, id);
        let mode = id
            .filter(|_| kind == TrackKind::Audio)
            .and_then(|id| tracks::mode_of(&self.state.tracks, id));
        let saved = store.save(media.id, &prefs);
        // From now on it's watched dubbed, or subbed.
        let saved = saved.and_then(|()| match mode {
            Some(mode) => store.save_stream_mode(media.id, mode),
            None => Ok(()),
        });
        if let Err(e) = saved {
            crate::log!("tracks: {e}");
        }
    }

    /// Those picked by hand stay, whatever else is still opened.
    fn pick_subtitles(&mut self) {
        if let Some(playing) = &mut self.playing {
            playing.adding = 0;
        }
    }

    /// Turns subtitles off, or on again as they were.
    pub fn toggle_subtitles(&mut self) {
        let subtitles = || {
            let tracks = self.state.tracks.iter();
            tracks.filter(|t| t.kind == TrackKind::Sub)
        };
        let shown = subtitles().find(|t| t.selected).map(|t| t.id);
        let last = self.playing.as_ref().and_then(|p| p.last_subtitles);
        let last = last.or_else(|| Some(subtitles().next()?.id));
        if shown.is_some() || last.is_some() {
            let next = if shown.is_some() { None } else { last };
            self.choose_track(TrackKind::Sub, next);
        }
    }

    /// What was skipped by itself since this was asked last.
    pub fn take_skipped(&mut self) -> Option<SkipKind> {
        self.said.take()
    }

    fn select(&mut self, kind: TrackKind, id: Option<i64>) {
        let property = match kind {
            TrackKind::Audio => "aid",
            TrackKind::Sub => "sid",
            TrackKind::Video => return,
        };
        if kind == TrackKind::Sub
            && id.is_some()
            && let Some(playing) = &mut self.playing
        {
            playing.last_subtitles = id;
        }
        let value = id.map_or_else(|| "no".to_owned(), |id| id.to_string());
        self.mpv.set(property, &value);
        for track in self.state.tracks.iter_mut().filter(|t| t.kind == kind) {
            track.selected = Some(track.id) == id;
        }
    }

    // --- every frame ----------------------------------------------------------

    /// Takes in what happened, and does what follows from it.
    pub fn update(&mut self) -> Option<Outcome> {
        let mut outcome = None;
        while let Some(event) = self.mpv.next_event() {
            match event {
                Event::Property(name, value) => self.set_property(name, value),
                Event::FileLoaded => self.file_loaded(),
                Event::Done(number) if number == self.number => self.subtitles_added(),
                Event::Finished if self.playing.as_ref().is_some_and(|p| p.is_loaded) => {
                    outcome = Some(match self.ended_early() {
                        Some(reason) => self.stopped(reason.to_owned(), Cause::EndedEarly),
                        None => {
                            self.finished();
                            Outcome::Finished
                        }
                    });
                }
                Event::Failed(reason) if self.playing.is_some() => {
                    let cause = match self.state.is_loaded() {
                        true => Cause::Broke,
                        false => Cause::NeverStarted,
                    };
                    outcome = Some(self.stopped(reason, cause));
                }
                Event::Finished | Event::Failed(_) | Event::Done(_) => {}
                Event::Picture(picture) => self.save_screenshot(picture),
            }
        }
        self.track_progress();
        self.skip_by_itself();
        outcome
    }

    /// The video's current picture, `size` pixels large, upside down.
    pub fn draw(&mut self, frame: &mut eframe::Frame, size: [u32; 2]) -> Result<TextureId> {
        self.renderer.draw(frame, size)
    }

    fn set_property(&mut self, name: &str, value: Value) {
        let is_loaded = self.playing.as_ref().is_some_and(|p| p.is_loaded);
        let state = &mut self.state;
        match (name, value) {
            ("time-pos", Value::Number(n)) if is_loaded => state.position = n,
            ("duration", Value::Number(n)) if is_loaded => state.duration = n,
            ("demuxer-cache-time", Value::Number(n)) if is_loaded => state.buffered = n,
            ("speed", Value::Number(n)) => state.speed = n,
            ("pause", Value::Flag(on)) => state.paused = on,
            ("mute", Value::Flag(on)) => state.muted = on,
            ("paused-for-cache" | "seeking", Value::Flag(on)) => state.waiting = on,
            ("track-list", Value::Text(json)) if is_loaded => state.tracks = read_tracks(&json),
            ("chapter-list", Value::Text(json)) if is_loaded => {
                state.chapters = read_chapters(&json);
            }
            _ => {}
        }
    }

    fn file_loaded(&mut self) {
        let Some(playing) = &mut self.playing else {
            return;
        };
        playing.is_loaded = true;
        self.state.waiting = false;
        self.state.position = self.mpv.number("time-pos").unwrap_or(playing.request.start);
        self.state.duration = self.mpv.number("duration").unwrap_or(0.0);
        self.state.tracks = read_tracks(&self.mpv.text("track-list").unwrap_or_default());
        self.state.chapters = read_chapters(&self.mpv.text("chapter-list").unwrap_or_default());
        playing.format = self.mpv.text("file-format").unwrap_or_default();
        let request = &playing.request;
        for file in request.other_subtitles() {
            self.mpv.ask(&["sub-add", &file, "auto"], self.number);
            playing.adding += 1;
        }
        let delay = request
            .tracked()
            .and_then(|(id, _)| self.backend.db.get_kv(&delay_key(id)));
        self.state.subtitle_delay = delay.unwrap_or(0.0);
        self.mpv.set_number("sub-delay", self.state.subtitle_delay);
        self.mpv.set_number("audio-delay", 0.0);
        let choice = tracks::choose_for(&self.backend, request, &self.state.tracks);
        if let Some(id) = choice.audio {
            self.select(TrackKind::Audio, Some(id));
        }
        if self.playing.as_ref().is_some_and(|p| p.adding == 0) {
            self.show_subtitles(choice.sub);
        }
    }

    fn show_subtitles(&mut self, choice: Option<SubChoice>) {
        match choice {
            Some(SubChoice::Track(id)) => self.select(TrackKind::Sub, Some(id)),
            Some(SubChoice::Off) => self.select(TrackKind::Sub, None),
            None => {}
        }
    }

    /// One of its subtitle files is open, or can't be. After the last, it's
    /// chosen from all there are.
    fn subtitles_added(&mut self) {
        let Some(playing) = self.playing.as_mut().filter(|p| p.adding > 0) else {
            return;
        };
        playing.adding -= 1;
        if playing.adding == 0 {
            let waiting = read_waiting_tracks(&self.mpv.text("track-list").unwrap_or_default());
            let choice = tracks::choose_for(&self.backend, &playing.request, &waiting);
            self.state.tracks = waiting;
            self.show_subtitles(choice.sub);
        }
    }

    /// Why what's over now can't be at its end.
    fn ended_early(&self) -> Option<&'static str> {
        let playing = self.playing.as_ref()?;
        let end = End {
            request: &playing.request,
            position: self.state.position,
            duration: self.state.duration,
            format: &playing.format,
        };
        end.is_early().then(|| end.reason())
    }

    /// It stopped before its end: remembers where.
    fn stopped(&mut self, reason: String, cause: Cause) -> Outcome {
        self.save_position();
        let start = self.request().map_or(0.0, |r| r.start);
        let at = match self.state.is_loaded() {
            true => self.state.position,
            false => start,
        };
        self.forget_file();
        Outcome::Stopped(Stop { reason, at, cause })
    }

    fn finished(&mut self) {
        if let Some(playing) = &mut self.playing
            && let Some((id, episode)) = playing.request.tracked()
        {
            self.state.position = self.state.duration;
            if playing.tracker.ended() {
                self.backend.finished_episode(id, episode);
            }
            self.save_position();
        }
        self.forget_file();
    }

    fn save_volume(&self) {
        let mut settings = (*self.backend.settings()).clone();
        settings.playback.volume = self.state.volume;
        self.backend.save_settings(settings);
    }

    fn save_position(&self) {
        let Some(playing) = self.playing.as_ref().filter(|_| self.state.is_loaded()) else {
            return;
        };
        if let Some(episode) = playing.request.tracked() {
            self.backend.save_position(
                episode,
                self.state.position,
                self.state.duration,
                playing.request.source,
            );
        }
    }

    fn track_progress(&mut self) {
        let settings = self.backend.settings();
        let Some(playing) = &mut self.playing else {
            return;
        };
        let Some((id, episode)) = playing.request.tracked() else {
            return;
        };
        let due = playing.tracker.at(
            Instant::now(),
            self.state.position,
            self.state.duration,
            settings.playback.completion_threshold,
        );
        if self.state.is_loaded() && playing.finding_skips.is_none() {
            let mal_id = playing.request.media.as_ref().and_then(|m| m.id_mal);
            let length = self.state.duration;
            playing.finding_skips = Some(self.backend.run(move |b| {
                mal_id.map_or_else(Vec::new, |mal| aniskip::fetch(&b.db, mal, episode, length))
            }));
        }
        if let Some(skips) = playing.finding_skips.as_ref().and_then(Task::take) {
            self.state.skips = skips;
        }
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

    /// Skips what the settings say to, once each.
    fn skip_by_itself(&mut self) {
        let Some(skip) = self.state.current_skip() else {
            return;
        };
        let settings = self.backend.settings();
        let Some(playing) = &mut self.playing else {
            return;
        };
        if skip.kind.is_automatic(&settings.playback) && !playing.skipped.contains(&skip.start) {
            playing.skipped.push(skip.start);
            self.skip(skip);
            self.said = Some(skip.kind);
        }
    }
}

fn read_chapters(json: &str) -> Vec<Chapter> {
    serde_json::from_str(json).unwrap_or_default()
}

/// What mpv calls a volume. Below 100 it's as loud as it sounds; above, twice
/// as many percent are twice the signal, for which mpv takes the cube root.
fn loudness(volume: f64) -> f64 {
    if volume > 100.0 {
        100.0 * (volume / 100.0).cbrt()
    } else {
        volume
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.save_position();
        self.save_volume();
    }
}
