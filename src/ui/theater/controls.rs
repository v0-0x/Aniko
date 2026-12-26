//! The player's controls, over the video.

use egui::{Align, Align2, Color32, CursorIcon, Layout, Rect, Sense, Ui, UiBuilder, pos2, vec2};
use lucide_icons::Icon;

use super::show::{shade, share_at, torrent_status};
use super::{Theater, is_fullscreen, toggle_fullscreen};
use crate::player::Play;
use crate::ui::cx::Cx;
use crate::ui::theme;
use crate::ui::widgets::{paint_line, video_button};
use crate::util::format::clock;

impl Theater {
    pub(super) fn top(&mut self, ui: &mut Ui, screen: Rect, cx: &Cx<'_>) {
        let rect = screen.with_max_y(screen.top() + 110.0);
        shade(
            ui,
            rect,
            Color32::from_black_alpha(190),
            Color32::TRANSPARENT,
        );
        let (name, mut detail) = self.names(cx);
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

    /// The anime and the episode; what was asked for until there's more to
    /// tell.
    fn names(&self, cx: &Cx<'_>) -> (String, String) {
        let Some(request) = self.request() else {
            let (id, episode) = match self.asked.as_ref().map(Play::usual) {
                Some(Play::Episode(id, episode))
                | Some(Play::Online(id, episode, _))
                | Some(Play::Torrent(id, episode, _)) => (*id, *episode),
                _ => return Default::default(),
            };
            let media = cx.backend.anilist.known_media(id);
            let name = media.map_or_else(String::new, |media| cx.title(&media).to_owned());
            return (name, format!("Episode {episode}"));
        };
        let Some(media) = &request.media else {
            return (request.title.clone(), String::new());
        };
        let mut detail = request.title.clone();
        if request.episode > 0 {
            let number = format!("Episode {}", request.episode);
            detail = match detail.as_str() {
                title if title.is_empty() || title == number => number,
                title => format!("{number} · {title}"),
            };
        }
        (cx.title(media).to_owned(), detail)
    }

    pub(super) fn bottom(&mut self, ui: &mut Ui, screen: Rect, cx: &Cx<'_>) {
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
                let symbol = if is_fullscreen(ui.ctx()) {
                    Icon::Minimize
                } else {
                    Icon::Maximize
                };
                if video_button(ui, symbol, 20.0, "Fullscreen (f)").clicked() {
                    toggle_fullscreen(ui.ctx());
                }
                let label = "In a window of its own (p)";
                if video_button(ui, Icon::PictureInPicture2, 20.0, label).clicked() {
                    self.float(ui.ctx(), cx);
                }
                let label = "Look around while it plays";
                if video_button(ui, Icon::Minimize2, 19.0, label).clicked() {
                    self.make_small(ui.ctx());
                }
                self.settings_menu(ui, cx);
                self.tracks_menu(ui, cx);
                self.episodes_button(ui, cx);
            });
        });
    }

    /// Play or pause, between 10 seconds back and forward.
    pub(super) fn transport(&mut self, ui: &mut Ui, size: f32) {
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
        let has_next = self.request().is_some_and(|r| r.next.is_some());
        if has_next && video_button(ui, Icon::SkipForward, 20.0, "Next episode (n)").clicked() {
            self.go_on(ui, cx, true);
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
}
