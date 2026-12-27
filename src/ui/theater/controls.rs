//! The player's controls, over the video.

use egui::{
    Align, Color32, CursorIcon, Layout, Mesh, Pos2, Rect, Sense, Shape, Ui, UiBuilder, pos2, vec2,
};
use lucide_icons::Icon;

use super::buttons::{Control, Sign, white};
use super::show::{share_at, torrent_status};
use super::{Theater, Trouble, is_fullscreen, toggle_fullscreen};
use crate::player::Play;
use crate::ui::cx::Cx;
use crate::ui::theme;
use crate::ui::widgets::{fit_text, paint_digits};
use crate::util::format::clock;

/// How far the controls are from the window's sides.
pub(super) const SIDE: f32 = 24.0;

impl Theater {
    pub(super) fn top(&mut self, ui: &mut Ui, screen: Rect, cx: &Cx<'_>) {
        let (name, mut detail) = self.names(cx);
        if self.is_torrent && !self.is_waiting() {
            let status = torrent_status(cx.backend.torrents.streamer.status());
            detail = [detail, status].join(" · ");
        }
        // Of the name's line, and the one below it.
        const NAME: f32 = 20.0;
        const DETAIL: f32 = 21.5;
        let height = if detail.is_empty() {
            40.0
        } else {
            NAME + DETAIL
        };
        let top = screen.top() + 20.0;
        let bottom = top + height + 56.0;
        shade(ui, screen, 0.0, &[(screen.top(), 0.75), (bottom, 0.0)]);

        let middle = top + height / 2.0;
        let button = pos2(screen.left() + SIDE + 20.0, middle);
        let button = Rect::from_center_size(button, vec2(40.0, 40.0));
        ui.scope_builder(UiBuilder::new().max_rect(button), |ui| {
            let close = Control::icon(Icon::ArrowLeft, "Close player (q)");
            if close.show(ui).clicked() {
                self.close(ui.ctx());
            }
        });
        let left = button.right() + 12.0;
        let width = screen.right() - SIDE - left;
        let line = |y, text: &str, font, color| {
            let text = fit_text(ui.painter(), text, font, color, width, 1);
            let at = pos2(left, y - text.size().y / 2.0);
            ui.painter().galley(at, text, color);
        };
        let first = if detail.is_empty() {
            middle
        } else {
            top + NAME / 2.0
        };
        line(first, &name, theme::semibold(16.0), Color32::WHITE);
        let second = top + height - 10.75;
        line(second, &detail, theme::sans(13.0), white(0.65));
    }

