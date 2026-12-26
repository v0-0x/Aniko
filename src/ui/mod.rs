//! The window: a bar over the pages, and the player over both.

mod bar;
mod cards;
mod cx;
mod login;
mod media_picker;
mod pages;
mod theater;
mod theme;
mod toasts;
mod widgets;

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
use crate::views::{self, Home};

use bar::Bar;
use cx::{Action, Cx, Page, Route};
use login::Login;
use theater::Theater;
use theme::Theme;
use toasts::Toasts;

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
    /// The last is the one that's open; never empty.
    visits: Vec<Visit>,
    next_visit: u64,
    mine: Mine,
    theater: Theater,
    toasts: Toasts,
    login: Login,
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
            logo: ui.load_texture("logo", logo, TextureOptions::LINEAR),
            visits: Vec::new(),
            next_visit: 0,
            mine: Mine::default(),
            theater: Theater::new(Graphics::new(cc)?),
            toasts: Toasts::default(),
            login: Login::default(),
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
        }
    }

    /// Back with Alt+Left or a mouse's button, search with Ctrl+K.
    fn keys(&mut self, ui: &egui::Context) {
        let goes_back = ui.input_mut(|i| {
            i.consume_key(Modifiers::ALT, Key::ArrowLeft)
                || i.pointer.button_clicked(PointerButton::Extra1)
        });
        if goes_back {
            self.back(ui);
        }
        if ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::K)) {
            self.open(Route::Search);
        }
    }
}

impl eframe::App for App {
    fn logic(&mut self, ui: &egui::Context, _: &mut eframe::Frame) {
        self.theater.update(ui, &self.backend);
        self.mine.update(&self.backend);
        self.toasts.add(ui, self.backend.take_notices());
        let settings = self.backend.settings();
        let theme = Theme::find(&settings.ui.theme);
        if Theme::applied(ui) != Some(theme) {
            theme.apply(ui);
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
        self.theater.show(ui, frame, &cx);
        self.login.show(ui.ctx(), &cx);
        self.toasts.show(ui.ctx());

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
    }

    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        visuals.panel_fill.to_normalized_gamma_f32()
    }
}
