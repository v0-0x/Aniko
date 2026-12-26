//! The window: a bar over the pages, and the player over both.

mod add_to_playlist;
mod bar;
mod bell;
mod cards;
mod charts;
mod cx;
mod holiday;
mod login;
mod media_picker;
mod pages;
mod quick_search;
mod theater;
mod theme;
mod toasts;
mod watch_picker;
mod widgets;

use std::process::Command;
use std::sync::Arc;

use egui::{
    ColorImage, Key, Modifiers, PointerButton, ScrollArea, TextureHandle, TextureOptions,
    ViewportCommand,
};

use crate::backend::Backend;
use crate::images::Images;
use crate::jobs::Task;
use crate::paths;
use crate::player::Graphics;
use crate::util::Result;
use crate::util::process::detach;
use crate::views::{self, Home};

use add_to_playlist::AddToPlaylist;
use bar::Bar;
use cx::{Action, Cx, Page, Route};
use login::Login;
use quick_search::QuickSearch;
use theater::Theater;
use theme::Theme;
use toasts::Toasts;
use watch_picker::WatchPicker;

/// How many pages back it's possible to go.
const HISTORY: usize = 30;

/// A page that was opened.
struct Visit {
    /// Keeps apart how far the same page was scrolled at different times.
    number: u64,
    route: Route,
    page: Box<dyn Page>,
}

/// The user's own anime, made anew when they change.
#[derive(Default)]
struct Mine {
    home: Option<Home>,
    revision: Option<u64>,
    task: Option<Task<Home>>,
}

impl Mine {
    fn update(&mut self, backend: &Arc<Backend>) {
        if let Some(home) = self.task.as_ref().and_then(Task::take) {
            self.home = Some(home);
            self.task = None;
        }
        let revision = backend.revision();
        if self.revision != Some(revision) && self.task.is_none() {
            self.revision = Some(revision);
            self.task = Some(backend.run(|b| views::home(b)));
        }
    }
}

pub struct App {
    backend: Arc<Backend>,
    images: Images,
    logo: TextureHandle,
    /// Whether the theme in use was applied with things moving.
    moves: bool,
    /// The last is the one that's open; never empty.
    visits: Vec<Visit>,
    next_visit: u64,
    mine: Mine,
    theater: Theater,
    toasts: Toasts,
    login: Login,
    add_to_playlist: Option<AddToPlaylist>,
    quick_search: Option<QuickSearch>,
    watch_picker: Option<WatchPicker>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, logo: ColorImage) -> Result<Self> {
        let ui = &cc.egui_ctx;
        theme::install_fonts(ui);
        let backend = Backend::open(ui.clone())?;
        backend.start();
        let cache = paths::image_cache_dir();
        paths::create_private_dir(&cache)?;
        let mut app = Self {
            images: Images::new(cache, ui.clone()),
            moves: true,
            logo: ui.load_texture("logo", logo, TextureOptions::LINEAR),
            visits: Vec::new(),
            next_visit: 0,
            mine: Mine::default(),
            theater: Theater::new(Graphics::new(cc)?),
            toasts: Toasts::default(),
            login: Login::default(),
            add_to_playlist: None,
            quick_search: None,
            watch_picker: None,
            backend,
        };
        app.open(Route::Home);
        Ok(app)
    }

    fn open(&mut self, route: Route) {
        if self.visits.len() == HISTORY {
            self.visits.remove(0);
        }
        self.next_visit += 1;
        self.visits.push(Visit {
            number: self.next_visit,
            page: pages::open(&route),
            route,
        });
    }

    fn back(&mut self, ui: &egui::Context) {
        if self.visits.len() < 2 {
            return;
        }
        let left = self.visits.pop();
        if left.is_some_and(|visit| visit.page.is_full()) {
            ui.send_viewport_cmd(ViewportCommand::Fullscreen(false));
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
            Action::Play(play) => self.theater.play(ui, &self.backend, play),
            Action::LogIn => self.login.open(),
            Action::AddToPlaylist(items) => {
                self.add_to_playlist = Some(AddToPlaylist::new(&self.backend, items));
            }
            Action::PickAnime => self.watch_picker = Some(WatchPicker::default()),
        }
    }

    /// Back with Alt+Left or a mouse's button.
    fn keys(&mut self, ui: &egui::Context) {
        let goes_back = ui.input_mut(|i| {
            i.consume_key(Modifiers::ALT, Key::ArrowLeft)
                || i.pointer.button_clicked(PointerButton::Extra1)
        });
        if goes_back {
            self.back(ui);
        }
    }
}

