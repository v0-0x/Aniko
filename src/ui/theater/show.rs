//! The video over the whole window, and what's told on it.

use std::time::Duration;

use egui::{
    Align2, Color32, CursorIcon, Event, Pos2, Rect, Response, Sense, Stroke, StrokeKind, TextureId,
    Ui, Vec2, epaint, pos2, vec2,
};
use lucide_icons::Icon;

use super::buttons::{Plate, Sign, box_color, come, rising, white};
use super::controls::SIDE;
use super::up_next::BELOW;
use super::{Theater, Trouble, View, toggle_fullscreen};
use crate::anilist::MediaId;
use crate::player::{Play, Player};
use crate::torrents::stream::Status;
use crate::ui::cx::{Cx, Route};
use crate::ui::theme::{self, Theme};
use crate::ui::widgets::{fit_text, paint_line, paint_spinner};
use crate::util::format::{count, speed};

/// How long the controls stay once the pointer rests, in seconds.
const RESTS_AFTER: f64 = 2.6;
/// How much of the video the controls are over.
const CONTROLS: f32 = 92.0;
/// How often what's shown of how a video plays is brought up to date.
const STATS_EVERY: f64 = 1.0;
/// Where a double tap jumps back or on, from each side, of the video.
const JUMPS: f32 = 0.3;

impl Theater {
    pub fn show(&mut self, ui: &mut Ui, frame: &mut eframe::Frame, cx: &mut Cx<'_>) {
        if self.view == View::Closed {
            return;
        }
        Theme::stay_dark(ui, |ui| match self.view {
            View::Closed => {}
            View::Full => self.show_full(ui, frame, cx),
            View::Corner => self.show_corner(ui, frame, cx),
            View::Floating => self.show_floating(ui, frame, cx),
        });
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

        self.take_dropped_subtitles(ui);
        let is_shown = self.are_controls_shown(ui, &screen);
        if !is_shown {
            ui.ctx().set_cursor_icon(CursorIcon::None);
        }
        if cx.settings.playback.stats {
            self.show_stats(ui, rect, false);
        }
        if self.is_waiting() {
            self.show_waiting(ui, rect, cx, false);
        }
        self.controls(ui, rect, is_shown, |theater, ui| {
            theater.top(ui, rect, cx);
            theater.bottom(ui, rect, cx, false, 0.0);
        });
        self.marks.show(ui, rect, false);
        self.offers(ui, rect, cx, false);
        self.show_resumed(ui, rect);
        self.show_failure(ui, rect, cx, false);
        self.show_episodes(ui, rect, cx);
        self.show_finder(ui, cx);
        let covered = if is_shown { CONTROLS } else { 0.0 };
        self.style_subtitles(cx, rect.size(), covered);
    }

    /// Shows them as far as they've come, or gone.
    pub(super) fn controls(
        &mut self,
        ui: &mut Ui,
        screen: Rect,
        is_shown: bool,
        show: impl FnOnce(&mut Self, &mut Ui),
    ) {
        let strength = come(ui, "controls", is_shown, 0.3);
        if strength > 0.0 {
            ui.scope(|ui| {
                ui.set_clip_rect(screen);
                ui.multiply_opacity(strength);
                show(self, ui);
            });
        }
    }

    /// Has them fit a picture of that size, over the controls while those
    /// cover so much of it.
    pub(super) fn style_subtitles(&mut self, cx: &Cx<'_>, size: Vec2, covered: f32) {
        let look = (cx.settings.playback.subtitles, size.round(), covered);
        if let Some(player) = &self.player
            && self.subtitles != Some(look)
        {
            self.subtitles = Some(look);
            player.style_subtitles(look.0, look.1, covered);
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
                share if by_touch && share < JUMPS => {
                    self.jump(ui, -10.0);
                    self.marks.sign(ui.ctx(), Sign::TenBack);
                }
                share if by_touch && share > 1.0 - JUMPS => {
                    self.jump(ui, 10.0);
                    self.marks.sign(ui.ctx(), Sign::TenOn);
                }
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
            self.marks.sign(ui.ctx(), Sign::Solid(symbol));
        }
    }

