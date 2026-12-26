//! Logging in with AniList: it shows a code in the browser, to paste here.

use egui::{Context, RichText};
use lucide_icons::Icon;

use super::cx::Cx;
use super::theme::BAD;
use super::widgets::{Look, button, dialog, muted, text_field};
use crate::jobs::Fetch;

#[derive(Default)]
pub struct Login {
    is_open: bool,
    /// Its field got the keyboard when it opened.
    has_focused: bool,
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
        let client = &cx.settings.anilist.client_id;
        let shown = dialog(ui, "login", "Log in with AniList", 400.0, |ui| {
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
                ui.ctx()
                    .open_url(egui::OpenUrl::new_tab(authorize_url(client)));
            }
            ui.add_space(4.0);
            let field = text_field(ui, &mut self.code, "2. Paste it here", f32::INFINITY);
            if !std::mem::replace(&mut self.has_focused, true) {
                field.request_focus();
            }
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

fn authorize_url(client: &str) -> String {
    let api = "https://anilist.co/api/v2/oauth/authorize";
    format!("{api}?client_id={client}&response_type=token")
}
