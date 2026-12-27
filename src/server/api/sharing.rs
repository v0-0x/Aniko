//! The other computers and TVs at home. What they get from this one is only
//! decided at this computer; everyone sees who's there, and can wake one up.

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::routing::{delete, get, post};
use axum::{Extension, Json, Router};
use serde::Deserialize;
use serde_json::{Value, json};

use super::Of;
use super::cards::Cards;
use crate::backend::Backend;
use crate::server::guard::Caller;
use crate::server::reply::{Answer, json, only_here};
use crate::share::{Controls, Device, GENRES, Grant, Note, Pin, Question, Rules, Watched};
use crate::util::Result;

pub fn routes() -> Router<Arc<Backend>> {
    Router::new()
        .route("/api/sharing", get(show))
        .route("/api/sharing/notes", get(notes))
        .route("/api/sharing/hubs", get(hubs))
        .route("/api/sharing/refresh", post(refresh))
        .route("/api/sharing/sync", post(sync))
        .route("/api/sharing/unlock", post(unlock))
        .route("/api/sharing/connect", post(connect))
        .route("/api/sharing/devices/{id}", post(grant).delete(forget))
        .route("/api/sharing/devices/{id}/answer", post(answer))
        .route("/api/sharing/devices/{id}/note", delete(put_note_away))
        .route("/api/sharing/devices/{id}/wake", post(wake))
        .route("/api/sharing/devices/{id}/account", post(use_account))
        .route("/api/sharing/devices/{id}/send", post(send_everything))
        .route("/api/sharing/devices/{id}/login", post(give_login))
        .route(
            "/api/sharing/devices/{id}/rules",
            get(rules).post(set_rules),
        )
}

// --- who's there ----------------------------------------------------------------

fn describe(device: &Device) -> Value {
    let mut described = json!(device);
    described["facts"] = device.facts().into();
    described["versionNote"] = device.version_note().into();
    described
}

fn describe_controls(controls: &Controls) -> Value {
    json!({
        "from": controls.from,
        "about": controls.rules.in_words(),
        "hasPin": controls.has_pin,
    })
}

async fn show(State(backend): Of) -> Answer<Json<Value>> {
    json(backend, |b| {
        let sharing = &b.sharing;
        let synced = sharing.lists_synced();
        Ok(json!({
            "isOn": sharing.is_on(),
            "isFindable": sharing.is_findable(),
            "name": sharing.name(b),
            "addresses": sharing.addresses(b),
            "isKeptAwake": sharing.is_kept_awake(),
            "downloadTo": b.settings().sharing.download_to,
            "isLoggedIn": b.account() != 0,
            "listsSynced": synced.map(|(at, with)| json!({"at": at, "with": with})),
            "controls": sharing.controls().as_ref().map(describe_controls),
            "devices": sharing.devices(b).iter().map(describe).collect::<Vec<_>>(),
        }))
    })
    .await
}

/// What Home says about some of them. What's to be decided is only asked at
/// this computer.
async fn notes(State(backend): Of, Extension(caller): Extension<Caller>) -> Answer<Json<Value>> {
    json(backend, move |b| {
        let notes = b.sharing.notes(b, &b.sharing.devices(b));
        let notes = notes.iter();
        let notes = notes.filter(|(_, note)| caller.is_here() || *note == Note::Asleep);
        let notes = notes.map(|(device, note)| {
            let (title, text) = note.text(device);
            json!({
                "id": device.id,
                "name": device.name,
                "title": title,
                "text": text,
                "isTv": device.platform == "android",
                "canWake": *note == Note::Asleep && device.can_wake && !device.is_waking,
                "question": match note {
                    Note::Asks(question) => Some(question),
                    _ => None,
                },
                "isVersion": matches!(note, Note::Differs(_)),
            })
        });
        Ok(notes.collect())
    })
    .await
}

