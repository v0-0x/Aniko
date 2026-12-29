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
use crate::library::{folders, natural_order};
use crate::paths;
use crate::programs::{self, Program};
use crate::server::guard::Caller;
use crate::server::reply::{Answer, json, only_here};
use crate::shelf::main_folder;
use crate::util::process::{find_program, open_folder};
use crate::util::{Error, Result};

/// The most folders, and files, shown of one.
const MOST: usize = 2000;

pub fn routes() -> Router<Arc<Backend>> {
    Router::new()
        .route("/api/folders", get(folders))
        .route("/api/computer", get(computer))
        .route("/api/computer/autostart", post(start_at_login))
        .route("/api/computer/open", post(open))
        .route("/api/programs/missing", get(missing).delete(hide_missing))
        .route("/api/programs/install", get(installing).post(install))
}

#[derive(Deserialize)]
struct Place {
    path: Option<PathBuf>,
    /// Also the files in it.
    #[serde(default)]
    files: bool,
}

/// The names in a folder that `is_wanted`, but not the hidden ones.
fn names(dir: &Path, is_wanted: fn(&Path) -> bool) -> Result<Vec<String>> {
    let failed = |e| Error(format!("{} can't be opened: {e}", dir.display()));
    let entries = std::fs::read_dir(dir).map_err(failed)?.flatten();
    let entries = entries.filter(|entry| {
        let is_hidden = entry.file_name().to_string_lossy().starts_with('.');
        // Links to folders are folders too.
        !is_hidden && is_wanted(&entry.path())
    });
    let names = entries.map(|entry| entry.file_name().to_string_lossy().into_owned());
    let mut names: Vec<String> = names.take(MOST).collect();
    names.sort_by(|a, b| natural_order(a, b));
    Ok(names)
}

/// What's in a folder, to choose from.
fn look(dir: &Path, has_files: bool) -> Result<Value> {
    let describe = |names: Vec<String>| -> Vec<Value> {
        let names = names.iter();
        names
            .map(|name| json!({"name": name, "path": dir.join(name)}))
            .collect()
    };
    let files = if has_files {
        names(dir, Path::is_file)?
    } else {
        Vec::new()
    };
    Ok(json!({
        "path": dir,
        "parent": dir.parent(),
        "home": paths::home(),
        "folders": describe(names(dir, Path::is_dir)?),
        "files": describe(files),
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
        look(&dir.unwrap_or_else(paths::home), place.files)
    })
    .await
}

fn describe(b: &Backend, program: &Program, is_installed: bool) -> Value {
    json!({
        "name": program.name,
        "about": program.about,
        "isInstalled": is_installed,
        // What installs it here, or else the page that says how.
        "command": program.install_command(),
        "page": program.page,
        "canInstall": program.can_install(),
        "progress": b.installer.progress(program.name),
    })
}

async fn computer(State(backend): Of, Extension(caller): Extension<Caller>) -> Answer<Json<Value>> {
    only_here(caller)?;
    json(backend, |b| {
        let settings = b.settings();
        let programs = programs::ALL.map(|p| describe(b, &p, p.is_installed(&settings)));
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
            (Some(id), _) => {
                let files = b.files();
                files.own(id).next().ok_or_else(gone)?;
                main_folder(files.own(id))
            }
            (_, Some(folder)) => {
                let is_there = folders::is_in(&b.settings().library, &folder) && folder.is_dir();
                is_there.then_some(folder).ok_or_else(gone)?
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
        let missing = programs::missing(b);
        Ok(missing.iter().map(|p| describe(b, p, false)).collect())
    })
    .await
}

#[derive(Deserialize)]
struct Named {
    name: String,
}

impl Named {
    fn find(&self) -> Result<Program> {
        let mut all = programs::ALL.into_iter();
        let found = all.find(|program| program.name == self.name);
        found.ok_or_else(|| Error::new("Aniko doesn't use such a program."))
    }
}

/// How far installing a program is.
async fn installing(
    State(backend): Of,
    Extension(caller): Extension<Caller>,
    Query(which): Query<Named>,
) -> Answer<Json<Value>> {
    only_here(caller)?;
    json(backend, move |b| {
        let program = which.find()?;
        Ok(describe(b, &program, program.is_installed(&b.settings())))
    })
    .await
}

async fn install(
    State(backend): Of,
    Extension(caller): Extension<Caller>,
    Json(which): Json<Named>,
) -> Answer<Json<()>> {
    only_here(caller)?;
    let program = which.find()?;
    if !program.can_install() {
        let text = format!("Aniko can't install {} on this computer.", program.name);
        return Err(Error(text).into());
    }
    programs::install(&backend, [program.name]);
    Ok(Json(()))
}

/// Home doesn't say that these are missing again.
async fn hide_missing(
    State(backend): Of,
    Extension(caller): Extension<Caller>,
) -> Answer<Json<()>> {
    only_here(caller)?;
    json(backend, |b| {
        let missing = programs::missing(b);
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
        let found = look(dir.path(), false).unwrap();
        let folders = found["folders"].as_array().unwrap().iter();
        let names: Vec<_> = folders.map(|f| f["name"].as_str().unwrap()).collect();
        assert_eq!(names, ["Show 9", "Show 10"]);
        assert_eq!(found["parent"], json!(dir.path().parent()));
        assert_eq!(found["files"], json!([]));
        assert!(look(&dir.path().join("a file"), false).is_err());

        let found = look(dir.path(), true).unwrap();
        assert_eq!(found["files"][0]["name"], "a file");
    }
}
