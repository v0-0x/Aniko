//! Where the video is, and jumping about in it.

use egui::{
    Align2, Color32, CursorIcon, Image, LayerId, Order, Pos2, Rect, Sense, TextureHandle, Ui,
    UiBuilder, pos2, vec2,
};

use super::Theater;
use super::show::share_at;
use crate::player::State;
use crate::ui::cx::Cx;
use crate::ui::theme::{self, Theme};
use crate::util::format::clock;

/// Parts of the bar shorter than this, in seconds, aren't set apart.
const SHORTEST_PART: f64 = 1.0;

impl Theater {
    /// Click or drag along it. In parts, at the opening and the ending, and
    /// where the file has chapters.
    pub(super) fn seek_bar(&mut self, ui: &mut Ui, rect: Rect, cx: &Cx<'_>) {
        let Some(player) = &mut self.player else {
            return;
        };
        let response = ui.interact(rect, ui.scope_id().with("seek"), Sense::click_and_drag());
        let total = player.state().duration;
        let time_at = |at: Pos2| f64::from(share_at(rect, at)) * total;
        if player.state().is_loaded() {
            if let Some(at) = response.interact_pointer_pos() {
                self.dragged_to = Some(time_at(at));
            } else if !response.drag_stopped() {
                self.dragged_to = None;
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
            let label = match part_at(state, time) {
                Some(part) => format!("{part} · {}", clock(time)),
                None => clock(time),
            };
            let x = rect.left() + (time / total) as f32 * rect.width();
            let font = theme::medium(12.5);
            let text = ui.painter().layout_no_wrap(label, font, Color32::WHITE);
            let half = text.size().x / 2.0;
            let x = x.clamp(rect.left() + half, rect.right() - half);
            let at = pos2(x, rect.top() - 4.0);
            let place = Align2::CENTER_BOTTOM.anchor_size(at, text.size());
            ui.painter().galley(place.min, text, Color32::WHITE);
            let previews = self.previews.as_mut();
            if let Some(picture) = previews.and_then(|p| p.at(ui.ctx(), cx.backend, time)) {
                paint_preview(ui, &picture, at - vec2(0.0, 22.0), rect);
            }
        }
        response.on_hover_cursor(CursorIcon::PointingHand);
    }
}

/// What the part of the video at that time is called.
fn part_at(state: &State, time: f64) -> Option<&str> {
    let skip = state.skips.iter().find(|s| s.start <= time && time < s.end);
    let chapter = || state.chapter_at(time).map(|chapter| chapter.title.trim());
    skip.map(|skip| skip.kind.name())
        .or_else(chapter)
        .filter(|name| !name.is_empty())
}

/// Where the bar's parts start and end.
fn cuts(state: &State, total: f64) -> Vec<f64> {
    let skips = state.skips.iter().flat_map(|s| [s.start, s.end]);
    let chapters = state.chapters.iter().map(|c| c.start);
    let mut cuts: Vec<f64> = skips.chain(chapters).collect();
    cuts.retain(|cut| (SHORTEST_PART..total - SHORTEST_PART).contains(cut));
    cuts.extend([0.0, total]);
    cuts.sort_by(f64::total_cmp);
    cuts.dedup_by(|a, b| *a - *b < SHORTEST_PART);
    cuts
}

fn paint_seek_bar(ui: &Ui, rect: Rect, state: &State, shown: f64, is_active: bool) {
    let theme = Theme::of(ui.ctx());
    let painter = ui.painter();
    let height = if is_active { 6.0 } else { 4.0 };
    let bar = Rect::from_center_size(rect.center(), vec2(rect.width(), height));
    let total = state.duration.max(2.0 * SHORTEST_PART);
    let x_of = |time: f64| bar.left() + (time / total).clamp(0.0, 1.0) as f32 * bar.width();
    for part in cuts(state, total).windows(2) {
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
        let knob = pos2(x_of(shown), bar.center().y);
        painter.circle_filled(knob, 7.0, theme.accent_on_art());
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
        let line = Color32::from_white_alpha(90);
        ui.painter().rect_filled(rect.expand(1.5), 7.0, line);
        Image::from_texture((picture.id(), size))
            .corner_radius(theme::RADIUS)
            .paint_at(ui, rect);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::aniskip::{Skip, SkipKind};
    use crate::player::Chapter;

    #[test]
    fn has_parts_at_skips_and_chapters() {
        let chapter = |title: &str, start| Chapter {
            title: title.into(),
            start,
        };
        let state = State {
            duration: 1000.0,
            skips: vec![Skip {
                kind: SkipKind::Opening,
                start: 100.4,
                end: 190.0,
            }],
            chapters: vec![
                chapter("Prologue", 0.0),
                chapter("", 100.0),
                chapter("Part A", 190.2),
            ],
            ..State::default()
        };
        assert_eq!(cuts(&state, 1000.0), [0.0, 100.0, 190.0, 1000.0]);
        assert_eq!(part_at(&state, 5.0), Some("Prologue"));
        assert_eq!(part_at(&state, 150.0), Some("Opening"));
        assert_eq!(part_at(&state, 100.1), None);
        assert_eq!(part_at(&state, 500.0), Some("Part A"));
    }
}
