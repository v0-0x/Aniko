//! The other computers and TVs: what's known of each, what it shares with
//! this one, and what this one shares with it.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::{Deserialize, Deserializer, Serialize};

use super::identity::PeerKey;
use super::network::clean_macs;
use super::rules::Rules;
use crate::db::Db;
use crate::library::{Host, LocalFile};
use crate::util::{Error, Result, unix_now};

const KEY: &str = "share:peers";

/// One that wasn't heard from for this long is away.
const ONLINE_FOR: Duration = Duration::from_secs(16);
/// How often one is asked what it shares.
pub const ASK_EVERY: Duration = Duration::from_secs(30);
/// The same for one that didn't answer.
const ASK_AGAIN: Duration = Duration::from_secs(10);
/// And for one that's waking up.
const ASK_WAKING: Duration = Duration::from_secs(3);
/// One that proved who it is this lately doesn't move for a beacon, which
/// anyone could repeat.
const VERIFIED_FOR: Duration = Duration::from_secs(60);
/// How many may be known that nothing's shared with.
const MAX_STRANGERS: usize = 64;
/// After this many failures its library is gone.
pub const MAX_FAILS: u32 = 3;
/// The role of a server that keeps the devices of a home in step.
pub const HUB: &str = "hub";

/// What's kept of another one.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Known {
    pub name: String,
    key: String,
    #[serde(deserialize_with = "address")]
    pub addr: Option<IpAddr>,
    pub port: u16,
    /// The address it was added by; empty for one that was found.
    pub manual: String,
    /// This computer shares its library with it.
    pub allowed: bool,
    /// It shares its library with this one.
    pub shares: bool,
    /// The user took what it shares. Until then it only offers it: anyone on
    /// the network can say that they share something.
    pub accepted: Option<bool>,
    /// When it was last around.
    pub seen: i64,
    /// It may use the AniList login here, and download to here.
    pub account: bool,
    pub downloads: bool,
    /// This computer may download to it.
    pub takes_downloads: bool,
    /// The AniList account it says it's on, when asked and when asking.
    pub user: i64,
    pub caller_user: i64,
    /// Up to where its history was taken, and this computer's was sent.
    pub history_seq: i64,
    pub pushed_seq: i64,
    /// The user said whether it's theirs. Anyone can say that they're on the
    /// same account, and nothing of it goes to them before that.
    pub is_own: Option<bool>,
    /// Its network cards, which can wake it.
    pub wake: Vec<String>,
    /// Like `android`.
    pub platform: String,
    /// The user didn't want to share with it.
    pub declined: bool,
    pub role: String,
    /// What it may watch, set here.
    pub rules: Option<Rules>,
    /// It proves what its answers say: one that doesn't isn't its own.
    pub proves_bodies: bool,
}

/// An address, or none for one that isn't.
fn address<'de, D: Deserializer<'de>>(from: D) -> Result<Option<IpAddr>, D::Error> {
    Ok(Option::<String>::deserialize(from)?.and_then(|text| text.parse().ok()))
}

/// Another one.
#[derive(Debug)]
pub struct Peer {
    pub id: String,
    pub key: PeerKey,
    pub known: Known,
    /// The program's version there.
    pub version: String,
    /// When it was last heard from since Sabiko started.
    seen: Option<Instant>,
    /// When its beacon last came, and when it first answered.
    beacon_at: Option<Instant>,
    answered_at: Option<Instant>,
    /// When it last proved who it is.
    verified: Option<Instant>,
    /// How many seconds its clock is ahead of this one.
    pub clock_offset: i64,
    pub asked: Option<Instant>,
    pub is_being_asked: bool,
    pub fails: u32,
    pub waking_until: Option<Instant>,
    pub auto_synced: Option<Instant>,
    /// It says it shares its library.
    pub offers: bool,
    /// The files it shares, and their version.
    pub files: Option<(String, Arc<Vec<LocalFile>>)>,
    /// Its list of files didn't come the last time.
    pub are_files_stale: bool,
    /// Stands for the AniList login it shares; empty when it doesn't.
    pub account_tag: String,
    pub has_ani_cli: bool,
}

impl Peer {
    fn new(id: &str, key: PeerKey, known: Known) -> Self {
        Self {
            id: id.to_owned(),
            key,
            known,
            version: String::new(),
            seen: None,
            beacon_at: None,
            answered_at: None,
            verified: None,
            clock_offset: 0,
            asked: None,
            is_being_asked: false,
            fails: 0,
            waking_until: None,
            auto_synced: None,
            offers: false,
            files: None,
            are_files_stale: false,
            account_tag: String::new(),
            has_ani_cli: false,
        }
    }