    /// The anime and the episode; what was asked for until there's more to
    /// tell.
    fn names(&self, cx: &Cx<'_>) -> (String, String) {
        let Some(request) = self.request() else {
            let Some((id, episode)) = self.asked.as_ref().and_then(Play::episode) else {
                return Default::default();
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

    /// The seek bar, then what plays at the left and what it plays with at the
    /// right. `radius` is how round the video's corners are.
    pub(super) fn bottom(
        &mut self,
        ui: &mut Ui,
        screen: Rect,
        cx: &Cx<'_>,
        is_small: bool,
        radius: f32,
    ) {
        let (side, below, gap) = if is_small {
            (12.0, 6.0, 2.0)
        } else {
            (SIDE, 12.0, 4.0)
        };
        let (row, bar, above) = if is_small {
            (32.0, 16.0, 40.0)
        } else {
            (40.0, 24.0, 80.0)
        };
        let inner = screen
            .shrink2(vec2(side, 0.0))
            .with_max_y(screen.bottom() - below);
        let row = inner.with_min_y(inner.bottom() - row);
        let seek_bottom = row.top() - if is_small { 0.0 } else { 4.0 };
        let seek = inner.with_max_y(seek_bottom).with_min_y(seek_bottom - bar);
        let from = seek.top() - above;
        let to = screen.bottom();
        let steps = [(from, 0.0), ((from + to) / 2.0, 0.35), (to, 0.85)];
        shade(ui, screen, radius, &steps);
        self.seek_bar(ui, seek, cx, is_small);

        ui.scope_builder(UiBuilder::new().id_salt("left").max_rect(row), |ui| {
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = gap;
                self.transport(ui, is_small);
                self.next_button(ui, cx, is_small);
                self.volume(ui, cx.settings.playback.max_volume(), is_small);
                self.time(ui, is_small);
            });
        });
        ui.scope_builder(UiBuilder::new().id_salt("right").max_rect(row), |ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                if is_small {
                    self.tracks_menu(ui, cx, is_small);
                    return;
                }
                let symbol = if is_fullscreen(ui.ctx()) {
                    Icon::Minimize
                } else {
                    Icon::Maximize
                };
                let button = Control::icon(symbol, "Fullscreen (f)");
                if button.show(ui).clicked() {
                    toggle_fullscreen(ui.ctx());
                }
                let button = Control::icon(Icon::PictureInPicture2, "Picture in picture (p)");
                if button.show(ui).clicked() {
                    self.float(ui.ctx(), cx);
                }
                let button = Control::icon(Icon::Minimize2, "Look around while it plays");
                if button.show(ui).clicked() {
                    self.make_small(ui.ctx());
                }
                self.settings_menu(ui, cx);
                self.tracks_menu(ui, cx, is_small);
                self.episodes_button(ui, cx);
            });
        });
    }

    /// Play or pause, and 10 seconds back and forward.
    fn transport(&mut self, ui: &mut Ui, is_small: bool) {
        let is_paused = matches!(self.trouble, Some(Trouble::Failed { .. }))
            || self.player.as_ref().is_none_or(|p| p.state().paused);
        let (symbol, label) = if is_paused {
            (Icon::Play, "Play (k)")
        } else {
            (Icon::Pause, "Pause (k)")
        };
        let button = Control::new(Sign::Solid(symbol), label).small(is_small);
        if button.show(ui).clicked() {
            self.toggle_pause(ui);
        }
        for (sign, label, seconds) in [
            (Sign::TenBack, "Back 10s (j)", -10.0),
            (Sign::TenOn, "Forward 10s (l)", 10.0),
        ] {
            let button = Control::new(sign, label).small(is_small);
            if button.show(ui).clicked() {
                self.jump(ui, seconds);
            }
        }
    }

    fn next_button(&mut self, ui: &mut Ui, cx: &Cx<'_>, is_small: bool) {
        let label = match self.request().and_then(|r| r.next.as_ref()) {
            None => return,
            Some(next) if matches!(next.play, Play::Listed(..)) => "Next in playlist (n)",
            Some(_) => "Next episode (n)",
        };
        let button = Control::icon(Icon::SkipForward, label).small(is_small);
        if button.show(ui).clicked() {
            self.go_on(ui, cx, true);
        }
    }

    fn volume(&mut self, ui: &mut Ui, max: f64, is_small: bool) {
        let Some(player) = &mut self.player else {
            return;
        };
        let is_muted = player.state().muted;
        let volume = if is_muted { 0.0 } else { player.state().volume };
        let symbol = match volume {
            0.0 => Icon::VolumeX,
            v if v < 50.0 => Icon::Volume1,
            _ => Icon::Volume2,
        };
        let label = if is_muted { "Unmute (m)" } else { "Mute (m)" };
        if Control::icon(symbol, label)
            .small(is_small)
            .show(ui)
            .clicked()
        {
            player.toggle_mute();
        }
        if is_small {
            return;
        }
        ui.add_space(-ui.spacing().item_spacing.x);
        let (rect, response) = ui.allocate_exact_size(vec2(80.0, 20.0), Sense::click_and_drag());
        if let Some(at) = response.interact_pointer_pos() {
            player.set_volume(f64::from(share_at(rect, at)) * max);
        }
        let line = Rect::from_center_size(rect.center(), vec2(rect.width(), 4.0));
        let share = (volume / max).min(1.0) as f32;
        let end = line.left() + line.width() * share;
        let painter = ui.painter();
        painter.rect_filled(line, 2.0, white(0.25));
        painter.rect_filled(line.with_max_x(end), 2.0, Color32::WHITE);
        if response.hovered() || response.dragged() {
            // It stays between the ends.
            let x = egui::lerp(line.left() + 6.0..=line.right() - 6.0, share);
            painter.circle_filled(pos2(x, line.center().y), 6.0, Color32::WHITE);
        }
        response.on_hover_cursor(CursorIcon::PointingHand);
        if volume > 100.0 {
            let text = format!("{volume:.0}%");
            let text = egui::RichText::new(text).font(theme::sans(13.0));
            ui.add_space(4.0);
            ui.label(text.color(white(0.5)));
        }
    }

    fn time(&self, ui: &mut Ui, is_small: bool) {
        let state = self.player.as_ref().map(|player| player.state());
        let (at, total) = state.map_or((0.0, 0.0), |s| (s.position, s.duration));
        let (space, size) = if is_small { (4.0, 12.0) } else { (8.0, 13.0) };
        ui.add_space(space);
        let room = ui.available_rect_before_wrap();
        // Digits have nothing below the line, so they look too low.
        let mut at_left = room.left_center() - vec2(0.0, 1.0);
        for (text, strength) in [(clock(at), 0.9), (format!(" / {}", clock(total)), 0.5)] {
            let font = theme::sans(size);
            let place = Some(at_left);
            at_left.x += paint_digits(ui.painter(), place, &text, &font, white(strength));
        }
    }
}

/// Darkens the video from one side to the other, by so much at each height.
/// Its corners are left out where they're round.
pub(super) fn shade(ui: &Ui, video: Rect, radius: f32, steps: &[(f32, f32)]) {
    let mut mesh = Mesh::default();
    let mut row = |y: f32, strength: f32| {
        // How deep in a corner it is.
        let deep = (radius - (y - video.top()).min(video.bottom() - y)).max(0.0);
        let inset = radius - (radius * radius - deep * deep).max(0.0).sqrt();
        let color = Color32::from_black_alpha((strength * 255.0).round() as u8);
        let first = mesh.vertices.len() as u32;
        for x in [video.left() + inset, video.right() - inset] {
            mesh.colored_vertex(Pos2::new(x, y), color);
        }
        if first > 0 {
            mesh.add_triangle(first - 2, first - 1, first);
            mesh.add_triangle(first - 1, first, first + 1);
        }
    };
    for pair in steps.windows(2) {
        let [(from, weak), (to, strong)] = [pair[0], pair[1]];
        row(from, weak);
        // Its corners are as many short lines.
        for corner in [video.top(), video.bottom() - radius] {
            for step in 0..=radius as i32 {
                let y = corner + step as f32;
                if from < y && y < to {
                    row(y, egui::remap(y, from..=to, weak..=strong));
                }
            }
        }
    }
    if let Some((y, strength)) = steps.last() {
        row(*y, *strength);
    }
    ui.painter().add(Shape::mesh(mesh));
}
