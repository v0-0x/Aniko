//! The folders of this device, for the page to choose from.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::extract::{Query, State};
use axum::routing::get;
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{Value, json};

use super::Of;
use crate::backend::Backend;
use crate::library::natural_order;
use crate::paths;
use crate::server::reply::{Answer, json};
use crate::util::{Error, Result};

/// The most folders, and files, shown of one.
const MOST: usize = 2000;

pub fn routes() -> Router<Arc<Backend>> {
    Router::new().route("/api/folders", get(folders))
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

async fn folders(State(backend): Of, Query(place): Query<Place>) -> Answer<Json<Value>> {
    json(backend, move |_| {
        let dir = place.path.filter(|path| path.is_absolute());
        look(&dir.unwrap_or_else(paths::home), place.files)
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
