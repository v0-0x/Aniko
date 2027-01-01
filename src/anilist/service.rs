//! The list and catalogue the rest of the app uses.
//!
//! Logged in, the list is the AniList account's; otherwise an equivalent one
//! is kept in the database, so the app works without an account. Changes are
//! shown at once and go to AniList through a queue in the database, which
//! also holds them while AniList can't be reached.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rusqlite::params;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::client::{ApiError, Client, MediaPage, RawCollection, SearchParams, Tag};
use super::controls::Controls;
use super::progress;
use super::social::Social;
use super::types::{
    AiringEpisode, Collection, EntryUpdate, Link, Linked, ListEntry, Media, MediaId, MediaKind,
    Status, Viewer,
};
use crate::db::{Db, to_json};
use crate::episodes;
use crate::removed::{Kept, changed_after};
use crate::util::format::anime_season;
use crate::util::{Error, Result, unix_now};

const TOKEN: &str = "anilist_token";
const VIEWER: &str = "anilist_viewer";
const QUEUE: &str = "anilist_pending:";
/// Whose login ended by itself.
const EXPIRED: &str = "anilist_expired";
const DISCOVER: &str = "discover";

const MINUTE: Duration = Duration::from_secs(60);
const HOUR: Duration = Duration::from_secs(3600);
const DAY: Duration = Duration::from_secs(24 * 3600);
const YEAR: Duration = Duration::from_secs(365 * 24 * 3600);

/// From when on a change has waited, and one made elsewhere since is newer.
/// Computers' clocks differ by less.
const WAITED: i64 = 10 * 60;

/// How long a change is tried that AniList refuses without saying it's wrong.
const GIVE_UP: i64 = 30 * 24 * 3600;

/// The most ids AniList takes in one search.
pub(super) const BATCH: usize = 50;

fn detail_key(id: MediaId) -> String {
    format!("media:{id}")
}

/// Says that AniList was asked for this one and doesn't have it.
fn gone_key(id: MediaId) -> String {
    format!("media-gone:{id}")
}

fn saved_list_key(kind: MediaKind) -> String {
    format!("collection:{}", kind.as_str())
}

fn lite_key(id: MediaId) -> String {
    format!("media-lite:{id}")
}

/// The Discover page's rows.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Discover {
    /// The one it was for, like `WINTER`.
    pub season: String,
    pub trending: Vec<Arc<Media>>,
    pub this_season: Vec<Arc<Media>>,
    pub next_season: Vec<Arc<Media>>,
    pub popular: Vec<Arc<Media>>,
    pub top_rated: Vec<Arc<Media>>,
}

/// The copy of the account's list kept for offline use.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SavedList {
    user_id: i64,
    collection: RawCollection,
}

/// A change waiting to go to AniList; one per anime or manga.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct QueuedChange {
    user_id: i64,
    media_id: MediaId,
    /// What came from watching. The entry may have moved on elsewhere: this
    /// never takes it back.
    update: EntryUpdate,
    /// What the user set. Older ones have it above.
    #[serde(default)]
    by_hand: EntryUpdate,
    delete: bool,
    media: Arc<Media>,
    /// When it last changed, in nanoseconds: they're sent in that order.
    at: u128,
    /// How often it couldn't be sent: the others go first then.
    #[serde(default)]
    tries: u32,
}

/// What happens to an entry of the list.
enum Change {
    Watched(EntryUpdate),
    ByHand(EntryUpdate),
    Removed,
}

impl QueuedChange {
    /// When it last changed, in seconds.
    fn changed_at(&self) -> i64 {
        (self.at / 1_000_000_000) as i64
    }

    fn waited(&self) -> i64 {
        unix_now() - self.changed_at()
    }

    /// What it changes of the entry as AniList has it; `None` for nothing.
    fn update_of(&self, current: Option<&ListEntry>) -> Option<EntryUpdate> {
        let (mut watched, mut by_hand) = (self.update.clone(), self.by_hand.clone());
        let is_newer = |entry: &ListEntry| entry.updated_at > self.changed_at();
        if self.waited() > WAITED && current.is_some_and(is_newer) {
            watched = by_hand.merged_with(watched);
            by_hand = EntryUpdate::default();
        }
        let mut current = current.cloned();
        if let Some(entry) = &mut current {
            by_hand.apply_to(entry);
        }
        let update = match progress::without_stale(watched, current.as_ref()) {
            Some(watched) => by_hand.merged_with(watched),
            None => by_hand,
        };
        Some(update).filter(|update| !update.is_empty())
    }
}

/// The user's anime and manga.
#[derive(Default, Clone)]
struct Lists {
    anime: Arc<Collection>,
    manga: Arc<Collection>,
}

impl Lists {
    fn new(make: impl Fn(MediaKind) -> Collection) -> Self {
        Self {
            anime: Arc::new(make(MediaKind::Anime)),
            manga: Arc::new(make(MediaKind::Manga)),
        }
    }

    fn of(&self, kind: MediaKind) -> &Arc<Collection> {
        match kind {
            MediaKind::Anime => &self.anime,
            MediaKind::Manga => &self.manga,
        }
    }

    fn replace(&mut self, kind: MediaKind, list: Collection) {
        match kind {
            MediaKind::Anime => self.anime = Arc::new(list),
            MediaKind::Manga => self.manga = Arc::new(list),
        }
    }

    fn find(&self, id: MediaId) -> Option<&ListEntry> {
        self.anime.find(id).or_else(|| self.manga.find(id))
    }
}

