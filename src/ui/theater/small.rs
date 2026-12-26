//! The video while the user does something else: small in the window's
//! corner, or in a window of its own that stays above all others.

use egui::{
    Align, Area, Color32, Context, CursorIcon, Id, Layout, Order, PointerState, Pos2, Rect,
    ResizeDirection, Sense, Ui, UiBuilder, Vec2, ViewportBuilder, ViewportCommand, ViewportId,
    pos2, vec2,
};
use lucide_icons::Icon;
use serde::{Deserialize, Serialize};

use super::show::{paint_video, spinner};
use super::{Theater, View, leave_fullscreen};
use crate::db::Db;
use crate::ui::cx::Cx;
use crate::ui::theme::{self, Theme};
use crate::ui::widgets::{Look, button, paint_line, video_button};

const KEY: &str = "player-window";
const CORNER: Vec2 = vec2(384.0, 216.0);
const FLOATING: Vec2 = vec2(480.0, 270.0);
const SMALLEST: Vec2 = vec2(320.0, 180.0);
/// From the edges of the screen, at first.
const MARGIN: f32 = 24.0;
/// How near its edges it's resized.
const EDGE: f32 = 7.0;

/// Where the video's own window is, in points.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
struct Place {
    at: [f32; 2],
    size: [f32; 2],
    /// The screen's size: on another, it starts in the corner again.
    screen: [f32; 2],
}

impl Place {
    /// Where it was the last time, or the screen's bottom right corner.
    fn find(ui: &Context, db: &Db) -> Self {
        let screen = ui.input_for(ViewportId::ROOT, |i| i.viewport().monitor_size);
        let screen = screen.unwrap_or(vec2(1280.0, 720.0));
        let last: Option<Self> = db.get_kv(KEY);
        last.filter(|place| (Vec2::from(place.screen) - screen).length() < 1.0)
            .unwrap_or(Self {
                at: (screen - FLOATING - Vec2::splat(MARGIN)).into(),
                size: FLOATING.into(),
                screen: screen.into(),
            })
    }
}

/// The video's own window, while it's open.
#[derive(Default)]
pub struct Floating {
    /// Where it opened. The window is asked for with this each frame.
    opened: Option<Place>,
    /// Where it is now.
    place: Option<Place>,
}

impl Floating {
    fn close(&mut self, db: &Db) {
        self.opened = None;
        if let Some(place) = self.place.take()
            && let Err(e) = db.set_kv(KEY, &place)
        {
            crate::log!("player's window: {e}");
        }
    }
}

impl Theater {
    /// Into a window of its own, above all others.
    pub(super) fn float(&mut self, ui: &Context, cx: &Cx<'_>) {
        if self.player.as_ref().is_some_and(|p| p.request().is_some()) {
            self.view = View::Floating;
            self.episodes = None;
            self.floating.opened = Some(Place::find(ui, &cx.backend.db));
            leave_fullscreen(ui);
        }
    }

