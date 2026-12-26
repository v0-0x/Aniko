//! Downloaded manga: this computer's for the others, and theirs to read here.

use std::fs;
use std::path::{Component, Path as FilePath, PathBuf};
use std::sync::{Arc, Weak};
use std::thread;
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use axum::http::header::CONTENT_TYPE;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::Sharing;
use super::call::{Call, Target};
use super::caller::{Allowed, Answer, Refused, work};
use super::peers::Peer;
use super::playing::with_query;
use crate::anilist::MediaId;
use crate::backend::Backend;
use crate::library::Host;
use crate::manga::archive::{Archive, picture_type};
use crate::manga::{self, Library, Series, Shelf, Volume};
use crate::paths;
use crate::providers::Chapter;
use crate::server::body::send_file;
use crate::util::{Error, Result};

/// How long the others are waited for before the page shows without theirs.
const PATIENCE: Duration = Duration::from_secs(6);

/// How long a cover is kept before it's fetched again.
const KEEP_COVER: Duration = Duration::from_secs(7 * 24 * 3600);

/// The most that's believed of a chapter's pages.
const MAX_PAGES: usize = 5000;

/// A manga, in Aniko's words.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct SeriesItem {
    #[serde(flatten)]
    series: Series,
    folder: String,
    count: usize,
    has_cover: bool,
    latest: String,
    updated: i64,
}

impl SeriesItem {
    fn new(shelf: Shelf) -> Self {
        Self {
            folder: String::new(),
            count: shelf.count,
            has_cover: shelf.cover.is_some(),
            latest: shelf.latest,
            updated: shelf.updated,
            series: shelf.series,
        }
    }
}

/// A chapter, in Aniko's words.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct ChapterItem {
    provider: String,
    chapter_id: String,
    chapter: String,
    title: String,
    /// From the manga's folder on, like `Title/chapter.cbz`.
    file: String,
    pages: usize,
    size: u64,
    added: i64,
}

impl ChapterItem {
    fn new(volume: Volume, library: &FilePath) -> Option<Self> {
        let file = volume.path.strip_prefix(library).ok()?;
        let names = file.components().map(|c| c.as_os_str().to_string_lossy());
        Some(Self {
            file: names.collect::<Vec<_>>().join("/"),
            provider: volume.provider,
            chapter_id: volume.chapter.id,
            chapter: volume.chapter.chapter,
            title: volume.chapter.title,
            pages: volume.pages,
            size: volume.size,
            added: 0,
        })
    }

    fn into_volume(self, host: &Arc<Host>) -> Volume {
        Volume {
            path: Host::path(&host.id, &self.file),
            chapter: Chapter {
                id: self.chapter_id,
                chapter: self.chapter,
                title: self.title,
                ..Chapter::default()
            },
            provider: self.provider,
            pages: self.pages,
            size: self.size,
            host: Some(Arc::clone(host)),
        }
    }
}

// --- for the others -----------------------------------------------------------------

pub fn routes() -> Router<Arc<Backend>> {
    Router::new()
        .route("/manga-library", get(all))
        .route("/manga-library/pages", get(pages))
        .route("/manga-library/page", get(page))
        .route("/manga-library/{id}", get(one))
        .route("/manga-library/{id}/cover", get(cover))
}

fn library(b: &Backend) -> Library {
    manga::library(&b.settings().manga)
}

fn missing() -> Refused {
    Refused::missing("this chapter isn't in the manga folder any more")
}

/// A chapter's file by what the others call it: one in a manga's folder, and
/// nowhere else.
fn chapter_file(library: &Library, file: &str) -> Answer<PathBuf> {
    let file = FilePath::new(file);
    let names: Vec<_> = file.components().collect();
    let is_plain = names.iter().all(|c| matches!(c, Component::Normal(_)));
    let is_chapter = file
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("cbz"));
    let path = library.dir.join(file);
    let inside = || -> std::io::Result<bool> {
        let real = path.canonicalize()?;
        Ok(real.starts_with(library.dir.canonicalize()?) && real.is_file())
    };
    if names.len() == 2 && is_plain && is_chapter && inside().unwrap_or(false) {
        Ok(path)
    } else {
        Err(missing())
    }
}