#[derive(Default)]
struct Session {
    /// Goes up with every login and logout: what was started in an earlier
    /// session mustn't touch this one.
    number: u64,
    /// Goes up with every change to the list: a list fetched before a change
    /// doesn't have it.
    changes: u64,
    token: Option<String>,
    viewer: Option<Viewer>,
    lists: Lists,
}

pub struct AniList {
    pub(super) db: Arc<Db>,
    pub(super) controls: Controls,
    session: Mutex<Session>,
    /// Held while the queue is being sent.
    sending: Mutex<()>,
    /// What other people do there.
    pub(super) social: Social,
}

impl AniList {
    pub fn new(db: Arc<Db>) -> Self {
        let token = db.get_kv::<String>(TOKEN).filter(|t| !t.is_empty());
        let viewer = token.as_ref().and_then(|_| db.get_kv::<Viewer>(VIEWER));
        let anilist = Self {
            db,
            controls: Controls::default(),
            session: Mutex::default(),
            sending: Mutex::default(),
            social: Social::default(),
        };
        let lists = match &viewer {
            Some(viewer) => anilist.saved_lists(viewer.id),
            None => anilist.local_lists(),
        };
        *anilist.session() = Session {
            token: token.filter(|_| viewer.is_some()),
            viewer,
            lists,
            ..Session::default()
        };
        anilist
    }

    fn session(&self) -> MutexGuard<'_, Session> {
        self.session.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(super) fn client(&self) -> Client {
        Client {
            token: self.session().token.clone(),
        }
    }

    /// The session's number, and what's asked of AniList in it.
    pub(super) fn account(&self) -> (u64, Client, Option<Viewer>) {
        let session = self.session();
        let client = Client {
            token: session.token.clone(),
        };
        (session.number, client, session.viewer.clone())
    }

    pub fn viewer(&self) -> Option<Viewer> {
        self.session().viewer.clone()
    }

    /// The user's login, for those they gave it to.
    pub fn token(&self) -> Option<String> {
        self.session().token.clone()
    }

    /// Asks AniList anything, as the account of `token` or as nobody.
    pub fn run_query(
        &self,
        token: Option<String>,
        query: &str,
        variables: Value,
    ) -> Result<Map<String, Value>> {
        Ok(Client { token }.ask(query, variables)?)
    }

    /// The user's anime.
    pub fn list(&self) -> Arc<Collection> {
        self.list_of(MediaKind::Anime)
    }

    pub fn manga_list(&self) -> Arc<Collection> {
        self.list_of(MediaKind::Manga)
    }

    pub fn list_of(&self, kind: MediaKind) -> Arc<Collection> {
        self.allowed_list(kind, self.whole_list(kind))
    }

    /// The same with what parental controls keep away.
    pub(super) fn whole_list(&self, kind: MediaKind) -> Arc<Collection> {
        Arc::clone(self.session().lists.of(kind))
    }

    /// Where an anime or manga is on the user's list.
    pub fn entry(&self, id: MediaId) -> Option<ListEntry> {
        self.session().lists.find(id).cloned()
    }

    // --- account ----------------------------------------------------------

    /// Logs in with a token from AniList's page, or that page's whole address.
    pub fn login(&self, pasted: &str) -> Result<Viewer> {
        let token = token_in(pasted).ok_or_else(|| Error::new("Paste the token first."))?;
        let client = Client {
            token: Some(token.to_owned()),
        };
        let viewer = client.viewer()?;
        self.db.delete_kv(EXPIRED)?;
        self.db.set_kv(TOKEN, token)?;
        self.db.set_kv(VIEWER, &viewer)?;
        self.social.forget();
        let lists = self.saved_lists(viewer.id);
        let mut session = self.session();
        *session = Session {
            number: session.number + 1,
            token: client.token,
            viewer: Some(viewer.clone()),
            lists,
            changes: 0,
        };
        Ok(viewer)
    }

    pub fn logout(&self) -> Result<()> {
        self.db.delete_kv(TOKEN)?;
        self.db.delete_kv(VIEWER)?;
        self.social.forget();
        let lists = self.local_lists();
        let mut session = self.session();
        *session = Session {
            number: session.number + 1,
            lists,
            ..Session::default()
        };
        Ok(())
    }

    /// Ends the session whose token AniList rejected, unless it's over already.
    pub(super) fn expire(&self, number: u64) {
        if self.session().number == number
            && let Err(e) = self.lose_login()
        {
            crate::log!("anilist: {e}");
        }
    }

    /// Logs out without the user wanting to: what changes from now on goes to
    /// the account too, once it's logged in again.
    pub fn lose_login(&self) -> Result<()> {
        if let Some(viewer) = self.viewer() {
            self.db.set_kv(EXPIRED, &viewer.id)?;
            // To still know what's on the account's list.
            for kind in MediaKind::ALL {
                let list = self.whole_list(kind);
                let media = list.entries().iter().map(|e| Arc::clone(&e.media));
                self.remember(&media.collect::<Vec<_>>());
            }
        }
        self.logout()
    }

    // --- the lists --------------------------------------------------------

    /// Fetches the account's lists again; without an account there's nothing
    /// to do.
    pub fn refresh_lists(&self) -> Result<()> {
        let mut kinds = MediaKind::ALL.into_iter();
        kinds.try_for_each(|kind| self.refresh_list(kind))?;
        self.look_up_tags();
        Ok(())
    }

