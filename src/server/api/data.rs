//! The user's data as one file and back, what's kept on the disk, and what
//! Sabiko said of itself.

use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Query, State};
use axum::http::HeaderValue;
use axum::http::header::{CONTENT_DISPOSITION, CONTENT_TYPE};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Extension, Json, Router};
use serde::Deserialize;
use serde_json::{Value, json};

use super::Of;
use crate::backend::Backend;
use crate::backup::{self, Backup};
use crate::db::to_json;
use crate::kept::{self, Kept};
use crate::server::guard::Caller;
use crate::server::reply::{Answer, json, may_delete, only_here, work};
use crate::util::{Error, log};

pub fn routes() -> Router<Arc<Backend>> {
    let backups = Router::new()
        .route("/api/backup", get(save))
        .route("/api/backup/look", post(look))
        .route("/api/backup/restore", post(restore))
        .layer(DefaultBodyLimit::max(backup::LARGEST));
    Router::new()
        .merge(backups)
        .route("/api/kept", get(count))
        .route("/api/kept/answers", delete(forget_answers))
        .route("/api/kept/pictures", delete(delete_pictures))
        .route("/api/history", delete(forget_history))
        .route("/api/log", get(show_log))
}

#[derive(Deserialize)]
struct What {
    #[serde(default)]
    logins: bool,
}

async fn save(
    State(backend): Of,
    Extension(caller): Extension<Caller>,
    Query(what): Query<What>,
) -> Answer<Response> {
    only_here(caller)?;
    work(backend, move |b| {
        let backup = Backup::new(&b.db, &b.settings(), what.logins)?;
        let name = format!("attachment; filename=\"{}\"", backup::file_name());
        let name = HeaderValue::try_from(name).map_err(|e| Error(e.to_string()))?;
        let kind = HeaderValue::from_static("application/json");
        let headers = [(CONTENT_TYPE, kind), (CONTENT_DISPOSITION, name)];
        Ok((headers, to_json(&backup)).into_response())
    })
    .await
}

/// What's in a backup, before it's put back.
async fn look(
    State(backend): Of,
    Extension(caller): Extension<Caller>,
    file: Bytes,
) -> Answer<Json<Value>> {
    only_here(caller)?;
    json(backend, move |_| {
        let backup = Backup::read(&file)?;
        Ok(json!({
            "origin": backup.origin(),
            "at": backup.created_at,
            "contents": backup.contents(),
        }))
    })
    .await
}

/// Sabiko starts again after.
async fn restore(
    State(backend): Of,
    Extension(caller): Extension<Caller>,
    file: Bytes,
) -> Answer<Json<()>> {
    only_here(caller)?;
    json(backend, move |b| {
        backup::restore(b, &Backup::read(&file)?)?;
        b.restart();
        Ok(())
    })
    .await
}

async fn count(State(backend): Of) -> Answer<Json<Value>> {
    json(backend, |b| {
        let kept = Kept::count(&b.db);
        Ok(json!({"answers": kept.answers, "pictures": kept.pictures, "bytes": kept.bytes}))
    })
    .await
}

async fn forget_answers(State(backend): Of) -> Answer<Json<()>> {
    json(backend, |b| {
        b.db.clear_cache()?;
        b.changed();
        Ok(())
    })
    .await
}

async fn delete_pictures(State(backend): Of) -> Answer<Json<()>> {
    json(backend, |_| kept::delete_pictures()).await
}

async fn forget_history(
    State(backend): Of,
    Extension(caller): Extension<Caller>,
) -> Answer<Json<()>> {
    may_delete(caller, &backend)?;
    json(backend, |b| {
        b.history.clear()?;
        b.changed();
        Ok(())
    })
    .await
}

async fn show_log(Extension(caller): Extension<Caller>) -> Answer<Json<Vec<String>>> {
    only_here(caller)?;
    Ok(Json(log::lines()))
}
