//! The other computers and TVs as the user sees them, and what the user
//! decides about them.

use std::cmp::Ordering;
use std::net::{SocketAddr, ToSocketAddrs};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::ask::Hello;
use super::call::whoami;
use super::identity::PeerKey;
use super::network::{self, is_at_home};
use super::peers::{MAX_FAILS, Peer, Peers, clean_name, clean_platform, compare_versions};
use super::{Sharing, VERSION, lock};
use crate::backend::Backend;
use crate::settings;
use crate::util::format::{ago, count};
use crate::util::{Error, Result};

/// The port Aniko listens on, which comes with an address without one.
const ANIKO_PORT: u16 = 43211;

/// How long one is given to wake up, and when it's called again meanwhile.
const WAKE_FOR: Duration = Duration::from_secs(2 * 60);
const CALL_AGAIN: [Duration; 2] = [Duration::from_secs(5), Duration::from_secs(20)];

/// Asked again by hand at most this often.
const REFRESH_AFTER: Duration = Duration::from_secs(3);

/// Another computer or TV.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    pub id: String,
    pub name: String,
    pub address: Option<String>,
    pub is_online: bool,
    /// When it was last around.
    pub seen: i64,
    /// Like `Aniko 2.1.0`.
    pub version: String,
    /// Like `android`.
    pub platform: String,
    /// It keeps the devices of a home in step.
    pub is_hub: bool,
    /// It was added by its address.
    pub is_manual: bool,
    /// It's asked, and doesn't answer.
    pub is_silent: bool,
    /// It can't be heard from, only asked.
    pub has_no_beacons: bool,

    /// This computer's library is shared with it, and what goes with that.
    pub is_allowed: bool,
    pub may_use_account: bool,
    pub may_download: bool,
    pub has_rules: bool,
    /// The user didn't want to share with it.
    pub is_declined: bool,
    /// It says it's on the AniList account that's used here.
    pub is_on_my_account: bool,
    /// It's the user's: what's watched is kept in step with it.
    pub is_own: bool,
    /// Whether it is wasn't said yet.
    pub is_own_unknown: bool,

    /// It shares its library, and how many files are in that.
    pub shares: bool,
    pub files: usize,
    /// It would, if the user takes it.
    pub offers: bool,
    pub shares_account: bool,
    pub is_account_used: bool,
    pub takes_downloads: bool,
    pub can_wake: bool,
    pub is_waking: bool,
    /// It shares its library, but doesn't answer.
    pub is_asleep: bool,

    /// How its version compares to this one's, if that can be told.
    #[serde(skip)]
    pub age: Option<Ordering>,
}

/// That those kept in step with before are taken for the user's.
const ADOPTED: &str = "share:own-adopted";

/// The version of this one, as the user sees it.
pub fn here() -> &'static str {
    VERSION.trim_end_matches("-sabiko")
}

impl Device {
    fn new(peers: &Peers, peer: &Peer, me: i64, account_host: Option<&str>, now: Instant) -> Self {
        let known = &peer.known;
        let version = peer.version.trim_end_matches("-sabiko");
        Self {
            id: peer.id.clone(),
            name: peers.name_of(peer),
            address: peer.address(),
            is_online: peer.is_online(now),
            seen: known.seen,
            version: if version.is_empty() {
                String::new()
            } else {
                format!("Aniko {}", clean_name(version))
            },
            platform: known.platform.clone(),
            is_hub: peer.is_hub(),
            is_manual: !known.manual.is_empty(),
            is_silent: peer.fails >= MAX_FAILS,
            has_no_beacons: peer.has_no_beacons(now),
            is_allowed: known.allowed,
            may_use_account: known.account,
            may_download: known.downloads,
            has_rules: peer.active_rules().is_some(),
            is_declined: known.declined,
            is_on_my_account: peer.is_on_account(me),
            is_own: peer.is_own(),
            is_own_unknown: peer.is_own_unknown(me),
            shares: known.shares,
            files: peer.files.as_ref().map_or(0, |(_, files)| files.len()),
            offers: peer.offers && !peer.is_accepted(),
            shares_account: !peer.account_tag.is_empty(),
            is_account_used: account_host == Some(peer.id.as_str()),
            takes_downloads: known.shares && known.takes_downloads,
            can_wake: known.shares && !known.wake.is_empty(),
            is_waking: peer.is_waking(now),
            // Not at the first answer that's missing: that's no sleep yet.
            is_asleep: known.shares && (peer.fails >= 2 || peer.is_waking(now)),
            age: compare_versions(&peer.version, VERSION),
        }
    }
}

