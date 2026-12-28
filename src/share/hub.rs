//! Using a hub, a server at home that everyone's Aniko or Sabiko shares: it
//! keeps the settings and lists of an account in step between its devices,
//! and hands its AniList login to those that may have it.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, State};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::account::Sealed;
use super::ask::Hello;
use super::call::{Call, SHORTLY, Target};
use super::caller::{Answer, Paired, Refused, work};
use super::lists::Blob;
use super::peers::{MAX_FAILS, Peer};
use super::prefs::{self, Prefs};
use super::routes::read;
use super::sync::BATCH;
use super::{Sharing, lock};
use crate::backend::Backend;
use crate::removed::Kept;
use crate::util::format::count;
use crate::util::{Error, Result, unix_now};

const PREFS: &str = "/api/peer/hub/prefs";
const HISTORY: &str = "/api/peer/history";

/// How long changes are gathered before they're sent.
const GATHER: Duration = Duration::from_secs(2);

/// How long a large list may take.
const PATIENCE: Duration = Duration::from_secs(60);

/// What was sent to hubs, and what's to be looked at.
#[derive(Default)]
pub struct Following {
    /// The state of things that was looked at last.
    revision: u64,
    /// When something changed since.
    changed: Option<Instant>,
    /// Up to when each kind of list was sent.
    sent: HashMap<Kept, i64>,
    /// When the lists were last in step, and with whom.
    synced: Option<(i64, String)>,
}

