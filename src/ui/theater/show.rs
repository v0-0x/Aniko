//! The video over the whole window, and what's told on it.

use std::time::Duration;

use egui::{
    Align, Align2, Color32, CursorIcon, Direction, Event, Frame, Layout, Margin, Pos2, Rect,
    Response, RichText, Sense, Shape, TextureId, Ui, UiBuilder, pos2, vec2,
};
use lucide_icons::Icon;

use super::{Theater, Trouble, View, toggle_fullscreen};
use crate::player::{Play, Player};
use crate::torrents::stream::Status;
use crate::ui::cx::{Cx, Route};
use crate::ui::theme::{self, Theme};
use crate::ui::widgets::{Look, button, muted, paint_line};
use crate::util::format::{count, speed};

/// How long the controls stay once the pointer rests, in seconds.
const RESTS_AFTER: f64 = 2.5;
/// How often what's shown of how a video plays is brought up to date.
const STATS_EVERY: f64 = 1.0;
/// Where a double tap jumps back or on, from each side.
const SIDE: f32 = 0.3;

impl Theater {
    pub fn show(&mut self, ui: &mut Ui, frame: &mut eframe::Frame, cx: &mut Cx<'_>) {
        match self.view {
            View::Closed => {}
            View::Full => self.show_full(ui, frame, cx),
            View::Corner => self.show_corner(ui, frame, cx),
            View::Floating => self.show_floating(ui, frame, cx),
        }
    }

