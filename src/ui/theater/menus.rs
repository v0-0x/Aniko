//! The player's two menus: what's heard and read, and how it plays.

use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{Popup, PopupCloseBehavior, ScrollArea, Ui};
use lucide_icons::Icon;

use super::{Sleep, Theater};
use crate::library::{SUBTITLE_EXTENSIONS, is_subtitles};
use crate::online::{self, ANI_CLI, Via};
use crate::player::{Fit, Play, Request, TrackKind};
use crate::settings::{StreamMode, SubtitleSize};
use crate::ui::cx::Cx;
use crate::ui::widgets::{Look, button, menu_choice, menu_item, menu_label, video_button};

const SPEEDS: [(f64, &str); 7] = [
    (0.5, "0.5"),
    (0.75, "0.75"),
    (1.0, "1"),
    (1.25, "1.25"),
    (1.5, "1.5"),
    (1.75, "1.75"),
    (2.0, "2"),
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
const SLEEP_AFTER: [(u64, &str); 3] = [(15, "15 min"), (30, "30 min"), (60, "1 h")];
/// How the sound and subtitles are moved, in seconds.
const STEPS: [f64; 4] = [-0.5, -0.1, 0.1, 0.5];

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
                && let Some(player) = &self.player
            {
                player.add_subtitles(file.path());
            }
        }
    }

    pub(super) fn tracks_menu(&mut self, ui: &mut Ui, cx: &Cx<'_>) {
        let Some(player) = &mut self.player else {
            return;
        };
        let opener = video_button(ui, Icon::Captions, 20.0, "Subtitles and audio");
        let state = player.state();
        let shows_subtitles = state.shows_subtitles();
        let (subtitle_delay, audio_delay) = (state.subtitle_delay, state.audio_delay);
        let mut settings = cx.settings.clone();
        let mut chosen = None;
        let mut delays = (subtitle_delay, audio_delay);
        let mut wants_file = false;
        menu(&opener, ui, |ui| {
            let of_kind = |kind| state.tracks.iter().filter(move |t| t.kind == kind);
            menu_label(ui, "Audio");
            for track in of_kind(TrackKind::Audio) {
                if menu_choice(ui, track.selected, &track.label()) {
                    chosen = Some((TrackKind::Audio, Some(track.id)));
                }
            }
            delays.1 = timing(ui, "Audio timing", audio_delay);
            ui.separator();
            menu_label(ui, "Subtitles");
            if menu_choice(ui, !shows_subtitles, "Off (c)") {
                chosen = Some((TrackKind::Sub, None));
            }
            for track in of_kind(TrackKind::Sub) {
                if menu_choice(ui, track.selected, &track.label()) {
                    chosen = Some((TrackKind::Sub, Some(track.id)));
                }
            }
            wants_file = menu_item(ui, Icon::FolderOpen, "Load a file…");
            if shows_subtitles {
                delays.0 = timing(ui, "Subtitle timing (z, x)", subtitle_delay);
                let size = &mut settings.playback.subtitles.size;
                if let Some(chosen) = chips(ui, "Size", &SIZES, Some(*size)) {
                    *size = chosen;
                }
            }
        });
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
            cx.backend.save_settings(settings);
        }
        if wants_file && self.choosing.is_none() {
            let choose = |_: &_| {
                let files = rfd::FileDialog::new().add_filter("Subtitles", SUBTITLE_EXTENSIONS);
                files.pick_file()
            };
            self.choosing = Some(cx.backend.run(choose));
        }
    }

    pub(super) fn settings_menu(&mut self, ui: &mut Ui, cx: &Cx<'_>) {
        let opener = video_button(ui, Icon::Settings, 20.0, "Speed, source and more");
        let request = self.request().cloned();
        let Some(player) = &mut self.player else {
            return;
        };
        let mut settings = cx.settings.clone();
        let mut choice = None;
        let mut sleep = self.sleep;
        menu(&opener, ui, |ui| {
            let speed = player.state().speed;
            if let Some(speed) = chips(ui, "Speed", &SPEEDS, Some(speed)) {
                player.set_speed(speed);
            }
            let fit = player.state().fit;
            if let Some(fit) = chips(ui, "Picture", &FITS, Some(fit)) {
                player.set_fit(fit);
            }
            sleep_chips(ui, &mut sleep);
            if let Some(request) = &request {
                choice = source_choices(ui, cx, request);
            }
            ui.separator();
            if menu_item(ui, Icon::SkipBack, "Start over (0)") {
                choice = Some(Choice::StartOver);
            }
            if menu_item(ui, Icon::Camera, "Screenshot (Shift+S)") {
                choice = Some(Choice::Screenshot);
            }
            if menu_item(ui, Icon::ExternalLink, "Go on in mpv") {
                choice = Some(Choice::Outside);
            }
            let playback = &mut settings.playback;
            if menu_choice(ui, playback.volume_boost, "Volume up to 300%") {
                playback.volume_boost ^= true;
            }
            if menu_choice(ui, playback.stats, "Stats (i)") {
                playback.stats ^= true;
            }
        });
        self.sleep = sleep;
        if settings != *cx.settings {
            settings.playback.volume = player.state().volume;
            cx.backend.save_settings(settings);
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
                let mut settings = cx.settings.clone();
                settings.ani_cli.quality = quality;
                cx.backend.save_settings(settings);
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
        ui.separator();
        menu_label(ui, "Source");
        for (index, source) in request.sources.iter().enumerate() {
            if menu_choice(ui, *source == request.stream, &source.name) {
                choice = Some(Choice::Source(index));
            }
        }
    }
    let providers = online::providers(cx.backend);
    if providers.len() > 1 {
        ui.separator();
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
fn sleep_chips(ui: &mut Ui, sleep: &mut Option<Sleep>) {
    let label = match sleep {
        Some(Sleep::At(time)) => {
            let left = time.saturating_duration_since(Instant::now());
            format!("Sleep timer: {} min left", left.as_secs().div_ceil(60))
        }
        _ => "Sleep timer".to_owned(),
    };
    menu_label(ui, &label);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        if chip(ui, sleep.is_none(), "Off") {
            *sleep = None;
        }
        if chip(ui, *sleep == Some(Sleep::AfterThis), "After this") {
            *sleep = Some(Sleep::AfterThis);
        }
        for (minutes, name) in SLEEP_AFTER {
            if chip(ui, false, name) {
                *sleep = Some(Sleep::At(
                    Instant::now() + Duration::from_secs(minutes * 60),
                ));
            }
        }
    });
}

