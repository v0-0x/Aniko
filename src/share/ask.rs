//! What the others share with this computer: each is asked every now and
//! then, and what it answers is followed.

use std::collections::HashMap;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::call::{Call, Target};
use super::network::clean_macs;
use super::peers::{MAX_FAILS, clean_name, clean_platform, clean_role};
use super::rules::Rules;
use super::{Sharing, lock};
use crate::backend::{Backend, NoticeKind};
use crate::library::LocalFile;
use crate::util::Result;

/// A long list of files, from a computer that's busy.
const PATIENCE_FOR_FILES: Duration = Duration::from_secs(3 * 60);

/// What one answers when it's asked what it shares with who asks.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Hello {
    pub id: String,
    pub name: String,
    pub key: String,
    pub version: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub platform: String,
    pub shares: bool,
    /// The version of its files.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub files: String,
    /// The AniList account it's on.
    #[serde(skip_serializing_if = "is_zero")]
    pub user: i64,
    /// Stands for its AniList login when it shares that.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub account: String,
    /// It takes downloads.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub downloads: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub ani_cli: bool,
    /// Its network cards.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub wake: Vec<String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub role: String,
    /// When what it keeps for the account last changed.
    #[serde(skip_serializing_if = "is_zero")]
    pub prefs_at: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blobs_at: Option<HashMap<String, i64>>,
    /// What this computer may watch.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parental: Option<Rules>,
}

fn is_zero(n: &i64) -> bool {
    *n == 0
}

impl Sharing {
    /// Asks everyone whose time it is.
    pub(super) fn ask_due(&self, b: &Arc<Backend>, now: Instant) {
        let mut peers = lock(&self.peers);
        for peer in peers.iter_mut().filter(|peer| peer.is_due(now)) {
            peer.is_being_asked = true;
            peer.asked = Some(now);
            let (b, id) = (Arc::clone(b), peer.id.clone());
            thread::spawn(move || {
                b.sharing.ask(&b, &id);
                if let Some(peer) = lock(&b.sharing.peers).get_mut(&id) {
                    peer.is_being_asked = false;
                }
            });
        }
    }

    fn ask(&self, b: &Arc<Backend>, id: &str) {
        let Ok(target) = self.target_if(id, |_| true) else {
            return;
        };
        match say_hello(b, &target) {
            Ok(hello) => self.take_answer(b, &target, hello),
            Err(e) => self.take_failure(b, id, &e.0),
        }
    }

    fn take_failure(&self, b: &Backend, id: &str, why: &str) {
        let mut peers = lock(&self.peers);
        let Some(peer) = peers.get_mut(id) else {
            return;
        };
        peer.fails += 1;
        if peer.fails == 1 {
            crate::log!("sharing: {why}");
        }
        let is_lost = peer.fails == MAX_FAILS && peer.files.take().is_some();
        // One that was added by name may be at another address by now.
        let named = peer.known.manual.clone();
        let is_to_find = !named.is_empty() && peer.fails.is_multiple_of(2);
        drop(peers);
        if is_lost {
            b.reload_files();
        }
        if is_to_find && let Ok(address) = super::devices::resolve(&named) {
            let mut peers = lock(&self.peers);
            if let Some(peer) = peers.get_mut(id)
                && (peer.known.addr, peer.known.port) != (Some(address.ip()), address.port())
            {
                (peer.known.addr, peer.known.port) = (Some(address.ip()), address.port());
                peers.save(&b.db);
            }
        }
        b.redraw();
    }

