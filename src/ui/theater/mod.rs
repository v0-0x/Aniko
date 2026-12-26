//! Where videos are watched: over the whole window, small in its corner while
//! the user looks around, or in a small window above all others.

mod buttons;
mod controls;
mod episodes;
mod keys;
mod marks;
mod menus;
mod seek_bar;
mod show;
mod small;
mod up_next;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{Context, Vec2, ViewportCommand, ViewportId};

use self::episodes::EpisodesPanel;
use self::marks::Marks;
use self::small::Floating;
use crate::backend::{Backend, NoticeKind};
use crate::desktop::{OnAir, Order};
use crate::discord::{self, Activity};
use crate::history::Source;
use crate::jobs::Task;
use crate::player::outside::{self, Now};
use crate::player::{
    Cause, Graphics, Outcome, Play, Player, Previews, Recovery, Remedy, Request, Stop, prepare,
};
use crate::settings::{PlaybackSettings, Screen, SubtitleStyle};
use crate::util::Result;
use crate::util::format::clock;

/// Going on this far into a video, in seconds, is worth telling.
const RESUME_TOLD_FROM: f64 = 30.0;
/// How long that's told, in seconds.
const RESUME_TOLD_FOR: f64 = 10.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum View {
    Closed,
    Full,
    /// In the window's corner.
    Corner,
    /// In a window of its own.
    Floating,
}

/// Why nothing plays now though something was asked for.
enum Trouble {
    /// It's opened again then.
    Waiting(Box<Request>, Instant),
    Failed {
        reason: String,
        /// What didn't play, and where it was.
        request: Option<Box<Request>>,
    },
}

/// When it's to stop by itself.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Sleep {
    AfterThis,
    At(Instant),
}