    fn refresh_list(&self, kind: MediaKind) -> Result<()> {
        const ATTEMPTS: usize = 3;
        for _ in 0..ATTEMPTS {
            let (number, changes, viewer) = {
                let s = self.session();
                let Some(viewer) = s.viewer.clone() else {
                    return Ok(());
                };
                (s.number, s.changes, viewer)
            };
            let fetched = match self.client().collection(viewer.id, kind) {
                Err(ApiError::Unauthorized) => {
                    self.expire(number);
                    return Err(ApiError::Unauthorized.into());
                }
                other => other?,
            };
            let saved = SavedList {
                user_id: viewer.id,
                collection: fetched,
            };
            self.db.cache(&saved_list_key(kind), &saved, YEAR);
            let list = Collection::new(saved.collection.entries());
            let list = self.with_queued(viewer.id, kind, list);
            let mut session = self.session();
            if session.number != number {
                return Ok(());
            }
            if session.changes == changes {
                session.lists.replace(kind, list);
                return Ok(());
            }
            // Changed meanwhile: what was fetched may not have it.
        }
        Ok(())
    }

    fn saved_lists(&self, user_id: i64) -> Lists {
        Lists::new(|kind| self.saved_list(user_id, kind))
    }

    fn saved_list(&self, user_id: i64, kind: MediaKind) -> Collection {
        let saved = self
            .db
            .cached_stale::<SavedList>(&saved_list_key(kind))
            .filter(|saved| saved.user_id == user_id)
            .map(|saved| Collection::new(saved.collection.entries()))
            .unwrap_or_default();
        self.with_queued(user_id, kind, saved)
    }

    /// Changes the list as the user says, at once. Logged in, the change is
    /// also queued: [`Self::send_queued`] is what sends it.
    pub fn update(&self, update: EntryUpdate) -> Result<()> {
        self.change(update, Change::ByHand)
    }

    fn change(&self, update: EntryUpdate, of: impl Fn(EntryUpdate) -> Change) -> Result<()> {
        let media = self.known_media(update.media_id).ok_or_else(|| {
            Error::new("AniList can't be reached to look it up. Try again in a moment.")
        })?;
        let viewer = self.viewer();
        let kind = media.kind();
        let mut entry = self
            .entry(update.media_id)
            .unwrap_or_else(|| new_entry(Arc::clone(&media)));
        update.apply_to(&mut entry);
        entry.updated_at = unix_now();
        match viewer {
            Some(viewer) => self.queue(viewer.id, media, of(update))?,
            None => {
                self.save_local(&entry)?;
                if let Some(id) = self.db.get_kv(EXPIRED) {
                    // The list here isn't the account's: that's never taken
                    // back by it.
                    self.queue(id, media, Change::Watched(update))?;
                }
            }
        }
        self.replace_list(kind, |list| list.with(entry));
        Ok(())
    }

    /// Takes an anime or manga off the list, like [`Self::update`].
    pub fn remove(&self, id: MediaId) -> Result<()> {
        let Some(entry) = self.entry(id) else {
            return Ok(());
        };
        let kind = entry.media.kind();
        match self.viewer() {
            Some(viewer) => self.queue(viewer.id, entry.media, Change::Removed)?,
            None => {
                self.remove_local_entry(id)?;
                let at = changed_after(entry.updated_at * 1000);
                Kept::Lists.note_removed(&self.db, &id.to_string(), at)?;
            }
        }
        self.replace_list(kind, |list| list.without(id));
        Ok(())
    }

    fn replace_list(&self, kind: MediaKind, change: impl FnOnce(&Collection) -> Collection) {
        let mut session = self.session();
        session.changes += 1;
        let list = change(session.lists.of(kind));
        session.lists.replace(kind, list);
    }

    /// Notes that an episode was watched, or a chapter read. Says whether the
    /// list changed.
    pub fn finished_episode(&self, id: MediaId, episode: i32) -> Result<bool> {
        let total = self.known_media(id).and_then(|m| m.length()).unwrap_or(0);
        let entry = self.entry(id);
        let update =
            progress::finished_episode(entry.as_ref(), id, episode, total, progress::today());
        self.update_if_some(update)
    }

    /// Notes that an anime started playing, or a manga being read. Says
    /// whether the list changed.
    pub fn started_watching(&self, id: MediaId) -> Result<bool> {
        let entry = self.entry(id);
        let update = progress::started_watching(entry.as_ref(), id, progress::today());
        self.update_if_some(update)
    }

    fn update_if_some(&self, update: Option<EntryUpdate>) -> Result<bool> {
        let changed = update.is_some();
        if let Some(update) = update {
            self.change(update, Change::Watched)?;
        }
        Ok(changed)
    }

    // --- the queue --------------------------------------------------------

    fn queued(&self, user_id: i64) -> Vec<QueuedChange> {
        let mut changes: Vec<QueuedChange> = self.db.kv_with_prefix(QUEUE);
        changes.retain(|c| c.user_id == user_id);
        changes.sort_by_key(|c| (c.tries, c.at));
        changes
    }

    fn queued_for(&self, user_id: i64, id: MediaId) -> Option<QueuedChange> {
        self.db
            .get_kv::<QueuedChange>(&format!("{QUEUE}{id}"))
            .filter(|c| c.user_id == user_id)
    }

