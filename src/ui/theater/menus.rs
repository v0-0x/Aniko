//! The player's two menus: what's heard and read, and how it plays.

use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{
    Align2, Color32, CursorIcon, PopupCloseBehavior, Rect, RectAlign, Role, Sense, Ui, WidgetInfo,
    vec2,
};
use lucide_icons::Icon;

use super::buttons::Control;
use super::{Sleep, Theater};
use crate::library::{SUBTITLE_EXTENSIONS, is_subtitles};
use crate::online::{self, ANI_CLI, Via};
use crate::player::{Fit, Play, Request, TrackKind};
use crate::settings::{Settings, StreamMode, SubtitleSize};
use crate::ui::cx::Cx;
use crate::ui::theme::{self, RADIUS, Theme};
use crate::ui::widgets::{Item, menu, menu_choice, menu_item, menu_label, menu_line, scrolled_at};

/// How wide what's in a menu is.
const WIDTH: f32 = 246.0;
/// The keyboard has those between them.
const SPEEDS: [(f64, &str); 5] = [
    (0.75, "0.75×"),
    (1.0, "1×"),
    (1.25, "1.25×"),
    (1.5, "1.5×"),
    (2.0, "2×"),
];
const FITS: [(Fit, &str); 3] = [
    (Fit::Whole, "Whole"),
    (Fit::Fill, "Fill"),
    (Fit::Stretch, "Stretch"),
];
const SIZES: [(SubtitleSize, &str); 4] = [
    (SubtitleSize::Small, "Small"),
    (SubtitleSize::Medium, "Medium"),
    (SubtitleSize::Large, "Large"),
    (SubtitleSize::ExtraLarge, "Largest"),
];
const MODES: [(StreamMode, &str); 2] =
    [(StreamMode::Sub, "Subtitled"), (StreamMode::Dub, "Dubbed")];
const QUALITIES: [(&str, &str); 4] = [
    ("best", "Best"),
    ("1080", "1080p"),
    ("720", "720p"),
    ("480", "480p"),
];
/// In minutes.
const SLEEP_AFTER: [(u64, &str); 4] = [(0, "Off"), (15, "15m"), (30, "30m"), (60, "1h")];
/// How the sound and subtitles are moved, in seconds.
const STEPS: [(f64, &str); 4] = [
    (-0.5, "−0.5s"),
    (-0.1, "−0.1s"),
    (0.1, "+0.1s"),
    (0.5, "+0.5s"),
];

/// What was chosen in the menu of how it plays.
enum Choice {
    Source(usize),
    Via(Via),
    Quality(String),
    StartOver,
    Screenshot,
    Outside,
}

impl Theater {
    /// Subtitle files can be dropped on the video.
    pub(super) fn take_dropped_subtitles(&mut self, ui: &Ui) {
        let dropped = ui.input(|i| i.raw.dropped_files.clone());
        for file in dropped {
            if is_subtitles(file.path())
                && let Some(player) = &mut self.player
            {
                player.add_subtitles(file.path());
            }
        }
    }