    pub fn name(&self) -> &str {
        match self.known.name.as_str() {
            "" => "Another computer",
            name => name,
        }
    }

    pub fn is_paired(&self) -> bool {
        self.known.allowed || self.known.shares
    }

    pub fn is_accepted(&self) -> bool {
        // Before it was asked for, one that shared was taken.
        let before = self.known.shares || !self.known.manual.is_empty();
        self.known.accepted.unwrap_or(before)
    }

    pub fn is_hub(&self) -> bool {
        self.known.role == HUB
    }

    /// Whether it's the user's own, as is one that may use their login.
    pub fn is_own(&self) -> bool {
        self.known.is_own.unwrap_or(self.known.account)
    }

    /// The AniList account it says it's on; 0 when it doesn't.
    fn user(&self) -> i64 {
        if self.known.user > 0 {
            self.known.user
        } else {
            self.known.caller_user
        }
    }

    /// Whether it shares something with this one, and says it's on the account
    /// `me`.
    pub fn is_on_account(&self, me: i64) -> bool {
        me > 0 && self.is_paired() && self.user() == me
    }

    /// Whether nobody said yet whether one that says so is the user's.
    pub fn is_own_unknown(&self, me: i64) -> bool {
        self.is_on_account(me) && self.known.is_own.is_none() && !self.is_own()
    }

    /// Takes one for the user's own that was kept in step with before they
    /// were asked.
    pub fn adopt(&mut self, me: i64) {
        let was_synced = self.known.history_seq > 0 || self.known.pushed_seq > 0;
        if self.is_paired() && (was_synced || self.is_on_account(me)) {
            self.known.is_own.get_or_insert(true);
        }
    }

    /// Those worth knowing the next time.
    fn is_worth_keeping(&self) -> bool {
        self.is_paired()
            || !self.known.manual.is_empty()
            || self.known.declined
            || self.is_accepted()
    }

    /// The rules it has to follow, if there are any.
    pub fn active_rules(&self) -> Option<&Rules> {
        let rules = self.known.rules.as_ref()?;
        (self.known.allowed && rules.is_active()).then_some(rules)
    }

    /// Whether it was heard from lately. One that's asked now and then is
    /// taken to be there until its next answer is due: some networks lose
    /// beacons, and a busy computer may miss a question.
    pub fn is_online(&self, now: Instant) -> bool {
        let Some(seen) = self.seen else { return false };
        let away = now.duration_since(seen);
        away < ONLINE_FOR
            || self.is_paired()
                && match self.fails {
                    0 => away < ASK_EVERY + ONLINE_FOR,
                    1 => away < 2 * ASK_EVERY + ONLINE_FOR,
                    _ => false,
                }
    }

    pub fn is_waking(&self, now: Instant) -> bool {
        self.waking_until.is_some_and(|until| now < until)
    }

    /// It was heard from now.
    pub fn saw(&mut self, now: Instant) {
        self.seen = Some(now);
        self.known.seen = unix_now();
    }

    pub fn proved(&mut self, now: Instant) {
        self.verified = Some(now);
        self.saw(now);
    }

    /// It answered what it's asked every now and then.
    pub fn answered(&mut self, now: Instant) {
        self.fails = 0;
        self.waking_until = None;
        self.answered_at.get_or_insert(now);
        self.saw(now);
    }

    /// It answers, but its own beacons don't get here.
    pub fn has_no_beacons(&self, now: Instant) -> bool {
        let answers = |at| now.duration_since(at) > Duration::from_secs(60);
        self.known.shares && self.beacon_at.is_none() && self.answered_at.is_some_and(answers)
    }

    pub fn has_address(&self) -> bool {
        self.known.addr.is_some() && self.known.port > 0
    }

    pub fn address(&self) -> Option<String> {
        let ip = self.known.addr?;
        Some(std::net::SocketAddr::new(ip, self.known.port).to_string())
    }

    /// Whether to ask it now what it shares.
    pub fn is_due(&self, now: Instant) -> bool {
        let is_worth_it = self.is_online(now)
            || !self.known.manual.is_empty()
            || self.known.shares
            || self.files.is_some();
        let every = if self.is_waking(now) {
            ASK_WAKING
        } else if self.fails > 0 || self.are_files_stale {
            ASK_AGAIN
        } else {
            ASK_EVERY
        };
        let is_time = |at| now.duration_since(at) >= every;
        !self.is_being_asked && self.has_address() && is_worth_it && self.asked.is_none_or(is_time)
    }

