//! What's offered near the end of a video, and at parts to skip.

use std::sync::Arc;

use egui::{Align2, Color32, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use lucide_icons::Icon;

use super::Theater;
use super::buttons::{Plate, Sign, box_color, rising, white};
use super::controls::SIDE;
use crate::aniskip::SkipKind;
use crate::player::{Next, Player};
use crate::settings::PlaybackSettings;
use crate::ui::cx::Cx;
use crate::ui::theme::{self, RADIUS};
use crate::ui::widgets::{fit_text, paint_picture};

/// How far what's offered is from the bottom: above the controls, whether they
/// show or not.
pub(super) const BELOW: f32 = 112.0;
/// How long before the end what plays next shows, unless there's an ending.
const SHOWS_BEFORE: f64 = 15.0;

impl Theater {
    /// The button to skip what plays now, and the card of what's next.
    pub(super) fn offers(&mut self, ui: &mut Ui, screen: Rect, cx: &mut Cx<'_>, is_small: bool) {
        let next = self.next_to_offer(&cx.settings.playback).cloned();
        let (side, below) = if is_small {
            (12.0, 56.0)
        } else {
            (SIDE, BELOW)
        };
        let corner = screen.max - vec2(side, below);
        let above = if next.is_some() { 145.0 } else { 0.0 };
        self.skip_button(ui, corner - vec2(0.0, above), is_small, next.is_some());
        rising(ui, "next", next.is_some(), |ui, down| {
            if let Some(next) = next {
                self.next_card(ui, corner + vec2(0.0, down), cx, next, is_small);
            }
        });
    }

    /// `is_next_shown`: that card skips the ending too.
    fn skip_button(&mut self, ui: &mut Ui, corner: Pos2, is_small: bool, is_next_shown: bool) {
        let is_last = |kind| matches!(kind, SkipKind::Ending | SkipKind::Preview);
        let skip = self.player.as_ref().and_then(|p| p.state().current_skip());
        let skip = skip.filter(|skip| !(is_next_shown && is_last(skip.kind)));
        rising(ui, "skip", skip.is_some(), |ui, down| {
            let (Some(player), Some(skip)) = (&mut self.player, skip) else {
                return;
            };
            let label = format!("Skip {}", skip.kind.name().to_lowercase());
            let plate = Plate {
                sign: Some(Sign::Solid(Icon::FastForward)),
                ..Plate::white(&label)
            };
            let plate = if is_small {
                plate.small()
            } else {
                Plate {
                    height: 44.0,
                    padding: 20.0,
                    icon: 16.0,
                    font: theme::semibold(14.0),
                    ..plate
                }
            };
            let at = corner + vec2(0.0, down);
            if plate.show(ui, Align2::RIGHT_BOTTOM, at).clicked() {
                player.skip(skip);
            }
        });
    }

    /// What to offer now: shown from the ending on.
    pub(super) fn next_to_offer(&mut self, settings: &PlaybackSettings) -> Option<&Next> {
        let player = self.player.as_ref()?;
        let (state, request) = (player.state(), player.request()?);
        let ending = state.skips.iter().find(|skip| {
            skip.kind == SkipKind::Ending
                && skip.start > state.duration / 2.0
                && !settings.skip_outro_ani_skip
        });
        let from = ending.map_or(state.duration - SHOWS_BEFORE, |skip| skip.start);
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

    /// Its bottom right corner is at `corner`.
    fn next_card(
        &mut self,
        ui: &mut Ui,
        corner: Pos2,
        cx: &mut Cx<'_>,
        next: Next,
        is_small: bool,
    ) {
        /// Of the words together.
        const WORDS: f32 = 56.0;
        let Some(state) = self.player.as_ref().map(Player::state) else {
            return;
        };
        let left = (state.duration - state.position) / state.speed.max(0.1);
        let goes_on = next.starts_by_itself(&cx.settings.playback) && self.sleep.is_none();
        let caption = if goes_on && left <= 10.0 {
            format!("Next in {:.0}s", left.ceil())
        } else {
            "Up next".to_owned()
        };
        let art = self.request().and_then(|r| r.media.as_ref());
        let image = match next.image.as_str() {
            "" => art.map_or_else(String::new, |media| media.banner().to_owned()),
            image => image.to_owned(),
        };
        let has_picture = !is_small && !image.is_empty();
        let (width, edge) = if is_small {
            (208.0, 10.0)
        } else {
            (320.0, 12.0)
        };
        let row = if has_picture { 63.0 } else { WORDS };
        let button = if is_small { 32.0 } else { 36.0 };
        let size = vec2(width, row + button + 3.0 * edge);
        let rect = Rect::from_min_max(corner - size, corner);
        // Clicks beside its buttons don't pause the video below.
        ui.interact(rect, ui.scope_id().with("next"), Sense::click());
        let painter = ui.painter();
        painter.add(ui.visuals().popup_shadow.as_shape(rect, 10.0));
        let line = Stroke::new(1.0, white(0.1));
        painter.rect(rect, 10.0, box_color(ui), line, StrokeKind::Outside);

        let inner = rect.shrink(edge);
        let mut left = inner.left();
        if has_picture {
            let picture = Rect::from_min_size(inner.min, vec2(112.0, row));
            paint_picture(ui, cx.images, &image, picture, RADIUS, 1.0);
            left = picture.right() + 12.0;
        }
        let top = inner.top() + (row - WORDS) / 2.0;
        let lines = [
            (8.0, caption, theme::sans(12.0), white(0.6)),
            (28.0, next.title, theme::semibold(14.0), Color32::WHITE),
            (48.0, next.detail, theme::sans(12.0), white(0.6)),
        ];
        for (middle, text, font, color) in lines {
            let text = fit_text(ui.painter(), &text, font, color, inner.right() - left, 1);
            let at = pos2(left, top + middle - text.size().y / 2.0);
            ui.painter().galley(at, text, color);
        }

        let sized = |plate: Plate<'static>| if is_small { plate.small() } else { plate };
        let not_now = sized(Plate::quiet(if goes_on { "Cancel" } else { "Hide" }));
        let play = Plate {
            sign: Some(Sign::Solid(Icon::Play)),
            width: Some(inner.width() - not_now.size(ui).x - 8.0),
            ..sized(Plate::white("Play now"))
        };
        let plays = play.show(ui, Align2::LEFT_BOTTOM, inner.left_bottom());
        let declines = not_now.show(ui, Align2::RIGHT_BOTTOM, inner.right_bottom());
        if plays.clicked() {
            self.start(ui.ctx(), cx.backend, next.play, None);
        } else if declines.clicked() {
            self.is_next_declined = true;
        }
    }

    /// Goes to the episode after or before.
    pub(super) fn go_on(&mut self, ui: &Ui, cx: &Cx<'_>, to_next: bool) {
        let request = self.request().map(|request| {
            let next = request.next.as_ref().map(|next| next.play.clone());
            if to_next {
                next
            } else {
                request.previous.clone()
            }
        });
        if let Some(play) = request.flatten() {
            self.start(ui.ctx(), &Arc::clone(cx.backend), play, None);
        }
    }
}