/// A menu that stays open while things are set in it.
fn menu(opener: &egui::Response, ui: &Ui, add: impl FnOnce(&mut Ui)) {
    let height = ui.ctx().content_rect().height() - 170.0;
    let popup = Popup::menu(opener).close_behavior(PopupCloseBehavior::CloseOnClickOutside);
    popup.show(|ui| {
        // So that it shows there's more.
        ui.spacing_mut().scroll.dormant_handle_opacity = 0.4;
        let area = ScrollArea::vertical().max_height(height);
        area.min_scrolled_height(height).show(ui, add);
    });
}

fn chip(ui: &mut Ui, is_on: bool, name: &str) -> bool {
    let look = if is_on { Look::Chosen } else { Look::Word };
    button(ui, look, None, name).clicked()
}

/// A few to choose from, side by side. Gives another one that was chosen.
fn chips<T: PartialEq + Copy>(
    ui: &mut Ui,
    label: &str,
    options: &[(T, &str)],
    now: Option<T>,
) -> Option<T> {
    let mut chosen = None;
    menu_label(ui, label);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        for (value, name) in options {
            let is_on = now == Some(*value);
            if chip(ui, is_on, name) && !is_on {
                chosen = Some(*value);
            }
        }
    });
    chosen
}

/// Moves something against the picture. Gives the delay there's to be.
fn timing(ui: &mut Ui, label: &str, delay: f64) -> f64 {
    let label = match delay {
        0.0 => label.to_owned(),
        _ => format!("{label}: {delay:+.1} s"),
    };
    let mut wanted = delay;
    menu_label(ui, &label);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        for step in STEPS {
            if chip(ui, false, &format!("{step:+}")) {
                wanted += step;
            }
        }
        if delay != 0.0 && chip(ui, false, "Reset") {
            wanted = 0.0;
        }
    });
    wanted
}
