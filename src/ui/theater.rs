//! Where videos are watched: over the whole window, or small in its corner
//! while the user looks around.

use std::sync::Arc;

use egui::{
    Align, Align2, Area, Color32, Context, CursorIcon, Direction, Id, Key, Layout, Order,
    PointerButton, Popup, Pos2, Rect, Response, Sense, Shape, TextureId, Ui, UiBuilder,
    ViewportCommand, pos2, vec2,
};
use lucide_icons::Icon;

use super::cx::Cx;
use super::theme::{self, Theme};
use super::widgets::{Look, button, menu_choice, menu_item, menu_label, paint_line, video_button};
use crate::backend::{Backend, NoticeKind};
use crate::jobs::Task;
use crate::player::{Graphics, Outcome, Play, Player, Request, State, TrackKind, prepare};
use crate::torrents::stream::Status;
use crate::util::Result;
use crate::util::format::clock;
use crate::util::format::{count, speed};

/// How long the controls stay once the pointer rests, in seconds.
const RESTS_AFTER: f64 = 2.5;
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
    are_subtitles_raised: bool,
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
            are_subtitles_raised: false,
        }
    }

    pub fn is_full(&self) -> bool {
        self.view == View::Full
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
        self.preparing = Some(backend.run(move |b| prepare(b, &play)));
        if self.view == View::Closed {
            self.view = View::Full;
        }
        self.moved_at = ui.input(|i| i.time);
    }

    fn close(&mut self, ui: &Context) {
        if let Some(player) = &mut self.player {
            player.stop();
            player.forget_torrent();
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
                Ok(request) => player.play(request),
                Err(e) => {
                    backend.notify(NoticeKind::Error, e.to_string());
                    return self.close(ui);
                }
            }
        }
        let request = player.request().cloned();
        match player.update() {
            None => {}
            Some(Outcome::Failed(reason)) => {
                backend.notify(NoticeKind::Error, format!("Couldn't play it: {reason}"));
                self.close(ui);
            }
            Some(Outcome::Finished) => {
                let next = request.and_then(|r| r.next());
                match next.filter(|_| backend.settings().playback.auto_play_next) {
                    Some(next) => self.play(ui, backend, next),
                    None => self.close(ui),
                }
            }
        }
    }

    pub fn show(&mut self, ui: &mut Ui, frame: &mut eframe::Frame, cx: &Cx<'_>) {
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
                eprintln!("video: {e}");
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

    fn show_full(&mut self, ui: &mut Ui, frame: &mut eframe::Frame, cx: &Cx<'_>) {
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
        self.skip_button(ui, rect, strength);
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
        if let Some(player) = &self.player
            && self.are_subtitles_raised != is_shown
        {
            self.are_subtitles_raised = is_shown;
            player.raise_subtitles(is_shown);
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
        self.seek_bar(ui, seek);

        let row = inner
            .with_min_y(inner.bottom() - 56.0)
            .with_max_y(inner.bottom() - 12.0);
        ui.scope_builder(UiBuilder::new().id_salt("left").max_rect(row), |ui| {
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                self.transport(ui, 21.0);
                self.next_button(ui, cx);
                self.volume(ui);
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
                if let Some(player) = &mut self.player {
                    settings_menu(ui, player);
                    tracks_menu(ui, player);
                }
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
            .and_then(Request::next);
        if let Some(next) = next
            && video_button(ui, Icon::SkipForward, 20.0, "Next episode (n)").clicked()
        {
            self.play(ui.ctx(), cx.backend, next);
        }
    }

    fn volume(&mut self, ui: &mut Ui) {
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
            player.set_volume(f64::from(share_at(rect, at)) * 100.0);
        }
        let line = Rect::from_center_size(rect.center(), vec2(rect.width(), 4.0));
        let share = (volume / 100.0).min(1.0) as f32;
        let end = line.left() + line.width() * share;
        let painter = ui.painter();
        painter.rect_filled(line, 2.0, Color32::from_white_alpha(64));
        painter.rect_filled(line.with_max_x(end), 2.0, Color32::WHITE);
        if response.hovered() || response.dragged() {
            painter.circle_filled(pos2(end, line.center().y), 6.0, Color32::WHITE);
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
    fn seek_bar(&mut self, ui: &mut Ui, rect: Rect) {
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
        }
        response.on_hover_cursor(CursorIcon::PointingHand);
    }

    fn skip_button(&mut self, ui: &mut Ui, screen: Rect, controls: f32) {
        let Some(player) = &mut self.player else {
            return;
        };
        let Some(skip) = player.state().current_skip() else {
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
            if ui.input(|i| i.viewport().fullscreen).unwrap_or(false) {
                toggle_fullscreen(ui.ctx());
            } else {
                return self.close(ui.ctx());
            }
        }
        if pressed(Key::P) {
            return self.shrink(ui.ctx());
        }
        let Some(player) = &mut self.player else {
            return;
        };
        let volume = player.state().volume;
        let speed = player.state().speed;
        let scrolled = f64::from(ui.input(|i| i.smooth_scroll_delta().y));
        if scrolled != 0.0 && !Popup::is_any_open(ui.ctx()) {
            player.set_volume((volume + scrolled / 10.0).min(100.0));
        }
        let mut has_acted = true;
        match () {
            () if pressed(Key::Space) || pressed(Key::K) => player.toggle_pause(),
            () if pressed(Key::J) => player.seek_by(-10.0),
            () if pressed(Key::L) => player.seek_by(10.0),
            () if pressed(Key::ArrowLeft) => player.seek_by(-5.0),
            () if pressed(Key::ArrowRight) => player.seek_by(5.0),
            () if pressed(Key::ArrowUp) => player.set_volume((volume + 5.0).min(100.0)),
            () if pressed(Key::ArrowDown) => player.set_volume(volume - 5.0),
            () if pressed(Key::M) => player.toggle_mute(),
            () if pressed(Key::Comma) => player.step_frame(true),
            () if pressed(Key::Period) => player.step_frame(false),
            () if pressed(Key::OpenBracket) => player.set_speed((speed - 0.25).max(0.25)),
            () if pressed(Key::CloseBracket) => player.set_speed((speed + 0.25).min(3.0)),
            () if pressed(Key::Z) => player.delay_subtitles(-0.1),
            () if pressed(Key::X) => player.delay_subtitles(0.1),
            () if pressed(Key::S) => {
                if let Some(skip) = player.state().current_skip() {
                    player.skip(skip);
                }
            }
            () => has_acted = false,
        }
        let other = match player.request() {
            Some(request) if pressed(Key::N) => request.next(),
            Some(request) if pressed(Key::B) => request.previous(),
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

fn tracks_menu(ui: &mut Ui, player: &mut Player) {
    let button = video_button(ui, Icon::Captions, 20.0, "Subtitles and audio");
    let mut chosen = None;
    Popup::menu(&button).show(|ui| {
        let tracks = &player.state().tracks;
        let of_kind = |kind| tracks.iter().filter(move |t| t.kind == kind);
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
        if of_kind(TrackKind::Audio).count() > 1 {
            ui.separator();
            menu_label(ui, "Audio");
            for track in of_kind(TrackKind::Audio) {
                if menu_choice(ui, track.selected, &track.label()) {
                    chosen = Some((TrackKind::Audio, Some(track.id)));
                }
            }
        }
    });
    if let Some((kind, id)) = chosen {
        player.choose_track(kind, id);
    }
}

fn settings_menu(ui: &mut Ui, player: &mut Player) {
    let button = video_button(ui, Icon::Settings, 20.0, "Speed and timing");
    Popup::menu(&button).show(|ui| {
        menu_label(ui, "Speed");
        for speed in SPEEDS {
            let is_on = (player.state().speed - speed).abs() < 0.01;
            if menu_choice(ui, is_on, &format!("{speed}×")) {
                player.set_speed(speed);
            }
        }
        ui.separator();
        menu_label(ui, "Subtitles");
        if menu_item(ui, Icon::Rewind, "0.1 s earlier (z)") {
            player.delay_subtitles(-0.1);
        }
        if menu_item(ui, Icon::FastForward, "0.1 s later (x)") {
            player.delay_subtitles(0.1);
        }
    });
}
