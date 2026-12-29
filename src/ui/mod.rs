//! The window: a bar over the pages, and the player over both.

mod account;
mod add_to_playlist;
mod art;
mod bar;
mod bell;
mod brand;
mod cards;
mod charts;
pub mod cx;
mod devices;
mod dialogs;
mod download_missing;
mod failure;
mod folder_choice;
mod folder_picker;
mod holiday;
mod images;
mod library_menu;
mod login;
mod match_files;
mod media_picker;
mod now_playing;
mod pages;
mod parental;
mod place;
mod plugins;
mod programs_notice;
mod quick_search;
mod scanning;
mod theater;
pub mod theme;
mod themes;
mod toasts;
mod updates;
mod upload;
mod watch_picker;
mod whats_new;
mod widgets;

pub use failure::show as show_failure;
pub use place::Place as WindowPlace;

use std::sync::Arc;
use std::thread;
use std::time::Duration;

use egui::{
    Event, Key, KeyboardShortcut, Modifiers, MouseWheelUnit, PointerButton, ScrollArea, UiBuilder,
    ViewportCommand, vec2,
};

use crate::anilist::MediaKind;
use crate::backend::{Backend, NoticeKind};
use crate::desktop::{self, Awake, Request, Wanted};
use crate::extensions::browser;
use crate::jobs::Task;
use crate::library::is_video;
use crate::paths;
use crate::player::{Graphics, Play};
use crate::settings::Holiday;
use crate::ui::images::Images;
use crate::util::Result;
use crate::views::{self, Home};

use add_to_playlist::AddToPlaylist;
use bar::Bar;
use cx::{Action, Cx, Page, Route};
use dialogs::Dialog;
use download_missing::DownloadMissing;
use login::Login;
use match_files::MatchFiles;
use parental::ParentalDialog;
use place::Place;
use plugins::Plugins;
use quick_search::QuickSearch;
use theater::Theater;
use theme::Theme;
use toasts::Toasts;
use upload::UploadDialog;
use watch_picker::WatchPicker;
use whats_new::WhatsNew;

/// How many pages back it's possible to go.
const HISTORY: usize = 30;

/// A page that was opened.
struct Visit {
    /// Keeps apart how far the same page was scrolled at different times.
    number: u64,
    route: Route,
    page: Box<dyn Page>,
    /// Since when it's shown.
    shown_at: Option<f64>,
}

impl Visit {
    /// How much of it has arrived, 0 to 1.
    fn arrived(&mut self, ui: &egui::Context) -> f32 {
        const TIME: f64 = 0.24;
        let now = ui.input(|i| i.time);
        let since = now - *self.shown_at.get_or_insert(now);
        if since < TIME && ui.global_style().animation_time > 0.0 {
            ui.request_repaint();
            widgets::ease((since / TIME) as f32)
        } else {
            1.0
        }
    }
}

/// The user's own anime, made anew when they change.
#[derive(Default)]
struct Mine {
    home: Option<Home>,
    revision: Option<u64>,
    /// When they were asked for last.
    asked_at: f64,
    task: Option<Task<Home>>,
}

impl Mine {
    fn update(&mut self, ui: &egui::Context, backend: &Arc<Backend>) {
        if let Some(home) = self.task.as_ref().and_then(Task::take) {
            self.home = Some(home);
            self.task = None;
        }
        if self.task.is_some() {
            return;
        }
        let (revision, now) = (backend.revision(), ui.input(|i| i.time));
        if self.revision != Some(revision) || self.is_to_ask_again(ui, backend, now) {
            self.revision = Some(revision);
            self.asked_at = now;
            self.task = Some(backend.run(|b| views::home(b)));
        }
    }

    /// While some couldn't be looked up, for want of a connection.
    fn is_to_ask_again(&self, ui: &egui::Context, backend: &Backend, now: f64) -> bool {
        const PAUSE: f64 = 30.0;
        let has_unknown = self.home.as_ref().is_some_and(|home| home.unknown > 0);
        if !has_unknown || backend.settings().offline {
            return false;
        }
        let left = self.asked_at + PAUSE - now;
        if left > 0.0 {
            ui.request_repaint_after(Duration::from_secs_f64(left));
        }
        left <= 0.0
    }
}

