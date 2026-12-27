//! The user's AniList account, and what's told about anime.

use egui::{Rect, Sense, Ui, Vec2, vec2};

use super::fields::Typed;
use super::looking;
use super::rows::{setting_below, toggle, words_of};
use crate::settings::Settings;
use crate::ui::cx::{Action, Cx};
use crate::ui::theme::{self, Theme};
use crate::ui::widgets::{Button, Look, Size, inside, paint_picture};

const PICTURE: f32 = 44.0;

pub fn show(ui: &mut Ui, cx: &mut Cx<'_>, settings: &mut Settings) {
    looking::group(ui, "AniList", "", |ui| {
        if looking::shows(ui, &["AniList account log in log out connected"]) {
            account(ui, cx);
        }
        let help = "Change it only to use your own AniList API client.";
        setting_below(ui, "AniList client ID", help, |ui| {
            Typed::new("13985").show(ui, &mut settings.anilist.client_id);
        });
    });
}

/// Who's logged in, and logging in or out.
fn account(ui: &mut Ui, cx: &mut Cx<'_>) {
    let theme = Theme::of(ui.ctx());
    let viewer = cx.backend.anilist.viewer();
    let height = if viewer.is_some() { PICTURE } else { 40.0 };
    let size = vec2(ui.available_width(), height + 32.0);
    let (row, _) = ui.allocate_exact_size(size, Sense::hover());
    let row = row.shrink(16.0);
    let (name, about, label, look) = match &viewer {
        Some(viewer) => (
            viewer.name.as_str(),
            "Lists, progress and scores sync with AniList",
            "Log out",
            Look::Danger,
        ),
        None => (
            "Not connected",
            "Your list is stored locally until you log in.",
            "Log in with AniList",
            Look::Filled,
        ),
    };
    let mut left = row.left();
    if let Some(viewer) = &viewer {
        let picture = Rect::from_min_size(row.min, Vec2::splat(PICTURE));
        let ground = theme.surface;
        ui.painter()
            .circle_filled(picture.center(), PICTURE / 2.0, ground);
        paint_picture(
            ui,
            cx.images,
            &viewer.avatar.large,
            picture,
            PICTURE / 2.0,
            1.0,
        );
        left += PICTURE + 12.0;
    }
    let font = if viewer.is_some() {
        theme::bold(16.0)
    } else {
        theme::medium(16.0)
    };
    let width = row.right() - left - 180.0;
    let name = words_of(ui, name, font, theme.text, 24.0, width);
    let about = words_of(ui, about, theme::sans(12.0), theme.faint, 16.0, width);
    let top = row.center().y - 20.0;
    let painter = ui.painter();
    painter.galley(egui::pos2(left, top), name, theme.text);
    painter.galley(egui::pos2(left, top + 24.0), about, theme.faint);
    let layout = egui::Layout::right_to_left(egui::Align::Center);
    let is_clicked = inside(ui, "log in", row, |ui| {
        let button = |ui: &mut Ui| {
            let button = Button::new(label).look(look).size(Size::Small);
            button.show(ui).clicked()
        };
        ui.allocate_ui_with_layout(row.size(), layout, button).inner
    });
    if is_clicked && viewer.is_some() {
        cx.backend.logout();
    } else if is_clicked {
        cx.actions.push(Action::LogIn);
    }
}

pub fn alerts(ui: &mut Ui, settings: &mut Settings) {
    let about = "Mute pop-ups, in the account's menu, quiets them.";
    looking::group(ui, "Alerts", about, |ui| {
        let notify = &mut settings.notify;
        let help = "For anime you're watching.";
        toggle(ui, "New episodes", help, &mut notify.new_episodes);
        let help = "When a download finishes or new episodes reach your library.";
        let downloads = &mut notify.downloads;
        toggle(ui, "Episodes ready to watch", help, downloads);
        let help = "Alerts wait in the bell, and only what goes wrong shows.";
        let mutes = &mut settings.ui.mute_notices;
        toggle(ui, "Mute pop-ups", help, mutes);
    });
}
