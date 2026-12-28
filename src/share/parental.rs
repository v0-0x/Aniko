//! Parental controls between two computers: one that shares its library sets
//! what another may watch, and is told what that one watched. They stay on
//! there, also away from home, until they're lifted: here, or there with a
//! PIN.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::time::{Duration, Instant};

use rusqlite::params;
use serde::{Deserialize, Serialize};

use super::call::{Call, Target};
use super::peers::Peer;
use super::rules::{Reason, Rules, hash_pin};
use super::{Sharing, lock};
use crate::anilist::{Media, MediaId};
use crate::backend::Backend;
use crate::db::Db;
use crate::history::Entry;
use crate::util::{Error, Result, unix_now};

const KEY: &str = "parental:received";

/// How many a device may tell of at once, and how many are kept of each.
const MAX_TOLD: usize = 500;
const KEEP: i64 = 3000;

/// What a computer that set rules here is still to be told is kept like what
/// a device watched, as that of this and its id.
const UNSENT: &str = "to:";

/// How much of what a device watched is shown.
const MOST_WATCHED: i64 = 200;

/// After this many wrong PINs none is taken for a while.
const MAX_WRONG: usize = 5;
const WRONG_FOR: Duration = Duration::from_secs(5 * 60);

/// The rules another computer set for this one.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Given {
    name: String,
    rules: Rules,
}

/// Those of every computer that set some, by its id.
#[derive(Default)]
pub struct Received {
    all: BTreeMap<String, Given>,
    wrong_pins: Vec<Instant>,
}

/// The parental controls that are on here.
#[derive(Debug, Clone, PartialEq)]
pub struct Controls {
    pub rules: Rules,
    /// Who set them.
    pub from: Vec<String>,
    /// There's a PIN that lifts them.
    pub has_pin: bool,
}

impl Received {
    pub fn load(db: &Db) -> Self {
        Self {
            all: db.get_kv(KEY).unwrap_or_default(),
            wrong_pins: Vec::new(),
        }
    }

    fn save(&self, db: &Db) {
        if let Err(e) = db.set_kv(KEY, &self.all) {
            crate::log!("parental controls: {e}");
        }
    }

    fn controls(&self) -> Option<Controls> {
        Some(Controls {
            rules: Rules::merged(self.all.values().map(|given| &given.rules))?,
            from: self.all.values().map(|given| given.name.clone()).collect(),
            has_pin: self.all.values().any(|given| !given.rules.pin.is_empty()),
        })
    }

    /// Takes the rules a computer has for this one now. Says whether they
    /// changed.
    fn take(&mut self, id: &str, name: &str, rules: Option<Rules>) -> bool {
        let known = self.all.get(id);
        let Some(rules) = rules.filter(Rules::is_active) else {
            return self.all.remove(id).is_some();
        };
        if known.is_some_and(|k| k.rules.set_at == rules.set_at && k.name == name) {
            return false;
        }
        let given = Given {
            name: name.to_owned(),
            rules: rules.clean(),
        };
        self.all.insert(id.to_owned(), given);
        true
    }

    fn lift(&mut self, pin: &str, now: Instant) -> Result<()> {
        self.wrong_pins
            .retain(|at| now.duration_since(*at) < WRONG_FOR);
        if self.wrong_pins.len() >= MAX_WRONG {
            return Err(Error::new(
                "Too many wrong PINs. Try again in a few minutes.",
            ));
        }
        let before = self.all.len();
        self.all.retain(|_, given| !given.rules.is_pin(pin));
        if self.all.len() == before {
            self.wrong_pins.push(now);
            return Err(Error::new("That isn't the PIN."));
        }
        self.wrong_pins.clear();
        Ok(())
    }
}

/// An episode a device with parental controls watched, as it told.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Watched {
    pub media_id: MediaId,
    pub episode: i32,
    pub position: f64,
    pub duration: f64,
    pub source: String,
    /// When, in seconds.
    pub at: i64,
}