pub struct App {
    backend: Arc<Backend>,
    images: Images,
    /// Whether the theme in use was applied with things moving.
    moves: bool,
    /// The last is the one that's open; never empty.
    visits: Vec<Visit>,
    next_visit: u64,
    /// Those gone back from: the last is the first to go forward to.
    left: Vec<Visit>,
    /// What's to be done from outside the pages.
    asked: Vec<Action>,
    turned: Turned,
    mine: Mine,
    theater: Theater,
    toasts: Toasts,
    login: Login,
    add_to_playlist: Option<AddToPlaylist>,
    dialog: Option<Box<dyn Dialog>>,
    quick_search: Option<QuickSearch>,
    watch_picker: Option<WatchPicker>,
    news: Option<WhatsNew>,
    place: Place,
    plugins: Plugins,
    /// The holiday theme that's on.
    holiday: Holiday,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, backend: Arc<Backend>) -> Result<Self> {
        let ui = &cc.egui_ctx;
        backend.window().set(Some(Arc::new(ui.clone())));
        theme::install_fonts(ui);
        // Kept with the settings instead.
        ui.options_mut(|o| o.zoom_with_keyboard = false);
        let cache = paths::image_cache_dir();
        paths::create_private_dir(&cache)?;
        let mut app = Self {
            images: Images::new(cache, backend.window().clone()),
            moves: true,
            visits: Vec::new(),
            next_visit: 0,
            left: Vec::new(),
            asked: Vec::new(),
            turned: Turned::default(),
            mine: Mine::default(),
            theater: Theater::new(Graphics::new(cc)?),
            toasts: Toasts::default(),
            login: Login::default(),
            add_to_playlist: None,
            dialog: None,
            quick_search: None,
            watch_picker: None,
            news: WhatsNew::unseen(&backend.db, backend.was_used()),
            place: Place::load(&backend.db),
            plugins: Plugins::default(),
            holiday: Holiday::Off,
            backend,
        };
        if app.backend.settings().ui.holiday == Holiday::Off {
            holiday::tell_once(&app.backend, Holiday::Off);
        }
        app.open(Route::Home);
        Ok(app)
    }

    fn open(&mut self, route: Route) {
        if self.visits.len() == HISTORY {
            self.visits.remove(0);
        }
        self.left.clear();
        self.next_visit += 1;
        self.visits.push(Visit {
            number: self.next_visit,
            page: pages::open(&route),
            route,
            shown_at: None,
        });
    }

    fn open_wanted(&mut self, ui: &egui::Context, wanted: Wanted) {
        match wanted {
            Wanted::Page(kind, id) => {
                self.theater.make_small(ui);
                self.asked.push(Action::Open(match kind {
                    MediaKind::Anime => Route::Anime(id),
                    MediaKind::Manga => Route::MangaEntry(id),
                }));
            }
            Wanted::File(path) if is_video(&path) && path.is_file() => {
                self.theater.play(ui, &self.backend, Play::File(path));
            }
            Wanted::File(path) => {
                let text = format!("{} isn't a video Aniko can play.", path.display());
                self.backend.notify(NoticeKind::Error, text);
            }
        }
    }

    /// Does what's asked of Sabiko from outside this window.
    fn answer(&mut self, ui: &egui::Context, request: Request) {
        match request {
            Request::Open(wanted) => {
                if let Some(wanted) = wanted {
                    self.open_wanted(ui, wanted);
                }
                ui.send_viewport_cmd(ViewportCommand::Minimized(false));
                ui.send_viewport_cmd(ViewportCommand::Focus);
                // Where a window can't come to the front by itself (Wayland).
                let attention = egui::UserAttentionType::Informational;
                ui.send_viewport_cmd(ViewportCommand::RequestUserAttention(attention));
            }
            Request::Quit => {
                self.backend.quit();
                ui.send_viewport_cmd(ViewportCommand::Close);
            }
        }
    }

    fn back(&mut self, ui: &egui::Context) {
        if self.visits.len() < 2 {
            return;
        }
        let Some(left) = self.visits.pop() else {
            return;
        };
        if left.page.is_full() {
            ui.send_viewport_cmd(ViewportCommand::Fullscreen(false));
        }
        self.left.push(left);
        if let Some(visit) = self.visits.last_mut() {
            visit.shown_at = None;
        }
    }

    fn act(&mut self, ui: &egui::Context, action: Action) {
        match action {
            Action::Open(route) => self.open(route),
            Action::Replace(route) => {
                self.visits.pop();
                self.open(route);
            }
            Action::Back => self.back(ui),
            Action::Forward => self.visits.extend(self.left.pop()),
            Action::Play(play) => self.theater.play(ui, &self.backend, play),
            Action::LogIn => self.login.open(),
            Action::AddToPlaylist(items) => {
                self.add_to_playlist = Some(AddToPlaylist::new(&self.backend, items));
            }
            Action::MatchFiles(files) => self.dialog = Some(Box::new(MatchFiles::new(files))),
            Action::AddFiles(media) => self.dialog = Some(Box::new(MatchFiles::of(media))),
            Action::DownloadMissing(media, missing) => {
                self.dialog = Some(Box::new(DownloadMissing::new(media, missing)));
            }
            Action::Ask(question) => self.dialog = Some(Box::new(question)),
            Action::Upload(to) => {
                self.dialog = Some(Box::new(UploadDialog::new(&self.backend, to)));
            }
            Action::Control(id, name) => {
                self.dialog = Some(Box::new(ParentalDialog::new(&self.backend, id, name)));
            }
            Action::ShowNews => self.news = Some(WhatsNew::all()),
            Action::PickAnime => self.watch_picker = Some(WatchPicker::default()),
        }
    }

    /// Back and forward with Alt and the arrows (Command and the brackets on a
    /// Mac), or a mouse's buttons. Settings with a comma. Not under a dialog,
    /// which is about the page that's there.
    fn keys(&mut self, ui: &egui::Context) {
        if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F11)) {
            theater::toggle_fullscreen(ui);
        }
        if widgets::is_covered(ui) {
            return;
        }
        let (back, forward) = if cfg!(target_os = "macos") {
            let command = |key| KeyboardShortcut::new(Modifiers::COMMAND, key);
            (command(Key::OpenBracket), command(Key::CloseBracket))
        } else {
            let alt = |key| KeyboardShortcut::new(Modifiers::ALT, key);
            (alt(Key::ArrowLeft), alt(Key::ArrowRight))
        };
        let goes_back = ui.input_mut(|i| {
            i.consume_shortcut(&back) || i.pointer.button_clicked(PointerButton::Extra1)
        });
        let goes_forward = ui.input_mut(|i| {
            i.consume_shortcut(&forward) || i.pointer.button_clicked(PointerButton::Extra2)
        });
        if goes_back {
            self.asked.push(Action::Back);
        } else if goes_forward {
            self.asked.push(Action::Forward);
        }
        let is_settings = |v: &Visit| matches!(v.route, Route::Settings | Route::SettingsAt(_));
        if ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Comma))
            && !self.visits.last().is_some_and(is_settings)
        {
            self.asked.push(Action::Open(Route::Settings));
        }
    }

    /// Goes on in the video's own window when only that's left: closing this
    /// one only puts it out of the way.
    fn keep_for_video(&self, ui: &egui::Context) {
        let is_closing = ui.input(|i| i.viewport().close_requested());
        if is_closing && self.theater.is_floating() && !self.backend.is_ending() {
            ui.send_viewport_cmd(ViewportCommand::CancelClose);
            ui.send_viewport_cmd(ViewportCommand::Minimized(true));
        }
    }

    /// Lets go of what's only kept to be quick, while nobody looks.
    fn free_memory(&mut self) {
        if self.theater.is_playing() || !self.backend.lock_screen.take_away() {
            return;
        }
        self.left.clear();
        self.images.clear();
        self.backend.run(|_| {
            // The pictures themselves go with the next frame.
            thread::sleep(Duration::from_secs(1));
            desktop::give_back_memory();
        });
    }

    /// Everything larger or smaller, like a browser does it.
    fn zoom(&mut self, ui: &egui::Context) {
        const STEPS: [f32; 9] = [0.7, 0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0];
        let is_pressed = |key| ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, key));
        let now = self.backend.settings().ui.scale;
        let turned = ui.input(|i| self.turned.step(&i.events));
        let scale = if is_pressed(Key::Plus) || is_pressed(Key::Equals) || turned > 0.0 {
            STEPS.into_iter().find(|s| *s > now + 0.01)
        } else if is_pressed(Key::Minus) || turned < 0.0 {
            STEPS.into_iter().rfind(|s| *s < now - 0.01)
        } else {
            is_pressed(Key::Num0).then_some(1.0)
        };
        if let Some(scale) = scale {
            self.backend
                .change_settings(|settings| settings.ui.scale = scale);
        }
    }
}