    pub(super) fn tracks_menu(&mut self, ui: &mut Ui, cx: &Cx<'_>, is_small: bool) {
        let state = self.player.as_ref().map(|player| player.state());
        let tracks = state.map_or(&[][..], |state| &state.tracks);
        let of_kind = |kind| tracks.iter().filter(move |t| t.kind == kind);
        let has_audio = of_kind(TrackKind::Audio).count() > 1;
        let shows_subtitles = state.is_some_and(|state| state.shows_subtitles());
        let label = if has_audio {
            "Subtitles and audio"
        } else {
            "Subtitles"
        };
        let button = Control::icon(Icon::Captions, label).small(is_small);
        let opener = button.on(shows_subtitles).show(ui);
        let (subtitle_delay, audio_delay) =
            state.map_or((0.0, 0.0), |s| (s.subtitle_delay, s.audio_delay));
        let mut settings = cx.settings.clone();
        let mut chosen = None;
        let mut delays = (subtitle_delay, audio_delay);
        let can_find = !is_small && self.request().is_some_and(|r| r.tracked().is_some());
        let mut wants_file = false;
        let mut wants_found = false;
        lasting_menu(&opener, ui, 500.0, |ui| {
            if has_audio {
                menu_label(ui, "Audio");
                for track in of_kind(TrackKind::Audio) {
                    if menu_choice(ui, track.selected, &track.label()) {
                        chosen = Some((TrackKind::Audio, Some(track.id)));
                    }
                }
                menu_line(ui);
            }
            menu_label(ui, "Subtitles");
            if menu_choice(ui, !shows_subtitles, "Off") {
                chosen = Some((TrackKind::Sub, None));
            }
            for track in of_kind(TrackKind::Sub) {
                if menu_choice(ui, track.selected, &track.label()) {
                    chosen = Some((TrackKind::Sub, Some(track.id)));
                }
            }
            wants_file = menu_item(ui, None, "Load file…");
            wants_found = can_find && menu_item(ui, None, "Find subtitles…");
            if shows_subtitles {
                menu_line(ui);
                delays.0 = timing(ui, "Timing", subtitle_delay);
                let size = &mut settings.playback.subtitles.size;
                if let Some(chosen) = chips(ui, "Size", &SIZES, Some(*size)) {
                    *size = chosen;
                }
            }
            if of_kind(TrackKind::Audio).next().is_some() {
                menu_line(ui);
                delays.1 = timing(ui, "Audio timing", audio_delay);
            }
        });
        let Some(player) = &mut self.player else {
            return;
        };
        if delays.0 != subtitle_delay {
            player.delay_subtitles(delays.0);
        }
        if delays.1 != audio_delay {
            player.delay_audio(delays.1);
        }
        if let Some((kind, id)) = chosen {
            player.choose_track(kind, id);
        }
        if settings != *cx.settings {
            cx.backend.save_edited_settings(cx.settings, settings);
        }
        if wants_file && self.choosing.is_none() {
            let choose = |_: &_| {
                let files = rfd::FileDialog::new().add_filter("Subtitles", SUBTITLE_EXTENSIONS);
                files.pick_file()
            };
            self.choosing = Some(cx.backend.run(choose));
        }
        if wants_found {
            self.find_subtitles(cx);
        }
    }

    pub(super) fn settings_menu(&mut self, ui: &mut Ui, cx: &Cx<'_>) {
        let opener = Control::icon(Icon::SlidersHorizontal, "Settings").show(ui);
        let request = self.request().cloned();
        let Some(player) = &mut self.player else {
            return;
        };
        let mut settings = cx.settings.clone();
        let mut choice = None;
        let mut sleep = self.sleep;
        lasting_menu(&opener, ui, 500.0, |ui| {
            let speed = player.state().speed;
            if let Some(speed) = chips(ui, "Speed", &SPEEDS, Some(speed)) {
                player.set_speed(speed);
            }
            if let Some(request) = &request {
                choice = source_choices(ui, cx, request);
            }
            menu_line(ui);
            if menu_item(ui, Icon::SkipBack, "Start over") {
                choice = Some(Choice::StartOver);
            }
            if menu_item(ui, Icon::MonitorPlay, "Continue in mpv") {
                choice = Some(Choice::Outside);
            }
            if menu_item(ui, Icon::Camera, "Screenshot") {
                choice = Some(Choice::Screenshot);
            }
            let playback = &mut settings.playback;
            let switch = |ui: &mut Ui, symbol, label, is_on: &mut bool| {
                *is_on ^= Item::new(label).with(symbol).on(*is_on).show(ui);
            };
            let boost = &mut playback.volume_boost;
            switch(ui, Icon::Volume2, "Volume boost", boost);
            switch(ui, Icon::ChartNoAxesColumn, "Stats", &mut playback.stats);
            menu_line(ui);
            let fit = player.state().fit;
            if let Some(fit) = chips(ui, "Picture", &FITS, Some(fit)) {
                player.set_fit(fit);
            }
            menu_line(ui);
            sleep_choices(ui, &mut sleep);
        });
        self.sleep = sleep;
        if settings != *cx.settings {
            settings.playback.volume = player.state().volume;
            cx.backend.save_edited_settings(cx.settings, settings);
            player.set_volume(player.state().volume);
        }
        match choice {
            None => {}
            Some(Choice::StartOver) => self.start_over(),
            Some(Choice::Screenshot) => self.take_screenshot(cx.backend),
            Some(Choice::Outside) => self.go_outside(ui.ctx(), cx.backend),
            Some(Choice::Source(index)) => self.play_source(index),
            Some(Choice::Via(via)) => self.watch_via(ui, cx, via),
            Some(Choice::Quality(quality)) => {
                let change = |settings: &mut Settings| settings.ani_cli.quality = quality;
                cx.backend.change_settings(change);
                self.ask_again(ui, cx);
            }
        }
    }

