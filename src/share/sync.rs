//! Keeping what was watched in step with the others on the same AniList
//! account: an episode goes on wherever it was left.

use std::collections::HashMap;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use super::call::{Call, SHORTLY, Target};
use super::peers::{MAX_FAILS, Peer};
use super::{Sharing, lock};
use crate::anilist::MediaId;
use crate::backend::Backend;
use crate::history::Entry;
use crate::util::format::count;
use crate::util::{Error, Result};

const HISTORY: &str = "/api/peer/history";

/// How many go at once.
pub const BATCH: i64 = 5000;

/// How often at most one that came back is synced with by itself.
const SYNC_EVERY: Duration = Duration::from_secs(2 * 60);

/// What syncing with everyone did.
#[derive(Debug, Default)]
pub struct Synced {
    pub with: Vec<String>,
    /// Those it didn't work with, and why.
    pub not_with: Vec<String>,
    /// How many positions changed here.
    pub changed: usize,
}

impl Synced {
    pub fn describe(&self) -> String {
        let mut parts = Vec::new();
        if !self.with.is_empty() {
            let news = match self.changed {
                0 => "nothing new here".to_owned(),
                n => format!("{} new here", count(n, "position")),
            };
            parts.push(format!("Synced with {}: {news}.", self.with.join(", ")));
        }
        parts.extend(self.not_with.iter().cloned());
        parts.join(" ")
    }
}

impl Sharing {
    /// Sends what was watched here to those it can go on with there.
    pub(super) fn send_positions(&self, b: &Backend, positions: HashMap<(MediaId, i32), Entry>) {
        let me = b.account();
        if me == 0 {
            return;
        }
        let entries: Vec<Entry> = positions.into_values().collect();
        let is_right = |peer: &Peer| {
            peer.known.shares && peer.known.user == me && peer.is_own() && peer.fails < MAX_FAILS
        };
        let hosts = self.targets(is_right);
        thread::scope(|scope| {
            for host in &hosts {
                let entries = &entries;
                scope.spawn(move || {
                    let call = Call::post(HISTORY, entries).within(SHORTLY);
                    if let Err(e) = call.ask(b, host) {
                        // It's sent once that one answers again.
                        crate::log!("sharing: {e}");
                    }
                });
            }
        });
    }

    /// Takes what a host stored since the last time.
    pub(super) fn take_history(&self, b: &Arc<Backend>, host: &Target) {
        let after = lock(&self.peers)
            .get(&host.id)
            .map_or(0, |peer| peer.known.history_seq);
        let path = format!("{HISTORY}?after={after}");
        let Ok(entries) = Call::get(&path).json::<Vec<Entry>>(b, host) else {
            return;
        };
        let last = entries.iter().map(|e| e.seq).max().unwrap_or(0);
        self.merge(b, entries);
        let mut peers = lock(&self.peers);
        if let Some(peer) = peers.get_mut(&host.id)
            && last > peer.known.history_seq
        {
            peer.known.history_seq = last;
            peers.save(&b.db);
        }
    }

    /// Sends a host what was stored here since the last time: it may have
    /// been away, or it came from another.
    pub(super) fn send_missed(&self, b: &Backend, host: &Target) {
        let after = lock(&self.peers)
            .get(&host.id)
            .map_or(0, |peer| peer.known.pushed_seq);
        let entries = b.history.after(after, BATCH);
        let Some(last) = entries.last().map(|e| e.seq) else {
            return;
        };
        if let Err(e) = Call::post(HISTORY, &entries).ask(b, host) {
            crate::log!("sharing: {e}");
            return;
        }
        let mut peers = lock(&self.peers);
        if let Some(peer) = peers.get_mut(&host.id) {
            peer.known.pushed_seq = last;
            peers.save(&b.db);
        }
    }

    /// Takes positions from another one, and says how many are news here.
    pub fn merge(&self, b: &Arc<Backend>, entries: Vec<Entry>) -> usize {
        let taken = b.history.merge(entries).unwrap_or_else(|e| {
            crate::log!("history: {e}");
            Vec::new()
        });
        if taken.is_empty() {
            return 0;
        }
        b.changed();
        if taken.iter().any(Entry::is_finished) {
            // It's on the list too, which AniList has.
            b.run(|b| b.sync_list());
        }
        taken.len()
    }

    /// The names of those there are to sync with.
    pub fn company(&self) -> Vec<String> {
        if !self.is_on() {
            return Vec::new();
        }
        let peers = lock(&self.peers);
        let paired = peers.iter().filter(|peer| peer.is_paired());
        paired.map(|peer| peer.name().to_owned()).collect()
    }

    /// Takes the latest of everyone, and sends them this computer's.
    pub fn sync_now(&self, b: &Arc<Backend>) -> Result<Synced> {
        let me = b.account();
        if me == 0 {
            return Err(Error::new(
                "Log in to AniList first: what's watched is kept in step between devices on \
                 the same account.",
            ));
        }
        let mut synced = Synced::default();
        let mut with = Vec::new();
        {
            let peers = lock(&self.peers);
            for peer in peers.iter().filter(|peer| peer.is_paired()) {
                match (peer.cant_sync(me), Target::of(peer)) {
                    (None, Ok(target)) => with.push(target),
                    (Some(why), _) => synced.not_with.push(format!("{}: {why}.", peer.name())),
                    (None, Err(e)) => synced.not_with.push(e.0),
                }
            }
        }
        let results: Vec<Result<usize>> = thread::scope(|scope| {
            let started: Vec<_> = with
                .iter()
                .map(|target| scope.spawn(|| self.sync_with(b, target)))
                .collect();
            started
                .into_iter()
                .map(|t| {
                    t.join()
                        .unwrap_or_else(|_| Err(Error::new("It didn't work.")))
                })
                .collect()
        });
        for (target, result) in with.into_iter().zip(results) {
            match result {
                Ok(changed) => {
                    synced.changed += changed;
                    synced.with.push(target.name);
                }
                Err(e) => synced.not_with.push(e.0),
            }
        }
        synced.with.sort();
        synced.not_with.sort();
        Ok(synced)
    }

    fn sync_with(&self, b: &Arc<Backend>, target: &Target) -> Result<usize> {
        let latest = format!("{HISTORY}?latest=1");
        let theirs = Call::get(&latest).json::<Vec<Entry>>(b, target)?;
        Call::post(HISTORY, &b.history.latest(BATCH)).ask(b, target)?;
        Ok(self.merge(b, theirs))
    }

    /// Syncs with one that came back, unless that was done a moment ago.
    pub(super) fn sync_soon(&self, b: &Arc<Backend>, id: &str) {
        let me = b.account();
        if me == 0 || !b.settings().sharing.auto_sync {
            return;
        }
        let target = {
            let mut peers = lock(&self.peers);
            let now = Instant::now();
            let is_due = |peer: &Peer| {
                let is_recent = |at| now.duration_since(at) < SYNC_EVERY;
                peer.is_paired()
                    && peer.cant_sync(me).is_none()
                    && !peer.auto_synced.is_some_and(is_recent)
            };
            let Some(peer) = peers.get_mut(id).filter(|peer| is_due(peer)) else {
                return;
            };
            peer.auto_synced = Some(now);
            Target::of(peer)
        };
        let Ok(target) = target else { return };
        let b = Arc::clone(b);
        thread::spawn(move || {
            if let Err(e) = b.sharing.sync_with(&b, &target) {
                crate::log!("sharing: {e}");
            }
        });
    }
}