pub struct Theater {
    graphics: Graphics,
    /// Made when something is first played.
    player: Option<Player>,
    /// What was asked for last.
    asked: Option<Play>,
    /// Being prepared, and where to start it if not where it was left.
    preparing: Option<(Task<Result<Request>>, Option<f64>)>,
    trouble: Option<Trouble>,
    recovery: Recovery,
    /// What's played comes from a torrent.
    is_torrent: bool,
    view: View,
    floating: Floating,
    /// When the pointer moved last.
    moved_at: f64,
    /// Where the seek bar is being dragged to.
    dragged_to: Option<f64>,
    /// Where a key jumped to, and until when that's told.
    jumped: Option<(f64, f64)>,
    /// How the subtitles were last told to look, in a video of what size, and
    /// how much of it the controls are over.
    subtitles: Option<(SubtitleStyle, Vec2, f32)>,
    marks: Marks,
    /// Until when it's told where the video went on.
    resumed_until: f64,
    episodes: Option<EpisodesPanel>,
    /// What plays next was turned down for this episode.
    is_next_declined: bool,
    sleep: Option<Sleep>,
    previews: Option<Previews>,
    /// How the video plays, and when that was asked.
    stats: (f64, Vec<(&'static str, String)>),
    /// The system's window to choose a subtitle file in, while it's open.
    choosing: Option<Task<Option<PathBuf>>>,
}

impl Theater {
    pub fn new(graphics: Graphics) -> Self {
        Self {
            graphics,
            player: None,
            asked: None,
            preparing: None,
            trouble: None,
            recovery: Recovery::default(),
            is_torrent: false,
            view: View::Closed,
            floating: Floating::default(),
            moved_at: 0.0,
            dragged_to: None,
            jumped: None,
            subtitles: None,
            marks: Marks::default(),
            resumed_until: 0.0,
            episodes: None,
            is_next_declined: false,
            sleep: None,
            previews: None,
            stats: (f64::NEG_INFINITY, Vec::new()),
            choosing: None,
        }
    }

    pub fn is_full(&self) -> bool {
        self.view == View::Full
    }

    pub fn is_open(&self) -> bool {
        self.view != View::Closed
    }

    /// Whether it's in a window of its own, which goes on without the large
    /// one.
    pub fn is_floating(&self) -> bool {
        self.view == View::Floating
    }

    /// What's playing, or what didn't play.
    fn request(&self) -> Option<&Request> {
        let playing = self.player.as_ref().and_then(Player::request);
        playing.map(Arc::as_ref).or(match &self.trouble {
            Some(Trouble::Waiting(request, _)) => Some(request),
            Some(Trouble::Failed { request, .. }) => request.as_deref(),
            None => None,
        })
    }

    /// Whether a video is running.
    pub fn is_playing(&self) -> bool {
        self.player
            .as_ref()
            .is_some_and(|player| player.request().is_some() && !player.state().paused)
    }

    /// Plays what was chosen in the window: there, wherever the video before
    /// was.
    pub fn play(&mut self, ui: &Context, backend: &Arc<Backend>, play: Play) {
        if self.is_open() {
            self.view = View::Full;
        }
        self.sleep = None;
        self.start(ui, backend, play, None);
    }

    /// Plays something where the video before was. `from` is where to start,
    /// if that's not where it was left.
    fn start(&mut self, ui: &Context, backend: &Arc<Backend>, play: Play, from: Option<f64>) {
        if self.player.is_none() {
            match Player::new(Arc::clone(backend), &self.graphics, ui) {
                Ok(player) => self.player = Some(player),
                Err(e) => return backend.notify(NoticeKind::Error, e.to_string()),
            }
        }
        self.is_torrent = matches!(play.usual(), Play::Torrent(..));
        if let Some(player) = &mut self.player {
            player.stop();
            if !self.is_torrent {
                player.forget_torrent();
            }
        }
        if self.is_torrent {
            // Only one is downloaded at a time.
            backend.outside.give_way();
        }
        self.asked = Some(play.clone());
        self.preparing = Some((backend.run(move |b| prepare(b, &play)), from));
        self.trouble = None;
        self.recovery = Recovery::default();
        self.episodes = None;
        // It may turn out to be for an mpv of its own.
        let playback = &backend.settings().playback;
        if self.is_torrent && playback.stream_screen == Screen::Mpv {
            let text = "Opening the torrent in mpv. That can take a minute.";
            backend.notify(NoticeKind::Success, text);
        }
        let is_for_here = [playback.screen, playback.stream_screen] == [Screen::Here; 2];
        if self.view == View::Closed && is_for_here {
            self.view = View::Full;
        }
        self.moved_at = ui.input(|i| i.time);
    }

    /// Out of the way, for a page that's to be seen.
    pub fn make_small(&mut self, ui: &Context) {
        if self.is_full() {
            self.view = View::Corner;
            leave_fullscreen(ui);
        }
    }

    fn close(&mut self, ui: &Context) {
        if let Some(player) = &self.player {
            player.forget_torrent();
        }
        self.leave(ui);
    }

    /// Closes, but keeps what's downloaded from a torrent.
    fn leave(&mut self, ui: &Context) {
        if let Some(player) = &mut self.player {
            player.stop();
        }
        self.asked = None;
        self.preparing = None;
        self.trouble = None;
        self.episodes = None;
        self.sleep = None;
        self.view = View::Closed;
        self.dragged_to = None;
        self.jumped = None;
        leave_fullscreen(ui);
    }

    /// Goes on with what's playing. Also needed while the window is hidden.
    pub fn update(&mut self, ui: &Context, backend: &Arc<Backend>) {
        for order in backend.media_keys.take_orders() {
            self.obey(ui, backend, order);
        }
        if let Some((result, from)) = self
            .preparing
            .as_ref()
            .and_then(|(task, from)| Some((task.take()?, *from)))
        {
            self.preparing = None;
            match result {
                Ok(request) => self.prepared(ui, backend, request, from),
                Err(e) => self.give_up(ui, backend, e.0, None),
            }
        }
        if let Some(Trouble::Waiting(request, until)) = &self.trouble {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                let request = Request::clone(request);
                self.trouble = None;
                self.open(request);
            } else {
                ui.request_repaint_after(left);
            }
        }
        self.go_to_sleep(ui, backend);
        self.forget_floating(&backend.db);
        let Some(player) = &mut self.player else {
            return;
        };
        if let Some(file) = self.choosing.as_ref().and_then(Task::take) {
            self.choosing = None;
            if let Some(file) = file {
                player.add_subtitles(&file);
            }
        }
        let request = player.request().cloned();
        let outcome = player.update();
        if let Some(part) = player.take_skipped() {
            let words = format!("Skipped {}", part.name().to_lowercase());
            self.tell_user(ui, backend, words);
        }
        if let (Some(outcome), Some(request)) = (outcome, request) {
            match outcome {
                Outcome::Stopped(stop) => self.stopped(ui, backend, &request, stop),
                Outcome::Finished => self.finished(ui, backend, &request),
            }
        }
    }

    /// Plays what was prepared, from where it was left if not from `from`.
    fn prepared(
        &mut self,
        ui: &Context,
        backend: &Arc<Backend>,
        mut request: Request,
        from: Option<f64>,
    ) {
        let is_resumed = from.is_none() && request.start > RESUME_TOLD_FROM;
        request.start = from.unwrap_or(request.start);
        if plays_outside(&backend.settings().playback, &request) {
            self.leave(ui);
            return outside::play(backend, request);
        }
        backend.outside.give_way();
        if self.view == View::Closed {
            self.view = View::Full;
        }
        self.previews = Some(Previews::new(&request.stream.url));
        self.is_next_declined = false;
        self.resumed_until = if is_resumed {
            ui.input(|i| i.time) + RESUME_TOLD_FOR
        } else {
            0.0
        };
        self.open(request);
    }

    fn open(&mut self, request: Request) {
        if let Some(player) = &mut self.player {
            player.play(request);
        }
    }

    fn finished(&mut self, ui: &Context, backend: &Arc<Backend>, request: &Request) {
        let is_asleep = self.sleep == Some(Sleep::AfterThis);
        let playback = &backend.settings().playback;
        let next = request
            .next
            .as_ref()
            .filter(|next| next.starts_by_itself(playback) && !self.is_next_declined && !is_asleep);
        match next {
            Some(next) => self.start(ui, backend, next.play.clone(), None),
            None => self.close(ui),
        }
    }

    /// Tries what may help when a stream broke off.
    fn stopped(&mut self, ui: &Context, backend: &Arc<Backend>, request: &Request, stop: Stop) {
        let again = |stream| request.at(stream, stop.at);
        match self.recovery.remedy(&stop, request) {
            Remedy::Again(wait) => {
                let words = if wait == Duration::ZERO {
                    "The video stopped early. Continuing…"
                } else {
                    "Connection lost. Trying again…"
                };
                self.tell_user(ui, backend, words);
                let request = Box::new(again(request.stream.clone()));
                self.trouble = Some(Trouble::Waiting(request, Instant::now() + wait));
                ui.request_repaint();
            }
            Remedy::OtherSource => {
                let Some(source) = request.next_source().cloned() else {
                    return;
                };
                let words = format!("Source failed, trying {}…", source.name);
                self.tell_user(ui, backend, words);
                self.open(again(source));
            }
            Remedy::GiveUp => {
                let reason = if stop.cause == Cause::NeverStarted && !request.sources.is_empty() {
                    "None of its sources can be opened right now.".to_owned()
                } else {
                    stop.reason
                };
                let request = Box::new(again(request.stream.clone()));
                self.give_up(ui, backend, reason, Some(request));
            }
        }
    }

    /// Says why it doesn't play. A playlist goes on with what comes after.
    fn give_up(
        &mut self,
        ui: &Context,
        backend: &Arc<Backend>,
        reason: String,
        request: Option<Box<Request>>,
    ) {
        if let Some(Play::Listed(list, index)) = self.asked.as_ref().map(Play::usual)
            && index + 1 < list.items.len()
        {
            let (list, index) = (Arc::clone(list), *index);
            let text = format!("Skipped {}: {reason}", list.items[index].title);
            backend.notify(NoticeKind::Error, text);
            return self.start(ui, backend, Play::Listed(list, index + 1), None);
        }
        if self.view == View::Closed {
            backend.notify(NoticeKind::Error, format!("Couldn't play it: {reason}"));
            return self.close(ui);
        }
        self.trouble = Some(Trouble::Failed { reason, request });
    }

    /// The same again, from where it was.
    fn try_again(&mut self, ui: &Context, backend: &Arc<Backend>) {
        let from = match &self.trouble {
            Some(Trouble::Failed { request, .. }) => request.as_ref().map(|r| r.start),
            _ => None,
        };
        if let Some(play) = self.asked.clone() {
            self.start(ui, backend, play, from);
        }
    }

    /// Pauses once it's time to.
    fn go_to_sleep(&mut self, ui: &Context, backend: &Backend) {
        let Some(Sleep::At(time)) = self.sleep else {
            return;
        };
        let left = time.saturating_duration_since(Instant::now());
        if !left.is_zero() {
            return ui.request_repaint_after(left);
        }
        self.sleep = None;
        if let Some(player) = &mut self.player {
            player.set_paused(true);
        }
        self.tell_user(ui, backend, "Paused by the sleep timer");
    }

    /// Says it as the window's other messages, or on the video in a window of
    /// its own.
    fn tell_user(&mut self, ui: &Context, backend: &Backend, words: impl Into<String>) {
        if self.view == View::Floating {
            self.marks.say(ui, words);
        } else {
            backend.notify(NoticeKind::Info, words.into());
        }
    }

    /// Does what was asked for with the keyboard's media keys, or by the
    /// desktop.
    fn obey(&mut self, ui: &Context, backend: &Arc<Backend>, order: Order) {
        let Some(player) = self.player.as_mut().filter(|p| p.request().is_some()) else {
            return;
        };
        match order {
            Order::Pause(paused) => player.set_paused(paused),
            Order::TogglePause => player.toggle_pause(),
            Order::SeekBy(seconds) => player.seek_by(seconds),
            Order::SeekTo(seconds) => player.seek(seconds),
            Order::SetVolume(volume) => player.set_volume(volume),
            Order::SetSpeed(speed) => player.set_speed(speed),
            Order::Stop => self.close(ui),
            Order::Next | Order::Previous => {
                let request = player.request().cloned();
                let play = request.and_then(|request| match order {
                    Order::Next => request.next.as_ref().map(|next| next.play.clone()),
                    _ => request.previous.clone(),
                });
                if let Some(play) = play {
                    self.start(ui, backend, play, None);
                }
            }
        }
    }

    /// What's playing, here or in an mpv of its own.
    fn now(&self, backend: &Backend) -> Option<Now> {
        let Some((player, request)) = self.player.as_ref().and_then(|p| Some((p, p.request()?)))
        else {
            return backend.outside.now();
        };
        let state = player.state();
        Some(Now {
            request: Arc::clone(request),
            position: state.position,
            duration: state.duration,
            paused: state.paused,
        })
    }

    /// Tells the desktop, and Discord if the user wants that, what's playing.
    pub fn tell(&self, backend: &Arc<Backend>) {
        let now = self.now(backend);
        self.tell_discord(backend, now.as_ref());
        let playing = self.player.as_ref().filter(|p| p.request().is_some());
        let state = playing.map(Player::state);
        backend.media_keys.show(
            backend,
            now.map(|now| OnAir {
                volume: state.map_or(100.0, |s| s.volume),
                speed: state.map_or(1.0, |s| s.speed),
                is_outside: state.is_none(),
                now,
            }),
        );
    }

    fn tell_discord(&self, backend: &Backend, now: Option<&Now>) {
        let settings = backend.settings();
        let wanted = &settings.discord;
        let shown = || {
            if !wanted.rich_presence || wanted.client_id.is_empty() {
                return None;
            }
            let now = now?;
            let request = &now.request;
            let media = request.media.as_ref()?;
            let detail = match request.episode {
                0 => request.title.clone(),
                episode => format!("Episode {episode}"),
            };
            let is_running = now.duration > 0.0 && !now.paused;
            Some(Activity {
                application: wanted.client_id.clone(),
                title: media.title(settings.ui.title_language).to_owned(),
                detail,
                image: media.cover().to_owned(),
                times: is_running.then(|| discord::times(now.position, now.duration)),
            })
        };
        backend.discord.show(shown());
    }

    fn is_waiting(&self) -> bool {
        let waits = |player: &Player| player.state().waiting || !player.state().is_loaded();
        match &self.trouble {
            Some(Trouble::Waiting(..)) => true,
            Some(Trouble::Failed { .. }) => false,
            None => self.preparing.is_some() || self.player.as_ref().is_some_and(waits),
        }
    }

    /// Goes on in an mpv of its own.
    fn go_outside(&mut self, ui: &Context, backend: &Arc<Backend>) {
        let playing = self.player.as_ref();
        let playing = playing.and_then(|player| {
            let request = player.request()?;
            Some(request.at(request.stream.clone(), player.state().position))
        });
        let failed = match self.trouble.take() {
            Some(Trouble::Failed { request, .. }) => request.map(|request| *request),
            _ => None,
        };
        if let Some(request) = playing.or(failed) {
            self.leave(ui);
            outside::play(backend, request);
        }
    }

    fn take_screenshot(&mut self, backend: &Backend) {
        let Some(player) = &mut self.player else {
            return;
        };
        match player.take_screenshot() {
            Ok(path) => {
                let text = format!("Screenshot saved in {}", path.display());
                backend.notify(NoticeKind::Success, text);
            }
            Err(e) => backend.notify(NoticeKind::Error, e.to_string()),
        }
    }

    /// Plays from the beginning.
    fn start_over(&mut self) {
        self.resumed_until = 0.0;
        self.is_next_declined = false;
        if let Some(player) = &mut self.player {
            player.start_over();
        }
    }

    /// Where the video went on, while that's told.
    fn resumed_at(&self, ui: &Context) -> Option<String> {
        let left = self.resumed_until - ui.input(|i| i.time);
        let player = self.player.as_ref().filter(|p| p.state().is_loaded())?;
        if left <= 0.0 {
            return None;
        }
        ui.request_repaint_after(Duration::from_secs_f64(left));
        Some(clock(player.request()?.start))
    }
}

/// Whether the user wants it in an mpv of its own.
fn plays_outside(settings: &PlaybackSettings, request: &Request) -> bool {
    let screen = match request.source {
        Source::Local => settings.screen,
        Source::Online => settings.stream_screen,
    };
    (screen == Screen::Mpv) != request.is_elsewhere
}

fn is_fullscreen(ui: &Context) -> bool {
    ui.input_for(ViewportId::ROOT, |i| i.viewport().fullscreen)
        .unwrap_or(false)
}

pub fn toggle_fullscreen(ui: &Context) {
    let is_full = is_fullscreen(ui);
    ui.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Fullscreen(!is_full));
}

fn leave_fullscreen(ui: &Context) {
    ui.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Fullscreen(false));
}