async fn all(State(b): State<Arc<Backend>>, Allowed(caller): Allowed) -> Answer<Json<Value>> {
    work(b, move |b| {
        let mut shelves = library(b).shelves()?;
        if let Some(rules) = &caller.rules {
            let ids: Vec<_> = shelves.iter().map(|s| s.series.anilist_id).collect();
            let blocked = b.anilist.blocked(rules, &ids);
            shelves.retain(|shelf| !blocked.contains_key(&shelf.series.anilist_id));
        }
        let series: Vec<_> = shelves.into_iter().map(SeriesItem::new).collect();
        Ok(Json(json!({ "series": series })))
    })
    .await
}

async fn one(
    State(b): State<Arc<Backend>>,
    Allowed(caller): Allowed,
    Path(id): Path<MediaId>,
) -> Answer<Json<Value>> {
    work(b, move |b| {
        caller.check(b, id)?;
        let library = library(b);
        let shelves = library.shelves()?;
        let shelf = shelves.into_iter().find(|s| s.series.anilist_id == id);
        let chapters = library.chapters(id).into_iter();
        let chapters: Vec<_> = chapters
            .filter_map(|volume| ChapterItem::new(volume, &library.dir))
            .collect();
        let series = shelf.map(SeriesItem::new);
        Ok(Json(json!({ "series": series, "chapters": chapters })))
    })
    .await
}

async fn cover(
    State(b): State<Arc<Backend>>,
    Allowed(caller): Allowed,
    Path(id): Path<MediaId>,
) -> Answer<Response> {
    work(b, move |b| {
        caller.check(b, id)?;
        let shelves = library(b).shelves()?;
        let shelf = shelves.into_iter().find(|s| s.series.anilist_id == id);
        let cover = shelf.and_then(|shelf| shelf.cover);
        cover
            .and_then(|cover| send_file(&cover, &HeaderMap::new(), ()).ok())
            .ok_or_else(|| Refused::missing("it has no cover"))
    })
    .await
}

#[derive(Deserialize)]
struct Wanted {
    file: String,
    #[serde(default)]
    n: usize,
}

/// A chapter that who asks may read.
async fn open(b: Arc<Backend>, caller: super::caller::Caller, file: String) -> Answer<Archive> {
    work(b, move |b| {
        let library = library(b);
        let path = chapter_file(&library, &file)?;
        if caller.rules.is_some() {
            let id = path.parent().and_then(manga::series_of);
            caller.check(b, id.ok_or_else(missing)?)?;
        }
        Archive::open(&path).map_err(|_| missing())
    })
    .await
}

async fn pages(
    State(b): State<Arc<Backend>>,
    Allowed(caller): Allowed,
    Query(wanted): Query<Wanted>,
) -> Answer<Json<Value>> {
    let archive = open(b, caller, wanted.file).await?;
    Ok(Json(json!({ "pages": archive.page_count() })))
}

async fn page(
    State(b): State<Arc<Backend>>,
    Allowed(caller): Allowed,
    Query(wanted): Query<Wanted>,
) -> Answer<Response> {
    let mut archive = open(Arc::clone(&b), caller, wanted.file).await?;
    let bytes = work(b, move |_| archive.page(wanted.n).map_err(|_| missing())).await?;
    let kind = match picture_type(&bytes) {
        Some("jpg") => "image/jpeg",
        Some("png") => "image/png",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("avif") => "image/avif",
        _ => "application/octet-stream",
    };
    Ok(([(CONTENT_TYPE, kind)], Bytes::from(bytes)).into_response())
}

// --- from the others ------------------------------------------------------------------