    /// Queues a change, over the one already waiting for the same anime.
    fn queue(&self, user_id: i64, media: Arc<Media>, change: Change) -> Result<()> {
        let id = media.id;
        let earlier = self.queued_for(user_id, id);
        let is_removed = earlier.as_ref().is_some_and(|c| c.delete);
        let earlier = earlier.filter(|c| !c.delete);
        let (watched, by_hand) = earlier.map(|c| (c.update, c.by_hand)).unwrap_or_default();
        let delete = matches!(change, Change::Removed);
        let (update, by_hand) = match change {
            Change::Removed => Default::default(),
            // It begins anew, whatever AniList still has of it.
            Change::Watched(update) if is_removed => (EntryUpdate::default(), update),
            Change::Watched(update) => (watched.merged_with(update), by_hand),
            Change::ByHand(update) => (watched.without(&update), by_hand.merged_with(update)),
        };
        let change = QueuedChange {
            user_id,
            media_id: id,
            update,
            by_hand,
            delete,
            media: Arc::new(media.lite()),
            at: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos()),
            tries: 0,
        };
        self.db.set_kv(&format!("{QUEUE}{id}"), &change)
    }

    /// The account's list with the changes AniList doesn't have yet.
    fn with_queued(&self, user_id: i64, kind: MediaKind, mut list: Collection) -> Collection {
        let queued = self.queued(user_id).into_iter();
        for change in queued.filter(|c| c.media.kind() == kind) {
            if change.delete {
                list = list.without(change.media_id);
                continue;
            }
            let current = list.find(change.media_id).cloned();
            if let Some(update) = change.update_of(current.as_ref()) {
                let mut entry = current.unwrap_or_else(|| new_entry(change.media));
                update.apply_to(&mut entry);
                list = list.with(entry);
            }
        }
        list
    }

    /// How many changes wait for AniList.
    pub fn queued_count(&self) -> usize {
        self.viewer().map_or(0, |v| self.queued(v.id).len())
    }

    /// Sends the queued changes, oldest first. Those that can't be sent now
    /// stay, and go last the next time; one that's wrong is dropped, and that
    /// is an error.
    pub fn send_queued(&self) -> Result<()> {
        let _sending = self.sending.lock().unwrap_or_else(PoisonError::into_inner);
        let (number, client, viewer) = self.account();
        let Some(viewer) = viewer else {
            return Ok(());
        };
        let mut wrong = None;
        let mut has_failed = false;
        for change in self.queued(viewer.id) {
            match send(&client, &change) {
                Ok(entry) => {
                    if self.drop_queued(&change)?
                        && let Some(entry) = entry
                    {
                        self.show_sent(number, &change, entry);
                    }
                }
                Err(ApiError::Unauthorized) => {
                    self.expire(number);
                    return Err(ApiError::Unauthorized.into());
                }
                Err(e) if is_final(&e, &change) => {
                    self.drop_queued(&change)?;
                    wrong = Some(e);
                }
                Err(e) => {
                    crate::log!("anilist: {}: {e}", change.media_id);
                    self.put_last(&change)?;
                    // Refused, it may be only this one.
                    let is_alone = matches!(e, ApiError::Refused(_)) && !has_failed;
                    if !is_alone {
                        break;
                    }
                    has_failed = true;
                }
            }
        }
        wrong.map_or(Ok(()), |e| Err(e.into()))
    }

    /// Shows an entry as AniList has it once a change was sent: it may have
    /// been further there.
    fn show_sent(&self, number: u64, change: &QueuedChange, entry: ListEntry) {
        let mut session = self.session();
        if session.number != number {
            return;
        }
        let kind = change.media.kind();
        let known = session.lists.find(change.media_id);
        let media = known.map_or(&change.media, |known| &known.media);
        let entry = ListEntry {
            media: Arc::clone(media),
            ..entry
        };
        let list = session.lists.of(kind).with(entry);
        session.lists.replace(kind, list);
        session.changes += 1;
    }

    /// Whether a change is still as it was when it was sent.
    fn is_queued(&self, sent: &QueuedChange) -> bool {
        let now = self.queued_for(sent.user_id, sent.media_id);
        now.is_some_and(|now| now.at == sent.at)
    }

    fn put_last(&self, change: &QueuedChange) -> Result<()> {
        if !self.is_queued(change) {
            return Ok(());
        }
        let change = QueuedChange {
            tries: change.tries.saturating_add(1),
            ..change.clone()
        };
        self.db
            .set_kv(&format!("{QUEUE}{}", change.media_id), &change)
    }

    /// Removes a change once sent, unless it changed again meanwhile. Says
    /// whether it did.
    fn drop_queued(&self, sent: &QueuedChange) -> Result<bool> {
        let is_done = self.is_queued(sent);
        if is_done {
            self.db.delete_kv(&format!("{QUEUE}{}", sent.media_id))?;
        }
        Ok(is_done)
    }

    // --- the lists without an account -------------------------------------

    pub(super) fn show_local_lists(&self) {
        let lists = self.local_lists();
        let mut session = self.session();
        session.changes += 1;
        session.lists = lists;
    }

    fn local_lists(&self) -> Lists {
        Lists::new(|kind| self.local_list(kind))
    }

    fn local_list(&self, kind: MediaKind) -> Collection {
        let conn = self.db.conn();
        let rows = conn
            .prepare(
                "SELECT media_id, status, progress, score, repeat, media, updated_at
                 FROM local_list WHERE type = ?1 ORDER BY updated_at DESC",
            )
            .and_then(|mut stmt| {
                stmt.query_map([kind.as_str()], |r| {
                    let status: String = r.get(1)?;
                    let media: String = r.get(5)?;
                    Ok(ListEntry {
                        media_id: r.get(0)?,
                        status: Status::parse(&status).unwrap_or_default(),
                        progress: r.get(2)?,
                        score: r.get(3)?,
                        repeat: r.get(4)?,
                        media: serde_json::from_str(&media).unwrap_or_default(),
                        updated_at: r.get(6)?,
                        ..ListEntry::default()
                    })
                })?
                .collect::<rusqlite::Result<Vec<_>>>()
            });
        match rows {
            Ok(entries) => Collection::new(entries),
            Err(e) => {
                crate::log!("local list: {e}");
                Collection::default()
            }
        }
    }

    fn save_local(&self, entry: &ListEntry) -> Result<()> {
        self.db.conn().execute(
            "INSERT OR REPLACE INTO local_list
                 (media_id, type, status, progress, score, repeat, media, updated_at)
             VALUES(?1, ?8, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                entry.media_id,
                entry.status.as_str(),
                entry.progress,
                entry.score,
                entry.repeat,
                to_json(&entry.media.lite()),
                entry.updated_at,
                entry.media.kind().as_str(),
            ],
        )?;
        Ok(())
    }

    // --- the catalogue ----------------------------------------------------

    /// An anime or manga as known here, without asking AniList.
    pub fn known_media(&self, id: MediaId) -> Option<Arc<Media>> {
        if let Some(entry) = self.entry(id) {
            return Some(entry.media);
        }
        self.db
            .cached_stale(&lite_key(id))
            .or_else(|| self.db.cached_stale(&detail_key(id)))
    }

    /// An anime's page as last fetched, however long ago.
    pub fn known_details(&self, id: MediaId) -> Option<Arc<Media>> {
        let media = self.db.cached_stale(&detail_key(id))?;
        self.allowed_page(media, false).ok()
    }

    /// An anime with everything its page shows.
    pub fn details(&self, id: MediaId, refresh: bool) -> Result<Arc<Media>> {
        if !refresh && let Some(media) = self.db.cached(&detail_key(id)) {
            return self.allowed_page(media, true);
        }
        match self.client().media(id) {
            Ok(media) => {
                self.db.cache(&detail_key(id), &media, 12 * HOUR);
                self.db.cache(&lite_key(id), &media.lite(), DAY);
                episodes::keep_named(&self.db, &media);
                self.allowed_page(Arc::new(media), true)
            }
            Err(e) => self.known_details(id).ok_or_else(|| e.into()),
        }
    }

    /// Several anime at once: from the cache, the rest from AniList. Those it
    /// can't be asked for now, or doesn't have any more, are as they were known
    /// before, or missing.
    pub fn media_batch(&self, ids: &[MediaId]) -> HashMap<MediaId, Arc<Media>> {
        let mut found = HashMap::new();
        let mut missing = Vec::new();
        for id in ids {
            match self.db.cached::<Arc<Media>>(&lite_key(*id)) {
                Some(media) => {
                    found.insert(*id, media);
                }
                None if self.is_gone(*id) => {
                    found.extend(self.known_media(*id).map(|media| (*id, media)));
                }
                None => missing.push(*id),
            }
        }
        for chunk in missing.chunks(BATCH) {
            let params = SearchParams {
                ids: chunk.to_vec(),
                sort: vec!["ID".into()],
                page: 1,
                per_page: BATCH as u32,
                ..SearchParams::default()
            };
            match self.client().search(&params) {
                Ok(page) => {
                    self.remember(&page.media);
                    self.remember_gone(chunk, &page.media);
                    found.extend(page.media.into_iter().map(|m| (m.id, m)));
                }
                Err(e) => crate::log!("anilist: {e}"),
            }
            for id in chunk {
                if !found.contains_key(id) {
                    found.extend(self.known_media(*id).map(|media| (*id, media)));
                }
            }
        }
        found
    }

    /// AniList was asked for it lately, and doesn't have it.
    pub fn is_gone(&self, id: MediaId) -> bool {
        self.db.cached(&gone_key(id)).unwrap_or(false)
    }

    fn remember_gone(&self, asked: &[MediaId], got: &[Arc<Media>]) {
        let is_gone = |id: &&MediaId| !got.iter().any(|media| media.id == **id);
        let gone = asked.iter().filter(is_gone);
        self.db
            .cache_all(gone.map(|id| (gone_key(*id), &true)), DAY);
    }

    /// Anime with their links to others, and whether that's all of them: some
    /// may be missing when AniList stopped answering.
    pub fn links(&self, ids: &[MediaId], refresh: bool) -> (HashMap<MediaId, Linked>, Result<()>) {
        let key = |id| format!("links:{id}");
        let mut found = HashMap::new();
        let mut missing = Vec::new();
        for id in ids {
            match self.db.cached::<Linked>(&key(*id)).filter(|_| !refresh) {
                Some(linked) => _ = found.insert(*id, linked),
                None => missing.push(*id),
            }
        }
        for chunk in missing.chunks(BATCH) {
            let got = match self.client().with_relations(chunk) {
                Ok(got) => got,
                Err(e) => {
                    for id in chunk {
                        if let Some(linked) = self.db.cached_stale::<Linked>(&key(*id)) {
                            found.insert(*id, linked);
                        }
                    }
                    let is_all = ids.iter().all(|id| found.contains_key(id));
                    return (found, if is_all { Ok(()) } else { Err(e.into()) });
                }
            };
            for media in got {
                let edges = media.relations.edges.iter();
                let links = edges.filter_map(|edge| {
                    let node = edge.node.as_ref()?;
                    (node.media_type == "ANIME" && node.id > 0).then(|| Link {
                        id: node.id,
                        relation: edge.relation_type.clone(),
                    })
                });
                let linked = Linked {
                    links: links.collect(),
                    media: Arc::new(media.lite()),
                };
                self.db.cache(&key(media.id), &linked, 7 * DAY);
                found.insert(media.id, linked);
            }
        }
        (found, Ok(()))
    }

    pub fn search(&self, params: &SearchParams) -> Result<MediaPage> {
        let mut page = self.search_all(params, 30 * MINUTE, false)?;
        self.keep_allowed(&mut page.media, true);
        Ok(page)
    }

    /// The same to find the anime of files. Kept for days: every scan asks it
    /// again for those whose anime isn't found.
    pub fn search_for_files(&self, params: &SearchParams, refresh: bool) -> Result<MediaPage> {
        let mut page = self.search_all(params, 3 * DAY, refresh)?;
        self.keep_allowed(&mut page.media, true);
        Ok(page)
    }

    fn search_all(
        &self,
        params: &SearchParams,
        keep: Duration,
        refresh: bool,
    ) -> Result<MediaPage> {
        let key = format!("search:{}", to_json(params));
        if !refresh && let Some(page) = self.db.cached(&key) {
            return Ok(page);
        }
        match self.client().search(params) {
            Ok(page) => {
                self.db.cache(&key, &page, keep);
                self.remember(&page.media);
                Ok(page)
            }
            Err(e) => self.db.cached_stale(&key).ok_or_else(|| e.into()),
        }
    }

    /// The Discover page as last fetched, if that was in the same season.
    pub fn known_discover(&self) -> Option<Discover> {
        let known: Discover = self.db.cached_stale(DISCOVER)?;
        let is_current = known.season == anime_season(0).0;
        is_current.then(|| self.allowed_discover(known, false))
    }

    pub fn discover(&self) -> Result<Discover> {
        let discover = self.whole_discover()?;
        Ok(self.allowed_discover(discover, true))
    }

    fn whole_discover(&self) -> Result<Discover> {
        if let Some(discover) = self.db.cached(DISCOVER) {
            return Ok(discover);
        }
        let row = |season: Option<(&'static str, i32)>, sort: &str| {
            let params = SearchParams {
                season: season.map(|s| s.0.to_owned()),
                season_year: season.map(|s| s.1),
                sort: vec![String::from(sort)],
                is_adult: Some(false),
                page: 1,
                per_page: 20,
                ..SearchParams::default()
            };
            self.client().search(&params).map(|page| page.media)
        };
        let discover = Discover {
            season: anime_season(0).0.to_owned(),
            trending: row(None, "TRENDING_DESC")?,
            this_season: row(Some(anime_season(0)), "POPULARITY_DESC")?,
            next_season: row(Some(anime_season(3)), "POPULARITY_DESC")?,
            popular: row(None, "POPULARITY_DESC")?,
            top_rated: row(None, "SCORE_DESC")?,
        };
        self.db.cache(DISCOVER, &discover, 30 * MINUTE);
        for row in [
            &discover.trending,
            &discover.this_season,
            &discover.next_season,
            &discover.popular,
            &discover.top_rated,
        ] {
            self.remember(row);
        }
        Ok(discover)
    }

    /// Every tag there is; they hardly change.
    pub fn tags(&self) -> Result<Vec<Tag>> {
        const KEY: &str = "tags";
        if let Some(tags) = self.db.cached(KEY) {
            return Ok(tags);
        }
        match self.client().tags() {
            Ok(tags) => {
                self.db.cache(KEY, &tags, 7 * DAY);
                Ok(tags)
            }
            Err(e) => self.db.cached_stale(KEY).ok_or_else(|| e.into()),
        }
    }

    pub fn schedule(&self, start: i64, end: i64) -> Result<Vec<AiringEpisode>> {
        let episodes = self.whole_schedule(start, end)?;
        Ok(self.allowed_episodes(episodes))
    }

    fn whole_schedule(&self, start: i64, end: i64) -> Result<Vec<AiringEpisode>> {
        let key = format!("schedule:{start}:{end}");
        if let Some(episodes) = self.db.cached(&key) {
            return Ok(episodes);
        }
        match self.client().schedule(start, end) {
            Ok(episodes) => {
                self.db.cache(&key, &episodes, HOUR);
                Ok(episodes)
            }
            Err(e) => self.db.cached_stale(&key).ok_or_else(|| e.into()),
        }
    }

    /// The episodes of some anime that aired since a time, the latest first.
    pub fn aired(&self, ids: &[MediaId], since: i64) -> Result<Vec<AiringEpisode>> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        Ok(self.client().aired(ids, since, unix_now())?)
    }

    /// Keeps them for when AniList can't be asked.
    pub fn remember(&self, media: &[Arc<Media>]) {
        self.db
            .cache_all(media.iter().map(|m| (lite_key(m.id), m.as_ref())), DAY);
    }
}

