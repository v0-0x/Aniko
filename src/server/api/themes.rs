//! What Sabiko can look like, in the colors CSS has.

use std::sync::Arc;

use axum::routing::get;
use axum::{Json, Router};
use egui::Color32;
use serde_json::{Value, json};

use crate::backend::Backend;
use crate::settings::Holiday;
use crate::ui::theme::{ACCENTS, BAD, THEMES, Theme, rgb};

pub fn routes() -> Router<Arc<Backend>> {
    Router::new().route("/api/themes", get(themes))
}

fn css(color: Color32) -> String {
    format!("#{:02x}{:02x}{:02x}", color.r(), color.g(), color.b())
}

/// The names are those of the page's own properties.
pub fn colors(theme: Theme) -> Value {
    json!({
        "isLight": theme.is_light,
        "background": css(theme.background),
        "surface": css(theme.surface),
        "text": css(theme.text),
        "muted": css(theme.muted),
        "faint": css(theme.faint),
        "accent": css(theme.accent),
        "onAccent": css(theme.on_accent),
        "good": css(theme.good()),
        "bad": css(BAD),
    })
}

async fn themes() -> Json<Value> {
    let themes =
        THEMES.map(|theme| json!({"id": theme.id, "name": theme.name, "colors": colors(theme)}));
    let holidays = Holiday::THEMES.map(|holiday| {
        json!({
            "id": holiday,
            "name": holiday.name(),
            "when": holiday.when(),
            "effect": holiday.effect_name(),
        })
    });
    let accents = ACCENTS.map(|(color, name)| json!({"color": css(rgb(color)), "name": name}));
    Json(json!({
        "themes": themes,
        "accents": accents,
        "holidays": holidays,
        // What the date says.
        "today": Holiday::Auto.now(),
    }))
}
