//! One AniList login for several computers: one may let another use its own.
//! It's encrypted for the one that asks, and gone there when it's not shared
//! any more.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use data_encoding::HEXLOWER;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::ask::Hello;
use super::call::{Call, Target};
use super::{Sharing, lock};
use crate::backend::{Backend, NoticeKind};
use crate::db::Db;
use crate::util::{Error, Result};

const KEY: &str = "share:account";

/// How long after it didn't work it's tried again.
const AGAIN: Duration = Duration::from_secs(5 * 60);

/// Whose login is used here.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    /// Empty for this computer's own, or none.
    host: String,
    /// Which of its logins.
    tag: String,
    /// Those whose the user logged out of: not again by itself.
    declined: Vec<String>,
}

impl Kept {
    fn load(db: &Db) -> Self {
        db.get_kv(KEY).unwrap_or_default()
    }

    fn save(&self, db: &Db) {
        if let Err(e) = db.set_kv(KEY, self) {
            crate::log!("sharing: {e}");
        }
    }
}

/// Held while a login is taken or given up.
#[derive(Default)]
pub struct Used {
    failed: HashMap<String, Instant>,
}

/// A login on its way.
#[derive(Serialize, Deserialize)]
pub struct Sealed {
    pub token: String,
}

/// Stands for a login: it changes with it, and tells nothing of it.
pub fn tag_of(token: &str) -> String {
    let hash = Sha256::digest(format!("kumo-share-v1|account|{token}"));
    HEXLOWER.encode(&hash[..8])
}

/// What to do about what a host says of its login.
#[derive(Debug, PartialEq, Eq)]
enum Step {
    Nothing,
    /// Its login is used here, and isn't shared any more.
    LogOut,
    /// It has another login by now.
    TakeAgain,
    /// There's none here: its is used.
    Take,
}

fn step(kept: &Kept, host: &str, tag: &str, is_logged_in: bool) -> Step {
    let is_used = kept.host == host;
    if is_used && tag.is_empty() {
        Step::LogOut
    } else if is_used && tag != kept.tag {
        Step::TakeAgain
    } else if !tag.is_empty()
        && !is_used
        && !is_logged_in
        && !kept.declined.iter().any(|d| d == host)
    {
        Step::Take
    } else {
        Step::Nothing
    }
}

impl Sharing {
    /// This computer's login, for one that may use it.
    pub(super) fn sealed_login(&self, b: &Backend, id: &str) -> Result<Sealed> {
        let token = b.anilist.token();
        let token = token.ok_or_else(|| Error::new("this computer isn't logged into AniList"))?;
        let key = lock(&self.peers).known(id)?.key.clone();
        let token = self.identity.seal(&key, id, &self.identity.id, &token)?;
        Ok(Sealed { token })
    }

    /// Follows what a host says of its login.
    pub(super) fn follow_account(&self, b: &Arc<Backend>, host: &Target, hello: &Hello) {
        let tag = if hello.shares { &hello.account } else { "" };
        let mut used = lock(&self.account);
        let mut kept = Kept::load(&b.db);
        match step(&kept, &host.id, tag, b.anilist.viewer().is_some()) {
            Step::Nothing => {}
            Step::LogOut => {
                (kept.host, kept.tag) = (String::new(), String::new());
                kept.save(&b.db);
                b.drop_login();
                let text = format!(
                    "{} stopped sharing its AniList account, so you're logged out of it here.",
                    host.name
                );
                b.notify(NoticeKind::Success, text);
            }
            Step::TakeAgain => {
                if let Err(e) = self.take_account(b, host, tag, kept) {
                    crate::log!("sharing: {}'s AniList account: {e}", host.name);
                }
            }
            Step::Take => {
                let login = format!("{}|{tag}", host.id);
                let is_recent = |at: &Instant| at.elapsed() < AGAIN;
                if used.failed.get(&login).is_some_and(is_recent) {
                    return;
                }
                match self.take_account(b, host, tag, kept) {
                    Ok(()) => {
                        used.failed.clear();
                        let text = format!("Logged into AniList with {}'s account", host.name);
                        b.notify(NoticeKind::Success, text);
                    }
                    Err(e) => {
                        crate::log!("sharing: {}'s AniList account: {e}", host.name);
                        used.failed.insert(login, Instant::now());
                    }
                }
            }
        }
    }

    fn take_account(
        &self,
        b: &Arc<Backend>,
        host: &Target,
        tag: &str,
        mut kept: Kept,
    ) -> Result<()> {
        let sealed: Sealed = Call::get("/api/peer/anilist").json(b, host)?;
        let key = lock(&self.peers).known(&host.id)?.key.clone();
        let token = self
            .identity
            .open(&key, &self.identity.id, &host.id, &sealed.token)?;
        b.take_login(&token)?;
        host.id.clone_into(&mut kept.host);
        tag.clone_into(&mut kept.tag);
        kept.declined.retain(|id| *id != host.id);
        kept.save(&b.db);
        // Whoever gives their login away is on the same account.
        self.set_own(b, &host.id);
        Ok(())
    }

    /// Uses the login a host shares instead of this computer's own.
    pub fn use_account_of(&self, b: &Arc<Backend>, id: &str) -> Result<()> {
        let host = self.target_if(id, |peer| !peer.account_tag.is_empty())?;
        let tag = lock(&self.peers).known(id)?.account_tag.clone();
        let _used = lock(&self.account);
        self.take_account(b, &host, &tag, Kept::load(&b.db))
    }

    /// Whose login is used here, if it's another computer's.
    pub fn account_host(&self, db: &Db) -> Option<String> {
        Some(Kept::load(db).host).filter(|host| !host.is_empty())
    }

    /// The user logged in, or out: this computer's login is its own.
    pub fn account_changed(&self, db: &Db, is_logged_in: bool) {
        let _used = lock(&self.account);
        let mut kept = Kept::load(db);
        if kept.host.is_empty() {
            return;
        }
        if !is_logged_in && !kept.declined.contains(&kept.host) {
            kept.declined.push(kept.host.clone());
        }
        (kept.host, kept.tag) = (String::new(), String::new());
        kept.save(db);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stands_for_a_login() {
        assert_eq!(tag_of("the token"), "62fb00d24700fb64");
    }

    #[test]
    fn follows_who_shares_its_login() {
        let none = Kept::default();
        assert_eq!(step(&none, "a", "t1", false), Step::Take);
        assert_eq!(step(&none, "a", "t1", true), Step::Nothing);
        assert_eq!(step(&none, "a", "", false), Step::Nothing);
        let used = Kept {
            host: "a".into(),
            tag: "t1".into(),
            declined: vec!["b".into()],
        };
        assert_eq!(step(&used, "a", "t1", true), Step::Nothing);
        assert_eq!(step(&used, "a", "t2", true), Step::TakeAgain);
        assert_eq!(step(&used, "a", "", true), Step::LogOut);
        assert_eq!(step(&used, "b", "t3", false), Step::Nothing);
    }
}
