//! Logging in with AniList: it shows a token in the browser, to paste here.

use egui::{Context, Key, Ui};
use lucide_icons::Icon;

use super::cx::Cx;
use super::theme::{self, Theme};
use super::widgets::{Button, Look, dialog, dialog_note, icon_field, labeled, words};
use crate::jobs::Fetch;

const WIDTH: f32 = 510.0;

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
        let shown = dialog(ui, "login", "Log in with AniList", WIDTH, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            dialog_note(
                ui,
                "Sync your lists, progress and scores with your AniList account.",
            );
            self.steps(ui, cx);
        });
        if shown.should_close() || self.login.get().is_some() {
            self.is_open = false;
        }
    }

    fn steps(&mut self, ui: &mut Ui, cx: &Cx<'_>) {
        let theme = Theme::of(ui.ctx());
        let font = theme::sans(14.0);
        let text = "Authorize Aniko on AniList, then paste the token below.";
        words(ui, text, font, theme.muted, 20.0);
        ui.add_space(16.0);
        let open = Button::new("Open AniList").with(Icon::ExternalLink);
        if open
            .look(Look::Filled)
            .wide(ui.available_width())
            .show(ui)
            .clicked()
        {
            let client = &cx.settings.anilist.client_id;
            let url = egui::OpenUrl::new_tab(authorize_url(client));
            ui.ctx().open_url(url);
        }
        ui.add_space(20.0);
        let help = "Or paste the whole URL you were sent to.";
        let field = labeled(ui, "Access token", help, |ui| {
            let hint = "eyJ0eXAiOiJKV1QiLCJhbGciOiJSUzI1NiJ9…";
            icon_field(ui, Icon::KeyRound, &mut self.code, hint, f32::INFINITY)
        });
        if !std::mem::replace(&mut self.has_focused, true) {
            field.request_focus();
        }
        if let Some(error) = self.login.error() {
            ui.add_space(6.0);
            let font = theme::sans(13.0);
            words(ui, error.to_string(), font, theme.bad(), 19.5);
        }
        ui.add_space(20.0);
        let is_entered = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        let is_working = self.login.is_loading();
        let can_log_in = !self.code.trim().is_empty() && !is_working;
        let button = Button::new("Log in")
            .wide(ui.available_width())
            .loading(is_working);
        let show = |ui: &mut Ui| button.show(ui).clicked();
        let is_clicked = ui.add_enabled_ui(can_log_in, show).inner;
        if can_log_in && (is_clicked || is_entered) {
            self.login.start(cx.backend.login(self.code.clone()));
        }
    }
}

fn authorize_url(client: &str) -> String {
    let api = "https://anilist.co/api/v2/oauth/authorize";
    format!("{api}?client_id={client}&response_type=token")
}