    /// Goes on from another of its sources.
    fn play_source(&mut self, index: usize) {
        let Some(request) = self.request() else {
            return;
        };
        let at = self.player.as_ref().map(|p| p.state().position);
        let at = at.filter(|at| *at > 0.0).unwrap_or(request.start);
        if let Some(source) = request.sources.get(index) {
            let request = request.at(source.clone(), at);
            self.trouble = None;
            self.open(request);
        }
    }

    /// Goes on from another site, or in the other language.
    fn watch_via(&mut self, ui: &Ui, cx: &Cx<'_>, via: Via) {
        let Some((id, episode)) = self.request().and_then(Request::tracked) else {
            return;
        };
        if let Err(e) = online::save_via(cx.backend, id, &via) {
            crate::log!("player: {e}");
        }
        if matches!(self.asked, Some(Play::Online(..))) {
            self.asked = Some(Play::Online(id, episode, via));
        }
        self.ask_again(ui, cx);
    }

    /// Finds what's playing anew, and goes on at the same place.
    fn ask_again(&mut self, ui: &Ui, cx: &Cx<'_>) {
        let state = self.player.as_ref().map(|p| p.state());
        let at = state.filter(|s| s.is_loaded()).map(|s| s.position);
        if let Some(play) = self.asked.clone() {
            self.start(ui.ctx(), &Arc::clone(cx.backend), play, at);
        }
    }
}

/// What's seen of the online ways to watch it.
fn source_choices(ui: &mut Ui, cx: &Cx<'_>, request: &Request) -> Option<Choice> {
    let mut choice = None;
    if request.sources.is_empty() {
        return None;
    }
    let via = &request.via;
    menu_line(ui);
    if let Some(mode) = chips(ui, "Language", &MODES, Some(via.mode)) {
        choice = Some(Choice::Via(Via {
            mode,
            ..via.clone()
        }));
    }
    if via.provider == ANI_CLI {
        let quality = cx.settings.ani_cli.quality.as_str();
        if let Some(quality) = chips(ui, "Quality", &QUALITIES, Some(quality)) {
            choice = Some(Choice::Quality(quality.to_owned()));
        }
    }
    if request.sources.len() > 1 {
        menu_line(ui);
        menu_label(ui, "Source");
        for (index, source) in request.sources.iter().enumerate() {
            if menu_choice(ui, *source == request.stream, &source.name) {
                choice = Some(Choice::Source(index));
            }
        }
    }
    let providers = online::providers(cx.backend);
    if providers.len() > 1 {
        menu_line(ui);
        menu_label(ui, "Watch from");
        for (id, name) in providers {
            if menu_choice(ui, id == via.provider, &name) && id != via.provider {
                choice = Some(Choice::Via(Via {
                    provider: id,
                    ..via.clone()
                }));
            }
        }
    }
    choice
}

/// When it's to pause by itself.
fn sleep_choices(ui: &mut Ui, sleep: &mut Option<Sleep>) {
    let label = match sleep {
        Some(Sleep::At(time)) => {
            let left = time.saturating_duration_since(Instant::now());
            format!("Sleep timer: {}m left", left.as_secs().div_ceil(60))
        }
        _ => "Sleep timer".to_owned(),
    };
    let now = sleep.is_none().then_some(0);
    match chips(ui, &label, &SLEEP_AFTER, now) {
        None => {}
        Some(0) => *sleep = None,
        Some(minutes) => {
            let time = Instant::now() + Duration::from_secs(minutes * 60);
            *sleep = Some(Sleep::At(time));
        }
    }
    if menu_choice(ui, *sleep == Some(Sleep::AfterThis), "After this one") {
        *sleep = Some(Sleep::AfterThis);
    }
}

