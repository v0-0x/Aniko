//! The video while the user does something else: small in the window's
//! corner, or in a window of its own that stays above all others.

use egui::{
    Area, Color32, Context, CursorIcon, Id, Order, PointerState, Pos2, Rect, ResizeDirection,
    Response, Role, Sense, Stroke, StrokeKind, Ui, Vec2, ViewportBuilder, ViewportCommand,
    ViewportId, WidgetInfo, vec2,
};
use lucide_icons::Icon;
use serde::{Deserialize, Serialize};

use super::buttons::{Sign, white};
use super::controls::shade;
use super::show::paint_video;
use super::{Theater, View, leave_fullscreen};
use crate::db::Db;
use crate::ui::cx::Cx;
use crate::ui::theme::{self, Theme};
use crate::ui::widgets::{Hint, fit_text, focus_line};

const KEY: &str = "player-window";
/// Desktops that lay out windows have rules for what browsers call this.
const TITLE: &str = "Picture-in-Picture";
const CORNER: Vec2 = vec2(384.0, 216.0);
/// How much of it the controls are over.
const CONTROLS: f32 = 48.0;
/// How round it is in the corner.
const ROUND: f32 = 10.0;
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
            let shadow = ui.visuals().popup_shadow.as_shape(rect, ROUND);
            ui.painter().add(shadow);
            paint_video(ui, rect, picture, ROUND);
            self.over_small(ui, &response, cx, ROUND);
            let line = Stroke::new(1.0, Theme::of(ui.ctx()).strong);
            let painter = ui.painter();
            painter.rect_stroke(rect, ROUND, line, StrokeKind::Outside);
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
        let builder = ViewportBuilder::default()
            .with_title(TITLE)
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
        self.over_small(ui, &video, cx, 0.0);
        self.offers(ui, rect, cx, true);
    }

    /// What's on the small video, whose corners are so round.
    fn over_small(&mut self, ui: &mut Ui, video: &Response, cx: &mut Cx<'_>, radius: f32) {
        let rect = video.rect;
        // There's no room for them in the corner.
        if cx.settings.playback.stats && self.view == View::Floating {
            self.show_stats(ui, rect, true);
        }
        if self.is_waiting() {
            self.show_waiting(ui, rect, cx, true);
        }
        self.show_failure(ui, rect, cx, true);
        let is_shown = self.are_controls_shown(ui, video);
        self.style_subtitles(cx, rect.size(), if is_shown { CONTROLS } else { 0.0 });
        self.controls(ui, rect, is_shown, |theater, ui| {
            theater.small_top(ui, rect, cx, radius);
            theater.bottom(ui, rect, cx, true, radius);
        });
        self.marks.show(ui, rect, true);
    }

    /// What plays, and the ways out of the small video.
    fn small_top(&mut self, ui: &mut Ui, video: Rect, cx: &Cx<'_>, radius: f32) {
        let steps = [(video.top(), 0.8), (video.top() + 72.0, 0.0)];
        shade(ui, video, radius, &steps);
        let mut at = video.right_top() + vec2(-12.0 - 16.0, 8.0 + 16.0);
        let mut button = |symbol, label| {
            let is_clicked = round_button(ui, at, symbol, label);
            at.x -= 32.0 + 6.0;
            is_clicked
        };
        let closes = button(Icon::X, "Close");
        let enlarges = button(Icon::Maximize2, "Back to Aniko (p)");
        let floats =
            self.view != View::Floating && button(Icon::PictureInPicture2, "Picture in picture");
        let left = video.left() + 12.0;
        let width = at.x + 16.0 - left;
        let font = theme::semibold(13.0);
        let name = self.small_title(cx);
        let name = fit_text(ui.painter(), &name, font, Color32::WHITE, width, 1);
        let place = Pos2::new(left, at.y - name.size().y / 2.0);
        ui.painter().galley(place, name, Color32::WHITE);
        if closes {
            self.close(ui.ctx());
        } else if enlarges {
            self.enlarge(ui.ctx());
        } else if floats {
            self.float(ui.ctx(), cx);
        }
    }

    fn small_title(&self, cx: &Cx<'_>) -> String {
        let Some(request) = self.request() else {
            return String::new();
        };
        match &request.media {
            Some(media) if request.episode > 0 => {
                format!("{} — Episode {}", cx.title(media), request.episode)
            }
            _ => request.title.clone(),
        }
    }
}

fn round_button(ui: &Ui, center: Pos2, symbol: Icon, label: &str) -> bool {
    let rect = Rect::from_center_size(center, vec2(32.0, 32.0));
    let response = ui.interact(rect, ui.scope_id().with(label), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
    let hover = ui.ctx().animate_bool(response.id, response.hovered());
    let painter = ui.painter();
    painter.circle_filled(center, 16.0, white(0.1 + 0.1 * hover));
    focus_line(painter, &response);
    Sign::Line(symbol).paint(painter, center, 16.0, Color32::WHITE);
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    response.hint(label).clicked()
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
    use egui::pos2;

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
