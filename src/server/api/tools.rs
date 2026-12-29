//! Putting the library in order: what its files are matched to, what's
//! missing of it, and what could go.

use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use axum::extract::{Query, State};
use axum::routing::{delete, get, post};
use axum::{Extension, Json, Router};
use serde::Deserialize;
use serde_json::{Value, json};

use super::Of;
use super::cards::Cards;
use crate::anilist::{Media, MediaId};
use crate::backend::Backend;
use crate::cleanup;
use crate::folders::{self, Listed};
use crate::library::trash::Outcome;
use crate::library::{Kind, LocalFile, Numbering, Source, natural_order};
use crate::server::guard::Caller;
use crate::server::reply::{Answer, json, only_here};
use crate::util::format::ranges;
use crate::util::{Error, Result};
use crate::views;

pub fn routes() -> Router<Arc<Backend>> {
    Router::new()
        .route("/api/tools", get(counts))
        .route("/api/tools/folders", get(list_folders))
        .route("/api/tools/unmatched", get(unmatched))
        .route("/api/tools/missing", get(missing))
        .route("/api/tools/cleanup", get(clean_up))
        .route("/api/tools/files", get(files))
        .route("/api/tools/ignored", get(ignored))
        .route("/api/tools/look", post(look))
        .route("/api/tools/numbering", post(number))
        .route("/api/tools/match", post(match_files))
        .route("/api/tools/unmatch", post(unmatch))
        .route("/api/tools/ignore", post(ignore))
        .route("/api/tools/restore", post(restore))
        .route("/api/tools/edit", post(edit))
        .route("/api/trash", post(put_away))
        .route("/api/trash/restore", post(put_back))
        .route("/api/trash", delete(empty))
}

// --- what there is -------------------------------------------------------------

async fn counts(State(backend): Of) -> Answer<Json<Value>> {
    json(backend, |b| {
        let files = b.files();
        Ok(json!({
            "unmatched": files.unmatched.len(),
            "ignored": files.ignored.len(),
            "missing": views::home(b).shelf.missing().len(),
        }))
    })
    .await
}

fn describe(file: &LocalFile) -> Value {
    json!({
        "path": file.path,
        "name": file.name(),
        // What its name says it is of.
        "title": file.title(),
        "facts": file.facts(),
        "size": file.size,
        "id": file.media_id,
        "episode": file.episode,
        "kind": file.kind,
        "nameSays": {
            "episode": file.parsed.episode,
            "season": file.parsed.season,
            "group": file.parsed.release_group,
        },
        "isLocked": file.locked && file.media_id != 0,
    })
}

fn describe_all(files: &[LocalFile]) -> Vec<Value> {
    files.iter().map(describe).collect()
}

#[derive(Deserialize)]
struct For {
    /// The anime whose folders are looked for, the likeliest first.
    id: Option<MediaId>,
}

/// What of a folder doesn't need its files, which come once they're shown.
fn describe_folder(backend: &Backend, listed: &Listed) -> Value {
    let folder = &listed.folder;
    let matches = listed.matches.iter().map(|(id, title, files)| {
        let media = backend.anilist.known_media(*id);
        let cover = media.as_ref().map(|media| media.cover());
        json!({"id": id, "title": title, "files": files, "cover": cover})
    });
    json!({
        "path": folder.dir,
        "name": folder.label,
        "title": folder.title(),
        "files": folder.files.len(),
        "size": folder.size(),
        "unmatched": folder.unmatched(),
        "new": folder.new,
        "isUsable": folder.is_usable(),
        "problem": folder.problem,
        "matches": matches.collect::<Vec<_>>(),
    })
}

async fn list_folders(State(backend): Of, Query(asked): Query<For>) -> Answer<Json<Value>> {
    json(backend, move |b| {
        let folders = match asked.id {
            Some(id) => folders::likely(b, &*b.media(id)?)?,
            None => folders::all(b)?,
        };
        Ok(folders.iter().map(|f| describe_folder(b, f)).collect())
    })
    .await
}

async fn unmatched(State(backend): Of) -> Answer<Json<Value>> {
    json(backend, |b| {
        let folders = b.files().unmatched_by_folder();
        let folders = folders.iter().map(|(dir, files)| {
            let mut titles = files.iter().map(LocalFile::title);
            json!({
                "path": dir,
                "title": titles.find(|title| !title.is_empty()),
                "files": describe_all(files),
            })
        });
        Ok(folders.collect())
    })
    .await
}

