//! Sending files of this computer to another one's library.

use std::path::PathBuf;
use std::sync::Arc;

use axum::extract::{Query, State};
use axum::routing::{get, post};
use axum::{Extension, Json, Router};
use serde::Deserialize;
use serde_json::{Value, json};

use super::Of;
use crate::backend::Backend;
use crate::manga;
use crate::server::guard::Caller;
use crate::server::reply::{Answer, json, only_here};
use crate::share::{Folders, Item, Progress, Sent, find_items, find_manga};
use crate::util::{Error, Result};

pub fn routes() -> Router<Arc<Backend>> {
    Router::new()
        .route("/api/uploads", get(show).post(send).delete(stop))
        .route("/api/uploads/folders", get(folders))
        .route("/api/uploads/look", post(look))
}

/// How far a file is: a word, how much of it is there, and what went wrong.
fn describe(sent: &Sent) -> Value {
    let size = sent.item.size;
    let (state, have, error) = match &sent.progress {
        Progress::Waiting => ("waiting", 0, None),
        Progress::Sending(have) => ("sending", *have, None),
        Progress::Done => ("done", size, None),
        Progress::WasThere => ("wasThere", size, None),
        Progress::Failed(why) => ("failed", 0, Some(why)),
    };
    json!({
        "path": sent.item.path,
        "to": sent.item.to,
        "size": size,
        "state": state,
        "have": have,
        "error": error,
    })
}

/// Who takes files, and how those that are being sent do.
async fn show(State(backend): Of, Extension(caller): Extension<Caller>) -> Answer<Json<Value>> {
    only_here(caller)?;
    let sharing = &backend.sharing;
    let takers = sharing.takers();
    let takers = takers
        .iter()
        .map(|(host, is_online)| json!({"id": host.id, "name": host.name, "isOnline": is_online}));
    Ok(Json(json!({
        "takers": takers.collect::<Vec<_>>(),
        "isRunning": sharing.uploads.is_running(),
        "files": sharing.uploads.all().iter().map(describe).collect::<Vec<_>>(),
    })))
}

#[derive(Deserialize)]
struct To {
    host: String,
}

/// The folders there that files can go to.
async fn folders(
    State(backend): Of,
    Extension(caller): Extension<Caller>,
    Query(to): Query<To>,
) -> Answer<Json<Folders>> {
    only_here(caller)?;
    json(backend, move |b| b.sharing.folders_on(b, &to.host)).await
}

#[derive(Deserialize)]
struct Chosen {
    /// Files and folders; without any it's all the downloaded manga.
    #[serde(default)]
    paths: Vec<PathBuf>,
}

impl Chosen {
    fn items(&self, b: &Backend) -> Vec<Item> {
        if self.paths.is_empty() {
            find_manga(&manga::library(&b.settings().manga).dir)
        } else {
            find_items(&self.paths)
        }
    }
}

/// The files that would be sent.
async fn look(
    State(backend): Of,
    Extension(caller): Extension<Caller>,
    Json(chosen): Json<Chosen>,
) -> Answer<Json<Value>> {
    only_here(caller)?;
    json(backend, move |b| {
        let items = chosen.items(b);
        let items = items
            .iter()
            .map(|item| json!({"path": item.path, "to": item.to, "size": item.size}));
        Ok(items.collect())
    })
    .await
}

#[derive(Deserialize)]
struct Upload {
    host: String,
    folder: String,
    files: Vec<ToSend>,
}

#[derive(Deserialize)]
struct ToSend {
    path: PathBuf,
    /// Where it goes in the folder there.
    to: String,
}

impl ToSend {
    fn item(self) -> Result<Item> {
        let about = self.path.metadata();
        let about = about.map_err(|e| Error(format!("{} can't be read: {e}", self.to)))?;
        Ok(Item {
            path: self.path,
            to: self.to,
            size: about.len(),
        })
    }
}

async fn send(
    State(backend): Of,
    Extension(caller): Extension<Caller>,
    Json(ask): Json<Upload>,
) -> Answer<Json<()>> {
    only_here(caller)?;
    json(backend, move |b| {
        let items: Result<Vec<_>> = ask.files.into_iter().map(ToSend::item).collect();
        let items = items?;
        // What was sent before isn't shown with these.
        b.sharing.uploads.stop();
        b.sharing.upload(b, &ask.host, &ask.folder, items);
        Ok(())
    })
    .await
}

async fn stop(State(backend): Of, Extension(caller): Extension<Caller>) -> Answer<Json<()>> {
    only_here(caller)?;
    backend.sharing.uploads.stop();
    Ok(Json(()))
}
