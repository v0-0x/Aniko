//! What plugins add to the page, and what's done with it.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::header::{CONTENT_SECURITY_POLICY, CONTENT_TYPE, X_DNS_PREFETCH_CONTROL};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{Value, json};

use super::Of;
use crate::backend::Backend;
use crate::extensions::browser::in_frame;
use crate::extensions::plugins::{Event, Plugin, changes};
use crate::server::reply::{Answer, Failure, json, work};

/// Plugins' pages run their scripts, but as a site of their own that can't
/// ask Sabiko for anything, and only reaches others that are encrypted: what's
/// in this home seldom is. Which ones is in the page itself.
const PAGE_POLICY: &str = "sandbox allow-scripts allow-forms; \
    default-src https: data: blob: 'unsafe-inline' 'unsafe-eval'; frame-ancestors 'self'";

pub fn routes() -> Router<Arc<Backend>> {
    Router::new()
        .route("/api/plugins", get(shown))
        .route("/api/plugins/events", post(tell_all))
        .route("/api/plugins/{id}/events", post(tell))
        .route("/api/plugins/{id}/link", post(open))
        .route("/api/plugins/{id}/blocked", post(blocked))
        .route("/api/plugins/{id}/pages/{page}", get(page))
}

fn describe(plugin: &Plugin, after: u64, now: u64) -> Value {
    let shown = plugin.board.shown();
    let pages = shown.pages.iter().map(|page| {
        let mut hasher = DefaultHasher::new();
        page.html.hash(&mut hasher);
        let mut described = json!(page);
        // Another one when it's to be loaded anew; none when it's empty.
        described["tag"] = if page.html.is_empty() {
            Value::Null
        } else {
            format!("{:x}", hasher.finish()).into()
        };
        described
    });
    json!({
        "id": plugin.id,
        "name": plugin.name,
        "icon": plugin.icon,
        "trays": shown.trays,
        "buttons": shown.buttons,
        "pages": pages.collect::<Vec<_>>(),
        "modals": shown.modals,
        "said": if after == 0 { Vec::new() } else { plugin.board.said(after, now) },
    })
}

#[derive(Deserialize)]
struct Known {
    /// The change up to which the page knows everything.
    #[serde(default)]
    after: u64,
}

/// What plugins show now, and what they said since; asked for often.
async fn shown(State(backend): Of, Query(known): Query<Known>) -> Answer<Json<Value>> {
    json(backend, move |b| {
        // Before looking, so that nothing is missed that comes meanwhile.
        let now = changes();
        if known.after == now && now != 0 {
            return Ok(json!({ "now": now }));
        }
        // Another run of Sabiko counted further.
        let after = if known.after > now { 0 } else { known.after };
        let plugins = b.extensions.plugins();
        let plugins: Vec<_> = plugins.iter().map(|p| describe(p, after, now)).collect();
        Ok(json!({ "now": now, "plugins": plugins }))
    })
    .await
}

fn find(backend: &Backend, id: &str) -> Answer<Arc<Plugin>> {
    let plugins = backend.extensions.plugins();
    let found = plugins.iter().find(|plugin| plugin.id == id);
    found
        .cloned()
        .ok_or_else(|| Failure::missing("That plugin is turned off."))
}

/// Tells a plugin what was done with something of it.
async fn tell(
    State(backend): Of,
    Path(id): Path<String>,
    Json(mut event): Json<Event>,
) -> Answer<Json<()>> {
    work(backend, move |b| {
        let plugin = find(b, &id)?;
        // The page only says which anime or manga it's about.
        if let Event::Action { media, .. } = &mut event {
            let id = media.as_i64().unwrap_or(0);
            *media = json!(b.media(id)?);
        }
        plugin.send_from_browser(&event);
        Ok(Json(()))
    })
    .await
}

/// Tells all of them, where the page is now.
async fn tell_all(State(backend): Of, Json(event): Json<Event>) -> Json<()> {
    for plugin in backend.extensions.plugins().iter() {
        plugin.send_from_browser(&event);
    }
    Json(())
}

#[derive(Deserialize)]
struct Site {
    url: String,
}

/// Whether one of its pages may open a site.
async fn open(
    State(backend): Of,
    Path(id): Path<String>,
    Json(site): Json<Site>,
) -> Answer<Json<()>> {
    let plugin = find(&backend, &id)?;
    Ok(Json(plugin.board.gate.check_site(&site.url)?))
}

/// Takes what one of its pages couldn't load, for its log.
async fn blocked(
    State(backend): Of,
    Path(id): Path<String>,
    Json(site): Json<Site>,
) -> Answer<Json<()>> {
    find(&backend, &id)?.board.gate.blocked(&site.url);
    Ok(Json(()))
}

async fn page(State(backend): Of, Path((id, page)): Path<(String, String)>) -> Answer<Response> {
    let plugin = find(&backend, &id)?;
    let shown = plugin.board.shown();
    let Some(page) = shown.page(&page) else {
        return Err(Failure::missing("The plugin doesn't have that page."));
    };
    let headers = [
        (CONTENT_TYPE, "text/html; charset=utf-8"),
        (CONTENT_SECURITY_POLICY, PAGE_POLICY),
        // Looking up a name tells who has it.
        (X_DNS_PREFETCH_CONTROL, "off"),
    ];
    Ok((headers, in_frame(&page.html)).into_response())
}
