//! Sharing the library with other computers and TVs at home, in the way
//! Aniko does: each says that it's there and finds the others. One that's
//! turned on here gets this library, and one that shares its own shows here
//! as if its files were on this computer.

mod account;
mod ask;
mod awake;
mod call;
mod caller;
mod devices;
mod discovery;
mod files;
mod helping;
mod hub;
mod identity;
mod json;
mod lists;
mod manga;
mod network;
mod notes;
mod parental;
mod peers;
mod playing;
mod prefs;
mod reception;
mod remote;
mod routes;
mod rules;
mod saving;
mod streaming;
mod sync;
mod tiles;
mod torrent_there;
mod upload;
mod video;

#[cfg(test)]
pub mod tests;

use std::collections::HashMap;
use std::env;
use std::mem;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::thread::{self, Thread};
use std::time::{Duration, Instant};

use crate::anilist::MediaId;
use crate::backend::Backend;
use crate::db::Db;
use crate::history::Entry;
use crate::library::{Host, LocalFile};
use crate::util::{Error, Result};

use call::Target;
use discovery::{Beacon, Discovery};
use identity::{Asker, Identity};
use parental::Received;
use peers::{Peer, Peers, clean_name};

pub use awake::{Awake, Sending};
pub use devices::{Device, Grant, Question};
pub use hub::{Hub, Status};
pub use manga::SharedPage;
pub use notes::Note;
pub use parental::{Controls, Known, Pin, Watched};
pub use playing::{Playable, RemoteFile};
pub use reception::Folders;
pub use remote::{EpisodesWish, OthersAniCli, OthersClient, TorrentsWish};
pub use routes::routes;
pub use rules::{GENRES, Reason, Rules, Subject};
pub use saving::Trouble;
pub use tiles::{Tile, size};
pub use upload::{Item, MANGA, Progress, Sent, find_items, find_manga};

/// The version others are told. Another program's than Aniko's, whose
/// versions it can't be compared to.
pub const VERSION: &str = concat!(env!("CARGO_PKG_VERSION"), "-sabiko");

/// What the others call this one, if it has no better name.
const NAME: &str = "SABIKO_DEVICE_NAME";

/// How often this computer says that it's there.
const ANNOUNCE_EVERY: Duration = Duration::from_secs(5);
/// After how many of those it looks for networks that came up since.
const JOIN_EVERY: u32 = 6;
/// How often it's looked at what there's to do.
const TICK: Duration = Duration::from_secs(2);
/// How long positions are gathered before they're sent on.
const GATHER: Duration = Duration::from_secs(2);
const GATHER_WATCHED: Duration = Duration::from_secs(5);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

pub struct Sharing {
    identity: Identity,
    peers: Mutex<Peers>,
    received: Mutex<Received>,
    account: Mutex<account::Used>,
    waiting: Mutex<Waiting>,
    running: Mutex<Option<Running>>,
    /// The library as the others get it.
    shared: Mutex<files::Made>,
    awake: Awake,
    streaming: streaming::Streaming,
    reception: reception::Reception,
    pub uploads: upload::Uploads,
    following: Mutex<hub::Following>,
    /// Held while the settings are compared with a hub's.
    applying: Mutex<()>,
    /// When a player elsewhere last had something to say for the log.
    noted: Mutex<Option<Instant>>,
    torrent_there: Mutex<Option<torrent_there::Playing>>,
}

/// What's sent a little later, so that what comes close together goes at
/// once.
#[derive(Default)]
struct Waiting {
    announce: bool,
    positions: Gathered<Entry>,
    watched: Gathered<Watched>,
}

/// The latest of each episode, and when to send them.
struct Gathered<T> {
    all: HashMap<(MediaId, i32), T>,
    at: Option<Instant>,
}

impl<T> Default for Gathered<T> {
    fn default() -> Self {
        Self {
            all: HashMap::new(),
            at: None,
        }
    }
}

impl<T> Gathered<T> {
    fn add(&mut self, episode: (MediaId, i32), what: T, wait: Duration) {
        self.all.insert(episode, what);
        let at = Instant::now() + wait;
        self.at = Some(self.at.map_or(at, |due| due.min(at)));
    }

