//! Logging in with AniList: it shows a token in the browser, to paste here.

use egui::{Context, RichText};
use lucide_icons::Icon;

use super::cx::Cx;
use super::theme::{self, Theme};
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
        let shown = dialog(ui, "login", "Log in with AniList", 420.0, |ui| {
            muted(
                ui,
                "Sync your lists, progress and scores with your AniList account.",
            );
            ui.add_space(14.0);
            muted(ui, "Allow Aniko on AniList, then paste the token below.");
            let label = "Open AniList";
            if button(ui, Look::Word, Some(Icon::ExternalLink), label).clicked() {
                let url = egui::OpenUrl::new_tab(authorize_url(client));
                ui.ctx().open_url(url);
            }
            ui.add_space(14.0);
            ui.label(RichText::new("Access token").font(theme::medium(14.0)));
            muted(ui, "Or paste the whole URL you were sent to.");
            let hint = "eyJ0eXAiOiJKV1QiLCJhbGciOiJSUzI1NiJ9…";
            let field = text_field(ui, &mut self.code, hint, f32::INFINITY);
            if !std::mem::replace(&mut self.has_focused, true) {
                field.request_focus();
            }
            if let Some(error) = self.login.error() {
                ui.label(
                    RichText::new(error.to_string())
                        .size(13.0)
                        .color(Theme::of(ui.ctx()).bad()),
                );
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