    /// `screen` is the video, below the controls.
    pub(super) fn are_controls_shown(&mut self, ui: &Ui, screen: &Response) -> bool {
        let now = ui.input(|i| i.time);
        let is_over = screen.contains_pointer() || ui.rect_contains_pointer(screen.rect);
        let has_moved = ui.input(|i| i.pointer.delta() != egui::Vec2::ZERO || i.pointer.any_down());
        // On the controls themselves, it isn't resting.
        let is_on_controls = !screen.hovered();
        // What was opened from them keeps them.
        let has_open = now < self.moved_at + RESTS_AFTER
            && (egui::Popup::is_any_open(ui.ctx()) || self.are_episodes_open());
        let is_used = is_over && (has_moved || is_on_controls);
        if is_used || self.dragged_to.is_some() || has_open {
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

    pub(super) fn show_waiting(&self, ui: &Ui, screen: Rect, cx: &Cx<'_>, is_small: bool) {
        let size = if is_small { 32.0 } else { 48.0 };
        let text = if self.is_torrent {
            torrent_status(cx.backend.torrents.streamer.status())
        } else if matches!(self.trouble, Some(Trouble::Waiting(..))) {
            "Trying again…".to_owned()
        } else {
            String::new()
        };
        let has_text = !is_small && !text.is_empty();
        let painter = ui.painter();
        // The two are in the middle together.
        let above = if has_text { 20.0 } else { 0.0 };
        let center = screen.center() - vec2(0.0, above);
        let ring = Rect::from_center_size(center, vec2(size, size));
        paint_spinner(painter, ring, white(0.8));
        if has_text {
            let color = white(0.85);
            let width = screen.width() - 48.0;
            let text = fit_text(painter, &text, theme::sans(13.0), color, width, 1);
            let size = vec2(text.size().x + 24.0, 27.5);
            let at = pos2(center.x, ring.bottom() + 12.0);
            let pill = Align2::CENTER_TOP.anchor_size(at, size);
            painter.rect_filled(pill, size.y / 2.0, Color32::from_black_alpha(128));
            painter.galley(pill.center() - text.size() / 2.0, text, color);
        }
    }

    /// That it goes on where it was left, with a way to the beginning.
    fn show_resumed(&mut self, ui: &mut Ui, screen: Rect) {
        let time = self.resumed_at(ui.ctx());
        let time = time.filter(|_| !self.are_episodes_open());
        rising(ui, "resumed", time.is_some(), |ui, down| {
            let text = format!("Resumed at {}", time.unwrap_or_default());
            let painter = ui.painter();
            let text = painter.layout_no_wrap(text, theme::sans(13.0), Color32::WHITE);
            let over = Plate {
                sign: Some(Sign::Line(Icon::SkipBack)),
                gap: 6.0,
                height: 32.0,
                radius: theme::RADIUS,
                ground: [white(0.15), white(0.25)],
                ink: [Color32::WHITE; 2],
                ..Plate::quiet("Start over")
            };
            let size = vec2(14.0 + text.size().x + 12.0 + over.size(ui).x + 6.0, 44.0);
            let at = screen.left_bottom() + vec2(SIDE, down - BELOW);
            let rect = Align2::LEFT_BOTTOM.anchor_size(at, size);
            painter.add(ui.visuals().popup_shadow.as_shape(rect, 10.0));
            let line = Stroke::new(1.0, white(0.1));
            painter.rect(rect, 10.0, box_color(ui), line, StrokeKind::Outside);
            let at = rect.left_center() + vec2(14.0, -text.size().y / 2.0);
            painter.galley(at, text, Color32::WHITE);
            let at = rect.right_center() - vec2(6.0, 0.0);
            if over.show(ui, Align2::RIGHT_CENTER, at).clicked() {
                self.start_over();
            }
        });
    }

    /// Why it doesn't play, and what to do about it.
    pub(super) fn show_failure(
        &mut self,
        ui: &mut Ui,
        screen: Rect,
        cx: &mut Cx<'_>,
        is_small: bool,
    ) {
        /// How wide its words are at most, and the space between its buttons.
        const WIDTH: f32 = 398.0;
        const GAP: f32 = 8.0;
        let Some(Trouble::Failed { reason, request }) = &self.trouble else {
            return;
        };
        let theme = Theme::of(ui.ctx());
        let anime = self.asked.as_ref().and_then(Play::episode);
        let plain = |label| Plate {
            height: 40.0,
            padding: 16.0,
            radius: 10,
            font: theme::medium(14.0),
            ground: [white(0.1), white(0.15)],
            ink: [theme.text; 2],
            ..Plate::quiet(label)
        };
        let filled = |label| Plate {
            ground: [theme.accent; 2],
            ink: [theme.on_accent; 2],
            ..plain(label)
        };
        let is_large = !is_small;
        let mut buttons = vec![(Way::Close, plain("Close"))];
        if let Some((id, _)) = anime.filter(|_| is_large) {
            buttons.push((Way::Sources(id), plain("Other sources")));
        }
        buttons.push((Way::Again, filled("Try again")));
        if is_large && request.is_some() {
            buttons.push((Way::Outside, filled("Open in mpv")));
        }

        let (edge, title, words, lines) = if is_small {
            (12.0, 14.0, 12.0, 2)
        } else {
            (24.0, 18.0, 14.0, 12)
        };
        let widths = buttons.iter().map(|(_, plate)| plate.size(ui).x);
        let row = widths.sum::<f32>() + GAP * (buttons.len() - 1) as f32;
        let limit = (screen.width() - 4.0 * edge).min(WIDTH);
        let painter = ui.painter();
        let font = theme::semibold(title);
        let title = painter.layout_no_wrap("Playback failed".to_owned(), font, theme.text);
        let words = fit_text(
            painter,
            reason,
            theme::sans(words),
            theme.muted,
            limit,
            lines,
        );
        let width = row.max(words.size().x).max(title.size().x);
        let (below_title, below_words) = if is_small { (4.0, 12.0) } else { (12.0, 20.0) };
        let height = title.size().y + below_title + words.size().y + below_words + 40.0;
        let rect = Rect::from_center_size(
            screen.center(),
            vec2(width, height) + vec2(2.0, 2.0) * (edge + 1.0),
        );
        // It isn't the video that's clicked there.
        ui.interact(rect, ui.scope_id().with("failure"), Sense::click());
        let line = Stroke::new(1.0, theme.strong);
        painter.rect(rect, 10.0, theme.panel, line, StrokeKind::Inside);
        let mut at = rect.center_top() + vec2(0.0, edge + 1.0);
        for (text, below) in [(title, below_title), (words, below_words)] {
            let size = text.size();
            painter.galley(at - vec2(size.x / 2.0, 0.0), text, theme.text);
            at.y += size.y + below;
        }
        at.x -= row / 2.0;
        let mut way = None;
        for (goes, plate) in buttons {
            let button = plate.show(ui, Align2::LEFT_TOP, at);
            at.x += button.rect.width() + GAP;
            way = button.clicked().then_some(goes).or(way);
        }
        match way {
            None => {}
            Some(Way::Again) => self.try_again(ui.ctx(), cx.backend),
            Some(Way::Outside) => self.go_outside(ui.ctx(), cx.backend),
            Some(Way::Close) => self.close(ui.ctx()),
            Some(Way::Sources(id)) => {
                self.close(ui.ctx());
                cx.open(Route::Anime(id));
            }
        }
    }

    pub(super) fn show_stats(&mut self, ui: &Ui, screen: Rect, is_small: bool) {
        const LINE: f32 = 16.5;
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
        let painter = ui.painter();
        let font = || theme::mono(11.0);
        // The names are at most eight letters and a space.
        let letter = painter.layout_no_wrap("0".to_owned(), font(), Color32::WHITE);
        let names = letter.size().x * 8.0;
        let from = if is_small {
            vec2(8.0, 44.0)
        } else {
            vec2(24.0, 96.0)
        };
        let room = screen.width() - 16.0 - 24.0 - names;
        let values: Vec<_> = rows
            .iter()
            .map(|(_, value)| fit_text(painter, value, font(), white(0.9), room, 1))
            .collect();
        let width = values.iter().map(|v| v.size().x).fold(0.0, f32::max);
        let size = vec2(names + width + 24.0, rows.len() as f32 * LINE + 16.0);
        let rect = Rect::from_min_size(screen.min + from, size);
        painter.rect_filled(rect, 8.0, Color32::from_black_alpha(178));
        for (index, ((name, _), value)) in rows.iter().zip(values).enumerate() {
            let at = rect.min + vec2(12.0, 8.0 + index as f32 * LINE);
            paint_line(painter, at, name, font(), white(0.5), names);
            painter.galley(at + vec2(names, 0.0), value, Color32::WHITE);
        }
    }
}

/// What can be done about a video that doesn't play.
enum Way {
    Close,
    /// To the page of its anime.
    Sources(MediaId),
    Again,
    Outside,
}

/// How the torrent that's played is doing, in words.
pub(super) fn torrent_status(status: Option<Status>) -> String {
    match status {
        None => "Connecting to the torrent's peers…".to_owned(),
        Some(status) => format!(
            "Torrent · {} · {} · {:.0}% here",
            count(status.peers, "peer"),
            speed(status.speed as i64),
            (status.progress * 100.0).floor()
        ),
    }
}

/// How far along `rect` a point is, 0 to 1.
pub(super) fn share_at(rect: Rect, at: Pos2) -> f32 {
    ((at.x - rect.left()) / rect.width()).clamp(0.0, 1.0)
}

pub(super) fn paint_video(ui: &Ui, rect: Rect, picture: Option<TextureId>, radius: f32) {
    ui.painter().rect_filled(rect, radius, Color32::BLACK);
    if let Some(texture) = picture {
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        let shape = epaint::RectShape::filled(rect, radius, Color32::WHITE);
        ui.painter().add(shape.with_texture(texture, uv));
    }
}
