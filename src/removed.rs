//! When the user removed something from here: other devices with the same
//! lists remove it too, and don't bring it back.

use std::collections::BTreeMap;

use crate::db::Db;
use crate::util::Result;

/// The lists that are the same on several devices, by the names Aniko has
/// for them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kept {
    /// The anime and manga of who has no AniList account.
    Lists,
    /// The user's own changes to franchises' order.
    WatchOrder,
    Playlists,
}

impl Kept {
    pub const ALL: [Self; 3] = [Self::Lists, Self::WatchOrder, Self::Playlists];

    pub fn name(self) -> &'static str {
        match self {
            Self::Lists => "lists",
            Self::WatchOrder => "watch-order",
            Self::Playlists => "playlists",
        }
    }

    fn key(self) -> String {
        format!("sync:{}-gone", self.name())
    }

    /// What was removed, and when, in milliseconds.
    pub fn removed(self, db: &Db) -> BTreeMap<String, i64> {
        db.get_kv(&self.key()).unwrap_or_default()
    }

    pub fn set_removed(self, db: &Db, removed: &BTreeMap<String, i64>) -> Result<()> {
        db.set_kv(&self.key(), removed)
    }

    pub fn note_removed(self, db: &Db, what: &str, at: i64) -> Result<()> {
        let mut removed = self.removed(db);
        removed.insert(what.to_owned(), at);
        self.set_removed(db, &removed)
    }
}

/// When something changed that last did at `before`: later than that in any
/// case, for the others to see that it's news.
pub fn changed_after(before: i64) -> i64 {
    (crate::util::unix_now() * 1000).max(before + 1000)
}