/// How far the wheel went with Ctrl since that last made things larger or
/// smaller, in notches.
#[derive(Default)]
struct Turned(f32);

impl Turned {
    /// Which way to go one step, if it went far enough: 0 when it didn't. A
    /// touchpad tells of many small movements where a wheel has one notch.
    fn step(&mut self, events: &[Event]) -> f32 {
        const NOTCH: f32 = 100.0;
        for event in events {
            let Event::MouseWheel {
                unit,
                delta,
                modifiers,
                ..
            } = event
            else {
                continue;
            };
            let by = match unit {
                MouseWheelUnit::Point => delta.y / NOTCH,
                MouseWheelUnit::Line | MouseWheelUnit::Page => delta.y,
            };
            if !modifiers.command || by * self.0 < 0.0 {
                self.0 = 0.0;
            }
            if modifiers.command {
                self.0 += by;
            }
        }
        // As far as adding many up comes to a whole one.
        if self.0.abs() < 0.999 {
            return 0.0;
        }
        std::mem::take(&mut self.0).signum()
    }
}

/// What's being typed counts when its page goes, as if it had been left.
fn end_typing(ui: &egui::Context) {
    ui.memory_mut(|m| {
        if let Some(id) = m.focused() {
            m.surrender_focus(id);
        }
    });
}

