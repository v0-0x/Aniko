//! Sabiko's side of what plugins can do: `host` in `plugin.js`. What wasn't
//! allowed isn't there.

use std::rc::Rc;
use std::sync::{Arc, Weak};

use rquickjs::function::{Func, Opt};
use rquickjs::{Ctx, Exception, Object};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::board::{Board, Message, Wish};
use crate::anilist::{EntryUpdate, MediaId, MediaKind, SearchParams, Status};
use crate::backend::{Backend, NoticeKind};
use crate::episodes;
use crate::extensions::permissions::{ANILIST, ANILIST_TOKEN, DATABASE, Permissions};
use crate::extensions::runtime::{Deadline, Log};
use crate::library::LocalFile;
use crate::util::{Error, Result};
use crate::views::{self, EpisodeView};

type JsResult<T> = rquickjs::Result<T>;

pub struct Host {
    pub name: String,
    pub allowed: Permissions,
    pub backend: Weak<Backend>,
    pub board: Arc<Board>,
}

/// What the functions of one plugin share.
struct Link {
    backend: Weak<Backend>,
    deadline: Deadline,
}

impl Link {
    /// Does something of the app, which may take its time.
    fn with<T>(&self, ctx: &Ctx<'_>, work: impl FnOnce(&Arc<Backend>) -> Result<T>) -> JsResult<T> {
        let backend = self.backend.upgrade();
        let backend = backend.ok_or_else(|| Error::new("Sabiko is closing."));
        let done = self.deadline.outside(|| work(&backend?));
        done.map_err(|e| Exception::throw_message(ctx, &e.0))
    }
}

impl Host {
    pub fn add_to(self, host: &Object<'_>, log: Arc<Log>, deadline: Deadline) -> JsResult<()> {
        let link = Rc::new(Link {
            backend: self.backend.clone(),
            deadline,
        });
        let (backend, board) = (self.backend.clone(), Arc::clone(&self.board));
        let emit = move |kind: String, json: String| {
            let done = emit(&board, &kind, json);
            match (done, backend.upgrade()) {
                (Ok(true), Some(backend)) => backend.redraw(),
                (Err(e), _) => log.add("error", format!("{kind}: {e}")),
                _ => {}
            }
        };
        host.set("emit", Func::from(emit))?;
        let (backend, board, name) = (self.backend, self.board, self.name);
        let toast = move |level: String, text: String| {
            let kind = if level == "error" {
                NoticeKind::Error
            } else {
                NoticeKind::Success
            };
            let text: String = text.chars().take(300).collect();
            if board.toast(&text, kind == NoticeKind::Error)
                && let Some(backend) = backend.upgrade()
            {
                backend.notify(kind, format!("{name}: {text}"));
            }
        };
        host.set("toast", Func::from(toast))?;

        let of = Rc::clone(&link);
        let media = move |ctx: Ctx<'_>, id: MediaId, is_whole: bool| {
            of.with(&ctx, |b| {
                let media = if is_whole {
                    b.anilist.details(id, false)?
                } else {
                    b.media(id)?
                };
                Ok(json!(media).to_string())
            })
        };
        host.set("media", Func::from(media))?;
        let of = Rc::clone(&link);
        let entry = move |ctx: Ctx<'_>, id: MediaId| of.with(&ctx, |b| anime_entry(b, id));
        host.set("animeEntry", Func::from(entry))?;

        if self.allowed.has(ANILIST) {
            add_anilist(host, &link, self.allowed.has(ANILIST_TOKEN))?;
        } else {
            let refuse = |ctx: Ctx<'_>| -> JsResult<String> {
                let why = "the plugin wasn't allowed to read your lists";
                Err(Exception::throw_message(&ctx, why))
            };
            host.set("collection", Func::from(refuse))?;
        }
        if self.allowed.has(DATABASE) {
            add_database(host, &link, self.allowed.has(ANILIST_TOKEN))?;
        }
        Ok(())
    }
}

/// Takes what a plugin shows, or wants. Says whether the window is to look.
fn emit(board: &Board, kind: &str, json: String) -> Result<bool, String> {
    if kind == "state" {
        return board.show(json);
    }
    let value: Value = serde_json::from_str(&json).map_err(|e| e.to_string())?;
    if kind == "webview-message" {
        board.send(Message {
            page: super::plain(&value["id"]),
            name: super::plain(&value["name"]),
            payload: value["payload"].clone(),
        });
        return Ok(true);
    }
    let wish = Wish::read(kind, value).ok_or("that can't be done")?;
    board.wish(wish);
    Ok(true)
}

