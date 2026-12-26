//! The bar's account menu: who's logged in, and what goes for all of it.

use egui::{CursorIcon, Role, Sense, Stroke, Ui, Vec2, WidgetInfo, vec2};
use lucide_icons::Icon;

use super::cx::{Action, Cx, Route};
use super::theme::Theme;
use super::widgets::{
    Hint, Item, menu, menu_item, menu_label, menu_line, paint_icon, paint_picture,
};
use crate::anilist::user_address;
use crate::backend::{Notice, NoticeKind};
use crate::settings::Settings;
use crate::util::format::count;

pub fn show(ui: &mut Ui, cx: &mut Cx<'_>) {
    let theme = Theme::of(ui.ctx());
    let viewer = cx.backend.anilist.viewer();
    let waiting = match viewer {
        Some(_) => cx.backend.anilist.queued_count(),
        None => 0,
    };
    // What the dot is there for.
    let note = if cx.settings.offline {
        Some("Offline".to_owned())
    } else {
        (waiting > 0).then(|| format!("{} to sync", count(waiting, "change")))
    };

    let (rect, button) = ui.allocate_exact_size(Vec2::splat(36.0), Sense::click());
    button.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Account"));
    let line = Stroke::new(1.0, theme.strong);
    ui.painter().circle_stroke(rect.center(), 15.5, line);
    paint_icon(
        ui.painter(),
        rect.center(),
        Icon::UserRound,
        16.0,
        theme.muted,
    );
    if let Some(viewer) = &viewer {
        let picture = rect.shrink(2.0);
        paint_picture(ui, cx.images, &viewer.avatar.large, picture, 16.0, 1.0);
    }
    let mut button = button.on_hover_cursor(CursorIcon::PointingHand);
    if let Some(note) = &note {
        let at = rect.right_bottom() - vec2(5.0, 5.0);
        ui.painter().circle_filled(at, 5.0, theme.background);
        ui.painter().circle_filled(at, 3.0, theme.warning());
        button = button.hint(note);
    }

    menu(&button).show(|ui| {
        ui.set_min_width(214.0);
        let name = viewer.as_ref().map_or("Not logged in", |v| v.name.as_str());
        let label = match &note {
            Some(note) => format!("{name} · {note}"),
            None => name.to_owned(),
        };
        menu_label(ui, &label);
        if let Some(viewer) = &viewer {
            if menu_item(ui, Icon::UserRound, "Your profile") {
                cx.open(Route::Profile(None));
            }
            if menu_item(ui, Icon::RefreshCw, "Sync with AniList") {
                cx.backend.sync_now();
            }
            if menu_item(ui, Icon::ExternalLink, "Open on AniList") {
                let url = user_address(&viewer.name);
                ui.ctx().open_url(egui::OpenUrl::new_tab(url));
            }
        } else if menu_item(ui, Icon::LogIn, "Log in with AniList") {
            cx.actions.push(Action::LogIn);
        }
        menu_line(ui);
        let mute = Item::new("Mute pop-ups").with(Icon::BellOff);
        if mute.on(cx.settings.ui.mute_notices).show(ui) {
            toggle_mute(cx);
        }
        let offline = Item::new("Offline mode").with(Icon::WifiOff);
        if offline.on(cx.settings.offline).show(ui) {
            toggle_offline(cx);
        }
        if viewer.is_some() {
            menu_line(ui);
            let leave = Item::new("Log out").with(Icon::LogOut);
            if leave.danger().show(ui) {
                cx.backend.logout();
            }
        }
    });
}

fn change(cx: &Cx<'_>, change: impl FnOnce(&mut Settings)) {
    let mut settings = cx.settings.clone();
    change(&mut settings);
    cx.backend.save_settings(settings);
}

fn toggle_mute(cx: &Cx<'_>) {
    let is_muted = !cx.settings.ui.mute_notices;
    change(cx, |settings| settings.ui.mute_notices = is_muted);
    let text = if is_muted {
        "Pop-ups muted. Errors still show."
    } else {
        "Pop-ups on"
    };
    let mut notice = Notice::new(NoticeKind::Success, text);
    notice.is_always_shown = true;
    cx.backend.tell_of(notice);
}

fn toggle_offline(cx: &Cx<'_>) {
    let is_offline = !cx.settings.offline;
    change(cx, |settings| settings.offline = is_offline);
    let text = if is_offline {
        "Offline mode: Aniko uses what it has here, and list changes wait"
    } else {
        "Back online"
    };
    cx.backend.notify(NoticeKind::Success, text);
}