    /// Its library: what it shares becomes files of this computer's library,
    /// with addresses of their own.
    pub fn take_files(&mut self, version: String, files: Vec<LocalFile>) {
        let host = Arc::new(Host {
            id: self.id.clone(),
            name: self.name().to_owned(),
        });
        let files = files.into_iter().filter(|f| f.media_id > 0).map(|file| {
            let there = file.path.to_string_lossy().into_owned();
            LocalFile {
                path: Host::path(&self.id, &there),
                host: Some(Arc::clone(&host)),
                ignored: false,
                ..file
            }
        });
        self.files = Some((version, Arc::new(files.collect())));
    }

    /// Why its history can't be kept in step with this computer's.
    pub fn cant_sync(&self, me: i64) -> Option<&'static str> {
        let user = self.user();
        if user == 0 {
            Some(
                "it hasn't said its AniList account yet: open it there, and say there that this device is yours",
            )
        } else if user != me {
            Some("another AniList account")
        } else if !self.is_own() {
            Some("it isn't one of yours: Settings › Devices & network changes that")
        } else if !self.has_address() {
            Some("its address isn't known yet")
        } else {
            None
        }
    }
}

/// What to do about a beacon.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Heard {
    /// It just came: it's told about this computer.
    pub is_new: bool,
    /// It's to be asked right away.
    pub ask: bool,
}

/// Everyone that's known, by id.
#[derive(Default)]
pub struct Peers {
    all: HashMap<String, Peer>,
}

impl Peers {
    pub fn load(db: &Db) -> Self {
        let saved: HashMap<String, Known> = db.get_kv(KEY).unwrap_or_default();
        let all = saved.into_iter().filter_map(|(id, mut known)| {
            let key = PeerKey::parse(&id, &known.key).ok()?;
            known.wake = clean_macs(&known.wake);
            let peer = Peer::new(&id, key, known);
            Some((id, peer))
        });
        Self { all: all.collect() }
    }