/// The servers this computer uses, and how they do.
async fn hubs(State(backend): Of) -> Answer<Json<Value>> {
    json(backend, |b| {
        let hubs = b.sharing.hubs(b);
        let hubs = hubs.iter().map(|hub| {
            let status = hub.status.as_ref();
            let disks = status.and_then(|s| s.system.disks.as_deref());
            let disks = disks.unwrap_or_default().iter().map(|disk| {
                json!({
                    "path": disk.path,
                    "free": disk.free,
                    "total": disk.total,
                    "used": disk.used(),
                })
            });
            let name = status.map(|s| &s.name).filter(|name| !name.is_empty());
            json!({
                "name": name.unwrap_or(&hub.name),
                "isOnline": hub.is_online,
                "version": status.map(|s| &s.version),
                "computer": status.map(|s| s.computer()),
                "tiles": status.map(|s| s.tiles()),
                "disks": disks.collect::<Vec<_>>(),
            })
        });
        Ok(hubs.collect())
    })
    .await
}

async fn refresh(State(backend): Of) -> Json<()> {
    backend.sharing.refresh();
    Json(())
}

/// Brings what was watched on the others here, and the other way. Says how
/// that went.
async fn sync(State(backend): Of) -> Answer<Json<String>> {
    json(backend, |b| {
        let synced = b.sharing.sync_now(b)?;
        b.sync_list();
        Ok(synced.describe())
    })
    .await
}

async fn wake(State(backend): Of, Path(id): Path<String>) -> Answer<Json<()>> {
    json(backend, move |b| b.sharing.wake(b, &id)).await
}

#[derive(Deserialize)]
struct Given {
    pin: String,
}

/// Lifts the parental controls on this computer.
async fn unlock(State(backend): Of, Json(given): Json<Given>) -> Answer<Json<()>> {
    json(backend, move |b| b.sharing.lift_rules(b, &given.pin)).await
}

// --- what they get, and what's used of theirs --------------------------------------

/// Does something with a device that only someone here may.
async fn decide(
    backend: Arc<Backend>,
    caller: Caller,
    act: impl FnOnce(&Arc<Backend>) -> Result<()> + Send + 'static,
) -> Answer<Json<()>> {
    only_here(caller)?;
    json(backend, act).await
}

#[derive(Deserialize)]
struct Place {
    address: String,
}