    fn take_answer(&self, b: &Arc<Backend>, target: &Target, mut hello: Hello) {
        let now = Instant::now();
        let (has_files, is_accepted) = {
            let mut peers = lock(&self.peers);
            let Some(peer) = peers.get_mut(&target.id) else {
                return;
            };
            peer.offers = hello.shares;
            let is_accepted = peer.is_accepted();
            // Nothing of it is followed before the user takes it.
            hello.shares &= is_accepted;
            // It answered, however long its list of files takes.
            peer.saw(now);
            let has_files = peer.files.as_ref().is_some_and(|f| f.0 == hello.files);
            (has_files, is_accepted)
        };
        let files = (hello.shares && !has_files).then(|| {
            Call::get("/api/peer/files")
                .within(PATIENCE_FOR_FILES)
                .json::<Option<Vec<LocalFile>>>(b, target)
        });

        let mut peers = lock(&self.peers);
        let Some(peer) = peers.get_mut(&target.id) else {
            return;
        };
        let now = Instant::now();
        let is_back = peer.fails > 0 || !peer.is_online(now);
        let before = peer.known.clone();
        peer.answered(now);
        let name = clean_name(&hello.name);
        if !name.is_empty() {
            peer.known.name = name;
        }
        peer.version.clone_from(&hello.version);
        if let Some(platform) = clean_platform(&hello.platform) {
            peer.known.platform = platform;
        }
        peer.known.role = clean_role(&hello.role);
        peer.known.shares = hello.shares;
        let cards = clean_macs(&hello.wake);
        if hello.shares && !cards.is_empty() {
            peer.known.wake = cards;
        }
        let had_files = peer.files.is_some();
        let mut has_new_files = false;
        peer.are_files_stale = false;
        match files {
            Some(Ok(files)) => {
                peer.take_files(hello.files.clone(), files.unwrap_or_default());
                has_new_files = true;
            }
            Some(Err(e)) => {
                // What's known of them stays, and it's asked again soon.
                peer.are_files_stale = true;
                crate::log!("sharing: {}'s files: {e}", target.name);
            }
            None if !hello.shares => {
                peer.files = None;
                has_new_files = had_files;
            }
            None => {}
        }
        peer.known.user = if hello.shares { hello.user } else { 0 };
        if peer.known.user != before.user && peer.known.user > 0 && before.user > 0 {
            // Where this computer was in it is about the other account.
            (peer.known.history_seq, peer.known.pushed_seq) = (0, 0);
        }
        peer.has_ani_cli = hello.shares && hello.ani_cli;
        peer.account_tag = if hello.shares {
            hello.account.clone()
        } else {
            String::new()
        };
        peer.known.takes_downloads = hello.shares && hello.downloads;
        let is_changed = (before.shares, before.takes_downloads, before.user)
            != (
                peer.known.shares,
                peer.known.takes_downloads,
                peer.known.user,
            )
            || before.wake != peer.known.wake
            || before.name != peer.known.name;
        let takes_downloads = peer.known.takes_downloads;
        let is_own = peer.is_own();
        let name = peer.name().to_owned();
        if is_changed && peer.is_paired() {
            peers.save(&b.db);
        }
        drop(peers);

        if has_new_files {
            b.reload_files();
        }
        // Not taking what it shares doesn't lift the rules it has.
        let has_rules = hello.parental.is_some();
        if is_accepted || !has_rules {
            self.take_rules(b, (&target.id, &name), hello.parental.take());
        }
        if is_accepted
            && has_rules
            && let Err(e) = self.tell_unsent(b, target)
        {
            crate::log!("parental controls: {e}");
        }
        self.follow_account(b, target, &hello);
        if before.takes_downloads != takes_downloads {
            self.follow_downloads(b, &target.id, &name, takes_downloads);
        }
        if hello.shares && is_own && hello.user > 0 && hello.user == b.account() {
            self.take_history(b, target);
            self.send_missed(b, target);
        }
        self.follow_hub(b, target, &hello);
        if is_back {
            self.sync_soon(b, &target.id);
        }
        b.redraw();
    }

    /// Another one takes downloads from here now, or stopped to.
    fn follow_downloads(&self, b: &Arc<Backend>, id: &str, name: &str, takes: bool) {
        let mut text = None;
        b.change_settings(|settings| {
            let to = &mut settings.sharing.download_to;
            if takes && to != id {
                id.clone_into(to);
                text = Some(format!(
                    "Your downloads go to {name} now. Settings › Devices & network changes that."
                ));
            } else if !takes && to == id {
                to.clear();
                text = Some(format!(
                    "{name} doesn't take your downloads any more: they're saved here again."
                ));
            }
        });
        if let Some(text) = text {
            b.notify(NoticeKind::Success, text);
        }
    }
}

fn say_hello(b: &Backend, target: &Target) -> Result<Hello> {
    let hello: Hello = Call::get("/api/peer/hello").json(b, target)?;
    if hello.id != target.id {
        return Err(crate::util::Error(format!(
            "Another computer ({}) answers at {}'s address.",
            clean_name(&hello.name),
            target.name
        )));
    }
    Ok(hello)
}
