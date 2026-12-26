//! What a plugin asks for, for the user to allow.

use egui::RichText;
use lucide_icons::Icon;

use crate::extensions::permissions::{ANILIST_TOKEN, Permissions, describe};
use crate::ui::theme::{BAD, Theme};
use crate::ui::widgets::{icon, muted};

pub fn show(ui: &mut egui::Ui, permissions: &Permissions) {
    muted(ui, "It asks to:");
    let domains = permissions.domains();
    if permissions.scopes.is_empty() && domains.is_empty() {
        point(ui, Icon::Check, "Nothing special", false);
    }
    let mut unsupported: Vec<_> = permissions.unsupported().collect();
    unsupported.sort_unstable();
    let known = permissions.scopes.iter();
    for scope in known.filter(|scope| !unsupported.contains(&&***scope)) {
        let is_risky = scope == ANILIST_TOKEN;
        let symbol = if is_risky {
            Icon::KeyRound
        } else {
            Icon::Check
        };
        point(ui, symbol, describe(scope), is_risky);
    }
    if !domains.is_empty() {
        let all = domains.iter().any(|domain| domain.trim() == "*");
        let text = if all {
            "Connect to any website".to_owned()
        } else {
            format!("Connect to {}", domains.join(", "))
        };
        point(ui, Icon::Globe, &text, all);
        let reason = permissions.allow.network_access.reasoning.trim();
        if !reason.is_empty() {
            ui.indent("reason", |ui| muted(ui, format!("“{reason}”")));
        }
    }
    ui.add_space(8.0);
    if permissions
        .scopes
        .iter()
        .any(|scope| scope == ANILIST_TOKEN)
    {
        muted(
            ui,
            "It can act as you on AniList. Only allow that if you trust its author.",
        );
    }
    if !unsupported.is_empty() {
        let missing = unsupported.join(", ");
        muted(
            ui,
            format!("Sabiko has nothing for {missing}: what needs that doesn't work."),
        );
    }
    if !permissions.allow.unsafe_flags.is_empty() {
        muted(
            ui,
            "It also wants to change Seanime's pages, which Sabiko doesn't have.",
        );
    }
    muted(
        ui,
        "Plugins can't reach your files, programs or home network.",
    );
}

fn point(ui: &mut egui::Ui, symbol: Icon, text: &str, is_risky: bool) {
    let theme = Theme::of(ui.ctx());
    let color = if is_risky { BAD } else { theme.text };
    ui.horizontal_top(|ui| {
        ui.label(icon(symbol, 15.0).color(color));
        ui.add(egui::Label::new(RichText::new(text).color(color)).wrap());
    });
}