fn new_entry(media: Arc<Media>) -> ListEntry {
    ListEntry {
        media_id: media.id,
        media,
        ..ListEntry::default()
    }
}

/// Whether AniList will never take a change.
fn is_final(e: &ApiError, change: &QueuedChange) -> bool {
    match e {
        ApiError::Invalid(_) | ApiError::NotFound => true,
        ApiError::Refused(_) => change.waited() > GIVE_UP,
        ApiError::Unauthorized | ApiError::Unreachable(_) => false,
    }
}

/// Sends a change. Gives the entry as AniList has it then, when it was asked.
fn send(client: &Client, change: &QueuedChange) -> Result<Option<ListEntry>, ApiError> {
    if !change.delete && change.update.is_empty() && change.waited() <= WAITED {
        client.save_entry(&change.by_hand)?;
        return Ok(None);
    }
    let current = client.list_entry(change.user_id, change.media_id)?;
    if change.delete {
        current.map_or(Ok(()), |entry| client.delete_entry(entry.id))?;
        return Ok(None);
    }
    let update = change.update_of(current.as_ref());
    let mut entry = current.unwrap_or_else(|| new_entry(Arc::clone(&change.media)));
    if let Some(update) = update {
        client.save_entry(&update)?;
        update.apply_to(&mut entry);
        entry.updated_at = unix_now();
    }
    Ok(Some(entry))
}

