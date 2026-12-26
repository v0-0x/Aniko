//! What only someone at this computer sees and changes: its folders, the
//! programs Sabiko uses, and Sabiko as one of them.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::extract::{Query, State};
use axum::routing::{get, post};
use axum::{Extension, Json, Router};
use serde::Deserialize;
use serde_json::{Value, json};

use super::Of;
use crate::anicli::AniCli;
use crate::anilist::MediaId;
use crate::backend::Backend;
use crate::desktop::autostart;
use crate::library::natural_order;
use crate::paths;
use crate::programs::{self, Program};
use crate::server::guard::Caller;
use crate::server::reply::{Answer, json, only_here};
use crate::shelf::main_folder;
use crate::util::process::{find_program, open_folder};
use crate::util::{Error, Result};

/// The most folders shown of one.
const MOST: usize = 2000;

pub fn routes() -> Router<Arc<Backend>> {
    Router::new()
        .route("/api/folders", get(folders))
        .route("/api/computer", get(computer))
        .route("/api/computer/autostart", post(start_at_login))
        .route("/api/computer/open", post(open))
        .route("/api/programs/missing", get(missing).delete(hide_missing))
}

#[derive(Deserialize)]
struct Place {
    path: Option<PathBuf>,
}

/// The folders in one, to choose from; without one in the user's own.
fn look(dir: &Path) -> Result<Value> {
    let failed = |e| Error(format!("{} can't be opened: {e}", dir.display()));
    let entries = std::fs::read_dir(dir).map_err(failed)?.flatten();
    let folders = entries.filter(|entry| {
        let is_hidden = entry.file_name().to_string_lossy().starts_with('.');
        // Links to folders are folders too.
        !is_hidden && entry.path().is_dir()
    });
    let names = folders.map(|entry| entry.file_name().to_string_lossy().into_owned());
    let mut names: Vec<String> = names.take(MOST).collect();
    names.sort_by(|a, b| natural_order(a, b));
    let inside = names
        .iter()
        .map(|name| json!({"name": name, "path": dir.join(name)}));
    Ok(json!({
        "path": dir,
        "parent": dir.parent(),
        "home": paths::home(),
        "folders": inside.collect::<Vec<_>>(),
    }))
}

async fn folders(
    State(backend): Of,
    Extension(caller): Extension<Caller>,
    Query(place): Query<Place>,
) -> Answer<Json<Value>> {
    only_here(caller)?;
    json(backend, move |_| {
        let dir = place.path.filter(|path| path.is_absolute());
        look(&dir.unwrap_or_else(paths::home))
    })
    .await
}

fn describe(program: &Program, is_installed: bool) -> Value {
    json!({
        "name": program.name,
        "about": program.about,
        "isInstalled": is_installed,
        // What installs it here, or else the page that says how.
        "command": program.install_command(),
        "page": program.page,
    })
}

async fn computer(State(backend): Of, Extension(caller): Extension<Caller>) -> Answer<Json<Value>> {
    only_here(caller)?;
    json(backend, |b| {
        let settings = b.settings();
        let programs = programs::ALL.map(|p| describe(&p, p.is_installed(&settings)));
        Ok(json!({
            "programs": programs,
            "aniCli": AniCli::version(&settings.ani_cli),
            "hasMpv": find_program(&settings.mpv.path).is_some(),
            "startsAtLogin": autostart::is_on(),
            "dataDir": paths::data_dir(),
        }))
    })
    .await
}

#[derive(Deserialize)]
struct Switch {
    #[serde(rename = "isOn")]
    is_on: bool,
}

async fn start_at_login(
    State(backend): Of,
    Extension(caller): Extension<Caller>,
    Json(switch): Json<Switch>,
) -> Answer<Json<()>> {
    only_here(caller)?;
    json(backend, move |_| autostart::set(switch.is_on)).await
}

#[derive(Deserialize)]
struct Which {
    /// The anime whose folder it is.
    id: Option<MediaId>,
    /// One of the library's folders. Without either it's Sabiko's own.
    folder: Option<PathBuf>,
}

/// Shows a folder in the system's file manager.
async fn open(
    State(backend): Of,
    Extension(caller): Extension<Caller>,
    Json(which): Json<Which>,
) -> Answer<Json<()>> {
    only_here(caller)?;
    json(backend, move |b| {
        let gone = || Error::new("It isn't there any more.");
        let folder = match (which.id, which.folder) {
            (Some(id), _) => match b.files().files(id) {
                [] => return Err(gone()),
                files => main_folder(files),
            },
            (_, Some(folder)) => {
                let mut known = b.folders()?.into_iter().map(|f| f.dir);
                known.find(|dir| *dir == folder).ok_or_else(gone)?
            }
            (None, None) => paths::data_dir(),
        };
        open_folder(&folder)
    })
    .await
}

/// Those something needs that aren't there, for Home to say so.
async fn missing(State(backend): Of, Extension(caller): Extension<Caller>) -> Answer<Json<Value>> {
    only_here(caller)?;
    json(backend, |b| {
        let missing = programs::missing(&b.db, &b.settings());
        Ok(missing.iter().map(|p| describe(p, false)).collect())
    })
    .await
}

/// Home doesn't say that these are missing again.
async fn hide_missing(
    State(backend): Of,
    Extension(caller): Extension<Caller>,
) -> Answer<Json<()>> {
    only_here(caller)?;
    json(backend, |b| {
        let missing = programs::missing(&b.db, &b.settings());
        programs::hide(&b.db, &missing)
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shows_the_folders_in_one() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["Show 10", "Show 9", ".hidden"] {
            std::fs::create_dir(dir.path().join(name)).unwrap();
        }
        std::fs::write(dir.path().join("a file"), "").unwrap();
        let found = look(dir.path()).unwrap();
        let folders = found["folders"].as_array().unwrap().iter();
        let names: Vec<_> = folders.map(|f| f["name"].as_str().unwrap()).collect();
        assert_eq!(names, ["Show 9", "Show 10"]);
        assert_eq!(found["parent"], json!(dir.path().parent()));
        assert!(look(&dir.path().join("a file")).is_err());
    }
}