impl eframe::App for App {
    fn logic(&mut self, ui: &egui::Context, _: &mut eframe::Frame) {
        self.theater.update(ui, &self.backend);
        let is_in_front = ui.input(|i| i.focused);
        self.backend.notifications.set_in_front(is_in_front);
        self.mine.update(ui, &self.backend);
        self.theater.tell(&self.backend);
        Awake::keep(&self.backend, self.theater.is_playing());
        if self.backend.is_restarting() {
            ui.send_viewport_cmd(ViewportCommand::Close);
        }
        while let Some(request) = self.backend.requests().take() {
            self.answer(ui, request);
        }
        self.keep_for_video(ui);
        self.free_memory();
        self.place.update(ui);
        self.zoom(ui);
        let settings = self.backend.settings();
        let notices = self.backend.take_notices();
        self.toasts.add(ui, notices, settings.ui.mute_notices);
        let holiday = settings.ui.holiday.now();
        if std::mem::replace(&mut self.holiday, holiday) != holiday {
            holiday::tell_once(&self.backend, settings.ui.holiday);
        }
        let theme = holiday.dress(Theme::find(&settings.ui.theme).with_accent(&settings.ui.accent));
        let moves = !settings.ui.reduced_motion;
        if Theme::applied(ui) != Some(theme) || self.moves != moves {
            theme.apply(ui, moves);
            self.moves = moves;
        }
        ui.set_zoom_factor(settings.ui.scale);
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let settings = self.backend.settings();
        let mut goes_back = false;
        if !self.theater.is_full() {
            self.keys(ui.ctx());
        }
        let mut actions = std::mem::take(&mut self.asked);
        let is_closing = ui.input(|i| i.viewport().close_requested());
        if is_closing || !actions.is_empty() {
            end_typing(ui.ctx());
        }
        // Also over a video, which would take the K, but not over a dialog.
        if ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::K)) {
            self.quick_search = match self.quick_search {
                None if !widgets::is_covered(ui.ctx()) => Some(QuickSearch::default()),
                _ => None,
            };
        }
        let can_go_back = self.visits.len() > 1;
        let route = self.visits.last().map(|visit| &visit.route);
        self.plugins
            .update(ui.ctx(), &self.backend, route, &mut actions);
        let mut cx = Cx {
            backend: &self.backend,
            images: &mut self.images,
            settings: &settings,
            mine: self.mine.home.as_ref(),
            actions: &mut actions,
            plugins: &mut self.plugins,
        };
        let is_page_full = self.visits.last().is_some_and(|v| v.page.is_full());
        // Nothing moves over a video or a manga, nor for no one.
        let holiday_moves = settings.ui.holiday_effects
            && !settings.ui.reduced_motion
            && ui.input(|i| i.focused)
            && !self.theater.is_open()
            && !is_page_full;
        if !self.theater.is_full()
            && let Some(visit) = self.visits.last_mut()
        {
            if visit.page.is_full() {
                ui.push_id(visit.number, |ui| visit.page.show(ui, &mut cx));
            } else {
                let window = ui.max_rect();
                // A video in the corner has them.
                let has_keys = !self.theater.is_open();
                holiday::paint_backdrop(ui.painter(), window, self.holiday);
                // It comes up a little as it appears.
                let arrived = visit.arrived(ui.ctx());
                let below = vec2(0.0, 8.0 * (1.0 - arrived));
                let builder = UiBuilder::new().max_rect(window.translate(below));
                let scrolled = ui.scope_builder(builder, |ui| {
                    ui.multiply_opacity(arrived);
                    ScrollArea::vertical()
                        .id_salt(visit.number)
                        .auto_shrink(false)
                        .show(ui, |ui| {
                            visit.page.show(ui, &mut cx);
                            let page = egui::Id::unique(("page", visit.number));
                            widgets::go_by_arrows(ui, page, has_keys);
                        })
                });
                let scrolled = scrolled.inner;
                let bar = Bar {
                    route: &visit.route,
                    can_go_back,
                    is_scrolled: scrolled.state.clamped_offset().y > 8.0,
                    holiday: self.holiday,
                };
                let below = window.with_min_y(window.top() + widgets::BAR_HEIGHT);
                holiday::paint_garland(ui.painter(), below, self.holiday, holiday_moves);
                // A page that's too wide doesn't take the bar with it.
                let within = UiBuilder::new().max_rect(window);
                let shown = ui.scope_builder(within, |ui| bar.show(ui, &mut cx));
                goes_back = shown.inner;
            }
        }
        if holiday_moves {
            holiday::paint_effect(ui.ctx(), self.holiday);
        }
        self.theater.show(ui, frame, &mut cx);
        if !self.theater.is_open() {
            now_playing::show(ui.ctx(), &mut cx);
        }
        if !self.theater.is_full() {
            scanning::show(ui.ctx(), &cx);
        }
        plugins::dialogs(ui, &mut cx);
        self.login.show(ui.ctx(), &cx);
        // Each says whether it stays.
        self.add_to_playlist
            .take_if(|dialog| !dialog.show(ui.ctx(), &cx));
        self.dialog
            .take_if(|dialog| !dialog.show(ui.ctx(), &mut cx));
        self.watch_picker
            .take_if(|picker| !picker.show(ui.ctx(), &mut cx));
        self.quick_search
            .take_if(|search| !search.show(ui.ctx(), &mut cx));
        if !self.theater.is_full() {
            self.news.take_if(|news| !news.show(ui.ctx(), &mut cx));
        }
        let top = widgets::BAR_HEIGHT + 12.0;
        self.toasts.show(ui.ctx(), &self.backend, top);

        if goes_back {
            self.back(ui.ctx());
        }
        for action in actions {
            self.act(ui.ctx(), action);
        }
        self.images.end_frame();
        self.plugins.end_frame();
    }

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.backend.window().set(None);
        self.backend.notifications.set_in_front(false);
        self.backend.forget_torrent();
        browser::close();
        self.backend.discord.show(None);
        self.backend.media_keys.show(&self.backend, None);
        Awake::keep(&self.backend, false);
        self.place.save(&self.backend.db);
    }

    #[cfg(target_os = "macos")]
    fn raw_input_hook(&mut self, _: &egui::Context, input: &mut egui::RawInput) {
        input.events.extend(crate::desktop::picked_keys());
    }

    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        visuals.panel_fill.to_normalized_gamma_f32()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wheel(unit: MouseWheelUnit, by: f32) -> Event {
        Event::MouseWheel {
            unit,
            delta: vec2(0.0, by),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            modifiers: Modifiers::COMMAND,
        }
    }

    #[test]
    fn a_touchpad_goes_as_far_as_a_wheel() {
        let mut turned = Turned::default();
        assert_eq!(turned.step(&[wheel(MouseWheelUnit::Line, 1.0)]), 1.0);
        assert_eq!(turned.step(&[wheel(MouseWheelUnit::Line, -3.0)]), -1.0);
        let small = wheel(MouseWheelUnit::Point, 10.0);
        let steps = (0..25).map(|_| turned.step(std::slice::from_ref(&small)));
        assert_eq!(steps.sum::<f32>(), 2.0);
        // Turning back begins anew.
        assert_eq!(turned.step(&[wheel(MouseWheelUnit::Point, -60.0)]), 0.0);
        assert_eq!(turned.step(&[wheel(MouseWheelUnit::Point, -60.0)]), -1.0);
        assert_eq!(turned.step(&[]), 0.0);
    }
}