/// A menu above its button that stays open while things are set in it, at most
/// so high.
fn lasting_menu(opener: &egui::Response, ui: &Ui, height: f32, add: impl FnOnce(&mut Ui)) {
    let room = opener.rect.top() - ui.ctx().content_rect().top();
    // It stays off the button and the window's edge, and has edges itself.
    let height = height.min(room - 24.0).max(80.0);
    let popup = menu(opener)
        .align(RectAlign::TOP_END)
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside);
    popup.show(|ui| {
        ui.set_width(WIDTH);
        // So that it shows there's more.
        ui.spacing_mut().scroll.dormant_handle_opacity = 0.4;
        scrolled_at(height).show(ui, add);
    });
}

/// A few to choose from, side by side. Gives another one that was chosen.
fn chips<T: PartialEq + Copy>(
    ui: &mut Ui,
    label: &str,
    options: &[(T, &str)],
    now: Option<T>,
) -> Option<T> {
    const GAP: f32 = 4.0;
    menu_label(ui, label);
    let size = vec2(ui.available_width(), 32.0);
    let (row, _) = ui.allocate_exact_size(size, Sense::hover());
    let count = options.len() as f32;
    let width = (row.width() - GAP * (count - 1.0)) / count;
    let mut chosen = None;
    for (index, (value, name)) in options.iter().enumerate() {
        let left = row.left() + (width + GAP) * index as f32;
        let rect = row.with_min_x(left).with_max_x(left + width);
        if chip(ui, rect, now == Some(*value), label, name) {
            chosen = Some(*value);
        }
    }
    chosen.filter(|chosen| now != Some(*chosen))
}

/// One of them; `of` is what they're all about.
fn chip(ui: &Ui, rect: Rect, is_on: bool, of: &str, name: &str) -> bool {
    // The time that's left is in what they're about, too.
    let of = of.split(':').next().unwrap_or(of);
    let response = ui.interact(rect, ui.scope_id().with((of, name)), Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::Button, true, is_on, name));
    let theme = Theme::of(ui.ctx());
    let is_lit = response.hovered() || response.has_focus();
    let (ground, ink) = match (is_on, is_lit) {
        (true, false) => (Color32::WHITE, Color32::BLACK),
        (true, true) => (Color32::WHITE.gamma_multiply(0.9), Color32::BLACK),
        (false, is_lit) => (theme.ink(if is_lit { 0.09 } else { 0.06 }), theme.text),
    };
    let painter = ui.painter();
    painter.rect_filled(rect, RADIUS, ground);
    let font = theme::sans(12.0);
    painter.text(rect.center(), Align2::CENTER_CENTER, name, font, ink);
    response.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

/// How far something is moved, in words.
pub(super) fn delay_text(delay: f64) -> String {
    match delay {
        d if d.abs() < 0.05 => "0s".to_owned(),
        d if d > 0.0 => format!("+{d:.1}s"),
        d => format!("−{:.1}s", d.abs()),
    }
}

/// Moves something against the picture. Gives the delay there's to be.
fn timing(ui: &mut Ui, label: &str, delay: f64) -> f64 {
    let is_moved = delay.abs() >= 0.05;
    let said = format!("{label}: {}", delay_text(delay));
    let by = chips(ui, &said, &STEPS, None);
    // It stays open: there's more to try.
    if is_moved && lasting_item(ui, label, "Reset timing") {
        return 0.0;
    }
    delay + by.unwrap_or_default()
}

/// A line of a menu that leaves it open.
fn lasting_item(ui: &mut Ui, of: &str, label: &str) -> bool {
    ui.push_id(of, |ui| {
        let size = vec2(ui.available_width(), 32.0);
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        response.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
        let theme = Theme::of(ui.ctx());
        let painter = ui.painter();
        if response.hovered() || response.has_focus() {
            painter.rect_filled(rect, RADIUS, theme.ink(0.09));
        }
        let at = rect.left_center() + vec2(10.0, 0.0);
        let font = theme::sans(13.0);
        painter.text(at, Align2::LEFT_CENTER, label, font, theme.text);
        response.on_hover_cursor(CursorIcon::PointingHand).clicked()
    })
    .inner
}