    /// Back over the whole window.
    pub(super) fn enlarge(&mut self, ui: &Context) {
        self.view = View::Full;
        ui.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Minimized(false));
        ui.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Focus);
    }

    /// Also when it was closed by something else: remembers where it was.
    pub(super) fn forget_floating(&mut self, db: &Db) {
        if self.view != View::Floating && self.floating.opened.is_some() {
            self.floating.close(db);
        }
    }

    pub(super) fn show_corner(&mut self, ui: &Ui, frame: &mut eframe::Frame, cx: &mut Cx<'_>) {
        let window = ui.ctx().content_rect();
        let rect = Rect::from_min_size(window.max - CORNER - vec2(20.0, 20.0), CORNER);
        let picture = self.picture(ui, frame, rect);
        let area = Area::new(Id::unique("mini player"))
            .order(Order::Middle)
            .fixed_pos(rect.min);
        area.show(ui.ctx(), |ui| {
            let (_, response) = ui.allocate_exact_size(CORNER, Sense::click());
            let line = Theme::of(ui.ctx()).ink(0.25);
            ui.painter().rect_filled(rect.expand(1.0), 7.0, line);
            paint_video(ui, rect, picture, 6.0);
            if self.is_waiting() {
                spinner(ui, rect);
            }
            if ui.rect_contains_pointer(rect) {
                self.small_controls(ui, rect, cx);
            }
            if response.clicked() {
                self.view = View::Full;
            }
        });
    }

    pub(super) fn show_floating(&mut self, ui: &Ui, frame: &mut eframe::Frame, cx: &mut Cx<'_>) {
        let Some(opened) = self.floating.opened else {
            self.view = View::Corner;
            return;
        };
        let title = self.request().map(|r| match &r.media {
            Some(media) => cx.title(media).to_owned(),
            None => r.title.clone(),
        });
        let builder = ViewportBuilder::default()
            .with_title(title.unwrap_or_else(|| "Sabiko".to_owned()))
            .with_app_id("sabiko")
            .with_position(opened.at)
            .with_inner_size(opened.size)
            .with_min_inner_size(SMALLEST)
            .with_decorations(false)
            .with_always_on_top();
        let id = ViewportId::from_hash_of("player");
        ui.ctx().show_viewport_immediate(id, builder, |ui, _| {
            self.floating_window(ui, frame, cx, opened.screen);
        });
    }

    fn floating_window(
        &mut self,
        ui: &mut Ui,
        frame: &mut eframe::Frame,
        cx: &mut Cx<'_>,
        screen: [f32; 2],
    ) {
        if ui.input(|i| i.viewport().close_requested()) {
            return self.close(ui.ctx());
        }
        let rect = ui.ctx().content_rect();
        let window = ui.input(|i| i.viewport().outer_rect);
        self.floating.place = Some(Place {
            // Wayland doesn't say where windows are.
            at: window.map_or([0.0; 2], |window| window.min.into()),
            size: rect.size().into(),
            screen: window.map_or([0.0; 2], |_| screen),
        });
        let picture = self.picture(ui, frame, rect);
        paint_video(ui, rect, picture, 0.0);
        let video = ui.interact(rect, ui.scope_id().with("screen"), Sense::click_and_drag());
        self.keys(ui, cx);
        if self.view != View::Floating {
            return;
        }
        // While it's pressed, where that began counts.
        let at = ui.input(|i| i.pointer.press_origin().or(i.pointer.latest_pos()));
        let edge = at.and_then(|at| edge_at(rect, at));
        if let Some((_, cursor)) = edge {
            ui.ctx().set_cursor_icon(cursor);
        }
        if video.drag_started() {
            ui.ctx().send_viewport_cmd(match edge {
                Some((direction, _)) => ViewportCommand::BeginResize(direction),
                None => ViewportCommand::StartDrag,
            });
            // The desktop has the pointer now, and keeps its release.
            ui.input_mut(|i| i.pointer = PointerState::default());
            ui.ctx().stop_dragging();
        }
        if video.double_clicked() {
            return self.enlarge(ui.ctx());
        }
        if video.clicked() {
            self.toggle_pause(ui);
        }
        if self.is_waiting() {
            spinner(ui, rect);
        }
        let is_pointed = ui.input(|i| i.pointer.has_pointer());
        if is_pointed || self.trouble.is_some() {
            self.small_controls(ui, rect, cx);
        }
        self.offer_next(ui, rect, cx);
        self.marks.show(ui, rect);
        self.style_subtitles(cx, false);
    }

    /// Over the small video, while the pointer is on it.
    fn small_controls(&mut self, ui: &mut Ui, rect: Rect, cx: &mut Cx<'_>) {
        let is_floating = self.view == View::Floating;
        let radius = if is_floating { 0.0 } else { 6.0 };
        let dim = Color32::from_black_alpha(120);
        ui.painter().rect_filled(rect, radius, dim);
        let top = rect.shrink(8.0).with_max_y(rect.top() + 46.0);
        ui.scope_builder(UiBuilder::new().max_rect(top), |ui| {
            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                if video_button(ui, Icon::X, 18.0, "Close").clicked() {
                    self.close(ui.ctx());
                }
                if video_button(ui, Icon::Maximize2, 16.0, "Back to the video").clicked() {
                    self.enlarge(ui.ctx());
                }
                let label = "In a window of its own (p)";
                if !is_floating && video_button(ui, Icon::PictureInPicture2, 16.0, label).clicked()
                {
                    self.float(ui.ctx(), cx);
                }
                self.small_title(ui, cx);
            });
        });
        let middle = Rect::from_center_size(rect.center(), vec2(150.0, 46.0));
        ui.scope_builder(UiBuilder::new().max_rect(middle), |ui| {
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                self.transport(ui, 22.0);
            });
        });
        let bar = Rect::from_min_max(
            pos2(rect.left() + 14.0, rect.bottom() - 28.0),
            pos2(rect.right() - 14.0, rect.bottom() - 8.0),
        );
        self.seek_bar(ui, bar, cx);
    }

    fn small_title(&self, ui: &Ui, cx: &Cx<'_>) {
        let Some(request) = self.request() else {
            return;
        };
        let name = match &request.media {
            Some(media) if request.episode > 0 => {
                format!("{} · Episode {}", cx.title(media), request.episode)
            }
            _ => request.title.clone(),
        };
        let rect = ui.available_rect_before_wrap();
        let at = rect.min + vec2(6.0, 8.0);
        let width = rect.width() - 12.0;
        let font = theme::medium(13.0);
        paint_line(ui.painter(), at, &name, font, Color32::WHITE, width);
    }

    /// Skipping what plays now, or going on to what comes next.
    fn offer_next(&mut self, ui: &mut Ui, rect: Rect, cx: &Cx<'_>) {
        let next = self.next_to_offer(&cx.settings.playback).cloned();
        let Some(next) = next else {
            return self.skip_button(ui, rect.with_min_x(rect.left()), 0.0, false);
        };
        let row = Rect::from_min_max(
            pos2(rect.left() + 14.0, rect.bottom() - 76.0),
            pos2(rect.right() - 14.0, rect.bottom() - 36.0),
        );
        ui.scope_builder(UiBuilder::new().max_rect(row), |ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let symbol = Some(Icon::SkipForward);
                if button(ui, Look::OnArt, symbol, "Next episode").clicked() {
                    self.start(ui.ctx(), cx.backend, next.play, None);
                }
            });
        });
    }
}

