//! Where videos are watched: over the whole window, or small in its corner
//! while the user looks around.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use egui::{
    Align, Align2, Area, Color32, Context, CursorIcon, Direction, Id, Image, Key, LayerId, Layout,
    Modifiers, Order, PointerButton, Popup, PopupCloseBehavior, Pos2, Rect, Response, Sense, Shape,
    TextureHandle, TextureId, Ui, UiBuilder, ViewportCommand, pos2, vec2,
};
use lucide_icons::Icon;

use super::cx::Cx;
use super::theme::{self, Theme};
use super::widgets::{
    Look, button, menu_choice, menu_item, menu_label, paint_line, paint_picture, video_button,
};
use crate::aniskip::SkipKind;
use crate::backend::{Backend, NoticeKind};
use crate::discord::{self, Activity};
use crate::history::Source;
use crate::jobs::Task;
use crate::library::{SUBTITLE_EXTENSIONS, is_subtitles};
use crate::player::outside::{self, Now};
use crate::player::{
    Graphics, Next, Outcome, Play, Player, Previews, Request, State, TrackKind, prepare,
};
use crate::settings::{PlaybackSettings, Screen, SubtitleStyle};
use crate::torrents::stream::Status;
use crate::util::Result;

use crate::util::format::{clock, count, speed};

/// How long the controls stay once the pointer rests, in seconds.
const RESTS_AFTER: f64 = 2.5;
/// How long before the end what plays next shows, unless there's an ending.
const NEXT_SHOWS_BEFORE: f64 = 15.0;
/// How often what's shown of how a video plays is brought up to date.
const STATS_EVERY: f64 = 1.0;
const SPEEDS: [f64; 7] = [0.5, 0.75, 1.0, 1.25, 1.5, 1.75, 2.0];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum View {
    Closed,
    Full,
    Mini,
}

pub struct Theater {
    graphics: Graphics,
    /// Made when something is first played.
    player: Option<Player>,
    preparing: Option<Task<Result<Request>>>,
    /// What's played comes from a torrent.
    is_torrent: bool,
    view: View,
    /// When the pointer moved last.
    moved_at: f64,
    /// Where the seek bar is being dragged to.
    dragged_to: Option<f64>,
    /// How the subtitles were last told to look, and whether they're raised.
    subtitles: Option<(SubtitleStyle, bool)>,
    /// What plays next was turned down for this episode.
    is_next_declined: bool,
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
            preparing: None,
            is_torrent: false,
            view: View::Closed,
            moved_at: 0.0,
            dragged_to: None,
            subtitles: None,
            is_next_declined: false,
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

    /// Whether a video is running.
    pub fn is_playing(&self) -> bool {
        self.player
            .as_ref()
            .is_some_and(|player| player.request().is_some() && !player.state().paused)
    }

    pub fn play(&mut self, ui: &Context, backend: &Arc<Backend>, play: Play) {
        if self.player.is_none() {
            match Player::new(Arc::clone(backend), &self.graphics, ui) {
                Ok(player) => self.player = Some(player),
                Err(e) => return backend.notify(NoticeKind::Error, e.to_string()),
            }
        }
        self.is_torrent = matches!(play, Play::Torrent(..));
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
        self.preparing = Some(backend.run(move |b| prepare(b, &play)));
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
            self.view = View::Mini;
            ui.send_viewport_cmd(ViewportCommand::Fullscreen(false));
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
        self.preparing = None;
        self.view = View::Closed;
        self.dragged_to = None;
        ui.send_viewport_cmd(ViewportCommand::Fullscreen(false));
    }

