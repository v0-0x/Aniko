//! The extensions that are installed, and the marketplace. Other devices see
//! them, but not what's typed into them: that may be a password.

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::routing::{delete, get, post};
use axum::{Extension, Json, Router};
use serde::Deserialize;
use serde_json::{Value, json};

use super::Of;
use crate::backend::Backend;
use crate::extensions::permissions::Permissions;
use crate::extensions::{self, Kind, LogLine};
use crate::server::guard::Caller;
use crate::server::reply::{Answer, json, only_here};

pub fn routes() -> Router<Arc<Backend>> {
    Router::new()
        .route("/api/extensions", get(installed).post(install))
        .route("/api/extensions/marketplace", get(marketplace))
        .route("/api/extensions/missing", get(missing))
        .route("/api/extensions/updates", get(updates))
        .route("/api/extensions/{id}", delete(uninstall))
        .route("/api/extensions/{id}/on", post(turn))
        .route("/api/extensions/{id}/settings", get(form).post(configure))
        .route(
            "/api/extensions/{id}/permissions",
            get(permissions).post(grant),
        )
        .route("/api/extensions/{id}/log", get(log))
}

fn describe(extension: &extensions::Extension) -> Value {
    let manifest = &extension.manifest;
    let is_granted = extension.is_granted();
    json!({
        "id": manifest.id,
        "name": manifest.name,
        "version": manifest.version,
        "author": manifest.author,
        "description": manifest.description,
        "kind": manifest.kind,
        "lang": manifest.lang,
        "language": manifest.language,
        "icon": manifest.icon,
        "website": manifest.website,
        "readme": manifest.readme,
        "address": manifest.manifest_uri,
        "isOn": extension.is_on,
        "isRunning": extension.is_running(),
        "isPlugin": extension.is_plugin(),
        "isAllowed": is_granted,
        "hasSettings": extension.has_settings(),
        "problem": extension.problem(is_granted),
    })
}

async fn installed(State(backend): Of) -> Answer<Json<Value>> {
    json(backend, |b| {
        let installed = b.extensions.installed();
        let installed: Vec<_> = installed.iter().map(|e| describe(e)).collect();
        let kinds = Kind::ALL.map(
            |kind| json!({"id": kind, "name": kind.name(), "isSupported": kind.is_supported()}),
        );
        Ok(json!({ "installed": installed, "kinds": kinds }))
    })
    .await
}

#[derive(Deserialize)]
struct Market {
    #[serde(default)]
    refresh: bool,
}

async fn marketplace(State(backend): Of, Query(ask): Query<Market>) -> Answer<Json<Value>> {
    json(backend, move |b| {
        Ok(json!(extensions::marketplace(b, ask.refresh)?))
    })
    .await
}

/// What plugins of the marketplace ask for that isn't there, by their
/// addresses. It takes long the first time.
async fn missing(State(backend): Of) -> Answer<Json<BTreeMap<String, Vec<String>>>> {
    json(backend, |b| {
        let entries = extensions::marketplace(b, false)?;
        Ok(extensions::missing_scopes(b, &entries))
    })
    .await
}

/// The newer versions there are, by the extensions' ids.
async fn updates(State(backend): Of) -> Answer<Json<BTreeMap<String, String>>> {
    json(backend, |b| {
        Ok(extensions::updates(b).into_iter().collect())
    })
    .await
}

#[derive(Deserialize)]
struct Address {
    address: String,
}

/// Installs one, or its latest version.
async fn install(
    State(backend): Of,
    Extension(caller): Extension<Caller>,
    Json(from): Json<Address>,
) -> Answer<Json<Value>> {
    only_here(caller)?;
    json(backend, move |b| {
        let installed = b.extensions.install(&from.address)?;
        b.changed();
        Ok(describe(&installed))
    })
    .await
}

async fn uninstall(
    State(backend): Of,
    Extension(caller): Extension<Caller>,
    Path(id): Path<String>,
) -> Answer<Json<()>> {
    only_here(caller)?;
    json(backend, move |b| {
        b.extensions.uninstall(&id)?;
        b.changed();
        Ok(())
    })
    .await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Turn {
    is_on: bool,
}

async fn turn(
    State(backend): Of,
    Extension(caller): Extension<Caller>,
    Path(id): Path<String>,
    Json(turn): Json<Turn>,
) -> Answer<Json<()>> {
    only_here(caller)?;
    json(backend, move |b| {
        b.extensions.turn(&id, turn.is_on)?;
        b.changed();
        Ok(())
    })
    .await
}

/// What can be set up, and how it is.
async fn form(
    State(backend): Of,
    Extension(caller): Extension<Caller>,
    Path(id): Path<String>,
) -> Answer<Json<Value>> {
    only_here(caller)?;
    json(backend, move |b| {
        let extension = b.extensions.get(&id)?;
        let config = extension.manifest.user_config.as_ref();
        let fields = config.map_or(&[][..], |config| &config.fields);
        Ok(json!({ "fields": fields, "values": extension.values() }))
    })
    .await
}

async fn configure(
    State(backend): Of,
    Extension(caller): Extension<Caller>,
    Path(id): Path<String>,
    Json(values): Json<BTreeMap<String, String>>,
) -> Answer<Json<()>> {
    only_here(caller)?;
    json(backend, move |b| {
        b.extensions.configure(&id, values)?;
        b.changed();
        Ok(())
    })
    .await
}

/// What a plugin asks for, in words, and as it's to be sent back to allow it.
async fn permissions(State(backend): Of, Path(id): Path<String>) -> Answer<Json<Value>> {
    json(backend, move |b| {
        let asked_for = b.extensions.get(&id)?.manifest.permissions();
        Ok(json!({
            "points": asked_for.points(),
            "remarks": asked_for.remarks(),
            "asked": asked_for,
        }))
    })
    .await
}

/// Allows what the user saw, and only that: another version may ask for more.
async fn grant(
    State(backend): Of,
    Extension(caller): Extension<Caller>,
    Path(id): Path<String>,
    Json(seen): Json<Permissions>,
) -> Answer<Json<()>> {
    only_here(caller)?;
    json(backend, move |b| {
        b.extensions.grant(&id, &seen)?;
        b.changed();
        Ok(())
    })
    .await
}

/// It may have addresses with keys in them.
async fn log(
    State(backend): Of,
    Extension(caller): Extension<Caller>,
    Path(id): Path<String>,
) -> Answer<Json<Vec<LogLine>>> {
    only_here(caller)?;
    json(backend, move |b| Ok(b.extensions.get(&id)?.log_lines())).await
}
