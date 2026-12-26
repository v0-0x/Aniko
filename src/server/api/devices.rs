//! The other computers and TVs at home: what each gets from this one, and
//! what this one uses of theirs.

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::routing::{get, post};
use axum::{Extension, Json, Router};
use serde::Deserialize;
use serde_json::{Value, json};

use super::Of;
use crate::backend::Backend;
use crate::server::guard::Caller;
use crate::server::reply::{Answer, json, only_here};
use crate::share::{Device, Grant, Note, Question};
use crate::util::Result;
use crate::util::format::time_of_day;

pub fn routes() -> Router<Arc<Backend>> {
    Router::new()
        .route("/api/devices", get(devices))
        .route("/api/devices/notes", get(notes))
        .route("/api/devices/do", post(general))
        .route("/api/devices/{id}/do", post(with_one))
}

fn describe(device: &Device) -> Value {
    json!({
        "id": device.id,
        "name": device.name,
        "facts": device.facts(),
        "versionNote": device.version_note(),
        "isOnline": device.is_online,
        "isHub": device.is_hub,
        "isAllowed": device.is_allowed,
        "mayUseAccount": device.may_use_account,
        "mayDownload": device.may_download,
        "shares": device.shares,
        "offers": device.offers,
        "sharesAccount": device.shares && device.shares_account,
        "isAccountUsed": device.is_account_used,
        "takesDownloads": device.takes_downloads,
        "canWake": device.can_wake && !device.is_online && !device.is_waking,
        "isWaking": device.is_waking,
        // Where a hub is told to share with this one.
        "address": device.address,
    })
}

/// How far the lists are in step, on a home with a hub.
fn lists_note(b: &Backend) -> String {
    match b.sharing.lists_synced() {
        _ if !b.settings().sharing.sync_lists => {
            "Off, each device's list, watch order and playlists stay as they are.".to_owned()
        }
        Some((at, with)) => format!(
            "What you remove on one is removed on all. Last synced with {with} at {}.",
            time_of_day(at)
        ),
        None => "What you remove on one is removed on all. Not synced yet: waiting for the hub."
            .to_owned(),
    }
}

async fn devices(State(backend): Of, Extension(caller): Extension<Caller>) -> Answer<Json<Value>> {
    only_here(caller)?;
    json(backend, |b| {
        let sharing = &b.sharing;
        let is_on = b.settings().sharing.enabled;
        let devices = if is_on {
            sharing.devices(b)
        } else {
            Vec::new()
        };
        Ok(json!({
            "name": sharing.name(b),
            "addresses": sharing.addresses(b),
            "isFindable": sharing.is_findable(),
            "isKeptAwake": sharing.is_kept_awake(),
            "canSync": sharing.has_company(),
            "listsNote": lists_note(b),
            "controls": sharing.controls().map(|controls| json!({
                "from": controls.from,
                "text": controls.rules.describe(),
                "hasPin": controls.has_pin,
            })),
            "devices": devices.iter().map(describe).collect::<Vec<_>>(),
        }))
    })
    .await
}

/// What the start page says about them.
async fn notes(State(backend): Of, Extension(caller): Extension<Caller>) -> Answer<Json<Value>> {
    only_here(caller)?;
    json(backend, |b| {
        let notes = b.sharing.notes(b);
        let notes = notes.iter().map(|(device, note)| {
            let (title, text) = note.text(device);
            json!({
                "id": device.id,
                "title": title,
                "text": text,
                "isTv": device.platform == "android",
                "canWake": device.can_wake && !device.is_waking,
                "kind": match note {
                    Note::Asleep => "asleep",
                    Note::Asks(Question::Share) => "share",
                    Note::Asks(Question::Use) => "use",
                    Note::Differs(_) => "differs",
                },
            })
        });
        Ok(Value::Array(notes.collect()))
    })
    .await
}

#[derive(Deserialize)]
#[serde(tag = "what", rename_all = "camelCase")]
enum General {
    /// Asks all of them again.
    Refresh,
    Connect {
        address: String,
    },
    /// Gets and sends where one stopped watching.
    Sync,
    /// Takes away what's kept away from this computer.
    Lift {
        pin: String,
    },
}

/// Answers with what it did, if there's something to say.
async fn general(
    State(backend): Of,
    Extension(caller): Extension<Caller>,
    Json(wish): Json<General>,
) -> Answer<Json<Option<String>>> {
    only_here(caller)?;
    json(backend, move |b| {
        let sharing = &b.sharing;
        Ok(match wish {
            General::Refresh => {
                sharing.refresh();
                None
            }
            General::Connect { address } => {
                Some(format!("Found {}", sharing.connect(b, &address)?))
            }
            General::Sync => Some(sharing.sync_now(b)?.describe()),
            General::Lift { pin } => {
                sharing.lift_rules(b, &pin)?;
                Some("Parental controls lifted".to_owned())
            }
        })
    })
    .await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum Given {
    Library,
    Account,
    Downloads,
}

#[derive(Deserialize)]
#[serde(tag = "what", rename_all = "camelCase")]
enum Wish {
    Give {
        given: Given,
        #[serde(rename = "isOn")]
        is_on: bool,
    },
    /// Uses the library it offers.
    Use,
    /// What the start page asked about it.
    Answer {
        #[serde(rename = "isYes")]
        is_yes: bool,
    },
    PutAway,
    Wake,
    Forget,
    UseAccount,
    SendEverything,
    GiveLogin,
}

async fn with_one(
    State(backend): Of,
    Extension(caller): Extension<Caller>,
    Path(id): Path<String>,
    Json(wish): Json<Wish>,
) -> Answer<Json<Option<String>>> {
    only_here(caller)?;
    json(backend, move |b| do_with(b, &id, wish)).await
}

fn do_with(b: &Arc<Backend>, id: &str, wish: Wish) -> Result<Option<String>> {
    let sharing = &b.sharing;
    match wish {
        Wish::Give { given, is_on } => {
            let grant = match given {
                Given::Library => Grant::Library,
                Given::Account => Grant::Account,
                Given::Downloads => Grant::Downloads,
            };
            sharing.grant(b, id, grant, is_on)?;
        }
        Wish::Use => sharing.accept(b, id)?,
        Wish::Answer { is_yes } => return sharing.answer(b, id, is_yes),
        Wish::PutAway => sharing.put_away_note(b, id)?,
        Wish::Wake => sharing.wake(b, id)?,
        Wish::Forget => sharing.forget(b, id),
        Wish::UseAccount => {
            sharing.use_account_of(b, id)?;
            return Ok(Some("Using its AniList account".to_owned()));
        }
        Wish::SendEverything => return sharing.send_everything(b, id).map(Some),
        Wish::GiveLogin => {
            sharing.give_login(b, id)?;
            return Ok(Some("It has your AniList login".to_owned()));
        }
    }
    Ok(None)
}