/// The edge or corner a point is on, and the pointer that shows it.
fn edge_at(rect: Rect, at: Pos2) -> Option<(ResizeDirection, CursorIcon)> {
    if !rect.contains(at) {
        return None;
    }
    let (left, right) = (at.x - rect.left() < EDGE, rect.right() - at.x < EDGE);
    let (top, bottom) = (at.y - rect.top() < EDGE, rect.bottom() - at.y < EDGE);
    Some(match (left, right, top, bottom) {
        (true, _, true, _) => (ResizeDirection::NorthWest, CursorIcon::ResizeNorthWest),
        (true, _, _, true) => (ResizeDirection::SouthWest, CursorIcon::ResizeSouthWest),
        (_, true, true, _) => (ResizeDirection::NorthEast, CursorIcon::ResizeNorthEast),
        (_, true, _, true) => (ResizeDirection::SouthEast, CursorIcon::ResizeSouthEast),
        (true, ..) => (ResizeDirection::West, CursorIcon::ResizeWest),
        (_, true, ..) => (ResizeDirection::East, CursorIcon::ResizeEast),
        (_, _, true, _) => (ResizeDirection::North, CursorIcon::ResizeNorth),
        (_, _, _, true) => (ResizeDirection::South, CursorIcon::ResizeSouth),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_resized_at_its_edges() {
        let rect = Rect::from_min_size(Pos2::ZERO, FLOATING);
        let at = |x, y| edge_at(rect, pos2(x, y)).map(|(direction, _)| direction);
        assert_eq!(at(100.0, 100.0), None);
        assert_eq!(at(2.0, 100.0), Some(ResizeDirection::West));
        assert_eq!(at(478.0, 268.0), Some(ResizeDirection::SouthEast));
        assert_eq!(at(500.0, 100.0), None);
    }
}