async fn missing(State(backend): Of) -> Answer<Json<Value>> {
    json(backend, |b| {
        let cards = Cards::new(b);
        let missing = views::home(b).shelf.missing();
        let downloads = b.downloads.all();
        let missing = missing.iter().map(|(media, missing)| {
            let of_it = downloads.iter().filter(|d| d.media_id == media.id);
            let coming = of_it.filter(|d| !d.status.is_finished()).map(|d| d.episode);
            json!({
                "media": cards.of(media),
                "gaps": missing.gaps,
                "newer": missing.newer,
                "gapsText": ranges(&missing.gaps),
                "newerText": ranges(&missing.newer),
                "coming": coming.collect::<Vec<_>>(),
            })
        });
        Ok(missing.collect())
    })
    .await
}

async fn clean_up(State(backend): Of) -> Answer<Json<Value>> {
    json(backend, |b| {
        let overview = cleanup::overview(b);
        let watched = overview.watched.iter().map(|(id, title, files)| {
            let files = files.iter().map(|watched| {
                let mut file = describe(&watched.file);
                file["at"] = json!(watched.at);
                file
            });
            json!({"id": id, "title": title, "files": files.collect::<Vec<_>>()})
        });
        let copies = overview.copies.iter().map(|copies| {
            let files = copies.files.iter().map(|file| {
                let mut described = describe(file);
                described["resolution"] = file.parsed.resolution.as_str().into();
                described
            });
            json!({
                "title": copies.title,
                "episode": copies.episode,
                // The biggest first.
                "files": files.collect::<Vec<_>>(),
            })
        });
        let trash = overview.trash.iter().map(|item| {
            let mut file = describe(&item.file);
            file["at"] = item.deleted_at.into();
            file
        });
        let drive = overview.drive;
        Ok(json!({
            "drive": drive.map(|(total, free)| json!({"total": total, "free": free})),
            "size": overview.library_bytes,
            "watched": watched.collect::<Vec<_>>(),
            "copies": copies.collect::<Vec<_>>(),
            "trash": trash.collect::<Vec<_>>(),
        }))
    })
    .await
}

#[derive(Deserialize)]
struct Inside {
    /// Only those right in this folder.
    folder: Option<PathBuf>,
    /// Only those of this anime.
    id: Option<MediaId>,
}

/// Every file but the ignored, by name, with its anime's title.
async fn files(State(backend): Of, Query(inside): Query<Inside>) -> Answer<Json<Value>> {
    json(backend, move |b| {
        let index = b.files().of(&Source::Here);
        let language = b.settings().ui.title_language;
        let title = |id| match b.anilist.known_media(id) {
            Some(media) => media.title(language).to_owned(),
            None => format!("AniList {id}"),
        };
        let titles: BTreeMap<_, _> = index.media_ids().map(|id| (id, title(id))).collect();
        let is_asked = |file: &&LocalFile| {
            let in_folder = inside.folder.as_ref().is_none_or(|f| *f == file.dir());
            in_folder && inside.id.is_none_or(|id| id == file.media_id)
        };
        let mut files: Vec<_> = index.all().filter(is_asked).collect();
        files.sort_by(|a, b| natural_order(&a.name(), &b.name()));
        let files = files.into_iter().map(|file| {
            let mut described = describe(file);
            described["anime"] = json!(titles.get(&file.media_id));
            described
        });
        Ok(files.collect())
    })
    .await
}

async fn ignored(State(backend): Of) -> Answer<Json<Value>> {
    json(backend, |b| {
        let files = b.files();
        let files = files.ignored.iter().map(|file| {
            let mut described = describe(file);
            described["folder"] = json!(file.dir());
            described
        });
        Ok(files.collect())
    })
    .await
}

// --- matching --------------------------------------------------------------------

#[derive(Deserialize)]
struct Files {
    paths: HashSet<PathBuf>,
}

/// Those of some files that are in the library: a page can only name them.
fn known(backend: &Backend, paths: &HashSet<PathBuf>) -> Result<Vec<LocalFile>> {
    let mut files = backend.library.all()?;
    files.retain(|file| paths.contains(&file.path));
    if files.is_empty() {
        return Err(Error::new("Those files aren't in the library any more."));
    }
    files.sort_by(|a, b| natural_order(&a.name(), &b.name()));
    Ok(files)
}

#[derive(Deserialize)]
struct Dirs {
    folders: HashSet<PathBuf>,
}

/// The files in some of the library's folders, also those no scan has added
/// yet.
async fn look(State(backend): Of, Json(asked): Json<Dirs>) -> Answer<Json<Value>> {
    json(backend, move |b| {
        // Not any path below the library's: `..` leads out of it.
        let mut dirs: HashSet<PathBuf> = b.folders()?.into_iter().map(|f| f.dir).collect();
        dirs.retain(|dir| asked.folders.contains(dir));
        let files = b.files_in(&dirs)?;
        if files.is_empty() {
            return Err(Error::new("There are no videos in that folder any more."));
        }
        Ok(describe_all(&files).into())
    })
    .await
}