impl eframe::App for App {
    fn logic(&mut self, ui: &egui::Context, _: &mut eframe::Frame) {
        self.theater.update(ui, &self.backend);
        let is_in_front = ui.input(|i| i.focused);
        self.backend.notifications.set_in_front(is_in_front);
        self.mine.update(&self.backend);
        self.theater.tell_discord(&self.backend);
        if self.backend.is_restarting() {
            ui.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        self.toasts.add(ui, self.backend.take_notices());
        let settings = self.backend.settings();
        let holiday = settings.ui.holiday.now();
        let theme = holiday.dress(Theme::find(&settings.ui.theme));
        let moves = !settings.ui.reduced_motion;
        if Theme::applied(ui) != Some(theme) || self.moves != moves {
            theme.apply(ui, moves);
            self.moves = moves;
        }
        ui.set_zoom_factor(settings.ui.scale);
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let settings = self.backend.settings();
        let mut actions = Vec::new();
        let mut goes_back = false;
        if !self.theater.is_full() {
            self.keys(ui.ctx());
        }
        // Also over a video, which would take the K.
        if ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::K)) {
            self.quick_search = match self.quick_search {
                Some(_) => None,
                None => Some(QuickSearch::default()),
            };
        }
        let can_go_back = self.visits.len() > 1;
        let mut cx = Cx {
            backend: &self.backend,
            images: &mut self.images,
            settings: &settings,
            mine: self.mine.home.as_ref(),
            actions: &mut actions,
        };
        if !self.theater.is_full()
            && let Some(visit) = self.visits.last_mut()
        {
            if visit.page.is_full() {
                ui.push_id(visit.number, |ui| visit.page.show(ui, &mut cx));
            } else {
                let scrolled = ScrollArea::vertical()
                    .id_salt(visit.number)
                    .auto_shrink(false)
                    .show(ui, |ui| visit.page.show(ui, &mut cx));
                let bar = Bar {
                    logo: &self.logo,
                    route: &visit.route,
                    can_go_back,
                    is_scrolled: scrolled.state.clamped_offset().y > 8.0,
                };
                goes_back = bar.show(ui, &mut cx);
            }
        }
        let is_page_full = self.visits.last().is_some_and(|v| v.page.is_full());
        // Not over a video or a manga, nor for no one.
        let is_seen = ui.input(|i| i.focused) && !self.theater.is_full() && !is_page_full;
        if settings.ui.holiday_effects && !settings.ui.reduced_motion && is_seen {
            holiday::paint_effect(ui.ctx(), settings.ui.holiday.now());
        }
        self.theater.show(ui, frame, &mut cx);
        self.login.show(ui.ctx(), &cx);
        // Each says whether it stays.
        self.add_to_playlist
            .take_if(|dialog| !dialog.show(ui.ctx(), &cx));
        self.watch_picker
            .take_if(|picker| !picker.show(ui.ctx(), &mut cx));
        self.quick_search
            .take_if(|search| !search.show(ui.ctx(), &mut cx));
        // Above the player's buttons.
        let bottom = if self.theater.is_full() { 90.0 } else { 20.0 };
        self.toasts.show(ui.ctx(), bottom);

        if goes_back {
            self.back(ui.ctx());
        }
        for action in actions {
            self.act(ui.ctx(), action);
        }
        self.images.end_frame();
    }

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.backend.downloads.close();
        self.backend.torrents.streamer.stop();
        if self.backend.is_restarting() {
            let program = std::env::current_exe();
            let started = program.and_then(|program| detach(&mut Command::new(program)));
            if let Err(e) = started {
                eprintln!("Sabiko couldn't start again: {e}");
            }
        }
    }

    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        visuals.panel_fill.to_normalized_gamma_f32()
    }
}
