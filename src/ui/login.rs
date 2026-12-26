//! Logging in with AniList: it shows a code in the browser, to paste here.

use egui::{Color32, Context, Id, Modal, RichText};
use lucide_icons::Icon;

use super::cx::Cx;
use super::theme::{self, BAD};
use super::widgets::{Look, button, muted, text_field};
use crate::jobs::Fetch;
use crate::settings::ANILIST_CLIENT_ID;

#[derive(Default)]
pub struct Login {
    is_open: bool,
    code: String,
    login: Fetch<()>,
}

impl Login {
    pub fn open(&mut self) {
        *self = Self {
            is_open: true,
            ..Self::default()
        };
    }

    pub fn show(&mut self, ui: &Context, cx: &Cx<'_>) {
        if !self.is_open {
            return;
        }
        self.login.poll();
        let modal = Modal::new(Id::unique("login")).backdrop_color(Color32::from_black_alpha(150));
        let shown = modal.show(ui, |ui| {
            ui.set_width(400.0);
            ui.label(RichText::new("Log in with AniList").font(theme::bold(20.0)));
            muted(
                ui,
                "Your lists, progress and scores stay the same everywhere.",
            );
            ui.add_space(10.0);
            if button(
                ui,
                Look::Word,
                Some(Icon::ExternalLink),
                "1. Get a code from AniList",
            )
            .clicked()
            {
                ui.ctx().open_url(egui::OpenUrl::new_tab(authorize_url()));
            }
            ui.add_space(4.0);
            let field = text_field(ui, &mut self.code, "2. Paste it here", f32::INFINITY);
            if let Some(error) = self.login.error() {
                ui.label(RichText::new(error.to_string()).size(13.0).color(BAD));
            }
            ui.add_space(14.0);
            let entered = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            ui.horizontal(|ui| {
                let can_log_in = !self.code.trim().is_empty() && !self.login.is_loading();
                let label = if self.login.is_loading() {
                    "Logging in…"
                } else {
                    "Log in"
                };
                let log_in = |ui: &mut egui::Ui| button(ui, Look::Filled, None, label).clicked();
                let clicked = ui.add_enabled_ui(can_log_in, log_in).inner;
                if can_log_in && (clicked || entered) {
                    self.login.start(cx.backend.login(self.code.clone()));
                }
                if button(ui, Look::Word, None, "Cancel").clicked() {
                    ui.close();
                }
            });
        });
        if shown.should_close() || self.login.get().is_some() {
            self.is_open = false;
        }
    }
}

fn authorize_url() -> String {
    let api = "https://anilist.co/api/v2/oauth/authorize";
    format!("{api}?client_id={ANILIST_CLIENT_ID}&response_type=token")
}