    /// Everything, once it's time.
    fn due(&mut self, now: Instant) -> Option<HashMap<(MediaId, i32), T>> {
        self.at.filter(|at| *at <= now)?;
        self.at = None;
        Some(mem::take(&mut self.all))
    }
}

/// The threads that listen and ask, while sharing is on.
struct Running {
    is_over: Arc<AtomicBool>,
    thread: Thread,
    /// `None` when the port for it is taken: the others are asked at their
    /// addresses.
    discovery: Option<Arc<Discovery>>,
}

impl Drop for Running {
    fn drop(&mut self) {
        self.is_over.store(true, Ordering::Release);
        self.thread.unpark();
    }
}

impl Sharing {
    /// `dir` is for torrents that are played for others.
    pub fn load(db: &Db, dir: PathBuf) -> Result<Self> {
        Ok(Self {
            identity: Identity::load(db)?,
            peers: Mutex::new(Peers::load(db)),
            received: Mutex::new(Received::load(db)),
            account: Mutex::default(),
            waiting: Mutex::default(),
            running: Mutex::default(),
            shared: Mutex::default(),
            awake: Awake::default(),
            streaming: streaming::Streaming::new(dir),
            reception: reception::Reception::default(),
            uploads: upload::Uploads::default(),
            following: Mutex::default(),
            applying: Mutex::default(),
            noted: Mutex::default(),
            torrent_there: Mutex::default(),
        })
    }

    /// What the others call this computer.
    pub fn name(&self, b: &Backend) -> String {
        let name = clean_name(&b.settings().sharing.name);
        if !name.is_empty() {
            return name;
        }
        // Android has no name for programs, but its app tells one.
        let own = env::var_os(NAME).unwrap_or_else(gethostname::gethostname);
        clean_name(&own.to_string_lossy())
    }

    pub fn is_on(&self) -> bool {
        lock(&self.running).is_some()
    }

    /// Shares and asks, or stops, as the settings say now.
    pub fn follow(&self, b: &Arc<Backend>) {
        self.adopt_known(b);
        let mut running = lock(&self.running);
        if !b.settings().sharing.enabled {
            if running.take().is_some() {
                drop(running);
                self.streaming.stop();
                self.forget_libraries();
                b.reload_files();
            }
            return;
        }
        if let Some(running) = running.as_ref() {
            // What this computer is called may have changed.
            lock(&self.waiting).announce = true;
            running.thread.unpark();
            return;
        }
        *running = Some(start(b));
    }

    /// Ends it, after sending on what was watched last.
    pub fn stop(&self, b: &Backend) {
        self.awake.stop();
        self.streaming.stop();
        let running = lock(&self.running).take();
        let (positions, watched) = {
            let mut waiting = lock(&self.waiting);
            let Waiting {
                positions, watched, ..
            } = &mut *waiting;
            (mem::take(&mut positions.all), mem::take(&mut watched.all))
        };
        self.keep_unsent(b, watched);
        if running.is_some() && !positions.is_empty() {
            self.send_positions(b, positions);
        }
    }

    fn forget_libraries(&self) {
        for peer in lock(&self.peers).iter_mut() {
            peer.files = None;
            peer.asked = None;
            peer.fails = 0;
        }
    }

    /// The files of everyone who shares theirs.
    pub fn files(&self) -> Vec<LocalFile> {
        let peers = lock(&self.peers);
        let shared = peers.iter().filter(|peer| peer.known.shares);
        shared
            .filter_map(|peer| peer.files.as_ref())
            .flat_map(|(_, files)| files.iter().filter(|f| f.media_id > 0).cloned())
            .collect()
    }

    /// The computers whose files are in the library.
    pub fn hosts(&self) -> Vec<Host> {
        let peers = lock(&self.peers);
        let has_files = |p: &&Peer| p.files.as_ref().is_some_and(|(_, f)| !f.is_empty());
        let shared = peers.iter().filter(|p| p.known.shares).filter(has_files);
        let mut hosts: Vec<_> = shared.map(|peer| peers.host(peer)).collect();
        hosts.sort();
        hosts
    }

