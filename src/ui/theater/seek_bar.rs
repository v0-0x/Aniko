//! Where the video is, and jumping about in it.

use egui::{
    Align2, Color32, CornerRadius, CursorIcon, Image, Pos2, Rect, Sense, Stroke, StrokeKind,
    TextureHandle, Ui, pos2, vec2,
};

use super::Theater;
use super::buttons::{come, white};
use super::show::share_at;
use crate::player::State;
use crate::ui::cx::Cx;
use crate::ui::theme::{self, Theme};
use crate::util::format::clock;

/// Parts of the bar shorter than this, in seconds, aren't set apart.
const SHORTEST_PART: f64 = 1.0;
/// How long it's told where a key jumped to, in seconds.
const JUMP_TOLD_FOR: f64 = 1.5;
/// How wide a scene over the bar is.
const PREVIEW: f32 = 208.0;

impl Theater {
    /// Jumps, and shows on the seek bar where to.
    pub(super) fn jump(&mut self, ui: &Ui, seconds: f64) {
        if let Some(player) = &mut self.player {
            player.seek_by(seconds);
            let now = ui.input(|i| i.time);
            self.jumped = Some((player.state().position, now + JUMP_TOLD_FOR));
            self.moved_at = now;
        }
    }

    /// Where a key jumped to, a moment ago.
    fn jumped_to(&mut self, ui: &Ui) -> Option<f64> {
        let now = ui.input(|i| i.time);
        let (time, until) = self.jumped.filter(|(_, until)| *until > now)?;
        let left = std::time::Duration::from_secs_f64(until - now);
        ui.ctx().request_repaint_after(left);
        Some(time)
    }

    /// Click or drag along it. In parts, at the opening and the ending, and
    /// where the file has chapters.
    pub(super) fn seek_bar(&mut self, ui: &mut Ui, rect: Rect, cx: &Cx<'_>, is_small: bool) {
        let jumped_to = self.jumped_to(ui);
        let Some(player) = &mut self.player else {
            return;
        };
        let id = ui.scope_id().with("seek");
        let response = ui.interact(rect, id, Sense::click_and_drag());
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
        let active = come(ui, "seek bar", is_active, 0.15);
        paint_seek_bar(ui, rect, state, shown, active);

        let pointed = response.hover_pos().map(time_at);
        let told = self.dragged_to.or(pointed).or(jumped_to);
        if let Some(time) = told.filter(|_| state.is_loaded()) {
            let scenes = self.previews.as_mut().filter(|p| !is_small && p.can_be());
            let half = if scenes.is_some() {
                PREVIEW / 2.0
            } else {
                32.0
            };
            let x = inside(rect, half, (time / total) as f32);
            let line = pos2(x, rect.top() - 12.0);
            paint_time(ui, line, part_at(state, time), time);
            if let Some(scenes) = scenes {
                let picture = scenes.at(ui.ctx(), cx.backend, time);
                paint_preview(ui, picture.as_ref(), line - vec2(0.0, 14.0));
            }
        }
        response.on_hover_cursor(CursorIcon::PointingHand);
    }
}

/// Where that share of the bar is, but `half` from its ends as far as there's
/// room for that: the window can be narrower than a scene.
fn inside(bar: Rect, half: f32, share: f32) -> f32 {
    let room = (bar.width() / 2.0 - half).max(0.0);
    bar.center().x + ((share - 0.5) * bar.width()).clamp(-room, room)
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

/// `active` is how much it's pointed at, 0 to 1.
fn paint_seek_bar(ui: &Ui, rect: Rect, state: &State, shown: f64, active: f32) {
    let accent = Theme::of(ui.ctx()).accent_on_art();
    let painter = ui.painter();
    let height = egui::lerp(4.0..=6.0, active);
    let bar = Rect::from_center_size(rect.center(), vec2(rect.width(), height));
    let total = state.duration.max(2.0 * SHORTEST_PART);
    let x_of = |time: f64| bar.left() + (time / total).clamp(0.0, 1.0) as f32 * bar.width();
    let round = CornerRadius::same(3);
    for part in cuts(state, total).windows(2) {
        let gap = if part[1] < total { 3.0 } else { 0.0 };
        let left = x_of(part[0]);
        let rect = bar
            .with_min_x(left)
            .with_max_x((x_of(part[1]) - gap).max(left));
        painter.rect_filled(rect, round, white(0.25));
        for (until, color) in [(state.buffered, white(0.3)), (shown, accent)] {
            let end = x_of(until).min(rect.right());
            if end > rect.left() {
                // It ends straight, but where the part does.
                let round = if end < rect.right() {
                    CornerRadius {
                        ne: 0,
                        se: 0,
                        ..round
                    }
                } else {
                    round
                };
                painter.rect_filled(rect.with_max_x(end), round, color);
            }
        }
    }
    if active > 0.0 {
        let knob = pos2(x_of(shown), bar.center().y);
        painter.circle_filled(knob, 7.0 * active, accent);
    }
}

/// A time over the bar, and what's there, its middle at `center`.
fn paint_time(ui: &Ui, center: Pos2, part: Option<&str>, time: f64) {
    let painter = ui.painter();
    let font = theme::medium(12.0);
    let text = |text: String, strength| painter.layout_no_wrap(text, font.clone(), white(strength));
    let part = part.map(|part| text(format!("{part} · "), 0.7));
    let time = text(clock(time), 1.0);
    let part_width = part.as_ref().map_or(0.0, |part| part.size().x);
    let size = vec2(part_width + time.size().x, time.size().y);
    let mut at = Align2::CENTER_CENTER.anchor_size(center, size).min;
    for words in part.into_iter().chain([time]) {
        // Also seen on a white scene.
        for below in [1.0, 2.0] {
            let shadow = Color32::from_black_alpha(80);
            painter.galley_with_override_text_color(at + vec2(0.0, below), words.clone(), shadow);
        }
        let width = words.size().x;
        painter.galley(at, words, Color32::WHITE);
        at.x += width;
    }
}

/// A scene over the seek bar, its bottom's middle at `at`; dark until it's
/// there.
fn paint_preview(ui: &Ui, picture: Option<&TextureHandle>, at: Pos2) {
    let shape = picture.map_or(vec2(16.0, 9.0), TextureHandle::resolution_vec2);
    let size = vec2(PREVIEW, PREVIEW * shape.y / shape.x.max(1.0));
    let rect = Align2::CENTER_BOTTOM.anchor_size(at, size);
    let painter = ui.painter();
    painter.rect_filled(rect, 8.0, Color32::from_black_alpha(204));
    if let Some(picture) = picture {
        Image::from_texture((picture.id(), size))
            .corner_radius(8)
            .paint_at(ui, rect);
    }
    let line = Stroke::new(1.0, white(0.15));
    painter.rect_stroke(rect, 8.0, line, StrokeKind::Outside);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::aniskip::{Skip, SkipKind};
    use crate::player::Chapter;

    #[test]
    fn a_scene_stays_inside_the_bar() {
        let bar = |width| Rect::from_min_size(pos2(24.0, 0.0), vec2(width, 20.0));
        assert_eq!(inside(bar(1000.0), 104.0, 0.5), 524.0);
        assert_eq!(inside(bar(1000.0), 104.0, 0.0), 128.0);
        assert_eq!(inside(bar(1000.0), 104.0, 1.0), 920.0);
        for width in [150.0, 33.3, 0.1, 0.0] {
            let middle = bar(width).center().x;
            assert!((inside(bar(width), 104.0, 0.9) - middle).abs() < 0.01);
        }
    }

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