/// Adds one by its address, and says what it's called.
async fn connect(
    State(backend): Of,
    Extension(caller): Extension<Caller>,
    Json(place): Json<Place>,
) -> Answer<Json<String>> {
    only_here(caller)?;
    json(backend, move |b| b.sharing.connect(b, &place.address)).await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Gift {
    what: Grant,
    is_given: bool,
}

async fn grant(
    State(backend): Of,
    Extension(caller): Extension<Caller>,
    Path(id): Path<String>,
    Json(gift): Json<Gift>,
) -> Answer<Json<()>> {
    let give = move |b: &Arc<Backend>| b.sharing.grant(b, &id, gift.what, gift.is_given);
    decide(backend, caller, give).await
}

async fn forget(
    State(backend): Of,
    Extension(caller): Extension<Caller>,
    Path(id): Path<String>,
) -> Answer<Json<()>> {
    let forget = move |b: &Arc<Backend>| {
        b.sharing.forget(b, &id);
        Ok(())
    };
    decide(backend, caller, forget).await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Said {
    question: Question,
    is_yes: bool,
}

async fn answer(
    State(backend): Of,
    Extension(caller): Extension<Caller>,
    Path(id): Path<String>,
    Json(said): Json<Said>,
) -> Answer<Json<Option<String>>> {
    only_here(caller)?;
    json(backend, move |b| {
        b.sharing.answer(b, &id, said.question, said.is_yes)
    })
    .await
}

async fn put_note_away(
    State(backend): Of,
    Extension(caller): Extension<Caller>,
    Path(id): Path<String>,
) -> Answer<Json<()>> {
    decide(backend, caller, move |b| b.sharing.put_note_away(b, &id)).await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Use {
    is_used: bool,
}

/// Uses the AniList account a device shares, or stops that.
async fn use_account(
    State(backend): Of,
    Extension(caller): Extension<Caller>,
    Path(id): Path<String>,
    Json(wanted): Json<Use>,
) -> Answer<Json<()>> {
    let change = move |b: &Arc<Backend>| {
        if wanted.is_used {
            return b.sharing.use_account_of(b, &id);
        }
        let devices = b.sharing.devices(b);
        if devices.iter().any(|d| d.id == id && d.is_account_used) {
            b.logout();
        }
        Ok(())
    };
    decide(backend, caller, change).await
}

/// Gives a hub what this computer has, and says what that was.
async fn send_everything(
    State(backend): Of,
    Extension(caller): Extension<Caller>,
    Path(id): Path<String>,
) -> Answer<Json<String>> {
    only_here(caller)?;
    json(backend, move |b| b.sharing.send_everything(b, &id)).await
}

async fn give_login(
    State(backend): Of,
    Extension(caller): Extension<Caller>,
    Path(id): Path<String>,
) -> Answer<Json<()>> {
    decide(backend, caller, move |b| b.sharing.give_login(b, &id)).await
}

// --- parental controls ----------------------------------------------------------------

async fn rules(
    State(backend): Of,
    Extension(caller): Extension<Caller>,
    Path(id): Path<String>,
) -> Answer<Json<Value>> {
    only_here(caller)?;
    json(backend, move |b| {
        let (rules, known) = (b.sharing.rules_of(&id), b.sharing.look_up(b, &id)?);
        let cards = Cards::new(b);
        let media = known.media.iter();
        let media = media.map(|(id, media)| (id.to_string(), cards.of(media)));
        let watched = known.watched.iter().map(|watched| {
            json!({
                "id": watched.media_id,
                "episode": watched.episode,
                "at": watched.at,
                "from": watched.how(),
                "share": share(watched),
            })
        });
        Ok(json!({
            "isOn": rules.is_active(),
            "hasPin": !rules.pin.is_empty(),
            // What's kept of the PIN is nothing for a page.
            "rules": Rules { pin: String::new(), ..rules },
            "genres": GENRES,
            "media": media.collect::<serde_json::Map<_, _>>(),
            "watched": watched.collect::<Vec<_>>(),
        }))
    })
    .await
}

/// How much of an episode was watched, of 1.
fn share(watched: &Watched) -> f64 {
    if watched.duration > 0.0 {
        (watched.position / watched.duration).clamp(0.0, 1.0)
    } else {
        0.0
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct NewRules {
    rules: Rules,
    /// A new PIN; the one there is stays without one.
    #[serde(default)]
    pin: String,
    #[serde(default)]
    removes_pin: bool,
}

impl NewRules {
    fn pin(&self) -> Pin {
        match self.pin.trim() {
            _ if self.removes_pin => Pin::Remove,
            "" => Pin::Keep,
            pin => Pin::New(pin.to_owned()),
        }
    }
}

async fn set_rules(
    State(backend): Of,
    Extension(caller): Extension<Caller>,
    Path(id): Path<String>,
    Json(new): Json<NewRules>,
) -> Answer<Json<()>> {
    let pin = new.pin();
    let set = move |b: &Arc<Backend>| b.sharing.set_rules(b, &id, new.rules, &pin);
    decide(backend, caller, set).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_to_do_with_the_pin() {
        let pin = |body: Value| serde_json::from_value::<NewRules>(body).unwrap().pin();
        assert_eq!(pin(json!({"rules": {}})), Pin::Keep);
        assert_eq!(
            pin(json!({"rules": {}, "pin": " 1234 "})),
            Pin::New("1234".to_owned())
        );
        let removed = json!({"rules": {}, "pin": "1234", "removesPin": true});
        assert_eq!(pin(removed), Pin::Remove);
    }
}