/// What to ask the user about another one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Question {
    /// It's new: whether to share the library with it.
    Share,
    /// It offers its library: whether to use that.
    Use,
    /// It says it's on the same AniList account: whether it's the user's.
    Own,
}

impl Device {
    /// What there is to know of it, in a line.
    pub fn facts(&self) -> String {
        let mut facts = Vec::new();
        facts.extend(self.address.clone());
        if self.is_hub {
            facts.push("Hub".to_owned());
        } else if !self.version.is_empty() {
            let on = match self.platform.as_str() {
                "android" => " for Android",
                _ => "",
            };
            facts.push(format!("{}{on}", self.version));
        }
        if !self.is_online && self.seen > 0 {
            facts.push(format!("seen {}", ago(self.seen)));
        }
        if self.shares {
            facts.push(match self.files {
                0 => "shares its library with you".to_owned(),
                n => format!("shares its library with you ({})", count(n, "file")),
            });
        }
        if self.offers {
            facts.push("offers its library".to_owned());
        }
        if self.is_silent {
            facts.push("doesn't answer".to_owned());
        } else if self.has_no_beacons {
            facts.push(
                "found by its address only: check its firewall, or a network set to Public"
                    .to_owned(),
            );
        }
        facts.join(" · ")
    }

    /// That it runs another version than this one: some things need both up
    /// to date.
    pub fn version_note(&self) -> Option<String> {
        let here = here();
        match self.age? {
            Ordering::Less => Some(format!(
                "Older than this one ({here}). Update Aniko on {}.",
                self.name
            )),
            Ordering::Greater => Some(format!(
                "Newer than this one ({here}). Update here in Settings › Updates & about."
            )),
            Ordering::Equal => None,
        }
    }

    pub fn question(&self) -> Option<Question> {
        if !self.is_online {
            None
        } else if self.is_own_unknown {
            Some(Question::Own)
        } else if self.is_declined {
            None
        } else if self.offers {
            Some(Question::Use)
        } else if !self.is_hub && !self.is_allowed && !self.shares {
            Some(Question::Share)
        } else {
            None
        }
    }
}

/// Something of the user's that another one may have.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Grant {
    Library,
    /// The AniList login.
    Account,
    /// Downloading to here.
    Downloads,
    /// What's watched and the lists, as the user's own.
    Own,
}

impl Sharing {
    /// Those that are around or matter to the user, those that are on first.
    pub fn devices(&self, b: &Backend) -> Vec<Device> {
        let now = Instant::now();
        let host = self.account_host(&b.db);
        let me = b.account();
        let peers = lock(&self.peers);
        let is_shown =
            |peer: &&Peer| peer.is_online(now) || peer.is_paired() || !peer.known.manual.is_empty();
        let mut devices: Vec<Device> = peers
            .iter()
            .filter(is_shown)
            .map(|peer| Device::new(&peers, peer, me, host.as_deref(), now))
            .collect();
        devices.sort_by_cached_key(|d| (!d.is_online, d.name.to_lowercase()));
        devices
    }

    /// What one of them is called.
    pub fn name_of(&self, id: &str) -> Result<String> {
        let peers = lock(&self.peers);
        Ok(peers.name_of(peers.known(id)?))
    }

    /// Whether the others can find this computer.
    pub fn is_findable(&self) -> bool {
        lock(&self.running)
            .as_ref()
            .is_some_and(|running| running.discovery.is_some())
    }

    /// Where the others reach this computer.
    pub fn addresses(&self, b: &Backend) -> Vec<String> {
        network::addresses(b.server.port(b))
    }