impl From<Entry> for Watched {
    fn from(entry: Entry) -> Self {
        Self {
            media_id: entry.media_id,
            episode: entry.episode,
            position: entry.position,
            duration: entry.duration,
            source: entry.source,
            at: entry.updated_at,
        }
    }
}

impl Watched {
    /// How it was watched.
    pub fn how(&self) -> &'static str {
        match self.source.as_str() {
            "local" => "From a library",
            "torrent" => "Torrent",
            _ => "Streamed",
        }
    }
}

/// What's known of the anime of the lists, and what the device watched.
pub struct Known {
    pub media: HashMap<MediaId, Arc<Media>>,
    pub watched: Vec<Watched>,
}

/// Keeps what a device says it watched.
pub fn keep_watched(db: &Db, device: &str, all: Vec<Watched>) -> Result<()> {
    let latest = unix_now() + 24 * 3600;
    let is_possible = |w: &Watched| {
        w.media_id > 0 && w.episode >= 0 && w.at > 0 && w.at <= latest && w.source.len() <= 16
    };
    let mut conn = db.conn();
    let tx = conn.transaction()?;
    for w in all.into_iter().take(MAX_TOLD).filter(is_possible) {
        tx.prepare_cached(
            "INSERT INTO parental_watched(device, media_id, episode, position, duration, source, at)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(device, media_id, episode) DO UPDATE SET
                 position = excluded.position, duration = excluded.duration,
                 source = excluded.source, at = excluded.at
             WHERE excluded.at >= parental_watched.at",
        )?
        .execute(params![
            device, w.media_id, w.episode, w.position, w.duration, w.source, w.at
        ])?;
    }
    tx.execute(
        "DELETE FROM parental_watched WHERE device = ?1 AND rowid NOT IN
             (SELECT rowid FROM parental_watched WHERE device = ?1 ORDER BY at DESC LIMIT ?2)",
        params![device, KEEP],
    )?;
    tx.commit()?;
    Ok(())
}