    /// Those that take files for their library, and whether they're on.
    pub fn takers(&self) -> Vec<(Host, bool)> {
        if !self.is_on() {
            return Vec::new();
        }
        let now = Instant::now();
        let peers = lock(&self.peers);
        let takers = peers.iter();
        let takers = takers.filter(|p| p.known.shares && p.known.takes_downloads);
        let takers = takers.map(|peer| (peers.host(peer), peer.is_online(now)));
        let mut takers: Vec<_> = takers.collect();
        takers.sort();
        takers
    }

    // --- going on ---------------------------------------------------------------

    /// Something to do came up.
    fn wake_up(&self) {
        if let Some(running) = &*lock(&self.running) {
            running.thread.unpark();
        }
    }

    /// Does what's due.
    fn tick(&self, b: &Arc<Backend>, discovery: Option<&Discovery>, clock: &mut Clock) {
        let now = Instant::now();
        let is_changed = mem::take(&mut lock(&self.waiting).announce);
        if is_changed || clock.announced.is_none_or(|at| now >= at + ANNOUNCE_EVERY) {
            clock.announced = Some(now);
            clock.count = clock.count.wrapping_add(1);
            if let Some(discovery) = discovery {
                if clock.count.is_multiple_of(JOIN_EVERY) {
                    discovery.join();
                }
                discovery.announce(&self.beacon(b));
            }
        }
        self.ask_due(b, now);
        self.follow_changes(b, now);
        self.streaming.forget_idle();
        let (positions, watched) = {
            let mut waiting = lock(&self.waiting);
            (waiting.positions.due(now), waiting.watched.due(now))
        };
        if let Some(positions) = positions {
            let b = Arc::clone(b);
            thread::spawn(move || b.sharing.send_positions(&b, positions));
        }
        if let Some(watched) = watched {
            let b = Arc::clone(b);
            thread::spawn(move || b.sharing.tell_watched(&b, watched));
        }
    }

    /// How long nothing has to be done.
    fn rest(&self) -> Duration {
        let waiting = lock(&self.waiting);
        let next = [waiting.positions.at, waiting.watched.at];
        let next = next.into_iter().flatten().min();
        next.map_or(TICK, |at| {
            TICK.min(at.saturating_duration_since(Instant::now()))
        })
    }

    fn beacon(&self, b: &Backend) -> Beacon {
        Beacon {
            id: self.identity.id.clone(),
            name: self.name(b),
            port: b.server.port(b),
            key: self.identity.public_key(),
            version: VERSION.to_owned(),
            platform: std::env::consts::OS.to_owned(),
            ..Beacon::default()
        }
    }

    /// Takes in what another one says about itself.
    fn heard(&self, b: &Backend, beacon: &Beacon, from: std::net::IpAddr) {
        let key = identity::PeerKey::parse(&beacon.id, &beacon.key);
        let Ok(key) = key else { return };
        if beacon.id == self.identity.id || !network::is_at_home(from) {
            return;
        }
        let now = Instant::now();
        let mut peers = lock(&self.peers);
        let before = peers.get(&beacon.id).and_then(Peer::address);
        let heard = peers.heard(beacon, &key, from, now);
        let has_moved = peers
            .get(&beacon.id)
            .is_some_and(|peer| peer.is_paired() && peer.address() != before);
        if has_moved {
            peers.save(&b.db);
        }
        drop(peers);
        if heard.is_new {
            if !beacon.reply {
                self.tell(b, from, false);
            }
            b.redraw();
        }
        if heard.ask {
            self.wake_up();
        }
    }

    /// Says to one of them that this computer is there, and to ask again when
    /// what it gets changed.
    fn tell(&self, b: &Backend, to: std::net::IpAddr, ask: bool) {
        let running = lock(&self.running);
        let discovery = running.as_ref().and_then(|r| r.discovery.clone());
        drop(running);
        if let Some(discovery) = discovery {
            let beacon = Beacon {
                ask,
                ..self.beacon(b)
            };
            discovery.tell(&beacon, to);
        }
    }

    fn tell_to_ask(&self, b: &Backend, id: &str) {
        let address = lock(&self.peers).get(id).and_then(|peer| peer.known.addr);
        if let Some(address) = address {
            self.tell(b, address, true);
        }
    }

    // --- asking the others --------------------------------------------------------