    pub fn save(&self, db: &Db) {
        let worth = self.all.values().filter(|p| p.is_worth_keeping());
        let saved: HashMap<&str, Known> = worth
            .map(|peer| {
                let known = Known {
                    key: peer.key.to_base64(),
                    accepted: Some(peer.is_accepted()),
                    ..peer.known.clone()
                };
                (peer.id.as_str(), known)
            })
            .collect();
        if let Err(e) = db.set_kv(KEY, &saved) {
            crate::log!("sharing: {e}");
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = &Peer> {
        self.all.values()
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut Peer> {
        self.all.values_mut()
    }

    pub fn get(&self, id: &str) -> Option<&Peer> {
        self.all.get(id)
    }

    pub fn get_mut(&mut self, id: &str) -> Option<&mut Peer> {
        self.all.get_mut(id)
    }

    pub fn remove(&mut self, id: &str) -> Option<Peer> {
        self.all.remove(id)
    }

    /// The one with that id, new if it wasn't known.
    pub fn meet(&mut self, id: &str, key: &PeerKey) -> &mut Peer {
        if !self.all.contains_key(id) {
            self.make_room();
        }
        self.all
            .entry(id.to_owned())
            .or_insert_with(|| Peer::new(id, key.clone(), Known::default()))
    }

    /// Anyone can make up more of them: only so many are kept.
    fn make_room(&mut self) {
        let is_stranger = |p: &&Peer| !p.is_paired() && p.known.manual.is_empty();
        let strangers: Vec<&Peer> = self.all.values().filter(is_stranger).collect();
        if strangers.len() < MAX_STRANGERS {
            return;
        }
        let oldest = strangers.iter().min_by_key(|p| p.known.seen);
        if let Some(id) = oldest.map(|p| p.id.clone()) {
            self.all.remove(&id);
        }
    }

    /// Takes in what one says about itself.
    pub fn heard(
        &mut self,
        beacon: &super::discovery::Beacon,
        key: &PeerKey,
        from: IpAddr,
        now: Instant,
    ) -> Heard {
        let peer = self.meet(&beacon.id, key);
        let was_online = peer.is_online(now);
        peer.known.name = clean_name(&beacon.name);
        peer.version.clone_from(&beacon.version);
        peer.known.role = clean_role(&beacon.role);
        if let Some(platform) = clean_platform(&beacon.platform) {
            peer.known.platform = platform;
        }
        peer.beacon_at = Some(now);
        peer.saw(now);
        let has_moved = peer.known.addr != Some(from) || peer.known.port != beacon.port;
        let is_failing = peer.fails > 0;
        let is_proven = peer
            .verified
            .is_some_and(|at| now.duration_since(at) <= VERIFIED_FOR);
        if has_moved && (is_failing || peer.known.manual.is_empty() && !is_proven) {
            peer.known.addr = Some(from);
            peer.known.port = beacon.port;
        }
        // Anyone can repeat a beacon: not at each of them.
        let was_asked = |at| now.duration_since(at) <= Duration::from_secs(2);
        let is_wanted = beacon.ask || is_failing && has_moved;
        let ask = !was_online || is_wanted && !peer.asked.is_some_and(was_asked);
        if ask {
            peer.asked = None;
        }
        Heard {
            is_new: !was_online,
            ask,
        }
    }

    /// Its name, told from another's of the same name.
    pub fn name_of(&self, peer: &Peer) -> String {
        let own = peer.known.name.to_lowercase();
        let has_double = self
            .all
            .values()
            .any(|other| other.id != peer.id && other.known.name.to_lowercase() == own);
        if own.is_empty() || has_double {
            format!("{} ({})", peer.name(), &peer.id[..4])
        } else {
            peer.name().to_owned()
        }
    }

    pub fn host(&self, peer: &Peer) -> Host {
        Host {
            name: self.name_of(peer),
            id: peer.id.clone(),
        }
    }

    pub fn known(&self, id: &str) -> Result<&Peer> {
        self.get(id)
            .ok_or_else(|| Error::new("That computer isn't known any more."))
    }
}

/// A name that can be shown: in one line, and short.
pub fn clean_name(name: &str) -> String {
    let shown = name.trim().chars().filter(|c| !c.is_control());
    shown.take(60).collect()
}

pub fn clean_role(role: &str) -> String {
    if role == HUB {
        role.to_owned()
    } else {
        String::new()
    }
}

/// What a computer runs on, if that's a word like `linux`.
pub fn clean_platform(name: &str) -> Option<String> {
    let is_word = |c: u8| c.is_ascii_lowercase() || c.is_ascii_digit();
    ((1..=16).contains(&name.len()) && name.bytes().all(is_word)).then(|| name.to_owned())
}

/// Which of two of Sabiko's versions is newer; `None` for another program's.
pub fn compare_versions(a: &str, b: &str) -> Option<std::cmp::Ordering> {
    let parts = |version: &str| -> Option<Vec<u32>> {
        let parts = version.strip_suffix("-sabiko")?.split('.');
        parts.map(|part| part.parse().ok()).collect()
    };
    Some(parts(a)?.cmp(&parts(b)?))
}

#[cfg(test)]
mod tests {
    use super::super::discovery::Beacon;
    use super::super::identity::Identity;
    use super::*;

    fn someone() -> (Identity, PeerKey) {
        let identity = Identity::load(&Db::in_memory()).unwrap();
        let key = PeerKey::parse(&identity.id, &identity.public_key()).unwrap();
        (identity, key)
    }

    fn beacon(id: &str, port: u16) -> Beacon {
        Beacon {
            id: id.to_owned(),
            name: "TV\n".into(),
            port,
            ..Beacon::default()
        }
    }

    const FROM: IpAddr = IpAddr::V4(std::net::Ipv4Addr::new(192, 168, 1, 5));
    const ELSEWHERE: IpAddr = IpAddr::V4(std::net::Ipv4Addr::new(192, 168, 1, 66));

    #[test]
    fn hears_who_is_there() {
        let (identity, key) = someone();
        let mut peers = Peers::default();
        let start = Instant::now();
        let at = |seconds| start + Duration::from_secs(seconds);
        let heard = peers.heard(&beacon(&identity.id, 1000), &key, FROM, start);
        assert_eq!((heard.is_new, heard.ask), (true, true));
        let peer = peers.get_mut(&identity.id).unwrap();
        assert_eq!(peer.name(), "TV");
        assert!(peer.is_online(at(15)) && !peer.is_online(at(17)));
        // One that's asked is there until its next answer is due.
        peer.known.allowed = true;
        assert!(peer.is_online(at(45)) && !peer.is_online(at(47)));
        peer.fails = 1;
        assert!(peer.is_online(at(75)));
        peer.fails = 2;
        assert!(!peer.is_online(at(17)));
    }

    #[test]
    fn only_moves_when_its_not_where_it_was() {
        let (identity, key) = someone();
        let mut peers = Peers::default();
        let start = Instant::now();
        let at = |seconds| start + Duration::from_secs(seconds);
        let id = identity.id.as_str();
        peers.heard(&beacon(id, 1000), &key, FROM, start);
        peers.get_mut(id).unwrap().proved(start);
        // Someone repeats its beacon from another address.
        peers.heard(&beacon(id, 1000), &key, ELSEWHERE, at(5));
        assert_eq!(peers.get(id).unwrap().known.addr, Some(FROM));
        // It doesn't answer where it was: it's asked where it says it is.
        let peer = peers.get_mut(id).unwrap();
        (peer.fails, peer.asked) = (1, Some(at(5)));
        let heard = peers.heard(&beacon(id, 1000), &key, ELSEWHERE, at(10));
        assert_eq!((heard.is_new, heard.ask), (false, true));
        assert_eq!(peers.get(id).unwrap().known.addr, Some(ELSEWHERE));
    }

    #[test]
    fn asks_when_its_time() {
        let (identity, key) = someone();
        let mut peers = Peers::default();
        let start = Instant::now();
        let at = |seconds| start + Duration::from_secs(seconds);
        let peer = peers.meet(&identity.id, &key);
        peer.known.shares = true;
        assert!(!peer.is_due(start), "it has no address");
        (peer.known.addr, peer.known.port) = (Some(FROM), 1);
        assert!(peer.is_due(start));
        peer.asked = Some(start);
        assert!(!peer.is_due(at(29)) && peer.is_due(at(30)));
        peer.fails = 1;
        assert!(peer.is_due(at(10)));
        peer.waking_until = Some(at(120));
        assert!(!peer.is_due(at(2)) && peer.is_due(at(3)));
    }

    #[test]
    fn keeps_who_matters() {
        let db = Db::in_memory();
        let mut peers = Peers::default();
        let (friend, friend_key) = someone();
        let (stranger, stranger_key) = someone();
        let peer = peers.meet(&friend.id, &friend_key);
        peer.known.shares = true;
        peer.known.addr = Some(FROM);
        peer.known.wake = vec!["aa:bb:cc:dd:ee:ff".into(), "nonsense".into()];
        peers.meet(&stranger.id, &stranger_key);
        peers.save(&db);
        let peers = Peers::load(&db);
        let peer = peers.get(&friend.id).unwrap();
        assert!(peer.is_accepted() && peer.known.shares);
        assert_eq!(peer.known.addr, Some(FROM));
        assert_eq!(peer.known.wake, ["aa:bb:cc:dd:ee:ff"]);
        assert!(peers.get(&stranger.id).is_none());
    }

    #[test]
    fn makes_room_for_new_ones() {
        let mut peers = Peers::default();
        let (friend, key) = someone();
        peers.meet(&friend.id, &key).known.allowed = true;
        for _ in 0..70 {
            let (stranger, key) = someone();
            peers.meet(&stranger.id, &key);
        }
        assert_eq!(peers.iter().count(), 1 + MAX_STRANGERS);
        assert!(peers.get(&friend.id).is_some());
    }

    #[test]
    fn cleans_what_others_say() {
        assert_eq!(clean_name("  Living\u{7} room \n"), "Living room");
        assert_eq!(clean_name(&"é".repeat(80)).chars().count(), 60);
        assert_eq!(clean_platform("android").as_deref(), Some("android"));
        assert_eq!(clean_platform("<b>"), None);
        assert_eq!(clean_role("owner"), "");
    }

    #[test]
    fn compares_versions() {
        use std::cmp::Ordering::{Equal, Greater, Less};
        let compare = |a: &str, b: &str| compare_versions(&format!("{a}-sabiko"), b);
        assert_eq!(compare("0.2.9", "0.2.10-sabiko"), Some(Less));
        assert_eq!(compare("1.0.0", "0.9.9-sabiko"), Some(Greater));
        assert_eq!(compare("0.1.0", "0.1.0-sabiko"), Some(Equal));
        assert_eq!(compare("0.1.0", "2.1.0"), None);
        assert_eq!(compare("dev", "0.1.0-sabiko"), None);
    }
}