    /// The video's picture, as large as `rect`.
    pub(super) fn picture(
        &mut self,
        ui: &Ui,
        frame: &mut eframe::Frame,
        rect: Rect,
    ) -> Option<TextureId> {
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

    fn show_full(&mut self, ui: &mut Ui, frame: &mut eframe::Frame, cx: &mut Cx<'_>) {
        let rect = ui.ctx().content_rect();
        let picture = self.picture(ui, frame, rect);
        paint_video(ui, rect, picture, 0.0);

        let screen = ui.interact(rect, ui.scope_id().with("screen"), Sense::click());
        self.keys(ui, cx);
        if self.view != View::Full {
            return;
        }
        self.clicked(ui, &screen);

        let is_shown = self.are_controls_shown(ui, &screen);
        let id = ui.scope_id().with("controls");
        let strength = ui.ctx().animate_bool_with_time(id, is_shown, 0.2);
        if self.is_waiting() {
            self.show_waiting(ui, rect, cx);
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
                if !matches!(self.trouble, Some(Trouble::Failed { .. })) {
                    self.bottom(ui, rect, cx);
                }
            });
        }
        if !is_shown {
            ui.ctx().set_cursor_icon(CursorIcon::None);
        }
        if let Some(next) = next {
            self.next_card(ui, rect, strength, cx, next);
        }
        self.show_resumed(ui, rect, strength);
        self.marks.show(ui, rect);
        self.show_failure(ui, rect, cx);
        self.show_episodes(ui, rect, cx);
        self.style_subtitles(cx, is_shown);
    }

    /// `raised`: over the controls.
    pub(super) fn style_subtitles(&mut self, cx: &Cx<'_>, raised: bool) {
        let look = (cx.settings.playback.subtitles, raised);
        if let Some(player) = &self.player
            && self.subtitles != Some(look)
        {
            self.subtitles = Some(look);
            player.style_subtitles(look.0, look.1);
        }
    }

    /// A click on the video pauses it, two make it fill the screen. With a
    /// finger, two at a side jump.
    fn clicked(&mut self, ui: &Ui, screen: &Response) {
        let by_touch = ui.input(|i| i.events.iter().any(|e| matches!(e, Event::Touch { .. })));
        if screen.double_clicked() {
            let share = screen
                .interact_pointer_pos()
                .map_or(0.5, |at| (at.x - screen.rect.left()) / screen.rect.width());
            match share {
                share if by_touch && share < SIDE => self.jump(ui, -10.0),
                share if by_touch && share > 1.0 - SIDE => self.jump(ui, 10.0),
                _ => toggle_fullscreen(ui.ctx()),
            }
        }
        if screen.clicked() {
            self.toggle_pause(ui);
        }
    }

    pub(super) fn toggle_pause(&mut self, ui: &Ui) {
        if let Some(player) = &mut self.player
            && player.state().is_loaded()
        {
            player.toggle_pause();
            let symbol = if player.state().paused {
                Icon::Pause
            } else {
                Icon::Play
            };
            self.marks.sign(ui.ctx(), symbol);
        }
    }

    pub(super) fn jump(&mut self, ui: &Ui, seconds: f64) {
        if let Some(player) = &mut self.player {
            player.seek_by(seconds);
            self.marks.say(ui.ctx(), format!("{seconds:+} s"));
        }
    }

    fn are_controls_shown(&mut self, ui: &Ui, screen: &Response) -> bool {
        let now = ui.input(|i| i.time);
        let has_moved = ui.input(|i| i.pointer.delta() != egui::Vec2::ZERO || i.pointer.any_down());
        // On the controls themselves, it isn't resting.
        let is_on_controls = ui.input(|i| i.pointer.has_pointer()) && !screen.hovered();
        let has_open = egui::Popup::is_any_open(ui.ctx()) || self.episodes.is_some();
        if has_moved || is_on_controls || self.dragged_to.is_some() || has_open {
            self.moved_at = now;
        }
        let left = self.moved_at + RESTS_AFTER - now;
        if left > 0.0 {
            ui.ctx()
                .request_repaint_after(Duration::from_secs_f64(left));
        }
        let is_paused = self.player.as_ref().is_some_and(|p| p.state().paused);
        left > 0.0 || is_paused || self.is_waiting() || self.trouble.is_some()
    }

    fn show_waiting(&self, ui: &Ui, screen: Rect, cx: &Cx<'_>) {
        spinner(ui, screen);
        let text = if self.is_torrent {
            torrent_status(cx.backend.torrents.streamer.status())
        } else if matches!(self.trouble, Some(Trouble::Waiting(..))) {
            "Trying again…".to_owned()
        } else {
            return;
        };
        let below = screen.center() + vec2(0.0, 48.0);
        let color = Color32::from_white_alpha(200);
        let font = theme::medium(13.5);
        ui.painter()
            .text(below, Align2::CENTER_CENTER, text, font, color);
    }

    /// That it goes on where it was left, with a way to the beginning.
    fn show_resumed(&mut self, ui: &mut Ui, screen: Rect, controls: f32) {
        let Some(time) = self.resumed_at(ui.ctx()) else {
            return;
        };
        let bottom = screen.bottom() - 40.0 - 70.0 * controls;
        let rect =
            Rect::from_min_size(pos2(screen.left() + 28.0, bottom - 40.0), vec2(300.0, 40.0));
        ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                if button(ui, Look::OnArt, Some(Icon::SkipBack), "Start over").clicked() {
                    self.start_over();
                }
                let text = RichText::new(format!("Resumed at {time}"));
                ui.label(text.font(theme::medium(13.0)).color(Color32::WHITE));
            });
        });
    }

    /// Why it doesn't play, and what to do about it.
    fn show_failure(&mut self, ui: &mut Ui, screen: Rect, cx: &mut Cx<'_>) {
        let Some(Trouble::Failed { reason, request }) = &self.trouble else {
            return;
        };
        let can_go_outside = request.is_some();
        let theme = Theme::of(ui.ctx());
        let mut tries_again = false;
        let mut goes_outside = false;
        let anime = self.asked.as_ref().and_then(Play::episode);
        let mut opens_anime = false;
        let mut closes = false;
        let rect = Rect::from_center_size(screen.center(), vec2(460.0, 170.0));
        let frame = Frame::new()
            .fill(theme.surface)
            .stroke(theme.line())
            .corner_radius(theme::RADIUS)
            .inner_margin(Margin::same(22));
        ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
            frame.show(ui, |ui| {
                ui.set_width(ui.available_width());
                let title = RichText::new("This didn't play").font(theme::bold(18.0));
                ui.label(title.color(theme.text));
                muted(ui, reason);
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    let again = Some(Icon::RotateCw);
                    tries_again = button(ui, Look::Filled, again, "Try again").clicked();
                    if can_go_outside {
                        let symbol = Some(Icon::ExternalLink);
                        goes_outside = button(ui, Look::Word, symbol, "Open in mpv").clicked();
                    }
                    if anime.is_some() {
                        let symbol = Some(Icon::List);
                        opens_anime = button(ui, Look::Word, symbol, "Other sources").clicked();
                    }
                    closes = button(ui, Look::Word, None, "Close").clicked();
                });
            });
        });
        if tries_again {
            self.try_again(ui.ctx(), cx.backend);
        } else if goes_outside {
            self.go_outside(ui.ctx(), cx.backend);
        } else if let Some((id, _)) = anime.filter(|_| opens_anime) {
            self.close(ui.ctx());
            cx.open(Route::Anime(id));
        } else if closes {
            self.close(ui.ctx());
        }
    }

    fn show_stats(&mut self, ui: &Ui, screen: Rect) {
        let Some(player) = self.player.as_ref().filter(|p| p.state().is_loaded()) else {
            return;
        };
        let now = ui.input(|i| i.time);
        if now - self.stats.0 >= STATS_EVERY {
            self.stats = (now, Player::stats(player));
        }
        ui.ctx()
            .request_repaint_after(Duration::from_secs_f64(STATS_EVERY));
        let rows = &self.stats.1;
        let size = vec2(430.0, rows.len() as f32 * 19.0 + 18.0);
        let rect = Rect::from_min_size(screen.min + vec2(20.0, 76.0), size);
        let painter = ui.painter();
        painter.rect_filled(rect, theme::RADIUS, Color32::from_black_alpha(170));
        for (index, (name, value)) in rows.iter().enumerate() {
            let at = rect.min + vec2(14.0, 9.0 + index as f32 * 19.0);
            let faint = Color32::from_white_alpha(150);
            paint_line(painter, at, name, theme::sans(12.0), faint, 70.0);
            let at = at + vec2(76.0, 0.0);
            let width = rect.right() - at.x - 12.0;
            let font = theme::medium(12.0);
            paint_line(painter, at, value, font, Color32::WHITE, width);
        }
    }
}

/// How the torrent that's played is doing, in words.
pub(super) fn torrent_status(status: Option<Status>) -> String {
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

/// How far along `rect` a point is, 0 to 1.
pub(super) fn share_at(rect: Rect, at: Pos2) -> f32 {
    ((at.x - rect.left()) / rect.width()).clamp(0.0, 1.0)
}

pub(super) fn shade(ui: &Ui, rect: Rect, from: Color32, to: Color32) {
    let shape = Shape::gradient_rect(rect, Direction::TopDown, [from, to]);
    ui.painter().add(shape);
}

pub(super) fn spinner(ui: &Ui, rect: Rect) {
    let rect = Rect::from_center_size(rect.center(), vec2(42.0, 42.0));
    egui::Spinner::new()
        .color(Color32::WHITE)
        .paint_at(ui, rect);
}

pub(super) fn paint_video(ui: &Ui, rect: Rect, picture: Option<TextureId>, radius: f32) {
    ui.painter().rect_filled(rect, radius, Color32::BLACK);
    if let Some(texture) = picture {
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        let shape = egui::epaint::RectShape::filled(rect, radius, Color32::WHITE);
        ui.painter().add(shape.with_texture(texture, uv));
    }
}