fn add_anilist<'js>(host: &Object<'js>, link: &Rc<Link>, may_log_in: bool) -> JsResult<()> {
    let anilist = Object::new(host.ctx().clone())?;
    let of = Rc::clone(link);
    let lists = move |ctx: Ctx<'_>, kind: String, is_fresh: bool| {
        of.with(&ctx, |b| {
            if is_fresh {
                b.sync_list();
            }
            let kind = if kind == "MANGA" {
                MediaKind::Manga
            } else {
                MediaKind::Anime
            };
            Ok(collection(b, kind).to_string())
        })
    };
    host.set("collection", Func::from(lists))?;
    let of = Rc::clone(link);
    let update = move |ctx: Ctx<'_>,
                       id: MediaId,
                       Opt(status): Opt<Option<String>>,
                       Opt(score): Opt<Option<f64>>,
                       Opt(progress): Opt<Option<f64>>| {
        of.with(&ctx, |b| {
            let update = EntryUpdate {
                media_id: id,
                status: status
                    .flatten()
                    .map(|status| to_status(&status))
                    .transpose()?,
                score: score.flatten(),
                progress: progress.flatten().map(|progress| progress.max(0.0) as i32),
                ..EntryUpdate::default()
            };
            // It has to be known to be put on the list.
            b.media(id)?;
            b.anilist.update(update)?;
            b.changed();
            b.anilist.send_queued()
        })
    };
    anilist.set("update", Func::from(update))?;
    let of = Rc::clone(link);
    let remove = move |ctx: Ctx<'_>, id: MediaId| {
        of.with(&ctx, |b| {
            b.anilist.remove(id)?;
            b.changed();
            b.anilist.send_queued()
        })
    };
    anilist.set("remove", Func::from(remove))?;
    let of = Rc::clone(link);
    let query = move |ctx: Ctx<'_>, body: String, token: String| {
        of.with(&ctx, |b| {
            let body: Query = serde_json::from_str(&body)
                .map_err(|e| Error(format!("that isn't a query: {e}")))?;
            // Without the user's login unless it was allowed.
            let own = Some(token).filter(|token| !token.is_empty());
            let token = own.or_else(|| b.anilist.token().filter(|_| may_log_in));
            let answer = b
                .anilist
                .run_query(token, &body.query, body.variables.into())?;
            Ok(Value::from(answer).to_string())
        })
    };
    anilist.set("query", Func::from(query))?;
    let of = Rc::clone(link);
    let search = move |ctx: Ctx<'_>, page: u32, search: String, per_page: u32| {
        of.with(&ctx, |b| {
            let found = b.anilist.search(&SearchParams {
                search: Some(search).filter(|search| !search.is_empty()),
                page: page.max(1),
                per_page: per_page.clamp(1, 50),
                ..SearchParams::default()
            })?;
            Ok(json!({ "Page": found }).to_string())
        })
    };
    anilist.set("search", Func::from(search))?;
    host.set("anilist", anilist)
}

#[derive(Deserialize)]
struct Query {
    query: String,
    #[serde(default)]
    variables: Map<String, Value>,
}

fn to_status(name: &str) -> Result<Status> {
    serde_json::from_value(name.into())
        .map_err(|_| Error(format!("“{name}” isn't one of AniList's lists")))
}

fn add_database<'js>(host: &Object<'js>, link: &Rc<Link>, may_log_in: bool) -> JsResult<()> {
    let database = Object::new(host.ctx().clone())?;
    let of = Rc::clone(link);
    let token = move |ctx: Ctx<'_>| {
        of.with(&ctx, |b| {
            let token = b.anilist.token().filter(|_| may_log_in);
            Ok(token.unwrap_or_default())
        })
    };
    database.set("token", Func::from(token))?;
    let of = Rc::clone(link);
    let name = move |ctx: Ctx<'_>| {
        of.with(&ctx, |b| {
            Ok(b.anilist.viewer().map_or_else(String::new, |v| v.name))
        })
    };
    database.set("userName", Func::from(name))?;
    let of = Rc::clone(link);
    let avatar = move |ctx: Ctx<'_>| {
        of.with(&ctx, |b| {
            let viewer = b.anilist.viewer();
            Ok(viewer.map_or_else(String::new, |v| v.avatar.large))
        })
    };
    database.set("avatar", Func::from(avatar))?;
    let of = Rc::clone(link);
    let files = move |ctx: Ctx<'_>| {
        of.with(&ctx, |b| {
            let files = b.library.all()?;
            let files: Vec<_> = files.iter().map(local_file).collect();
            Ok(Value::from(files).to_string())
        })
    };
    database.set("files", Func::from(files))?;
    host.set("database", database)
}

/// The user's list the way AniList has it, with each status a list.
pub fn collection(backend: &Backend, kind: MediaKind) -> Value {
    let list = backend.anilist.list_of(kind);
    let lists = Status::ALL.into_iter().filter_map(|status| {
        let entries = list.entries().iter().filter(|e| e.status == status);
        let entries: Vec<Value> = entries.map(|e| json!(e)).collect();
        (!entries.is_empty()).then(|| {
            json!({
                "name": status.label(kind),
                "status": status,
                "isCustomList": false,
                "entries": entries,
            })
        })
    });
    let lists: Vec<Value> = lists.collect();
    json!({ "MediaListCollection": { "lists": lists } })
}

/// All there is on an anime's page.
fn anime_entry(backend: &Arc<Backend>, id: MediaId) -> Result<String> {
    let media = backend.anilist.details(id, false)?;
    // Without what the episodes are called when that can't be found out.
    let about = episodes::fetch(&backend.db, id).unwrap_or_default();
    let view = views::entry(backend, media, &about);
    let files = backend.files();
    let files: Vec<_> = files.files(id).iter().map(local_file).collect();
    let mut entry = json!({
        "mediaId": id,
        "media": view.media,
        "episodes": view.episodes.iter().map(episode).collect::<Vec<_>>(),
        "localFiles": files,
    });
    if let Some(listed) = &view.entry {
        entry["listData"] = json!({
            "progress": listed.progress,
            "score": listed.score,
            "status": listed.status,
            "repeat": listed.repeat,
        });
    }
    if let Some(next) = view.next_episode() {
        entry["nextEpisode"] = episode(next);
    }
    Ok(entry.to_string())
}

fn episode(view: &EpisodeView) -> Value {
    json!({
        "number": view.number,
        "title": view.title,
        "image": view.image,
        "summary": view.summary,
        "airDate": view.air_date,
        "runtime": view.runtime,
        "kind": "main",
        "file": view.file.as_ref().map(local_file),
        "watched": view.is_watched,
        "aired": view.has_aired,
        "hasFile": view.file.is_some(),
    })
}

fn local_file(file: &LocalFile) -> Value {
    let mut told = json!(file);
    told["name"] = file.name().into();
    told["dir"] = file.dir().to_string_lossy().into();
    told
}
