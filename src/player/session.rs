//! What's playing, and everything that can be done with it.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use egui::TextureId;

use super::mpv::{Event, Format, Mpv, Value};
use super::render::{Graphics, Renderer};
use super::request::Request;
use super::source::Source;
use super::tracker::Tracker;
use super::tracks::{self, SubChoice, Track, TrackKind};
use crate::anilist::MediaId;
use crate::aniskip::{self, Skip};
use crate::backend::Backend;
use crate::history;
use crate::jobs::Task;
use crate::paths;
use crate::providers::Headers;
use crate::settings::{StreamMode, SubtitleBackground, SubtitlePosition, SubtitleStyle};
use crate::torrents::stream;
use crate::util::format::clock;
use crate::util::text::file_name;
use crate::util::{Error, Result};

/// How playing something ended by itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Finished,
    Failed(String),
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
}

/// The player: made once, when something is first played, and kept.
pub struct Player {
    // In this order: drawing has to end before mpv does.
    renderer: Renderer,
    mpv: Mpv,
    backend: Arc<Backend>,
    playing: Option<Playing>,
    state: State,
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
            // Enough to jump back and forth in a stream without waiting.
            ("cache", "auto"),
            ("demuxer-max-bytes", "128MiB"),
            ("demuxer-max-back-bytes", "48MiB"),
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
            state: State {
                speed: 1.0,
                volume: settings.playback.volume,
                ..State::default()
            },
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
        self.mpv.set_flag("pause", false);
        self.mpv.command(&["loadfile", &request.stream.url]);
        self.playing = Some(Playing {
            request: Arc::new(request),
            is_loaded: false,
            tracker: Tracker::default(),
            finding_skips: None,
            skipped: Vec::new(),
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

    /// Has subtitles look like that, and out of the way of the controls while
    /// `raised`. Those with a look of their own keep it.
    pub fn style_subtitles(&self, style: SubtitleStyle, raised: bool) {
        self.mpv.set_number("sub-scale", style.size.scale());
        let (ground, border) = match style.background {
            SubtitleBackground::None => ("#00000000", "outline-and-shadow"),
            SubtitleBackground::Box => ("#8C000000", "background-box"),
            SubtitleBackground::Solid => ("#EB000000", "background-box"),
        };
        self.mpv.set("sub-back-color", ground);
        // Before mpv 0.39 there's no such option, and the ground is enough.
        self.mpv.set("sub-border-style", border);
        let lowest = match style.position {
            SubtitlePosition::Bottom => 100.0,
            SubtitlePosition::Raised => 90.0,
        };
        self.mpv
            .set_number("sub-pos", if raised { lowest - 13.0 } else { lowest });
    }

    /// Shows subtitles from a file of the user's own.
    pub fn add_subtitles(&self, file: &Path) {
        self.mpv
            .command(&["sub-add", &file.to_string_lossy(), "select"]);
    }

    /// Saves what's shown as a picture, and says where.
    pub fn take_screenshot(&self) -> Result<PathBuf> {
        let Some(request) = self.request() else {
            return Err(Error::new("Nothing is playing."));
        };
        let dir = paths::pictures_dir().join("Sabiko");
        std::fs::create_dir_all(&dir)?;
        let anime = request.media.as_ref().map_or(&*request.title, |media| {
            media.title(self.backend.settings().ui.title_language)
        });
        let time = clock(self.state.position).replace(':', ".");
        let name = match request.episode {
            0 => format!("{anime} {time}"),
            episode => format!("{anime} {episode} {time}"),
        };
        let path = dir.join(format!("{}.png", file_name(&name)));
        self.mpv
            .command(&["screenshot-to-file", &path.to_string_lossy()]);
        Ok(path)
    }

    /// How the video is being played, as names and values. Asks mpv: not for
    /// every frame.
    pub fn stats(&self) -> Vec<(&'static str, String)> {
        let text = |name| self.mpv.text(name).unwrap_or_default();
        let number = |name| self.mpv.number(name).unwrap_or_default();
        let source = self.request().map_or_else(String::new, |request| {
            match (&request.torrent, request.source) {
                (Some(torrent), _) => torrent.result.name.clone(),
                (None, history::Source::Online) => request.via.provider.clone(),
                (None, history::Source::Local) => text("filename"),
            }
        });
        let decoder = match text("hwdec-current").as_str() {
            "" | "no" => "in software".to_owned(),
            decoder => decoder.to_owned(),
        };
        let mut stats = vec![
            ("Source", source),
            (
                "Picture",
                format!(
                    "{}×{} · {:.3} fps",
                    number("width"),
                    number("height"),
                    number("container-fps")
                ),
            ),
            ("Video", format!("{} · {decoder}", text("video-format"))),
            (
                "Audio",
                format!(
                    "{} · {} channels · {} Hz",
                    text("audio-codec-name"),
                    number("audio-params/channel-count"),
                    number("audio-params/samplerate")
                ),
            ),
            (
                "Bitrate",
                format!("{:.1} Mbit/s", number("video-bitrate") / 1e6),
            ),
            (
                "Dropped",
                format!(
                    "{} frames",
                    number("frame-drop-count") + number("decoder-frame-drop-count")
                ),
            ),
            (
                "Buffer",
                format!("{:.0} s", number("demuxer-cache-duration")),
            ),
        ];
        if self.state.volume > 100.0 {
            stats.push(("Volume", format!("{:.0}%", self.state.volume)));
        }
        stats
    }

    /// Switches a track by hand, which its anime's next episodes follow.
    /// `None` turns subtitles off.
    pub fn choose_track(&mut self, kind: TrackKind, id: Option<i64>) {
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
        if let Err(e) = store.save(media.id, &prefs) {
            crate::log!("tracks: {e}");
        }
    }

    fn select(&mut self, kind: TrackKind, id: Option<i64>) {
        let property = match kind {
            TrackKind::Audio => "aid",
            TrackKind::Sub => "sid",
            TrackKind::Video => return,
        };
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
                Event::Finished if self.playing.is_some() => {
                    self.finished();
                    outcome = Some(Outcome::Finished);
                }
                Event::Failed(reason) if self.playing.is_some() => {
                    self.forget_file();
                    outcome = Some(Outcome::Failed(reason));
                }
                Event::Finished | Event::Failed(_) => {}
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
        let request = &playing.request;
        let subtitles = &request.stream.subtitles;
        if !subtitles.is_empty() {
            self.mpv.command(&["sub-add", subtitles, "select"]);
        }
        for file in &request.subtitles {
            let file = file.to_string_lossy();
            self.mpv.command(&["sub-add", &file, "auto"]);
        }
        let delay = request
            .tracked()
            .and_then(|(id, _)| self.backend.db.get_kv(&delay_key(id)));
        self.state.subtitle_delay = delay.unwrap_or(0.0);
        self.mpv.set_number("sub-delay", self.state.subtitle_delay);
        let settings = self.backend.settings();
        let prefs = match &request.media {
            Some(media) if settings.playback.remember_tracks => self.backend.tracks.get(media.id),
            _ => tracks::TrackPrefs::default(),
        };
        let choice = tracks::choose(
            &self.state.tracks,
            &prefs,
            request.via.mode == StreamMode::Dub,
            &settings.playback,
        );
        if let Some(id) = choice.audio {
            self.select(TrackKind::Audio, Some(id));
        }
        match choice.sub {
            Some(SubChoice::Track(id)) => self.select(TrackKind::Sub, Some(id)),
            Some(SubChoice::Off) => self.select(TrackKind::Sub, None),
            None => {}
        }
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
        }
    }
}

/// Where an anime's subtitle delay is kept.
pub fn delay_key(id: MediaId) -> String {
    format!("sub-delay:{id}")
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

pub(super) fn read_tracks(json: &str) -> Vec<Track> {
    serde_json::from_str(json).unwrap_or_else(|e| {
        crate::log!("tracks: {e}");
        Vec::new()
    })
}

impl Drop for Player {
    fn drop(&mut self) {
        self.save_position();
        self.save_volume();
    }
}

/// Headers as mpv's lists are written: with commas between them, and those of
/// their own behind a backslash.
pub(super) fn header_list(headers: &Headers) -> String {
    let fields = headers
        .iter()
        .map(|(name, value)| format!("{name}: {value}").replace(',', "\\,"));
    fields.collect::<Vec<_>>().join(",")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_headers_as_mpv_reads_them() {
        let headers = [("Accept", "a,b"), ("Referer", "https://example.com")];
        let headers = headers.map(|(name, value)| (name.to_owned(), value.to_owned()));
        assert_eq!(
            header_list(&headers.into()),
            r"Accept: a\,b,Referer: https://example.com"
        );
    }
}