/// How a hub's computer is.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Status {
    pub name: String,
    pub version: String,
    pub system: System,
    /// What it converts videos with.
    pub encoder: String,
    pub streams: usize,
    pub converting: usize,
    pub downloads: usize,
    pub files: usize,
    pub anime: usize,
    pub size: i64,
    pub scanning: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct System {
    pub model: String,
    pub hostname: String,
    pub cores: usize,
    /// In percent.
    pub cpu: f64,
    pub load: f64,
    pub mem_total: i64,
    pub mem_used: i64,
    /// In degrees; 0 when it isn't known.
    pub temp: f64,
    /// It's too hot, or has too little power, to go at full speed.
    pub throttled: bool,
    /// In seconds.
    pub uptime: i64,
    pub disks: Option<Vec<Disk>>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Disk {
    pub path: String,
    pub total: i64,
    pub free: i64,
}

/// A hub as its page shows it.
#[derive(Debug, Clone)]
pub struct Hub {
    pub id: String,
    pub name: String,
    pub is_online: bool,
    pub status: Option<Status>,
}

// --- what a hub sends ----------------------------------------------------------

/// Settings that were changed on another device of the account.
pub async fn take_prefs(
    State(b): State<Arc<Backend>>,
    Paired(caller): Paired,
    body: Bytes,
) -> Answer<Json<Value>> {
    work(b, move |b| {
        let prefs: Prefs = read(&body, 128 << 10)?;
        if !caller.is_same_user(b) {
            let why = "not logged into the same AniList account";
            return Err(Refused::forbidden(why));
        }
        if b.sharing.is_hub(&caller.id) && b.settings().sharing.sync_prefs {
            b.sharing.apply_prefs(b, &prefs)?;
        }
        Ok(Json(Value::Null))
    })
    .await
}

/// Lists that were changed on another device of the account.
pub async fn take_blob(
    State(b): State<Arc<Backend>>,
    Paired(caller): Paired,
    Path(kind): Path<String>,
    body: Bytes,
) -> Answer<Json<Value>> {
    work(b, move |b| {
        let blob: Blob = read(&body, 1 << 20)?;
        let kind = Kept::ALL.into_iter().find(|k| k.name() == kind);
        let kind = kind.ok_or_else(|| Refused::missing("there are no such lists"))?;
        let is_wanted = b.sharing.is_hub(&caller.id) && b.settings().sharing.sync_lists;
        let is_nobodys = caller.user == 0 && b.account() == 0;
        if is_wanted && (is_nobodys || caller.is_same_user(b)) {
            blob.apply(b, kind)?;
            b.sharing.note_synced(&caller.name);
        }
        Ok(Json(Value::Null))
    })
    .await
}

// --- keeping in step --------------------------------------------------------------

impl Sharing {
    /// Whether it's a hub this computer uses.
    fn is_hub(&self, id: &str) -> bool {
        let peers = lock(&self.peers);
        peers
            .get(id)
            .is_some_and(|peer| peer.is_hub() && peer.known.shares)
    }

    fn note_synced(&self, with: &str) {
        lock(&self.following).synced = Some((unix_now(), with.to_owned()));
    }

    /// When the lists were last in step with a hub, and which.
    pub fn lists_synced(&self) -> Option<(i64, String)> {
        lock(&self.following).synced.clone()
    }

    fn apply_prefs(&self, b: &Arc<Backend>, prefs: &Prefs) -> Result<()> {
        let _held = lock(&self.applying);
        let mut result = Ok(());
        b.change_settings(|settings| match prefs::take(&b.db, settings, prefs) {
            Ok(Some(taken)) => *settings = taken,
            Ok(None) => {}
            Err(e) => result = Err(e),
        });
        result
    }

    /// Follows what a hub says of the account's settings and lists.
    pub(super) fn follow_hub(&self, b: &Arc<Backend>, hub: &Target, hello: &Hello) {
        let is_right = hello.user == b.account() && (hello.user == 0 || self.is_own(&hub.id));
        if !hello.shares || !self.is_hub(&hub.id) || !is_right {
            return;
        }
        let settings = b.settings();
        if settings.sharing.sync_prefs
            && hello.user > 0
            && let Err(e) = self.sync_prefs(b, hub, hello.prefs_at)
        {
            crate::log!("sharing: the settings: {e}");
        }
        if settings.sharing.sync_lists {
            match self.sync_lists(b, hub, hello.blobs_at.as_ref()) {
                Ok(()) => self.note_synced(&hub.name),
                Err(e) => crate::log!("sharing: the lists: {e}"),
            }
        }
    }

    /// The newer of the two wins.
    fn sync_prefs(&self, b: &Arc<Backend>, hub: &Target, there: i64) -> Result<()> {
        let mut own = prefs::told(&b.db, &b.settings());
        if there > own.updated_at {
            let prefs: Prefs = Call::get(PREFS).json(b, hub)?;
            return self.apply_prefs(b, &prefs);
        }
        if own.updated_at == 0 {
            // Nobody changed any: the account starts with those here.
            own.updated_at = unix_now() * 1000;
        } else if own.updated_at == there {
            return Ok(());
        }
        Call::post(PREFS, &own).ask(b, hub)?;
        Ok(())
    }

    fn sync_lists(
        &self,
        b: &Backend,
        hub: &Target,
        there: Option<&HashMap<String, i64>>,
    ) -> Result<()> {
        for kind in Kept::ALL {
            let at = match there {
                Some(there) => match there.get(kind.name()) {
                    Some(at) => *at,
                    // An older hub, which doesn't keep these.
                    None => continue,
                },
                None => 0,
            };
            let own = Blob::own(b, kind)?;
            if own.updated_at > at && !own.items.is_empty() {
                self.send_list(b, hub, kind, &own)?;
            } else if at > own.updated_at {
                let path = format!("/api/peer/hub/blobs/{}", kind.name());
                let blob: Blob = Call::get(&path).within(PATIENCE).json(b, hub)?;
                blob.apply(b, kind)?;
            }
        }
        Ok(())
    }

    /// Sends a kind of list, and takes what the hub made of it and its own.
    fn send_list(&self, b: &Backend, hub: &Target, kind: Kept, own: &Blob) -> Result<()> {
        let path = format!("/api/peer/hub/blobs/{}", kind.name());
        let call = Call::post(&path, own).within(PATIENCE);
        let merged: Blob = call.json(b, hub)?;
        merged.apply(b, kind)?;
        Ok(())
    }

    /// Notices what was changed here a moment ago, and sends it to the hubs.
    pub(super) fn follow_changes(&self, b: &Arc<Backend>, now: Instant) {
        {
            let mut following = lock(&self.following);
            let revision = b.revision();
            if following.revision != revision {
                following.revision = revision;
                following.changed = Some(now);
            }
            if following.changed.is_none_or(|at| now < at + GATHER) {
                return;
            }
            following.changed = None;
        }
        let b = Arc::clone(b);
        std::thread::spawn(move || {
            if let Err(e) = b.sharing.send_changes(&b) {
                crate::log!("sharing: {e}");
            }
        });
    }

    fn send_changes(&self, b: &Backend) -> Result<()> {
        let settings = b.settings();
        // Also without a hub: it's compared with one's later.
        let is_changed = {
            let _held = lock(&self.applying);
            prefs::note_change(&b.db, &b.settings(), unix_now() * 1000)?
        };
        let me = b.account();
        let hubs = self.targets(|peer| {
            peer.is_hub()
                && peer.known.shares
                && peer.known.user == me
                && (me == 0 || peer.is_own())
                && peer.fails < MAX_FAILS
        });
        for hub in &hubs {
            if is_changed && me > 0 && settings.sharing.sync_prefs {
                let own = prefs::told(&b.db, &settings);
                Call::post(PREFS, &own).within(SHORTLY).ask(b, hub)?;
            }
            if !settings.sharing.sync_lists {
                continue;
            }
            for kind in Kept::ALL {
                let own = Blob::own(b, kind)?;
                let sent = lock(&self.following).sent.get(&kind).copied();
                if sent.is_none_or(|sent| own.updated_at > sent) && !own.items.is_empty() {
                    self.send_list(b, hub, kind, &own)?;
                    lock(&self.following).sent.insert(kind, own.updated_at);
                    self.note_synced(&hub.name);
                }
            }
        }
        Ok(())
    }

    // --- what the user gives a hub ---------------------------------------------------

    fn hub(&self, id: &str) -> Result<Target> {
        let peers = lock(&self.peers);
        let peer = peers.known(id)?;
        if !peer.is_hub() {
            return Err(Error(format!("{} isn't a hub.", peer.name())));
        }
        if !peer.known.shares {
            return Err(Error(format!(
                "{} doesn't share its library with this computer yet: allow it on its dashboard.",
                peer.name()
            )));
        }
        Target::of(peer)
    }

    /// Gives a hub this computer's AniList login, for the devices that it
    /// lets use it.
    pub fn give_login(&self, b: &Backend, id: &str) -> Result<()> {
        let hub = self.hub(id)?;
        let token = b.anilist.token();
        let token = token.ok_or_else(|| Error::new("You aren't logged in to AniList."))?;
        let token = self
            .identity
            .seal(hub.key(), &hub.id, &self.identity.id, &token)?;
        Call::post("/api/peer/hub/account", &Sealed { token }).ask(b, &hub)?;
        // It keeps the account in step from now on.
        self.set_own(b, id);
        Ok(())
    }

    /// Gives a hub all that it can keep: the login, the settings and what was
    /// watched. Says what that was.
    pub fn send_everything(&self, b: &Backend, id: &str) -> Result<String> {
        let hub = self.hub(id)?;
        if b.account() == 0 {
            return Err(Error::new(
                "There's nothing to send: log in to AniList first.",
            ));
        }
        let of = |what: &'static str| move |e: Error| Error(format!("{what}: {e}"));
        self.give_login(b, id).map_err(of("The AniList login"))?;
        let own = Prefs {
            // From now: the hub takes them over the ones it has.
            updated_at: unix_now() * 1000,
            ..prefs::told(&b.db, &b.settings())
        };
        let sent = Call::post(PREFS, &own).ask(b, &hub);
        sent.map_err(of("The settings"))?;
        let mut done = vec![
            "the AniList login".to_owned(),
            "the theme and settings".to_owned(),
        ];
        let (mut after, mut positions) = (0, 0);
        loop {
            let entries = b.history.after(after, BATCH);
            let Some(last) = entries.last().map(|entry| entry.seq) else {
                break;
            };
            let sent = Call::post(HISTORY, &entries).within(PATIENCE).ask(b, &hub);
            sent.map_err(of("What you watched"))?;
            positions += entries.len();
            after = last;
        }
        if positions > 0 {
            done.push(count(positions, "watched position"));
        }
        let imported = json!({ "what": done });
        if let Err(e) = Call::post("/api/peer/hub/imported", &imported).ask(b, &hub) {
            crate::log!("sharing: {e}");
        }
        let last = done.pop().unwrap_or_default();
        Ok(format!(
            "Sent {} and {last} to {}",
            done.join(", "),
            hub.name
        ))
    }

    // --- how it is ------------------------------------------------------------------

    /// Whether there's a hub that's on.
    pub fn has_hub(&self) -> bool {
        let now = Instant::now();
        let is_on = |peer: &Peer| peer.is_hub() && peer.known.shares && peer.is_online(now);
        lock(&self.peers).iter().any(is_on)
    }

    /// The hubs this computer uses, and how they are.
    pub fn hubs(&self, b: &Backend) -> Vec<Hub> {
        let now = Instant::now();
        let hubs = {
            let peers = lock(&self.peers);
            let hubs = peers.iter().filter(|p| p.is_hub() && p.known.shares);
            hubs.map(|peer| {
                let hub = Hub {
                    id: peer.id.clone(),
                    name: peer.name().to_owned(),
                    is_online: peer.is_online(now),
                    status: None,
                };
                (hub, Target::of(peer).ok())
            })
            .collect::<Vec<_>>()
        };
        let mut hubs: Vec<Hub> = hubs
            .into_iter()
            .map(|(mut hub, target)| {
                if hub.is_online
                    && let Some(target) = target
                {
                    let call = Call::get("/api/peer/hub/status").within(SHORTLY);
                    let status = call.json(b, &target);
                    hub.status = status.inspect_err(|e| crate::log!("sharing: {e}")).ok();
                }
                hub
            })
            .collect();
        hubs.sort_by(|a, b| a.name.cmp(&b.name));
        hubs
    }
}
