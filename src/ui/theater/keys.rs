//! What the keyboard does while a video is open.

use egui::{Key, Modifiers, PointerButton, Popup, Ui};

use super::menus::delay_text;
use super::{Theater, View, is_fullscreen, toggle_fullscreen};
use crate::ui::cx::Cx;
use crate::ui::widgets::is_covered;

/// Each jumps to that many tenths of the video.
const DIGITS: [Key; 10] = [
    Key::Num0,
    Key::Num1,
    Key::Num2,
    Key::Num3,
    Key::Num4,
    Key::Num5,
    Key::Num6,
    Key::Num7,
    Key::Num8,
    Key::Num9,
];

impl Theater {
    pub(super) fn keys(&mut self, ui: &Ui, cx: &Cx<'_>) {
        if is_covered(ui.ctx()) {
            return;
        }
        // A button clicked before would take the space bar.
        ui.memory_mut(|m| {
            if let Some(id) = m.focused() {
                m.surrender_focus(id);
            }
        });
        let is_floating = self.view == View::Floating;
        let pressed = |key| ui.input(|i| i.key_pressed(key) && i.modifiers.is_none());
        if pressed(Key::Q) || ui.input(|i| i.pointer.button_clicked(PointerButton::Extra1)) {
            return self.close(ui.ctx());
        }
        if pressed(Key::Escape) && !Popup::is_any_open(ui.ctx()) {
            if self.close_episodes() {
                // That was it.
            } else if self.next_to_offer(&cx.settings.playback).is_some() {
                self.is_next_declined = true;
            } else if !is_floating && is_fullscreen(ui.ctx()) {
                toggle_fullscreen(ui.ctx());
            } else {
                return self.close(ui.ctx());
            }
        }
        if is_floating && (pressed(Key::P) || pressed(Key::F)) {
            return self.enlarge(ui.ctx());
        }
        if pressed(Key::P) {
            return self.float(ui.ctx(), cx);
        }
        if pressed(Key::F) || ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F11)) {
            toggle_fullscreen(ui.ctx());
        }
        if pressed(Key::E) && !is_floating {
            self.toggle_episodes(cx);
        }
        if ui.input_mut(|i| i.consume_key(Modifiers::SHIFT, Key::S)) {
            self.take_screenshot(cx.backend);
        }
        if pressed(Key::I) {
            let mut settings = cx.settings.clone();
            settings.playback.stats ^= true;
            cx.backend.save_settings(settings);
        }
        if pressed(Key::N) {
            return self.go_on(ui, cx, true);
        }
        if pressed(Key::B) {
            return self.go_on(ui, cx, false);
        }
        if self.control_with_keys(ui) {
            self.moved_at = ui.input(|i| i.time);
        }
    }

    /// Says whether something was pressed.
    fn control_with_keys(&mut self, ui: &Ui) -> bool {
        let pressed = |key| ui.input(|i| i.key_pressed(key) && i.modifiers.is_none());
        let Some(state) = self.player.as_ref().map(|player| player.state()) else {
            return false;
        };
        let (volume, speed, duration) = (state.volume, state.speed, state.duration);
        let (delay, skip) = (state.subtitle_delay, state.current_skip());
        let has_subtitles = state.shows_subtitles();
        let is_free = !Popup::is_any_open(ui.ctx()) && !self.are_episodes_open();
        let scrolled = f64::from(ui.input(|i| i.smooth_scroll_delta().y));
        if scrolled != 0.0 && is_free {
            self.set_volume(ui, volume + scrolled / 10.0);
        }
        let digit = DIGITS.iter().position(|key| pressed(*key));
        match () {
            () if pressed(Key::Space) || pressed(Key::K) => self.toggle_pause(ui),
            () if pressed(Key::J) => self.jump(ui, -10.0),
            () if pressed(Key::L) => self.jump(ui, 10.0),
            () if pressed(Key::ArrowLeft) => self.jump(ui, -5.0),
            () if pressed(Key::ArrowRight) => self.jump(ui, 5.0),
            () if pressed(Key::ArrowUp) => self.set_volume(ui, volume + 5.0),
            () if pressed(Key::ArrowDown) => self.set_volume(ui, volume - 5.0),
            () if pressed(Key::OpenBracket) => self.set_speed(ui, (speed - 0.25).max(0.25)),
            () if pressed(Key::CloseBracket) => self.set_speed(ui, (speed + 0.25).min(3.0)),
            () if pressed(Key::Z) && has_subtitles => self.delay_subtitles(ui, delay - 0.1),
            () if pressed(Key::X) && has_subtitles => self.delay_subtitles(ui, delay + 0.1),
            () if pressed(Key::M) => self.toggle_mute(ui),
            () if pressed(Key::C) => self.toggle_subtitles(ui),
            () if digit == Some(0) => self.start_over(),
            () => {
                let Some(player) = &mut self.player else {
                    return false;
                };
                match (digit, skip) {
                    (Some(tenths), _) => player.seek(duration * tenths as f64 / 10.0),
                    (_, Some(skip)) if pressed(Key::S) => player.skip(skip),
                    _ if pressed(Key::Comma) => player.step_frame(true),
                    _ if pressed(Key::Period) => player.step_frame(false),
                    _ => return false,
                }
            }
        }
        true
    }

    fn set_volume(&mut self, ui: &Ui, volume: f64) {
        if let Some(player) = &mut self.player {
            player.set_volume(volume);
            let words = format!("Volume {:.0}%", player.state().volume);
            self.marks.say(ui.ctx(), words);
        }
    }

    fn toggle_mute(&mut self, ui: &Ui) {
        if let Some(player) = &mut self.player {
            player.toggle_mute();
            let words = if player.state().muted {
                "Muted".to_owned()
            } else {
                format!("Volume {:.0}%", player.state().volume)
            };
            self.marks.say(ui.ctx(), words);
        }
    }

    fn set_speed(&mut self, ui: &Ui, speed: f64) {
        if let Some(player) = &mut self.player {
            player.set_speed(speed);
            self.marks.say(ui.ctx(), format!("Speed {speed}×"));
        }
    }

    fn toggle_subtitles(&mut self, ui: &Ui) {
        if let Some(player) = &mut self.player {
            player.toggle_subtitles();
            let words = if player.state().shows_subtitles() {
                "Subtitles on"
            } else {
                "Subtitles off"
            };
            self.marks.say(ui.ctx(), words);
        }
    }

    pub(super) fn delay_subtitles(&mut self, ui: &Ui, delay: f64) {
        if let Some(player) = &mut self.player {
            player.delay_subtitles(delay);
            let delay = player.state().subtitle_delay;
            let direction = match delay {
                d if d > 0.0 => " (later)",
                d if d < 0.0 => " (earlier)",
                _ => "",
            };
            let words = format!("Subtitle timing: {}{direction}", delay_text(delay));
            self.marks.say(ui.ctx(), words);
        }
    }
}