/// A page of a chapter that's on another computer.
#[derive(Clone)]
pub struct SharedPage {
    backend: Weak<Backend>,
    /// The chapter, as it's called here.
    file: PathBuf,
    index: usize,
}

impl std::fmt::Debug for SharedPage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "page {} of {}", self.index, self.file.display())
    }
}

impl PartialEq for SharedPage {
    fn eq(&self, other: &Self) -> bool {
        (&self.file, self.index) == (&other.file, other.index)
    }
}

impl SharedPage {
    pub fn load(&self) -> Result<Vec<u8>> {
        let b = self.backend.upgrade();
        let b = b.ok_or_else(|| Error::new("Sabiko is closing."))?;
        let (target, file) = b.sharing.manga_file(&self.file)?;
        let index = self.index.to_string();
        let path = with_query(
            "/api/peer/manga-library/page",
            &[("file", file), ("n", &index)],
        );
        Call::get(&path).ask(&b, &target)?.bytes()
    }
}

impl Sharing {
    fn manga_file<'a>(&self, path: &'a FilePath) -> Result<(Target, &'a str)> {
        let (id, file) = Host::parse(path)
            .ok_or_else(|| Error::new("That isn't a chapter on another computer."))?;
        Ok((self.target_if(id, |peer: &Peer| peer.known.shares)?, file))
    }

    /// The pages of a chapter that's on another computer.
    pub fn manga_pages(&self, b: &Arc<Backend>, chapter: &FilePath) -> Result<Vec<SharedPage>> {
        #[derive(Deserialize)]
        struct Pages {
            pages: usize,
        }
        let (target, file) = self.manga_file(chapter)?;
        let path = with_query("/api/peer/manga-library/pages", &[("file", file)]);
        let there: Pages = Call::get(&path).json(b, &target)?;
        let page = |index| SharedPage {
            backend: Arc::downgrade(b),
            file: chapter.to_owned(),
            index,
        };
        Ok((0..there.pages.min(MAX_PAGES)).map(page).collect())
    }

    /// Asks everyone who shares and is on, all at once.
    fn ask_libraries<T: Send>(
        &self,
        ask: impl Fn(&Target, &Arc<Host>) -> Result<Vec<T>> + Sync,
    ) -> Vec<T> {
        if !self.is_on() {
            return Vec::new();
        }
        let now = std::time::Instant::now();
        let mut hosts = self.targets(|peer| peer.known.shares && peer.is_online(now));
        hosts.sort_by(|a, b| a.name.cmp(&b.name));
        let ask = &ask;
        let answers: Vec<_> = thread::scope(|scope| {
            let started: Vec<_> = hosts
                .iter()
                .map(|target| {
                    scope.spawn(move || {
                        let host = Arc::new(Host {
                            id: target.id.clone(),
                            name: target.name.clone(),
                        });
                        ask(target, &host).unwrap_or_else(|e| {
                            crate::log!("sharing: manga: {e}");
                            Vec::new()
                        })
                    })
                })
                .collect();
            let answers = started.into_iter().filter_map(|t| t.join().ok());
            answers.collect()
        });
        answers.into_iter().flatten().collect()
    }

    /// The manga that the others have downloaded.
    pub fn manga_shelves(&self, b: &Backend) -> Vec<Shelf> {
        #[derive(Default, Deserialize)]
        #[serde(default)]
        struct All {
            series: Option<Vec<SeriesItem>>,
        }
        self.ask_libraries(|target, host| {
            let all = Call::get("/api/peer/manga-library").within(PATIENCE);
            let all: All = all.json(b, target)?;
            let items = all.series.unwrap_or_default().into_iter();
            let shelves = items.filter(|item| item.series.anilist_id > 0);
            Ok(shelves
                .map(|item| Shelf {
                    cover: item
                        .has_cover
                        .then(|| shared_cover(b, target, item.series.anilist_id))
                        .flatten(),
                    series: item.series,
                    count: item.count,
                    latest: item.latest,
                    updated: item.updated,
                    host: Some(Arc::clone(host)),
                })
                .collect())
        })
    }

    /// The chapters of a manga that the others have.
    pub fn manga_chapters(&self, b: &Backend, id: MediaId) -> Vec<Volume> {
        #[derive(Default, Deserialize)]
        #[serde(default)]
        struct One {
            chapters: Option<Vec<ChapterItem>>,
        }
        let path = format!("/api/peer/manga-library/{id}");
        self.ask_libraries(|target, host| {
            let one: One = Call::get(&path).within(PATIENCE).json(b, target)?;
            let chapters = one.chapters.unwrap_or_default().into_iter();
            Ok(chapters.map(|chapter| chapter.into_volume(host)).collect())
        })
    }
}