#[derive(Deserialize)]
struct Match {
    paths: HashSet<PathBuf>,
    /// The anime they're of.
    id: MediaId,
    /// Without one it's what fits them.
    numbering: Option<Numbering>,
}

impl Match {
    fn of(&self, backend: &Backend) -> Result<(Vec<LocalFile>, Arc<Media>, Numbering)> {
        let files = known(backend, &self.paths)?;
        let media = backend.anilist.details(self.id, false);
        let media = media.or_else(|_| backend.media(self.id))?;
        let suggest = || Numbering::suggest(&files, &media);
        let numbering = self.numbering.unwrap_or_else(suggest);
        Ok((files, media, numbering))
    }
}

/// Which episodes files would be, to check before they're matched.
async fn number(State(backend): Of, Json(asked): Json<Match>) -> Answer<Json<Value>> {
    json(backend, move |b| {
        let (files, media, numbering) = asked.of(b)?;
        let last = media.episodes.unwrap_or(0);
        let episodes = numbering.episodes(&files, &media);
        let files = files.iter().zip(episodes).map(|(file, episode)| {
            json!({
                "name": file.name(),
                "number": file.number_name(episode),
                "isAbove": last > 0 && episode > last,
            })
        });
        Ok(json!({
            "numbering": numbering,
            "last": last,
            "files": files.collect::<Vec<_>>(),
        }))
    })
    .await
}

async fn match_files(State(backend): Of, Json(asked): Json<Match>) -> Answer<Json<()>> {
    json(backend, move |b| {
        let (files, media, numbering) = asked.of(b)?;
        b.save_matched(files, &media, numbering)
    })
    .await
}

async fn unmatch(State(backend): Of, Json(asked): Json<Files>) -> Answer<Json<()>> {
    json(backend, move |b| b.save_unmatched(known(b, &asked.paths)?)).await
}

async fn ignore(State(backend): Of, Json(asked): Json<Files>) -> Answer<Json<()>> {
    json(backend, move |b| b.save_ignored(&known(b, &asked.paths)?)).await
}

async fn restore(State(backend): Of, Json(asked): Json<Files>) -> Answer<Json<()>> {
    json(backend, move |b| b.save_restored(known(b, &asked.paths)?)).await
}

#[derive(Deserialize)]
struct Edit {
    path: PathBuf,
    episode: Option<i32>,
    kind: Option<Kind>,
}

/// Puts a file's episode or kind right.
async fn edit(State(backend): Of, Json(edit): Json<Edit>) -> Answer<Json<()>> {
    json(backend, move |b| {
        for file in known(b, &HashSet::from([edit.path]))? {
            b.save_edited(LocalFile {
                episode: edit.episode.unwrap_or(file.episode).clamp(0, 99_999),
                kind: edit.kind.unwrap_or(file.kind),
                ..file
            })?;
        }
        Ok(())
    })
    .await
}

// --- the trash -----------------------------------------------------------------------

/// How many files it went well for, and why it didn't for the others.
fn say(backend: &Backend, outcome: Outcome) -> Value {
    backend.reload_files();
    json!({
        "done": outcome.done,
        "bytes": outcome.bytes,
        "failed": outcome.failed,
        "error": outcome.error.map(|e| e.0),
    })
}

async fn put_away(
    State(backend): Of,
    Extension(caller): Extension<Caller>,
    Json(asked): Json<Files>,
) -> Answer<Json<Value>> {
    only_here(caller)?;
    json(backend, move |b| {
        let folders = &b.settings().library.folders;
        let paths: Vec<PathBuf> = asked.paths.into_iter().collect();
        Ok(say(b, b.trash.put(&b.library, folders, &paths)?))
    })
    .await
}

async fn put_back(
    State(backend): Of,
    Extension(caller): Extension<Caller>,
    Json(asked): Json<Files>,
) -> Answer<Json<Value>> {
    only_here(caller)?;
    json(backend, move |b| {
        let mut items = b.trash.items();
        items.retain(|item| asked.paths.contains(&item.file.path));
        Ok(say(b, b.trash.restore(&b.library, &items)?))
    })
    .await
}

async fn empty(State(backend): Of, Extension(caller): Extension<Caller>) -> Answer<Json<Value>> {
    only_here(caller)?;
    json(backend, |b| Ok(say(b, b.trash.empty()?))).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_how_to_number() {
        let read = |numbering: Value| {
            let asked = json!({"paths": [], "id": 1, "numbering": numbering});
            serde_json::from_value::<Match>(asked).unwrap().numbering
        };
        assert_eq!(read(Value::Null), None);
        assert_eq!(read(json!("inOrder")), Some(Numbering::InOrder));
        assert_eq!(read(json!({"shifted": -12})), Some(Numbering::Shifted(-12)));
    }
}