/// The token in what was pasted: the token itself, or an address with it.
fn token_in(pasted: &str) -> Option<&str> {
    let pasted = pasted.trim();
    let token = match pasted.split_once("access_token=") {
        Some((_, rest)) => rest.split(['&', '#']).next()?,
        None => pasted,
    };
    Some(token).filter(|t| !t.is_empty() && !t.contains(char::is_whitespace))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn media(id: MediaId, episodes: i32) -> Media {
        Media {
            id,
            episodes: Some(episodes),
            ..Media::default()
        }
    }

    fn offline(user: Option<i64>) -> AniList {
        let db = Arc::new(Db::in_memory());
        db.cache(&lite_key(1), &media(1, 12), DAY);
        if let Some(id) = user {
            db.set_kv(TOKEN, "t").unwrap();
            let viewer = Viewer {
                id,
                ..Viewer::default()
            };
            db.set_kv(VIEWER, &viewer).unwrap();
        }
        AniList::new(db)
    }

    #[test]
    fn what_anilist_does_not_have_is_told_apart() {
        let anilist = offline(None);
        anilist.remember_gone(&[1, 2, 3], &[Arc::new(media(3, 12))]);
        assert!(anilist.is_gone(2) && !anilist.is_gone(3));
        // One that was known stays so.
        let found = anilist.media_batch(&[1, 2]);
        assert_eq!(found.keys().collect::<Vec<_>>(), [&1]);
    }

    #[test]
    fn keeps_a_list_without_an_account() {
        let anilist = offline(None);
        assert_eq!(anilist.finished_episode(1, 3), Ok(true));
        assert_eq!(anilist.finished_episode(1, 2), Ok(false));
        assert_eq!(anilist.queued_count(), 0);

        let reopened = AniList::new(Arc::clone(&anilist.db));
        let list = reopened.list();
        let entry = list.find(1).unwrap();
        assert_eq!((entry.status, entry.progress), (Status::Current, 3));

        reopened.remove(1).unwrap();
        assert!(reopened.list().find(1).is_none());
        assert!(
            AniList::new(Arc::clone(&anilist.db))
                .list()
                .find(1)
                .is_none()
        );
    }

    #[test]
    fn keeps_manga_apart() {
        for user in [None, Some(7)] {
            let anilist = offline(user);
            let manga = Media {
                media_type: "MANGA".into(),
                chapters: Some(3),
                ..media(2, 0)
            };
            anilist.db.cache(&lite_key(2), &manga, DAY);
            assert_eq!(anilist.finished_episode(2, 3), Ok(true));
            assert_eq!(anilist.list().entries().len(), 0);

            let reopened = AniList::new(Arc::clone(&anilist.db));
            assert_eq!(reopened.list().entries().len(), 0);
            let list = reopened.manga_list();
            assert_eq!(list.find(2).unwrap().status, Status::Completed);
            reopened.remove(2).unwrap();
            assert!(reopened.entry(2).is_none());
        }
    }

    #[test]
    fn changes_wait_in_one_queue_entry_per_anime() {
        let anilist = offline(Some(7));
        anilist.finished_episode(1, 3).unwrap();
        anilist
            .update(EntryUpdate {
                media_id: 1,
                score: Some(90.0),
                ..EntryUpdate::default()
            })
            .unwrap();
        assert_eq!(anilist.queued_count(), 1);
        let queued = anilist.queued_for(7, 1).unwrap();
        assert_eq!(
            (queued.update.progress, queued.by_hand.score),
            (Some(3), Some(90.0))
        );

        // Still shown after a restart, and gone once sent.
        let reopened = AniList::new(Arc::clone(&anilist.db));
        assert_eq!(reopened.list().find(1).unwrap().progress, 3);
        assert_eq!(reopened.drop_queued(&queued), Ok(true));
        assert_eq!(reopened.queued_count(), 0);
    }

    #[test]
    fn a_change_made_while_sending_stays_queued() {
        let anilist = offline(Some(7));
        anilist.finished_episode(1, 3).unwrap();
        let sent = anilist.queued_for(7, 1).unwrap();
        anilist.finished_episode(1, 4).unwrap();
        assert_eq!(anilist.drop_queued(&sent), Ok(false));
        assert_eq!(anilist.queued_for(7, 1).unwrap().update.progress, Some(4));
    }

    fn entry(status: Status, progress: i32) -> ListEntry {
        ListEntry {
            status,
            progress,
            ..new_entry(Arc::new(media(1, 12)))
        }
    }

    fn by_hand(status: Option<Status>, progress: Option<i32>) -> EntryUpdate {
        EntryUpdate {
            media_id: 1,
            status,
            progress,
            ..EntryUpdate::default()
        }
    }

    #[test]
    fn only_the_user_takes_progress_back() {
        let there = entry(Status::Current, 10);
        let sent = |anilist: &AniList| {
            let update = anilist.queued_for(7, 1).unwrap().update_of(Some(&there));
            update.map(|u| (u.status, u.progress))
        };
        let anilist = offline(Some(7));
        anilist.finished_episode(1, 5).unwrap();
        assert_eq!(sent(&anilist), None);
        // Setting something else doesn't make the rest the user's word.
        let paused = by_hand(Some(Status::Paused), None);
        anilist.update(paused).unwrap();
        assert_eq!(sent(&anilist), Some((Some(Status::Paused), None)));
        anilist.update(by_hand(None, Some(3))).unwrap();
        assert_eq!(sent(&anilist), Some((Some(Status::Paused), Some(3))));
        // Watching goes on from there.
        anilist.finished_episode(1, 4).unwrap();
        assert_eq!(sent(&anilist), Some((Some(Status::Current), Some(4))));
        let completed = by_hand(Some(Status::Completed), Some(10));
        anilist.update(completed).unwrap();
        assert_eq!(sent(&anilist), Some((Some(Status::Completed), Some(10))));
    }

    #[test]
    fn what_was_set_long_ago_gives_way_to_newer_changes() {
        let anilist = offline(Some(7));
        anilist.update(by_hand(None, Some(3))).unwrap();
        let mut queued = anilist.queued_for(7, 1).unwrap();
        queued.at -= 3600 * 1_000_000_000;
        let there = |updated_at| ListEntry {
            updated_at,
            ..entry(Status::Current, 10)
        };
        let progress = |current| queued.update_of(Some(&current)).map(|u| u.progress);
        assert_eq!(progress(there(unix_now() - 7200)), Some(Some(3)));
        assert_eq!(progress(there(unix_now() - 60)), None);
    }

    #[test]
    fn what_comes_after_taking_it_off_the_list_begins_anew() {
        let anilist = offline(Some(7));
        anilist.finished_episode(1, 8).unwrap();
        anilist.remove(1).unwrap();
        anilist.finished_episode(1, 1).unwrap();
        let queued = anilist.queued_for(7, 1).unwrap();
        let sent = queued.update_of(Some(&entry(Status::Current, 8)));
        assert_eq!(sent.unwrap().progress, Some(1));
    }

    #[test]
    fn reads_changes_queued_by_older_versions() {
        let anilist = offline(Some(7));
        let older = serde_json::json!({
            "userId": 7, "mediaId": 1, "update": {"mediaId": 1, "progress": 5},
            "delete": false, "media": {"id": 1}, "at": 5, "delayed": true,
        });
        anilist.db.set_kv("anilist_pending:1", &older).unwrap();
        let queued = anilist.queued_for(7, 1).unwrap();
        let sent = |progress| queued.update_of(Some(&entry(Status::Current, progress)));
        assert_eq!(sent(4).unwrap().progress, Some(5));
        assert_eq!(sent(6), None);
    }

    #[test]
    fn what_cant_be_sent_goes_behind_the_others() {
        let anilist = offline(Some(7));
        anilist.db.cache(&lite_key(2), &media(2, 12), DAY);
        anilist.finished_episode(1, 3).unwrap();
        anilist.finished_episode(2, 3).unwrap();
        let first = anilist.queued(7).remove(0);
        assert_eq!(first.media_id, 1);
        anilist.put_last(&first).unwrap();
        let order: Vec<_> = anilist.queued(7).iter().map(|c| c.media_id).collect();
        assert_eq!(order, [2, 1]);

        let off = ApiError::Refused("Temporarily disabled".into());
        assert!(!is_final(&off, &first));
        assert!(is_final(&ApiError::Invalid("validation".into()), &first));
        let old = QueuedChange { at: 0, ..first };
        assert!(is_final(&off, &old));
        assert!(!is_final(&ApiError::Unreachable("no network".into()), &old));
    }

    #[test]
    fn what_is_watched_after_a_login_expired_waits_for_the_next() {
        let anilist = offline(Some(7));
        let listed = entry(Status::Current, 4);
        anilist.replace_list(MediaKind::Anime, |list| list.with(listed));
        anilist.db.clear_cache().unwrap();
        anilist.expire(anilist.account().0);
        assert!(anilist.viewer().is_none());
        anilist.finished_episode(1, 5).unwrap();
        assert_eq!(anilist.entry(1).unwrap().progress, 5);
        // By hand too, it's of the list here and not of the account's.
        anilist.update(by_hand(None, Some(2))).unwrap();
        let queued = anilist.queued_for(7, 1).unwrap();
        assert_eq!(queued.update_of(Some(&entry(Status::Current, 4))), None);
        assert_eq!(anilist.saved_lists(7).find(1).unwrap().progress, 2);

        // Logged out by the user, it isn't the account's.
        let anilist = offline(Some(7));
        anilist.logout().unwrap();
        anilist.finished_episode(1, 5).unwrap();
        assert!(anilist.queued_for(7, 1).is_none());
    }

    #[test]
    fn finds_the_token_in_an_address() {
        assert_eq!(token_in(" abc \n"), Some("abc"));
        assert_eq!(
            token_in("https://anilist.co/api/v2/oauth/pin#access_token=abc&token_type=Bearer"),
            Some("abc")
        );
        assert_eq!(token_in("  "), None);
    }

    #[test]
    fn saved_lists_are_only_shown_to_their_account() {
        let anilist = offline(Some(7));
        let saved = SavedList {
            user_id: 7,
            collection: RawCollection {
                lists: vec![crate::anilist::client::RawList {
                    is_custom_list: false,
                    entries: vec![new_entry(Arc::new(media(5, 1)))],
                }],
            },
        };
        let key = saved_list_key(MediaKind::Anime);
        anilist.db.cache(&key, &saved, YEAR);
        assert!(anilist.saved_lists(7).find(5).is_some());
        assert!(anilist.saved_lists(8).find(5).is_none());
    }
}
