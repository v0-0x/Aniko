//! Torrents to download by themselves.

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::routing::{delete, get, post};
use axum::{Extension, Json, Router};
use serde_json::{Value, json};

use super::Of;
use super::cards::Cards;
use crate::anilist::MediaId;
use crate::backend::Backend;
use crate::server::guard::Caller;
use crate::server::reply::{Answer, json, may_delete};
use crate::settings::TorrentClientKind;
use crate::torrents::auto::{self, Rule, Verdict};
use crate::torrents::providers;
use crate::util::Result;

pub fn routes() -> Router<Arc<Backend>> {
    Router::new()
        .route("/api/auto", get(all).post(save))
        .route("/api/auto/{id}", delete(remove))
        .route("/api/auto/run", post(run))
        .route("/api/auto/test", post(test))
}

async fn all(State(backend): Of) -> Answer<Json<Value>> {
    json(backend, |b| {
        let rules = auto::rules(&b.db)?;
        let ids: Vec<MediaId> = rules.iter().map(|rule| rule.media_id).collect();
        let media = b.anilist.media_batch(&ids);
        let cards = Cards::new(b);
        let rules = rules.iter().map(|rule| {
            let media = media.get(&rule.media_id).map(|media| cards.of(media));
            json!({"rule": rule, "media": media})
        });
        let grabbed = auto::grabbed(&b.db)?;
        let grabbed = grabbed.iter().map(|g| json!({"name": g.name, "at": g.at}));
        let settings = b.settings();
        Ok(json!({
            "rules": rules.collect::<Vec<_>>(),
            "grabbed": grabbed.collect::<Vec<_>>(),
            "isOn": settings.torrent.auto_downloader,
            "minutes": settings.torrent.auto_download_minutes,
            "hasClient": settings.torrent.default_client != TorrentClientKind::None,
            "providers": providers(b).iter()
                .map(|(id, name)| json!({"id": id, "name": name}))
                .collect::<Vec<_>>(),
        }))
    })
    .await
}

async fn save(State(backend): Of, Json(rule): Json<Rule>) -> Answer<Json<()>> {
    json(backend, move |b| {
        auto::save_rule(&b.db, &rule)?;
        b.changed();
        Ok(())
    })
    .await
}

async fn remove(
    State(backend): Of,
    Extension(caller): Extension<Caller>,
    Path(id): Path<i64>,
) -> Answer<Json<()>> {
    may_delete(caller, &backend)?;
    json(backend, move |b| {
        auto::delete_rule(&b.db, id)?;
        b.changed();
        Ok(())
    })
    .await
}

/// Looks for new episodes now. Gives how many were found.
async fn run(State(backend): Of) -> Answer<Json<usize>> {
    json(backend, |b| auto::run(b)).await
}

/// What a rule would do now, and why it leaves out the others.
async fn test(State(backend): Of, Json(rule): Json<Rule>) -> Answer<Json<Vec<Value>>> {
    json(backend, move |b| -> Result<Vec<Value>> {
        let found = auto::test(b, &rule)?.into_iter().map(|candidate| {
            let skipped = match candidate.verdict {
                Verdict::Grab(_) => None,
                Verdict::Skip(why) => Some(why),
            };
            json!({
                "name": candidate.result.name,
                "size": candidate.result.size,
                "seeders": candidate.result.seeders,
                "episode": candidate.result.episode_number,
                "group": candidate.result.release_group,
                "resolution": candidate.result.resolution,
                "skipped": skipped,
            })
        });
        Ok(found.collect())
    })
    .await
}
