//! What a plugin asks for, for the user to allow.

use egui::{Rect, Stroke, Ui, vec2};
use lucide_icons::Icon;

use crate::extensions::permissions::{ANILIST_TOKEN, LIMITS, Permissions, describe};
use crate::ui::theme::{self, Theme};
use crate::ui::widgets::{Hint, icon, low_row, words};

/// Between its parts.
const BETWEEN: f32 = 20.0;

pub fn show(ui: &mut Ui, permissions: &Permissions) {
    let theme = Theme::of(ui.ctx());
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        title(ui, "Requested access");
        show_scopes(ui, permissions);
        let domains = permissions.domains();
        if !domains.is_empty() {
            ui.add_space(BETWEEN);
            title(ui, "Network");
            let font = theme::sans(14.0);
            if permissions.is_for_any_site() {
                words(ui, "Any website", font, theme.warning(), 20.0);
            } else {
                words(ui, domains.join(", "), font, theme.muted, 20.0);
            }
            let why = permissions.allow.network_access.reasoning.trim();
            if !why.is_empty() {
                ui.add_space(4.0);
                let why = format!("“{why}”");
                words(ui, why, theme::sans(12.0), theme.faint, 16.0);
            }
        }
        if !permissions.allow.unsafe_flags.is_empty() {
            ui.add_space(BETWEEN);
            warn(
                ui,
                "Page modification",
                "Aniko doesn’t let plugins modify its pages. Those features won’t work.",
            );
        }
        let mut missing: Vec<_> = permissions.unsupported().collect();
        missing.sort_unstable();
        if !missing.is_empty() {
            ui.add_space(BETWEEN);
            let missing = missing.join(", ");
            let text = format!("Aniko doesn’t support {missing}. Those features won’t work.");
            warn(ui, "Not supported", &text);
        }
        ui.add_space(BETWEEN);
        let mut note = LIMITS.to_owned();
        if permissions.has(ANILIST_TOKEN) {
            note += " This plugin can read your AniList token and act as you on AniList.";
        }
        words(ui, note, theme::sans(12.0), theme.faint, 16.0);
    });
}

fn title(ui: &mut Ui, text: &str) {
    let color = Theme::of(ui.ctx()).muted;
    words(ui, text, theme::medium(12.0), color, 18.0);
    ui.add_space(8.0);
}

/// The parts of Aniko it asks for, as plugins call them.
fn show_scopes(ui: &mut Ui, permissions: &Permissions) {
    let theme = Theme::of(ui.ctx());
    if permissions.scopes.is_empty() {
        let font = theme::sans(14.0);
        words(ui, "Nothing special", font, theme.muted, 20.0);
        return;
    }
    ui.spacing_mut().interact_size.y = 20.0;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(12.0, 4.0);
        for scope in &permissions.scopes {
            let color = if scope.contains("token") || scope == "system" {
                theme.warning()
            } else {
                theme.muted
            };
            let word = words(ui, scope, theme::medium(12.0), color, 20.0);
            let means = describe(scope);
            if means != scope {
                word.hint(means);
            }
        }
    });
}

/// What won't work, along a line in the color of a warning.
fn warn(ui: &mut Ui, title: &str, text: &str) {
    const INSET: f32 = 13.0;
    let color = Theme::of(ui.ctx()).warning();
    let top = ui.cursor().top();
    let shown = ui.horizontal(|ui| {
        ui.add_space(INSET);
        ui.vertical(|ui| {
            low_row(ui, 20.0, |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                ui.label(icon(Icon::ShieldAlert, 16.0).color(color));
                words(ui, title, theme::bold(14.0), color, 20.0);
            });
            ui.add_space(4.0);
            words(ui, text, theme::sans(12.0), color, 16.0);
        });
    });
    let rect: Rect = shown.response.rect;
    let line = Stroke::new(1.0, color);
    ui.painter()
        .vline(rect.left() + 0.5, top..=rect.bottom(), line);
}