    fn asker(&self, b: &Backend) -> Asker {
        Asker {
            name: self.name(b),
            port: b.server.port(b),
            user: b.account(),
        }
    }

    /// One of them answered, as only it can. Once it proved what it said, it
    /// always has to.
    fn proved(&self, b: &Backend, id: &str, clock_offset: i64, proves_body: bool) {
        let mut peers = lock(&self.peers);
        let Some(peer) = peers.get_mut(id) else {
            return;
        };
        peer.clock_offset = clock_offset;
        peer.proved(Instant::now());
        if proves_body && !peer.known.proves_bodies {
            peer.known.proves_bodies = true;
            if peer.is_paired() {
                peers.save(&b.db);
            }
        }
    }

    /// One of them, to ask it something.
    fn target_if(&self, id: &str, is_right: impl Fn(&Peer) -> bool) -> Result<Target> {
        let peers = lock(&self.peers);
        let peer = peers.known(id)?;
        if !is_right(peer) {
            return Err(Error(format!(
                "{} doesn't share this with your computer.",
                peer.name()
            )));
        }
        Target::of(peer)
    }

    /// Everyone like that who can be asked.
    fn targets(&self, is_right: impl Fn(&Peer) -> bool) -> Vec<Target> {
        let peers = lock(&self.peers);
        let right = peers.iter().filter(|peer| is_right(peer));
        right.filter_map(|peer| Target::of(peer).ok()).collect()
    }

    /// Whether another device keeps this computer awake now.
    pub fn is_kept_awake(&self) -> bool {
        self.awake.is_kept()
    }

    // --- what's watched -------------------------------------------------------------

    /// Something was watched here: who shares with this computer is told.
    pub fn watched(&self, b: &Backend, entry: &Entry) {
        if !self.is_on() {
            return;
        }
        let episode = (entry.media_id, entry.episode);
        {
            let mut waiting = lock(&self.waiting);
            if self.has_rules() {
                let watched = Watched::from(entry.clone());
                waiting.watched.add(episode, watched, GATHER_WATCHED);
            }
            if b.account() > 0 {
                let wait = if entry.is_finished() {
                    Duration::ZERO
                } else {
                    GATHER
                };
                waiting.positions.add(episode, entry.clone(), wait);
            }
        }
        self.wake_up();
    }
}

/// When something was last done.
#[derive(Default)]
struct Clock {
    announced: Option<Instant>,
    count: u32,
}

fn start(b: &Arc<Backend>) -> Running {
    let is_over = Arc::new(AtomicBool::new(false));
    let discovery = if cfg!(test) {
        // Tests aren't devices for the others at home.
        None
    } else {
        Discovery::start()
            .inspect_err(|e| crate::log!("sharing: others can't be found: {e}"))
            .ok()
            .map(Arc::new)
    };
    if let Some(discovery) = &discovery {
        let (discovery, is_over) = (Arc::clone(discovery), Arc::clone(&is_over));
        let backend = Arc::downgrade(b);
        thread::spawn(move || listen(&backend, &discovery, &is_over));
    }
    let backend = Arc::downgrade(b);
    let thread = {
        let (discovery, is_over) = (discovery.clone(), Arc::clone(&is_over));
        thread::spawn(move || go_on(&backend, discovery.as_deref(), &is_over))
    };
    Running {
        is_over,
        thread: thread.thread().clone(),
        discovery,
    }
}

fn listen(backend: &Weak<Backend>, discovery: &Discovery, is_over: &AtomicBool) {
    while !is_over.load(Ordering::Acquire) {
        let heard = discovery.hear();
        let Some(b) = backend.upgrade() else { return };
        if let Some((beacon, from)) = heard {
            b.sharing.heard(&b, &beacon, from);
        }
    }
}

fn go_on(backend: &Weak<Backend>, discovery: Option<&Discovery>, is_over: &AtomicBool) {
    let mut clock = Clock::default();
    while !is_over.load(Ordering::Acquire) {
        let Some(b) = backend.upgrade() else { return };
        b.sharing.tick(&b, discovery, &mut clock);
        let rest = b.sharing.rest();
        drop(b);
        thread::park_timeout(rest);
    }
}