    /// Gives another one something, or takes it back.
    pub fn grant(&self, b: &Arc<Backend>, id: &str, what: Grant, is_given: bool) -> Result<()> {
        self.decide(b, id, |peer| {
            let known = &mut peer.known;
            match what {
                Grant::Library => {
                    known.allowed = is_given;
                    if is_given {
                        known.declined = false;
                    } else {
                        // Nor what came with it, which sharing again doesn't
                        // give back unasked.
                        (known.account, known.downloads) = (false, false);
                    }
                }
                Grant::Account => known.account = is_given,
                Grant::Downloads => known.downloads = is_given,
                Grant::Own => {
                    known.is_own = Some(is_given);
                    // Then there's more to be had from it.
                    peer.asked = None;
                }
            }
        })?;
        self.wake_up();
        Ok(())
    }

    /// Whether one of them is the user's.
    pub(super) fn is_own(&self, id: &str) -> bool {
        lock(&self.peers).get(id).is_some_and(Peer::is_own)
    }

    /// Takes one for the user's by what they did with it, unless they said
    /// that it isn't.
    pub(super) fn set_own(&self, b: &Backend, id: &str) {
        let mut peers = lock(&self.peers);
        if let Some(peer) = peers.get_mut(id) {
            peer.known.is_own.get_or_insert(true);
            peers.save(&b.db);
        }
    }

    /// Takes those for the user's that were kept in step with by versions that
    /// didn't ask, once.
    pub(super) fn adopt_known(&self, b: &Backend) {
        if b.db.get_kv(ADOPTED) == Some(true) {
            return;
        }
        let me = b.account();
        let mut peers = lock(&self.peers);
        peers.iter_mut().for_each(|peer| peer.adopt(me));
        peers.save(&b.db);
        if let Err(e) = b.db.set_kv(ADOPTED, &true) {
            crate::log!("sharing: {e}");
        }
    }

    /// Doesn't ask the user about it again.
    pub fn decline(&self, b: &Arc<Backend>, id: &str) -> Result<()> {
        self.decide(b, id, |peer| peer.known.declined = true)
    }

    /// Uses the library it offers.
    pub fn accept(&self, b: &Arc<Backend>, id: &str) -> Result<()> {
        self.decide(b, id, |peer| {
            peer.known.accepted = Some(true);
            peer.known.declined = false;
            peer.asked = None;
        })?;
        self.wake_up();
        Ok(())
    }

    fn decide(&self, b: &Backend, id: &str, change: impl FnOnce(&mut Peer)) -> Result<()> {
        let mut peers = lock(&self.peers);
        peers.known(id)?;
        if let Some(peer) = peers.get_mut(id) {
            change(peer);
        }
        peers.save(&b.db);
        drop(peers);
        self.tell_to_ask(b, id);
        b.redraw();
        Ok(())
    }

    /// Forgets one, and everything that came from it but the parental
    /// controls: those are lifted there, or with their PIN.
    pub fn forget(&self, b: &Arc<Backend>, id: &str) {
        let mut peers = lock(&self.peers);
        let Some(peer) = peers.remove(id) else { return };
        peers.save(&b.db);
        drop(peers);
        let mut settings = (*b.settings()).clone();
        if settings.sharing.download_to == id {
            settings.sharing.download_to.clear();
            b.save_settings(settings);
        }
        if self.account_host(&b.db).as_deref() == Some(id) {
            b.logout();
        }
        if peer.files.is_some() {
            b.reload_files();
        }
        b.redraw();
    }

    /// Asks everyone again what they share.
    pub fn refresh(&self) {
        let now = Instant::now();
        for peer in lock(&self.peers).iter_mut() {
            if peer
                .asked
                .is_some_and(|at| now.duration_since(at) > REFRESH_AFTER)
            {
                peer.asked = None;
            }
        }
        self.wake_up();
    }