    /// Goes on with what's playing. Also needed while the window is hidden.
    pub fn update(&mut self, ui: &Context, backend: &Arc<Backend>) {
        let Some(player) = &mut self.player else {
            return;
        };
        if let Some(result) = self.preparing.as_ref().and_then(Task::take) {
            self.preparing = None;
            match result {
                Ok(request) if plays_outside(&backend.settings().playback, &request) => {
                    self.leave(ui);
                    return outside::play(backend, request);
                }
                Ok(request) => {
                    backend.outside.give_way();
                    if self.view == View::Closed {
                        self.view = View::Full;
                    }
                    self.previews = Some(Previews::new(&request.stream.url));
                    self.is_next_declined = false;
                    player.play(request);
                }
                Err(e) => {
                    backend.notify(NoticeKind::Error, e.to_string());
                    return self.close(ui);
                }
            }
        }
        if let Some(file) = self.choosing.as_ref().and_then(Task::take) {
            self.choosing = None;
            if let Some(file) = file {
                player.add_subtitles(&file);
            }
        }
        let next = player.request().and_then(|r| r.next.clone());
        match player.update() {
            None => {}
            Some(Outcome::Failed(reason)) => {
                backend.notify(NoticeKind::Error, format!("Couldn't play it: {reason}"));
                self.close(ui);
            }
            Some(Outcome::Finished) => {
                let goes_on = backend.settings().playback.auto_play_next && !self.is_next_declined;
                match next.filter(|_| goes_on) {
                    Some(next) => self.play(ui, backend, next.play),
                    None => self.close(ui),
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

    /// Has Discord show what's playing, if the user wants that.
    pub fn tell_discord(&self, backend: &Backend) {
        let settings = backend.settings();
        let wanted = &settings.discord;
        let shown = || {
            if !wanted.rich_presence || wanted.client_id.is_empty() {
                return None;
            }
            let now = self.now(backend)?;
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

    pub fn show(&mut self, ui: &mut Ui, frame: &mut eframe::Frame, cx: &mut Cx<'_>) {
        match self.view {
            View::Closed => {}
            View::Full => self.show_full(ui, frame, cx),
            View::Mini => self.show_mini(ui, frame),
        }
    }

    /// The video's picture, as large as `rect`.
    fn picture(&mut self, ui: &Ui, frame: &mut eframe::Frame, rect: Rect) -> Option<TextureId> {
        let player = self.player.as_mut().filter(|p| p.request().is_some())?;
        let size = rect.size() * ui.pixels_per_point();
        let size = [
            size.x.round().max(1.0) as u32,
            size.y.round().max(1.0) as u32,
        ];
        match player.draw(frame, size) {
            Ok(texture) => Some(texture),
            Err(e) => {
                crate::log!("video: {e}");
                None
            }
        }
    }

    // --- small ------------------------------------------------------------------

    fn show_mini(&mut self, ui: &Ui, frame: &mut eframe::Frame) {
        let window = ui.ctx().content_rect();
        let size = vec2(384.0, 216.0);
        let rect = Rect::from_min_size(window.max - size - vec2(20.0, 20.0), size);
        let picture = self.picture(ui, frame, rect);
        let area = Area::new(Id::unique("mini player"))
            .order(Order::Middle)
            .fixed_pos(rect.min);
        area.show(ui.ctx(), |ui| {
            let (_, response) = ui.allocate_exact_size(size, Sense::click());
            ui.painter()
                .rect_filled(rect.expand(1.0), 11.0, Theme::of(ui.ctx()).ink(0.25));
            paint_video(ui, rect, picture, 10.0);
            let is_shown = ui.rect_contains_pointer(rect);
            if self.is_waiting() {
                spinner(ui, rect);
            } else if is_shown {
                ui.painter()
                    .rect_filled(rect, 10.0, Color32::from_black_alpha(120));
            }
            if is_shown {
                self.mini_buttons(ui, rect);
            } else if response.clicked() {
                self.view = View::Full;
            }
        });
    }

    fn mini_buttons(&mut self, ui: &mut Ui, rect: Rect) {
        let top = rect.shrink(8.0).with_max_y(rect.top() + 46.0);
        ui.scope_builder(UiBuilder::new().max_rect(top), |ui| {
            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                if video_button(ui, Icon::X, 18.0, "Close").clicked() {
                    self.close(ui.ctx());
                }
                if video_button(ui, Icon::Maximize2, 16.0, "Back to the video").clicked() {
                    self.view = View::Full;
                }
            });
        });
        let middle = Rect::from_center_size(rect.center(), vec2(150.0, 46.0));
        ui.scope_builder(UiBuilder::new().max_rect(middle), |ui| {
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                self.transport(ui, 22.0);
            });
        });
    }

    // --- over the whole window ------------------------------------------------------

    fn show_full(&mut self, ui: &mut Ui, frame: &mut eframe::Frame, cx: &mut Cx<'_>) {
        let rect = ui.ctx().content_rect();
        let picture = self.picture(ui, frame, rect);
        ui.painter().rect_filled(rect, 0.0, Color32::BLACK);
        paint_video(ui, rect, picture, 0.0);

        let screen = ui.interact(rect, ui.scope_id().with("screen"), Sense::click());
        if screen.double_clicked() {
            toggle_fullscreen(ui.ctx());
        }
        self.keys(ui, cx);
        if self.view != View::Full {
            return;
        }
        if screen.clicked()
            && let Some(player) = &mut self.player
        {
            player.toggle_pause();
        }

        let is_shown = self.are_controls_shown(ui, &screen);
        let strength =
            ui.ctx()
                .animate_bool_with_time(ui.scope_id().with("controls"), is_shown, 0.2);
        if self.is_waiting() {
            spinner(ui, rect);
            if self.is_torrent {
                let below = rect.center() + vec2(0.0, 48.0);
                let color = Color32::from_white_alpha(200);
                let text = torrent_status(cx.backend.torrents.streamer.status());
                let font = theme::medium(13.5);
                let center = egui::Align2::CENTER_CENTER;
                ui.painter().text(below, center, text, font, color);
            }
        }
        self.take_dropped_subtitles(ui);
        let next = self.next_to_offer(&cx.settings.playback).cloned();
        self.skip_button(ui, rect, strength, next.is_some());
        if cx.settings.playback.stats {
            self.show_stats(ui, rect);
        }
        if strength > 0.0 {
            ui.scope(|ui| {
                ui.set_opacity(strength);
                self.top(ui, rect, cx);
                self.bottom(ui, rect, cx);
            });
        }
        if !is_shown {
            ui.ctx().set_cursor_icon(CursorIcon::None);
        }
        if let Some(next) = next {
            self.next_card(ui, rect, strength, cx, next);
        }
        let look = (cx.settings.playback.subtitles, is_shown);
        if let Some(player) = &self.player
            && self.subtitles != Some(look)
        {
            self.subtitles = Some(look);
            player.style_subtitles(look.0, look.1);
        }
    }

    fn is_waiting(&self) -> bool {
        let waits = |player: &Player| player.state().waiting || !player.state().is_loaded();
        self.preparing.is_some() || self.player.as_ref().is_some_and(waits)
    }

    fn are_controls_shown(&mut self, ui: &Ui, screen: &Response) -> bool {
        let now = ui.input(|i| i.time);
        let has_moved = ui.input(|i| i.pointer.delta() != egui::Vec2::ZERO || i.pointer.any_down());
        // On the controls themselves, it isn't resting.
        let is_on_controls = ui.input(|i| i.pointer.has_pointer()) && !screen.hovered();
        if has_moved || is_on_controls || self.dragged_to.is_some() || Popup::is_any_open(ui.ctx())
        {
            self.moved_at = now;
        }
        let left = self.moved_at + RESTS_AFTER - now;
        if left > 0.0 {
            let left = std::time::Duration::from_secs_f64(left);
            ui.ctx().request_repaint_after(left);
        }
        let is_paused = self.player.as_ref().is_some_and(|p| p.state().paused);
        left > 0.0 || is_paused || self.is_waiting()
    }

    fn top(&mut self, ui: &mut Ui, screen: Rect, cx: &Cx<'_>) {
        let rect = screen.with_max_y(screen.top() + 110.0);
        shade(
            ui,
            rect,
            Color32::from_black_alpha(190),
            Color32::TRANSPARENT,
        );
        let request = self.player.as_ref().and_then(Player::request);
        let (name, mut detail) =
            request.map_or_else(Default::default, |request| match &request.media {
                Some(media) if request.episode > 0 => {
                    let mut detail = format!("Episode {}", request.episode);
                    if !request.title.is_empty() && request.title != detail {
                        detail += &format!(" · {}", request.title);
                    }
                    (cx.title(media).to_owned(), detail)
                }
                Some(media) => (cx.title(media).to_owned(), request.title.clone()),
                None => (request.title.clone(), String::new()),
            });
        let row = rect.shrink2(vec2(18.0, 14.0)).with_max_y(rect.top() + 58.0);
        ui.scope_builder(UiBuilder::new().max_rect(row), |ui| {
            if video_button(ui, Icon::ArrowLeft, 20.0, "Close (q)").clicked() {
                self.close(ui.ctx());
            }
        });
        if self.is_torrent && !self.is_waiting() {
            let status = torrent_status(cx.backend.torrents.streamer.status());
            detail = [detail, status].join(" · ");
        }
        let at = row.min + vec2(50.0, 1.0);
        let width = row.width() - 60.0;
        let painter = ui.painter();
        paint_line(painter, at, &name, theme::bold(16.0), Color32::WHITE, width);
        let at = at + vec2(0.0, 21.0);
        let faint = Color32::from_white_alpha(170);
        paint_line(painter, at, &detail, theme::sans(13.0), faint, width);
    }

    fn bottom(&mut self, ui: &mut Ui, screen: Rect, cx: &Cx<'_>) {
        let rect = screen.with_min_y(screen.bottom() - 150.0);
        shade(
            ui,
            rect,
            Color32::TRANSPARENT,
            Color32::from_black_alpha(215),
        );
        let inner = rect.shrink2(vec2(24.0, 0.0));
        let seek = Rect::from_min_max(
            pos2(inner.left(), inner.bottom() - 84.0),
            pos2(inner.right(), inner.bottom() - 60.0),
        );
        self.seek_bar(ui, seek, cx);

        let row = inner
            .with_min_y(inner.bottom() - 56.0)
            .with_max_y(inner.bottom() - 12.0);
        ui.scope_builder(UiBuilder::new().id_salt("left").max_rect(row), |ui| {
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                self.transport(ui, 21.0);
                self.next_button(ui, cx);
                self.volume(ui, cx.settings.playback.max_volume());
                self.time(ui);
            });
        });
        ui.scope_builder(UiBuilder::new().id_salt("right").max_rect(row), |ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let is_full = ui.input(|i| i.viewport().fullscreen).unwrap_or(false);
                let symbol = if is_full {
                    Icon::Minimize
                } else {
                    Icon::Maximize
                };
                if video_button(ui, symbol, 20.0, "Fullscreen (f)").clicked() {
                    toggle_fullscreen(ui.ctx());
                }
                if video_button(ui, Icon::PictureInPicture2, 20.0, "Small player (p)").clicked() {
                    self.shrink(ui.ctx());
                }
                self.settings_menu(ui, cx);
                self.tracks_menu(ui, cx);
            });
        });
    }

    fn shrink(&mut self, ui: &Context) {
        self.view = View::Mini;
        ui.send_viewport_cmd(ViewportCommand::Fullscreen(false));
    }

    /// Play or pause, between 10 seconds back and forward.
    fn transport(&mut self, ui: &mut Ui, size: f32) {
        let Some(player) = &mut self.player else {
            return;
        };
        let (symbol, label) = if player.state().paused {
            (Icon::Play, "Play (k)")
        } else {
            (Icon::Pause, "Pause (k)")
        };
        if video_button(ui, symbol, size, label).clicked() {
            player.toggle_pause();
        }
        for (symbol, label, seconds) in [
            (Icon::RotateCcw, "Back 10s (j)", -10.0),
            (Icon::RotateCw, "Forward 10s (l)", 10.0),
        ] {
            let button = video_button(ui, symbol, size, label);
            let font = theme::bold(size * 0.36);
            let center = button.rect.center() + vec2(0.0, 0.5);
            ui.painter()
                .text(center, Align2::CENTER_CENTER, "10", font, Color32::WHITE);
            if button.clicked() {
                player.seek_by(seconds);
            }
        }
    }

    fn next_button(&mut self, ui: &mut Ui, cx: &Cx<'_>) {
        let next = self
            .player
            .as_ref()
            .and_then(Player::request)
            .and_then(|request| request.next.as_ref());
        if let Some(next) = next
            && video_button(ui, Icon::SkipForward, 20.0, "Next episode (n)").clicked()
        {
            let play = next.play.clone();
            self.play(ui.ctx(), cx.backend, play);
        }
    }

    fn volume(&mut self, ui: &mut Ui, max: f64) {
        let Some(player) = &mut self.player else {
            return;
        };
        let volume = if player.state().muted {
            0.0
        } else {
            player.state().volume
        };
        let symbol = match volume {
            0.0 => Icon::VolumeX,
            v if v < 50.0 => Icon::Volume1,
            _ => Icon::Volume2,
        };
        if video_button(ui, symbol, 20.0, "Mute (m)").clicked() {
            player.toggle_mute();
        }
        let (rect, response) = ui.allocate_exact_size(vec2(84.0, 28.0), Sense::click_and_drag());
        if let Some(at) = response.interact_pointer_pos() {
            player.set_volume(f64::from(share_at(rect, at)) * max);
        }
        let line = Rect::from_center_size(rect.center(), vec2(rect.width(), 4.0));
        let share = (volume / max).min(1.0) as f32;
        let end = line.left() + line.width() * share;
        let painter = ui.painter();
        painter.rect_filled(line, 2.0, Color32::from_white_alpha(64));
        painter.rect_filled(line.with_max_x(end), 2.0, Color32::WHITE);
        if response.hovered() || response.dragged() {
            painter.circle_filled(pos2(end, line.center().y), 6.0, Color32::WHITE);
        }
        if volume > 100.0 {
            let font = theme::medium(12.0);
            let color = Color32::from_white_alpha(200);
            ui.label(
                egui::RichText::new(format!("{volume:.0}%"))
                    .font(font)
                    .color(color),
            );
        }
        response.on_hover_cursor(CursorIcon::PointingHand);
        ui.add_space(10.0);
    }

    fn time(&self, ui: &mut Ui) {
        let Some(player) = &self.player else {
            return;
        };
        let state = player.state();
        let at = self.dragged_to.unwrap_or(state.position);
        let text = format!("{} / {}", clock(at), clock(state.duration));
        let text = egui::RichText::new(text).font(theme::medium(13.0));
        ui.label(text.color(Color32::from_white_alpha(225)));
    }

    /// Click or drag along it. In parts, at the opening and the ending.
    fn seek_bar(&mut self, ui: &mut Ui, rect: Rect, cx: &Cx<'_>) {
        let Some(player) = &mut self.player else {
            return;
        };
        let response = ui.interact(rect, ui.scope_id().with("seek"), Sense::click_and_drag());
        let total = player.state().duration;
        let time_at = |at: Pos2| f64::from(share_at(rect, at)) * total;
        if player.state().is_loaded() {
            if let Some(at) = response.interact_pointer_pos() {
                self.dragged_to = Some(time_at(at));
            }
            if response.drag_stopped() || response.clicked() {
                player.seek(self.dragged_to.take().unwrap_or_default());
            }
        }
        let state = player.state();
        let shown = self.dragged_to.unwrap_or(state.position);
        let is_active = response.hovered() || self.dragged_to.is_some();
        paint_seek_bar(ui, rect, state, shown, is_active);

        let pointed = response.hover_pos().map(time_at);
        if let Some(time) = self.dragged_to.or(pointed).filter(|_| state.is_loaded()) {
            let part = state.skips.iter().find(|s| s.start <= time && time < s.end);
            let label = part.map_or_else(
                || clock(time),
                |part| format!("{} · {}", part.kind.label(), clock(time)),
            );
            let x = rect.left() + (time / total) as f32 * rect.width();
            let x = x.clamp(rect.left() + 50.0, rect.right() - 50.0);
            let font = theme::medium(12.5);
            let at = pos2(x, rect.top() - 4.0);
            ui.painter()
                .text(at, Align2::CENTER_BOTTOM, label, font, Color32::WHITE);
            let previews = self.previews.as_mut();
            if let Some(picture) = previews.and_then(|p| p.at(ui.ctx(), cx.backend, time)) {
                paint_preview(ui, &picture, at - vec2(0.0, 22.0), rect);
            }
        }
        response.on_hover_cursor(CursorIcon::PointingHand);
    }

    /// `is_next_shown`: that card is where the button would be, and skips the
    /// ending too.
    fn skip_button(&mut self, ui: &mut Ui, screen: Rect, controls: f32, is_next_shown: bool) {
        let Some(player) = &mut self.player else {
            return;
        };
        let is_last = |kind| matches!(kind, SkipKind::Ending | SkipKind::Preview);
        let skip = player.state().current_skip();
        let Some(skip) = skip.filter(|skip| !(is_next_shown && is_last(skip.kind))) else {
            return;
        };
        let bottom = screen.bottom() - 40.0 - 70.0 * controls;
        let rect = Rect::from_min_max(
            pos2(screen.right() - 260.0, bottom - 40.0),
            pos2(screen.right() - 28.0, bottom),
        );
        ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let label = format!("Skip {}", skip.kind.label().to_lowercase());
                if button(ui, Look::OnArt, Some(Icon::FastForward), &label).clicked() {
                    player.skip(skip);
                }
            });
        });
    }

    // --- what plays next ------------------------------------------------------------

    /// What to offer now: shown from the ending on.
    fn next_to_offer(&mut self, settings: &PlaybackSettings) -> Option<&Next> {
        let player = self.player.as_ref()?;
        let (state, request) = (player.state(), player.request()?);
        let ending = state.skips.iter().find(|skip| {
            skip.kind == SkipKind::Ending
                && skip.start > state.duration / 2.0
                && !settings.skip_outro_ani_skip
        });
        let from = ending.map_or(state.duration - NEXT_SHOWS_BEFORE, |skip| skip.start);
        if state.position < from - 5.0 {
            // Gone back: it's offered anew.
            self.is_next_declined = false;
        }
        let is_due = state.duration > 60.0 && state.position >= from;
        request
            .next
            .as_ref()
            .filter(|_| is_due && !self.is_next_declined)
    }

    fn next_card(&mut self, ui: &mut Ui, screen: Rect, controls: f32, cx: &mut Cx<'_>, next: Next) {
        let Some(state) = self.player.as_ref().map(Player::state) else {
            return;
        };
        let left = (state.duration - state.position) / state.speed.max(0.1);
        let caption = if cx.settings.playback.auto_play_next && left <= 10.0 {
            format!("Next in {:.0}s", left.ceil())
        } else {
            "Up next".to_owned()
        };
        let size = vec2(380.0, 140.0);
        let bottom = screen.bottom() - 36.0 - 76.0 * controls;
        let rect = Rect::from_min_size(pos2(screen.right() - 28.0 - size.x, bottom - size.y), size);
        // Clicks beside its buttons don't pause the video below.
        ui.interact(rect, ui.scope_id().with("next"), Sense::click());
        ui.painter()
            .rect_filled(rect, 10.0, Color32::from_black_alpha(225));
        let inner = rect.shrink(14.0);
        let mut words = inner.min;
        if !next.image.is_empty() {
            let picture = Rect::from_min_size(inner.min, vec2(112.0, 63.0));
            paint_picture(ui, cx.images, &next.image, picture, 6.0, 1.0);
            words.x = picture.right() + 14.0;
        }
        let width = inner.right() - words.x;
        let faint = Color32::from_white_alpha(160);
        let painter = ui.painter();
        paint_line(painter, words, &caption, theme::sans(12.0), faint, width);
        let at = words + vec2(0.0, 18.0);
        paint_line(
            painter,
            at,
            &next.title,
            theme::bold(14.5),
            Color32::WHITE,
            width,
        );
        let at = at + vec2(0.0, 22.0);
        paint_line(painter, at, &next.detail, theme::sans(12.0), faint, width);

        let buttons = inner.with_min_y(inner.bottom() - 36.0);
        ui.scope_builder(UiBuilder::new().max_rect(buttons), |ui| {
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                if button(ui, Look::OnArt, Some(Icon::Play), "Play now").clicked() {
                    self.play(ui.ctx(), cx.backend, next.play);
                }
                if video_button(ui, Icon::X, 18.0, "Not now (Esc)").clicked() {
                    self.is_next_declined = true;
                }
            });
        });
    }

    // --- subtitles, and how it plays ------------------------------------------------------

    /// Subtitle files can be dropped on the video.
    fn take_dropped_subtitles(&mut self, ui: &Ui) {
        let dropped = ui.input(|i| i.raw.dropped_files.clone());
        for file in dropped {
            if is_subtitles(file.path())
                && let Some(player) = &self.player
            {
                player.add_subtitles(file.path());
            }
        }
    }

    fn show_stats(&mut self, ui: &Ui, screen: Rect) {
        let Some(player) = self.player.as_ref().filter(|p| p.state().is_loaded()) else {
            return;
        };
        let now = ui.input(|i| i.time);
        if now - self.stats.0 >= STATS_EVERY {
            self.stats = (now, player.stats());
        }
        ui.ctx()
            .request_repaint_after(Duration::from_secs_f64(STATS_EVERY));
        let rows = &self.stats.1;
        let size = vec2(430.0, rows.len() as f32 * 19.0 + 18.0);
        let rect = Rect::from_min_size(screen.min + vec2(20.0, 76.0), size);
        let painter = ui.painter();
        painter.rect_filled(rect, 8.0, Color32::from_black_alpha(170));
        for (index, (name, value)) in rows.iter().enumerate() {
            let at = rect.min + vec2(14.0, 9.0 + index as f32 * 19.0);
            let faint = Color32::from_white_alpha(150);
            paint_line(painter, at, name, theme::sans(12.0), faint, 70.0);
            let at = at + vec2(76.0, 0.0);
            let width = rect.right() - at.x - 12.0;
            paint_line(
                painter,
                at,
                value,
                theme::medium(12.0),
                Color32::WHITE,
                width,
            );
        }
    }

    fn take_screenshot(&self, backend: &Backend) {
        let Some(player) = &self.player else {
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

    fn tracks_menu(&mut self, ui: &mut Ui, cx: &Cx<'_>) {
        let Some(player) = &mut self.player else {
            return;
        };
        let opener = video_button(ui, Icon::Captions, 20.0, "Subtitles and audio");
        let mut chosen = None;
        let mut delay = player.state().subtitle_delay;
        let mut wants_file = false;
        let popup = Popup::menu(&opener).close_behavior(PopupCloseBehavior::CloseOnClickOutside);
        popup.show(|ui| {
            let tracks = &player.state().tracks;
            let of_kind = |kind| tracks.iter().filter(move |t| t.kind == kind);
            if of_kind(TrackKind::Audio).count() > 1 {
                menu_label(ui, "Audio");
                for track in of_kind(TrackKind::Audio) {
                    if menu_choice(ui, track.selected, &track.label()) {
                        chosen = Some((TrackKind::Audio, Some(track.id)));
                    }
                }
                ui.separator();
            }
            menu_label(ui, "Subtitles");
            let is_off = !of_kind(TrackKind::Sub).any(|t| t.selected);
            if menu_choice(ui, is_off, "Off") {
                chosen = Some((TrackKind::Sub, None));
            }
            for track in of_kind(TrackKind::Sub) {
                if menu_choice(ui, track.selected, &track.label()) {
                    chosen = Some((TrackKind::Sub, Some(track.id)));
                }
            }
            wants_file = menu_item(ui, Icon::FolderOpen, "Load a file…");
            if !is_off {
                ui.separator();
                let timing = match delay {
                    0.0 => "Timing".to_owned(),
                    _ => format!("Timing: {delay:+.1} s"),
                };
                menu_label(ui, &timing);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    for step in [-0.5, -0.1, 0.1, 0.5] {
                        if button(ui, Look::Word, None, &format!("{step:+}")).clicked() {
                            delay += step;
                        }
                    }
                });
                if delay != 0.0 && menu_item(ui, Icon::RotateCcw, "Reset timing") {
                    delay = 0.0;
                }
            }
            if chosen.is_some() || wants_file {
                ui.close();
            }
        });
        if delay != player.state().subtitle_delay {
            player.delay_subtitles(delay);
        }
        if let Some((kind, id)) = chosen {
            player.choose_track(kind, id);
        }
        if wants_file && self.choosing.is_none() {
            let choose = |_: &_| {
                let files = rfd::FileDialog::new().add_filter("Subtitles", SUBTITLE_EXTENSIONS);
                files.pick_file()
            };
            self.choosing = Some(cx.backend.run(choose));
        }
    }

    fn settings_menu(&mut self, ui: &mut Ui, cx: &Cx<'_>) {
        let Some(player) = &mut self.player else {
            return;
        };
        let button = video_button(ui, Icon::Settings, 20.0, "Speed and more");
        let mut settings = cx.settings.clone();
        let mut wants_screenshot = false;
        let mut goes_outside = false;
        Popup::menu(&button).show(|ui| {
            menu_label(ui, "Speed");
            for speed in SPEEDS {
                let is_on = (player.state().speed - speed).abs() < 0.01;
                if menu_choice(ui, is_on, &format!("{speed}×")) {
                    player.set_speed(speed);
                }
            }
            ui.separator();
            if menu_item(ui, Icon::SkipBack, "Start over") {
                player.seek(0.0);
            }
            wants_screenshot = menu_item(ui, Icon::Camera, "Screenshot (Shift+S)");
            goes_outside = menu_item(ui, Icon::ExternalLink, "Go on in mpv");
            let playback = &mut settings.playback;
            if menu_choice(ui, playback.volume_boost, "Volume up to 300%") {
                playback.volume_boost ^= true;
            }
            if menu_choice(ui, playback.stats, "Stats (i)") {
                playback.stats ^= true;
            }
        });
        if settings != *cx.settings {
            settings.playback.volume = player.state().volume;
            cx.backend.save_settings(settings);
            player.set_volume(player.state().volume);
        }
        if wants_screenshot {
            self.take_screenshot(cx.backend);
        }
        if goes_outside {
            self.go_outside(ui.ctx(), cx.backend);
        }
    }

    /// Goes on in an mpv of its own.
    fn go_outside(&mut self, ui: &Context, backend: &Arc<Backend>) {
        let playing = self.player.as_ref();
        let request = playing.and_then(|player| {
            Some(Request {
                start: player.state().position,
                ..Request::clone(player.request()?)
            })
        });
        if let Some(request) = request {
            self.leave(ui);
            outside::play(backend, request);
        }
    }

    // --- keys -----------------------------------------------------------------------

    fn keys(&mut self, ui: &Ui, cx: &Cx<'_>) {
        // A button clicked before would take the space bar.
        ui.memory_mut(|m| {
            if let Some(id) = m.focused() {
                m.surrender_focus(id);
            }
        });
        let pressed = |key| ui.input(|i| i.key_pressed(key) && i.modifiers.is_none());
        if pressed(Key::Q) || ui.input(|i| i.pointer.button_clicked(PointerButton::Extra1)) {
            return self.close(ui.ctx());
        }
        if pressed(Key::F) {
            toggle_fullscreen(ui.ctx());
        }
        if pressed(Key::Escape) && !Popup::is_any_open(ui.ctx()) {
            if self.next_to_offer(&cx.settings.playback).is_some() {
                self.is_next_declined = true;
            } else if ui.input(|i| i.viewport().fullscreen).unwrap_or(false) {
                toggle_fullscreen(ui.ctx());
            } else {
                return self.close(ui.ctx());
            }
        }
        if pressed(Key::P) {
            return self.shrink(ui.ctx());
        }
        if ui.input_mut(|i| i.consume_key(Modifiers::SHIFT, Key::S)) {
            self.take_screenshot(cx.backend);
        }
        if pressed(Key::I) {
            let mut settings = cx.settings.clone();
            settings.playback.stats ^= true;
            cx.backend.save_settings(settings);
        }
        let Some(player) = &mut self.player else {
            return;
        };
        let volume = player.state().volume;
        let speed = player.state().speed;
        let delay = player.state().subtitle_delay;
        let scrolled = f64::from(ui.input(|i| i.smooth_scroll_delta().y));
        if scrolled != 0.0 && !Popup::is_any_open(ui.ctx()) {
            player.set_volume(volume + scrolled / 10.0);
        }
        let mut has_acted = true;
        match () {
            () if pressed(Key::Space) || pressed(Key::K) => player.toggle_pause(),
            () if pressed(Key::J) => player.seek_by(-10.0),
            () if pressed(Key::L) => player.seek_by(10.0),
            () if pressed(Key::ArrowLeft) => player.seek_by(-5.0),
            () if pressed(Key::ArrowRight) => player.seek_by(5.0),
            () if pressed(Key::ArrowUp) => player.set_volume(volume + 5.0),
            () if pressed(Key::ArrowDown) => player.set_volume(volume - 5.0),
            () if pressed(Key::M) => player.toggle_mute(),
            () if pressed(Key::Comma) => player.step_frame(true),
            () if pressed(Key::Period) => player.step_frame(false),
            () if pressed(Key::OpenBracket) => player.set_speed((speed - 0.25).max(0.25)),
            () if pressed(Key::CloseBracket) => player.set_speed((speed + 0.25).min(3.0)),
            () if pressed(Key::Z) => player.delay_subtitles(delay - 0.1),
            () if pressed(Key::X) => player.delay_subtitles(delay + 0.1),
            () if pressed(Key::S) => {
                if let Some(skip) = player.state().current_skip() {
                    player.skip(skip);
                }
            }
            () => has_acted = false,
        }
        let other = match player.request() {
            Some(request) if pressed(Key::N) => request.next.as_ref().map(|n| n.play.clone()),
            Some(request) if pressed(Key::B) => request.previous.clone(),
            _ => None,
        };
        if has_acted {
            self.moved_at = ui.input(|i| i.time);
        }
        if let Some(play) = other {
            self.play(ui.ctx(), cx.backend, play);
        }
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

/// How the torrent that's played is doing, in words.
fn torrent_status(status: Option<Status>) -> String {
    match status {
        None => "Finding out what's in the torrent".to_owned(),
        Some(status) if status.progress >= 1.0 => "All here".to_owned(),
        Some(status) if status.peers == 0 => "Looking for people who have it".to_owned(),
        Some(status) => format!(
            "{} from {} · {:.0}% here",
            speed(status.speed as i64),
            count(status.peers, "peer"),
            status.progress * 100.0
        ),
    }
}

fn toggle_fullscreen(ui: &Context) {
    let is_full = ui.input(|i| i.viewport().fullscreen).unwrap_or(false);
    ui.send_viewport_cmd(ViewportCommand::Fullscreen(!is_full));
}

/// How far along `rect` a point is, 0 to 1.
fn share_at(rect: Rect, at: Pos2) -> f32 {
    ((at.x - rect.left()) / rect.width()).clamp(0.0, 1.0)
}

fn shade(ui: &Ui, rect: Rect, from: Color32, to: Color32) {
    let shape = Shape::gradient_rect(rect, Direction::TopDown, [from, to]);
    ui.painter().add(shape);
}

fn spinner(ui: &Ui, rect: Rect) {
    let rect = Rect::from_center_size(rect.center(), vec2(42.0, 42.0));
    egui::Spinner::new()
        .color(Color32::WHITE)
        .paint_at(ui, rect);
}

fn paint_video(ui: &Ui, rect: Rect, picture: Option<TextureId>, radius: f32) {
    ui.painter().rect_filled(rect, radius, Color32::BLACK);
    if let Some(texture) = picture {
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        let shape = egui::epaint::RectShape::filled(rect, radius, Color32::WHITE);
        ui.painter().add(shape.with_texture(texture, uv));
    }
}

fn paint_seek_bar(ui: &Ui, rect: Rect, state: &State, shown: f64, is_active: bool) {
    let theme = Theme::of(ui.ctx());
    let painter = ui.painter();
    let height = if is_active { 6.0 } else { 4.0 };
    let bar = Rect::from_center_size(rect.center(), vec2(rect.width(), height));
    let total = state.duration.max(1.0);
    let x_of = |time: f64| bar.left() + (time / total).clamp(0.0, 1.0) as f32 * bar.width();

    let mut cuts: Vec<f64> = state.skips.iter().flat_map(|s| [s.start, s.end]).collect();
    cuts.retain(|cut| (1.0..total - 1.0).contains(cut));
    cuts.extend([0.0, total]);
    cuts.sort_by(f64::total_cmp);
    cuts.dedup();
    for part in cuts.windows(2) {
        let gap = if part[1] < total { 3.0 } else { 0.0 };
        let left = x_of(part[0]);
        let rect = bar
            .with_min_x(left)
            .with_max_x((x_of(part[1]) - gap).max(left));
        painter.rect_filled(rect, height / 2.0, Color32::from_white_alpha(64));
        let layers = [
            (state.buffered, Color32::from_white_alpha(76)),
            (shown, theme.accent_on_art()),
        ];
        for (until, color) in layers {
            let end = x_of(until).min(rect.right());
            if end > rect.left() {
                painter.rect_filled(rect.with_max_x(end), height / 2.0, color);
            }
        }
    }
    if is_active {
        painter.circle_filled(
            pos2(x_of(shown), bar.center().y),
            7.0,
            theme.accent_on_art(),
        );
    }
}

/// A scene over the seek bar, its bottom's middle at `at`.
fn paint_preview(ui: &mut Ui, picture: &TextureHandle, at: Pos2, bar: Rect) {
    let size = picture.resolution_vec2();
    let size = vec2(200.0, 200.0 * size.y / size.x.max(1.0));
    let half = size.x / 2.0;
    let x = at.x.clamp(bar.left() + half, bar.right() - half);
    let rect = Rect::from_min_size(pos2(x - half, at.y - size.y), size);
    // Also over what's next.
    let layer = LayerId::new(Order::Foreground, ui.scope_id().with("preview"));
    ui.scope_builder(UiBuilder::new().layer_id(layer), |ui| {
        ui.painter()
            .rect_filled(rect.expand(1.5), 7.0, Color32::from_white_alpha(90));
        Image::from_texture((picture.id(), size))
            .corner_radius(6.0)
            .paint_at(ui, rect);
    });
}