/// What a device watched, the latest first.
fn watched_by(db: &Db, device: &str, limit: i64) -> Result<Vec<Watched>> {
    let conn = db.conn();
    let mut stmt = conn.prepare_cached(
        "SELECT media_id, episode, position, duration, source, at
         FROM parental_watched WHERE device = ?1 ORDER BY at DESC LIMIT ?2",
    )?;
    let rows = stmt.query_map(params![device, limit], |row| {
        Ok(Watched {
            media_id: row.get(0)?,
            episode: row.get(1)?,
            position: row.get(2)?,
            duration: row.get(3)?,
            source: row.get(4)?,
            at: row.get(5)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// What a host is still to be told, the oldest first.
fn unsent(db: &Db, host: &str) -> Result<Vec<Watched>> {
    let mut all = watched_by(db, &format!("{UNSENT}{host}"), KEEP)?;
    all.reverse();
    all.truncate(MAX_TOLD);
    Ok(all)
}

/// Forgets what a host was told by now, but not what was watched since.
fn forget_sent(db: &Db, host: &str, sent: &[Watched]) -> Result<()> {
    let mut conn = db.conn();
    let tx = conn.transaction()?;
    for w in sent {
        tx.prepare_cached(
            "DELETE FROM parental_watched
             WHERE device = ?1 AND media_id = ?2 AND episode = ?3 AND at = ?4 AND position = ?5",
        )?
        .execute(params![
            format!("{UNSENT}{host}"),
            w.media_id,
            w.episode,
            w.at,
            w.position
        ])?;
    }
    tx.commit()?;
    Ok(())
}

/// What to do with the PIN of a device's rules when they're set again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pin {
    Keep,
    Remove,
    New(String),
}

impl Sharing {
    // --- for another -----------------------------------------------------------

    /// Sets what a device this computer shares with may watch.
    pub fn set_rules(&self, b: &Backend, id: &str, rules: Rules, pin: &Pin) -> Result<()> {
        let mut peers = lock(&self.peers);
        let peer = peers
            .get_mut(id)
            .filter(|peer| peer.known.allowed)
            .ok_or_else(|| {
                Error::new("Share your library with it first: its parental controls go with it.")
            })?;
        let known = peer.known.rules.take().unwrap_or_default().pin;
        let rules = Rules {
            pin: match pin {
                Pin::Keep => known,
                Pin::Remove => String::new(),
                Pin::New(pin) => hash_pin(pin)?,
            },
            set_at: unix_now() * 1000,
            ..rules.clean()
        };
        peer.known.rules = rules.is_active().then_some(rules);
        peers.save(&b.db);
        drop(peers);
        // It asks for them now, not in half a minute.
        self.tell_to_ask(b, id);
        Ok(())
    }

    /// What a device may watch.
    pub fn rules_of(&self, id: &str) -> Rules {
        let peers = lock(&self.peers);
        let rules = peers.get(id).and_then(|peer| peer.known.rules.clone());
        rules.unwrap_or_default()
    }

    /// The anime of a device's rules, and what it watched.
    pub fn look_up(&self, b: &Backend, device: &str) -> Result<Known> {
        let watched = watched_by(&b.db, device, MOST_WATCHED)?;
        let rules = self.rules_of(device);
        let mut ids = [rules.allowed, rules.blocked].concat();
        ids.extend(watched.iter().map(|w| w.media_id));
        ids.sort_unstable();
        ids.dedup();
        Ok(Known {
            media: b.anilist.media_batch(&ids),
            watched,
        })
    }

    // --- for this computer -------------------------------------------------------

    /// The parental controls on this computer: the strictest of everyone's.
    pub fn controls(&self) -> Option<Controls> {
        lock(&self.received).controls()
    }

    /// Takes the rules a computer says it has for this one.
    pub(super) fn take_rules(&self, b: &Backend, peer: (&str, &str), rules: Option<Rules>) {
        let mut received = lock(&self.received);
        if !received.take(peer.0, peer.1, rules) {
            return;
        }
        received.save(&b.db);
        drop(received);
        self.follow_rules(b);
    }

    /// Lifts the rules whose PIN this is. They're back when who set them says
    /// so again.
    pub fn lift_rules(&self, b: &Backend, pin: &str) -> Result<()> {
        let mut received = lock(&self.received);
        let lifted = received.lift(pin.trim(), Instant::now());
        if lifted.is_ok() {
            received.save(&b.db);
        }
        drop(received);
        if lifted.is_err() {
            // Trying them all takes a while.
            std::thread::sleep(Duration::from_secs(1));
        }
        lifted?;
        self.follow_rules(b);
        Ok(())
    }

    /// Hides what the rules on this computer keep away, everywhere.
    pub fn follow_rules(&self, b: &Backend) {
        b.anilist.follow_rules(self.controls().map(|c| c.rules));
        b.reload_files();
    }

    /// Why an anime can't be watched here, if it can't.
    pub fn refusal(&self, b: &Backend, id: MediaId) -> Option<Reason> {
        let rules = self.controls()?.rules;
        b.anilist.blocked(&rules, &[id]).remove(&id)
    }

    /// Keeps what was watched for those who set rules here, until they know.
    pub(super) fn keep_unsent(&self, b: &Backend, watched: HashMap<(MediaId, i32), Watched>) {
        let watched: Vec<Watched> = watched.into_values().collect();
        for id in lock(&self.received).all.keys() {
            for part in watched.chunks(MAX_TOLD) {
                if let Err(e) = keep_watched(&b.db, &format!("{UNSENT}{id}"), part.to_vec()) {
                    crate::log!("parental controls: {e}");
                }
            }
        }
    }

    /// Tells who set rules here what was watched.
    pub(super) fn tell_watched(&self, b: &Backend, watched: HashMap<(MediaId, i32), Watched>) {
        self.keep_unsent(b, watched);
        let hosts: Vec<String> = lock(&self.received).all.keys().cloned().collect();
        for id in hosts {
            if let Ok(target) = self.target_if(&id, |peer: &Peer| peer.known.shares)
                && let Err(e) = self.tell_unsent(b, &target)
            {
                // It's told once it answers again.
                crate::log!("parental controls: {e}");
            }
        }
    }

    /// Tells one of them what it doesn't know yet.
    pub(super) fn tell_unsent(&self, b: &Backend, host: &Target) -> Result<()> {
        loop {
            let watched = unsent(&b.db, &host.id)?;
            if watched.is_empty() {
                return Ok(());
            }
            Call::post("/api/peer/parental/watched", &watched).ask(b, host)?;
            forget_sent(&b.db, &host.id, &watched)?;
        }
    }

    pub(super) fn has_rules(&self) -> bool {
        !lock(&self.received).all.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rules(set_at: i64, pin: &str) -> Rules {
        Rules {
            no_adult: true,
            pin: hash_pin(pin).unwrap(),
            set_at,
            ..Rules::default()
        }
    }

    #[test]
    fn takes_and_lifts_rules() {
        let mut received = Received::default();
        assert!(received.take("a", "Desktop", Some(rules(1, "1234"))));
        assert!(!received.take("a", "Desktop", Some(rules(1, "1234"))));
        assert!(received.take("b", "Hub", Some(rules(2, "9999"))));
        let controls = received.controls().unwrap();
        assert_eq!(controls.from, ["Desktop", "Hub"]);
        assert!(controls.has_pin && controls.rules.no_adult);

        let now = Instant::now();
        assert!(received.lift("1234", now).is_ok());
        assert_eq!(received.controls().unwrap().from, ["Hub"]);
        assert!(received.take("b", "Hub", None));
        assert_eq!(received.controls(), None);
    }

    #[test]
    fn doesnt_take_every_pin() {
        let mut received = Received::default();
        received.take("a", "Desktop", Some(rules(1, "1234")));
        let now = Instant::now();
        for _ in 0..MAX_WRONG {
            assert!(received.lift("0000", now).is_err());
        }
        assert!(received.lift("1234", now).is_err());
        assert!(received.lift("1234", now + WRONG_FOR).is_ok());
    }

    #[test]
    fn keeps_what_was_watched() {
        let db = Db::in_memory();
        let watched = |episode, position, at| Watched {
            media_id: 1,
            episode,
            position,
            duration: 100.0,
            source: "local".into(),
            at,
        };
        let told = vec![watched(1, 10.0, 5), watched(2, 20.0, 6), watched(3, 0.0, 0)];
        keep_watched(&db, "tv", told).unwrap();
        keep_watched(&db, "tv", vec![watched(1, 5.0, 4), watched(2, 90.0, 9)]).unwrap();
        let kept = watched_by(&db, "tv", 10).unwrap();
        assert_eq!(kept, [watched(2, 90.0, 9), watched(1, 10.0, 5)]);
        assert!(watched_by(&db, "other", 10).unwrap().is_empty());

        // What a host is still to be told goes once it knows, unless there's
        // news of it.
        let to = format!("{UNSENT}desk");
        keep_watched(&db, &to, vec![watched(1, 10.0, 5), watched(2, 20.0, 6)]).unwrap();
        let sent = unsent(&db, "desk").unwrap();
        assert_eq!(sent, [watched(1, 10.0, 5), watched(2, 20.0, 6)]);
        keep_watched(&db, &to, vec![watched(2, 50.0, 6)]).unwrap();
        forget_sent(&db, "desk", &sent).unwrap();
        assert_eq!(unsent(&db, "desk").unwrap(), [watched(2, 50.0, 6)]);
    }
}
