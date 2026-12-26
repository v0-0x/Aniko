//! What's offered near the end of a video, and at parts to skip.

use std::sync::Arc;

use egui::{Align, Color32, Layout, Rect, Sense, Ui, UiBuilder, pos2, vec2};
use lucide_icons::Icon;

use super::Theater;
use crate::aniskip::SkipKind;
use crate::player::{Next, Player};
use crate::settings::PlaybackSettings;
use crate::ui::cx::Cx;
use crate::ui::theme;
use crate::ui::widgets::{Look, button, paint_line, paint_picture, video_button};

/// How long before the end what plays next shows, unless there's an ending.
const SHOWS_BEFORE: f64 = 15.0;

impl Theater {
    /// `is_next_shown`: that card is where the button would be, and skips the
    /// ending too.
    pub(super) fn skip_button(
        &mut self,
        ui: &mut Ui,
        screen: Rect,
        controls: f32,
        is_next_shown: bool,
    ) {
        let Some(player) = &mut self.player else {
            return;
        };
        let is_last = |kind| matches!(kind, SkipKind::Ending | SkipKind::Preview);
        let skip = player.state().current_skip();
        let Some(skip) = skip.filter(|skip| !(is_next_shown && is_last(skip.kind))) else {
            return;
        };
        let bottom = screen.bottom() - 40.0 - 70.0 * controls;
        let rect = Rect::from_min_max(
            pos2(screen.right() - 260.0, bottom - 40.0),
            pos2(screen.right() - 28.0, bottom),
        );
        ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let label = format!("Skip {}", skip.kind.name().to_lowercase());
                if button(ui, Look::OnArt, Some(Icon::FastForward), &label).clicked() {
                    player.skip(skip);
                }
            });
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

    pub(super) fn next_card(
        &mut self,
        ui: &mut Ui,
        screen: Rect,
        controls: f32,
        cx: &mut Cx<'_>,
        next: Next,
    ) {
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
        let size = vec2(380.0, 140.0);
        let bottom = screen.bottom() - 36.0 - 76.0 * controls;
        let rect = Rect::from_min_size(pos2(screen.right() - 28.0 - size.x, bottom - size.y), size);
        // Clicks beside its buttons don't pause the video below.
        ui.interact(rect, ui.scope_id().with("next"), Sense::click());
        let ground = Color32::from_black_alpha(225);
        ui.painter().rect_filled(rect, theme::RADIUS, ground);
        let inner = rect.shrink(14.0);
        let mut words = inner.min;
        if !next.image.is_empty() {
            let picture = Rect::from_min_size(inner.min, vec2(112.0, 63.0));
            paint_picture(ui, cx.images, &next.image, picture, theme::RADIUS, 1.0);
            words.x = picture.right() + 14.0;
        }
        let width = inner.right() - words.x;
        let faint = Color32::from_white_alpha(160);
        let painter = ui.painter();
        paint_line(painter, words, &caption, theme::sans(12.0), faint, width);
        let at = words + vec2(0.0, 18.0);
        let font = theme::bold(14.5);
        paint_line(painter, at, &next.title, font, Color32::WHITE, width);
        let at = at + vec2(0.0, 22.0);
        paint_line(painter, at, &next.detail, theme::sans(12.0), faint, width);

        let buttons = inner.with_min_y(inner.bottom() - 36.0);
        ui.scope_builder(UiBuilder::new().max_rect(buttons), |ui| {
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                if button(ui, Look::OnArt, Some(Icon::Play), "Play now").clicked() {
                    self.start(ui.ctx(), cx.backend, next.play, None);
                }
                if video_button(ui, Icon::X, 18.0, "Not now (Esc)").clicked() {
                    self.is_next_declined = true;
                }
            });
        });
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