    /// Adds one by its address, for a network where they don't find each
    /// other, and says what it's called.
    pub fn connect(&self, b: &Arc<Backend>, address: &str) -> Result<String> {
        let address = address.trim();
        let address = address
            .strip_prefix("http://")
            .or_else(|| address.strip_prefix("https://"))
            .unwrap_or(address)
            .trim_end_matches('/');
        let candidates = if address.contains(':') {
            vec![address.to_owned()]
        } else {
            [ANIKO_PORT, settings::PORT]
                .map(|port| format!("{address}:{port}"))
                .to_vec()
        };
        let mut result = Err(Error::new("That isn't an address like 192.168.1.20."));
        for address in candidates {
            result = self.connect_to(b, &address);
            if result.is_ok() {
                break;
            }
        }
        result
    }

    fn connect_to(&self, b: &Arc<Backend>, address: &str) -> Result<String> {
        let at = resolve(address)?;
        let hello: Hello = whoami(&at.to_string())?;
        if hello.id == self.identity.id {
            return Err(Error::new("That's this computer."));
        }
        let key = PeerKey::parse(&hello.id, &hello.key)?;
        let mut peers = lock(&self.peers);
        let peer = peers.meet(&hello.id, &key);
        peer.known.name = clean_name(&hello.name);
        peer.version = hello.version;
        if let Some(platform) = clean_platform(&hello.platform) {
            peer.known.platform = platform;
        }
        (peer.known.addr, peer.known.port) = (Some(at.ip()), at.port());
        address.clone_into(&mut peer.known.manual);
        // One that's added by hand is meant to be used.
        peer.known.accepted = Some(true);
        (peer.asked, peer.fails) = (None, 0);
        peer.saw(Instant::now());
        let name = peer.name().to_owned();
        peers.save(&b.db);
        drop(peers);
        self.wake_up();
        b.redraw();
        Ok(name)
    }

    /// Wakes one that shares its library and sleeps.
    pub fn wake(&self, b: &Arc<Backend>, id: &str) -> Result<()> {
        let (cards, address) = {
            let mut peers = lock(&self.peers);
            peers.known(id)?;
            let Some(peer) = peers.get_mut(id) else {
                return Ok(());
            };
            if !peer.known.shares {
                return Err(Error(format!(
                    "{} doesn't share its library with your computer.",
                    peer.name()
                )));
            }
            if peer.known.wake.is_empty() {
                return Err(Error(format!(
                    "{} hasn't said yet how to wake it. Leave it on until it was here once.",
                    peer.name()
                )));
            }
            peer.waking_until = Some(Instant::now() + WAKE_FOR);
            peer.asked = None;
            (peer.known.wake.clone(), peer.known.addr)
        };
        network::wake(&cards, address)
            .map_err(|e| Error(format!("The wake-up call couldn't be sent: {e}")))?;
        self.wake_up();
        b.redraw();
        let b = Arc::clone(b);
        let id = id.to_owned();
        std::thread::spawn(move || {
            // The first call gets lost now and then.
            for wait in CALL_AGAIN {
                std::thread::sleep(wait);
                let is_waking = |peer: &Peer| peer.is_waking(Instant::now());
                if !lock(&b.sharing.peers).get(&id).is_some_and(is_waking) {
                    break;
                }
                if let Err(e) = network::wake(&cards, address) {
                    crate::log!("sharing: {e}");
                }
            }
        });
        Ok(())
    }
}

/// Where a computer at home is, by its address or name.
pub fn resolve(address: &str) -> Result<SocketAddr> {
    let not_found = || {
        let host = address.rsplit_once(':').map_or(address, |(host, _)| host);
        Error(format!("{host} can't be found on your network."))
    };
    let found = address.to_socket_addrs().map_err(|_| not_found())?;
    let found = found.filter(SocketAddr::is_ipv4).find(|a| a.port() > 0);
    let found = found.ok_or_else(not_found)?;
    if !is_at_home(found.ip()) {
        return Err(Error::new(
            "Only computers on your home network can share with yours.",
        ));
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_finds_who_is_at_home() {
        let at = resolve("127.0.0.1:43211").unwrap();
        assert_eq!(at.to_string(), "127.0.0.1:43211");
        assert!(resolve("8.8.8.8:43211").is_err());
        assert!(resolve("127.0.0.1").is_err());
    }
}