/// A cover from another computer, kept here for a while.
fn shared_cover(b: &Backend, target: &Target, id: MediaId) -> Option<PathBuf> {
    let folder = paths::data_dir().join("shared-covers");
    let file = folder.join(format!("{}-{id}.jpg", target.id));
    let changed = file.metadata().and_then(|about| about.modified()).ok();
    let is_fresh = changed.is_some_and(|at| at.elapsed().is_ok_and(|age| age < KEEP_COVER));
    if !is_fresh {
        let path = format!("/api/peer/manga-library/{id}/cover");
        let answer = Call::get(&path).within(PATIENCE).ask(b, target);
        let fetched = answer.and_then(|mut answer| answer.bytes()).ok();
        let picture = fetched.filter(|bytes| picture_type(bytes).is_some());
        if let Some(bytes) = picture {
            fs::create_dir_all(&folder).ok()?;
            fs::write(&file, bytes).ok()?;
        }
    }
    file.is_file().then_some(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gives_only_chapters() {
        let dir = tempfile::tempdir().unwrap();
        let shelf = dir.path().join("manga/Show [anilist-5]");
        fs::create_dir_all(&shelf).unwrap();
        fs::write(shelf.join("Show - Ch. 001.cbz"), "x").unwrap();
        fs::write(shelf.join("series.json"), "{}").unwrap();
        fs::write(dir.path().join("secret.cbz"), "x").unwrap();
        let library = Library {
            dir: dir.path().join("manga"),
        };
        let file = |name: &str| chapter_file(&library, name).ok();
        assert!(file("Show [anilist-5]/Show - Ch. 001.cbz").is_some());
        for odd in [
            "Show [anilist-5]/series.json",
            "Show [anilist-5]/../../secret.cbz",
            "../secret.cbz",
            "Show [anilist-5]",
            "",
        ] {
            assert!(file(odd).is_none(), "{odd}");
        }
        let absolute = shelf.join("Show - Ch. 001.cbz");
        assert!(file(absolute.to_str().unwrap()).is_none());
        #[cfg(unix)]
        {
            let link = shelf.join("out.cbz");
            std::os::unix::fs::symlink(dir.path().join("secret.cbz"), link).unwrap();
            assert!(file("Show [anilist-5]/out.cbz").is_none());
        }
    }

    #[test]
    fn speaks_of_manga_like_aniko() {
        let item: ChapterItem = serde_json::from_str(
            r#"{"provider":"site","chapterId":"c1","chapter":"12.5","file":"Show/12.cbz","pages":20}"#,
        )
        .unwrap();
        let host = Arc::new(Host {
            id: "abc".into(),
            name: "PC".into(),
        });
        let volume = item.into_volume(&host);
        assert_eq!(volume.path, FilePath::new("kumo://abc/Show/12.cbz"));
        assert_eq!(
            (volume.chapter.chapter.as_str(), volume.pages),
            ("12.5", 20)
        );
        let series: SeriesItem =
            serde_json::from_str(r#"{"anilistId":5,"title":"Show","count":3,"hasCover":true}"#)
                .unwrap();
        assert_eq!((series.series.anilist_id, series.count), (5, 3));
        assert_eq!(serde_json::to_value(&series).unwrap()["anilistId"], 5);
    }
}
