//! The auto downloader: rules for which releases of an anime to download as
//! they come out.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};

use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};

use super::batch::{self, Batch};
use super::client::{ClientError, Part};
use super::release::plain_resolution;
use super::search::{search_words, sorted};
use super::season::Season;
use super::{add_part, fixes, magnet, provider, send};
use crate::anilist::{Media, MediaId, MediaKind};
use crate::backend::{Backend, NoticeKind};
use crate::db::{Db, to_json};
use crate::library::{self, LocalFile};
use crate::notifications::{self, News, Topic};
use crate::providers::TorrentResult;
use crate::util::text::{first_non_empty, normalize_title, similarity};
use crate::util::{Error, Result, http, unix_now};

/// How long it's remembered when a release without a date was first seen.
const FORGET_AFTER: i64 = 7 * 24 * 3600;

const MB: i64 = 1 << 20;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Wanted {
    All,
    /// Those after the user's progress.
    #[default]
    #[serde(other)]
    Recent,
}

/// Which releases to download of an anime.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Rule {
    pub id: i64,
    pub enabled: bool,
    pub media_id: MediaId,
    /// What releases call the anime.
    pub title: String,
    /// The most wanted first, like the resolutions.
    pub release_groups: Vec<String>,
    pub resolutions: Vec<String>,
    pub additional_terms: Vec<String>,
    pub exclude_terms: Vec<String>,
    pub episode_type: Wanted,
    pub min_seeders: i32,
    pub provider: String,
    /// In MB; 0 for no limit.
    pub min_size_mb: i64,
    pub max_size_mb: i64,
    /// How long after an episode's first release to wait for a better one.
    pub delay_minutes: i64,
    /// Whether a finished anime may come as a whole season.
    pub batches: bool,
}

impl Default for Rule {
    fn default() -> Self {
        Self {
            id: 0,
            enabled: true,
            media_id: 0,
            title: String::new(),
            release_groups: Vec::new(),
            resolutions: Vec::new(),
            additional_terms: Vec::new(),
            exclude_terms: Vec::new(),
            episode_type: Wanted::Recent,
            min_seeders: 1,
            provider: "nyaa".into(),
            min_size_mb: 0,
            max_size_mb: 0,
            delay_minutes: 0,
            batches: true,
        }
    }
}

/// A release that was downloaded.
#[derive(Debug, Clone, PartialEq)]
pub struct Grabbed {
    pub name: String,
    pub at: i64,
}

/// What becomes of a release.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    Grab(Take),
    Skip(String),
}

/// What a release is taken for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Take {
    Episode,
    /// To replace the file of the one it fixes.
    Fix,
    /// For all the episodes that are missing.
    Season,
}

impl Verdict {
    pub fn is_grab(&self) -> bool {
        matches!(self, Self::Grab(_))
    }
}

#[derive(Debug, Clone)]
pub struct Candidate {
    pub result: TorrentResult,
    pub verdict: Verdict,
}

#[derive(Default)]
pub struct AutoDownloader {
    /// Held while it runs: once at a time.
    running: Mutex<()>,
    /// When releases that have no date were first seen.
    first_seen: Mutex<HashMap<String, i64>>,
}

// --- the rules ------------------------------------------------------------------

pub fn rules(db: &Db) -> Result<Vec<Rule>> {
    let conn = db.conn();
    let mut stmt = conn.prepare_cached("SELECT id, data FROM autodownload_rules ORDER BY id")?;
    let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get::<_, String>(1)?)))?;
    let rules = rows.flatten().filter_map(|(id, data)| {
        let rule = serde_json::from_str::<Rule>(&data).ok()?;
        Some(Rule { id, ..rule })
    });
    Ok(rules.collect())
}

/// Changes a rule, or adds it when it has no id yet.
pub fn save_rule(db: &Db, rule: &Rule) -> Result<()> {
    if rule.media_id <= 0 {
        return Err(Error::new("Pick an anime first"));
    }
    let id = Some(rule.id).filter(|id| *id > 0);
    db.conn().execute(
        "INSERT INTO autodownload_rules(id, data) VALUES(?1, ?2)
         ON CONFLICT(id) DO UPDATE SET data = excluded.data",
        params![id, to_json(rule)],
    )?;
    Ok(())
}

pub fn delete_rule(db: &Db, id: i64) -> Result<()> {
    db.conn()
        .execute("DELETE FROM autodownload_rules WHERE id = ?1", [id])?;
    Ok(())
}

/// What was downloaded, the latest first.
pub fn grabbed(db: &Db) -> Result<Vec<Grabbed>> {
    let conn = db.conn();
    let mut stmt = conn.prepare_cached(
        "SELECT title, MAX(created_at) FROM autodownload_items WHERE key NOT LIKE 'fix:%'
         GROUP BY title ORDER BY 2 DESC LIMIT 30",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(Grabbed {
            name: r.get(0)?,
            at: r.get(1)?,
        })
    })?;
    Ok(rows.flatten().collect())
}

fn key(id: MediaId, episode: i32) -> String {
    format!("{id}:{episode}")
}

/// The one that has a torrent's hash is for fixes: each is only tried once.
fn fix_key(hash: &str) -> String {
    format!("fix:{}", hash.to_lowercase())
}

/// The release that was taken for something.
fn grabbed_as(db: &Db, key: &str) -> Option<String> {
    let sql = "SELECT title FROM autodownload_items WHERE key = ?1";
    let found = db.conn().query_row(sql, [key], |r| r.get(0)).optional();
    // When it can't be told, rather not than twice.
    found.unwrap_or_else(|_| Some(String::new()))
}

fn remember(db: &Db, rule: &Rule, key: &str, name: &str) -> Result<()> {
    db.conn().execute(
        "INSERT OR IGNORE INTO autodownload_items(key, rule_id, title, created_at)
         VALUES(?1, ?2, ?3, ?4)",
        params![key, rule.id, name, unix_now()],
    )?;
    Ok(())
}

/// Notes that an episode is of another release now.
pub(super) fn rename_grabbed(db: &Db, of: (MediaId, i32), name: &str) -> Result<()> {
    db.conn().execute(
        "UPDATE autodownload_items SET title = ?2, created_at = ?3 WHERE key = ?1",
        params![key(of.0, of.1), name, unix_now()],
    )?;
    Ok(())
}

// --- running them ---------------------------------------------------------------

/// Goes through the rules once. Says how many torrents were added.
pub fn run(backend: &Backend) -> Result<usize> {
    let Ok(_running) = backend.torrents.auto.running.try_lock() else {
        return Ok(0);
    };
    let mut added = 0;
    for rule in rules(&backend.db)?.iter().filter(|r| r.enabled) {
        match run_rule(backend, rule) {
            Ok(n) => added += n,
            Err(e) => crate::log!("auto downloader: {}: {e}", rule.title),
        }
    }
    Ok(added)
}

/// Goes on with the fixed releases that are on their way.
pub(super) fn advance_fixes(backend: &Backend) -> Result<()> {
    match backend.torrents.auto.running.try_lock() {
        Ok(_running) => fixes::advance(backend),
        Err(_) => Ok(()),
    }
}

/// What a rule would do now, without doing it.
pub fn test(backend: &Backend, rule: &Rule) -> Result<Vec<Candidate>> {
    let search = Search::new(backend, rule)?;
    let first_seen = backend.torrents.auto.first_seen(&search.results, false);
    let mut candidates = choose(rule, &search, &first_seen, unix_now());
    find_batch(rule, &search, &mut candidates, get_torrent);
    Ok(candidates)
}

fn get_torrent(result: &TorrentResult) -> Result<Vec<u8>> {
    http::get_bytes(&result.download_url)
}

fn run_rule(backend: &Backend, rule: &Rule) -> Result<usize> {
    let search = Search::new(backend, rule)?;
    let first_seen = backend.torrents.auto.first_seen(&search.results, true);
    let mut candidates = choose(rule, &search, &first_seen, unix_now());
    let singles = candidates.clone();
    let mut added = 0;
    if let Some(batch) = find_batch(rule, &search, &mut candidates, get_torrent) {
        match take_batch(backend, rule, &search, &candidates, &batch) {
            Ok(()) => added += 1,
            Err(e @ (ClientError::Unreachable(_) | ClientError::Refused(_))) => {
                return Err(e.into());
            }
            Err(e) => {
                crate::log!("auto downloader: {e}");
                candidates = singles;
            }
        }
    }
    for Candidate { result, verdict } in &candidates {
        let (Verdict::Grab(take), Some(episode)) = (verdict, result.episode_number) else {
            continue;
        };
        let link = match magnet(backend, result) {
            Ok(link) => link,
            Err(e) => {
                crate::log!("auto downloader: {e}");
                continue;
            }
        };
        match take {
            Take::Episode => {
                // Without a client the other episodes would fail the same way.
                send(backend, rule.media_id, vec![link])?;
                let key = key(rule.media_id, episode);
                remember(&backend.db, rule, &key, &result.name)?;
            }
            Take::Fix => match take_fix(backend, rule, &search, result, &link) {
                Ok(true) => {}
                Ok(false) => continue,
                Err(e) => {
                    crate::log!("auto downloader: {e}");
                    continue;
                }
            },
            Take::Season => continue,
        }
        tell(backend, rule, &result.name);
        added += 1;
    }
    Ok(added)
}

/// Says that a release was taken.
fn tell(backend: &Backend, rule: &Rule, name: &str) {
    let news = News {
        title: rule.title.clone(),
        text: format!("The auto downloader took {name}"),
        topic: Topic::AutoDownload,
        media: Some((MediaKind::Anime, rule.media_id)),
        ..News::default()
    };
    notifications::record(backend, news, backend.settings().notify.downloads);
    let text = format!("Auto downloader: added {name}");
    backend.notify(NoticeKind::Success, text);
}

/// Has a season downloaded, or what's missing of it.
fn take_batch(
    backend: &Backend,
    rule: &Rule,
    search: &Search,
    candidates: &[Candidate],
    batch: &Batch,
) -> Result<(), ClientError> {
    let is_it = |c: &&Candidate| c.verdict == Verdict::Grab(Take::Season);
    let Some(Candidate { result, .. }) = candidates.iter().find(is_it) else {
        return Ok(());
    };
    if batch.is_whole {
        let link = magnet(backend, result)?;
        send(backend, rule.media_id, vec![link])?;
    } else {
        let part = Part {
            hash: &result.info_hash,
            torrent: &batch.torrent,
            files: &batch.files,
        };
        add_part(backend, &search.media, &part)?;
    }
    for episode in search.missing(rule) {
        let key = key(rule.media_id, episode);
        remember(&backend.db, rule, &key, &result.name)?;
    }
    tell(backend, rule, &result.name);
    Ok(())
}

/// Has a fixed release downloaded. `false` when the client has it already.
fn take_fix(
    backend: &Backend,
    rule: &Rule,
    search: &Search,
    result: &TorrentResult,
    link: &str,
) -> Result<bool> {
    let Some(old) = search.file_to_fix(result) else {
        return Ok(false);
    };
    let key = fix_key(&result.info_hash);
    // Before it's tried: one that fails isn't tried again and again.
    remember(&backend.db, rule, &key, &result.name)?;
    let release = (result.info_hash.as_str(), result.name.as_str());
    let started = fixes::start(backend, &rule.title, release, link, old);
    if let Err(ClientError::Unreachable(_) | ClientError::Refused(_)) = started {
        let sql = "DELETE FROM autodownload_items WHERE key = ?1";
        backend.db.conn().execute(sql, [&key])?;
    }
    Ok(started?)
}

/// What a rule chooses from.
struct Search {
    media: Arc<Media>,
    title: String,
    season: Option<Season>,
    progress: i32,
    /// The episodes that are here, or were downloaded before.
    have: HashSet<i32>,
    /// By what's called how.
    grabbed: HashMap<i32, String>,
    /// The files that are here, and the fixes that were tried.
    files: Vec<LocalFile>,
    tried: HashSet<String>,
    /// Whether downloads go to this computer.
    is_here: bool,
    results: Vec<TorrentResult>,
}

impl Search {
    fn new(backend: &Backend, rule: &Rule) -> Result<Self> {
        let media = backend.anilist.details(rule.media_id, false)?;
        let titles = [&rule.title, &media.title.romaji, &media.title.english];
        let title = first_non_empty(titles.map(|t| t.trim())).to_owned();
        if normalize_title(&title).is_empty() {
            // Every release would match nothing.
            return Err(Error::new("the rule has no title to look for"));
        }
        if rule.episode_type == Wanted::Recent && backend.anilist.list().entries().is_empty() {
            // It may not have been loaded yet: without it, episodes watched
            // before would look new.
            backend.anilist.refresh_lists()?;
        }
        let entry = backend.anilist.list().find(rule.media_id).cloned();
        let mut text = search_words(&title);
        if let [group] = rule.release_groups.as_slice() {
            text = format!("{group} {text}");
        }
        if let [resolution] = rule.resolutions.as_slice() {
            text = format!("{text} {resolution}");
        }
        let provider = provider(backend, &rule.provider);
        let mut results = provider.search(&text)?;
        if rule.batches && media.status == "FINISHED" && media.length() > Some(1) {
            // Many episodes may keep it off the first page.
            match provider.search(&format!("{text} batch")) {
                Ok(batches) => results.extend(batches),
                Err(e) => crate::log!("auto downloader: {e}"),
            }
            results = sorted(results);
        }
        let numbers = results.iter().filter_map(|r| r.episode_number);
        let numbers: HashSet<i32> = numbers.chain(1..=media.length().unwrap_or(0)).collect();
        let grabbed = numbers.into_iter().filter_map(|n| {
            let name = grabbed_as(&backend.db, &key(rule.media_id, n))?;
            Some((n, name))
        });
        let index = backend.files();
        let host = backend.sharing.download_host(backend);
        let hashes = results.iter().map(|r| r.info_hash.to_lowercase());
        Ok(Self {
            grabbed: grabbed.collect(),
            files: index.own(rule.media_id).cloned().collect(),
            tried: hashes
                .filter(|hash| grabbed_as(&backend.db, &fix_key(hash)).is_some())
                .collect(),
            is_here: host.is_ok_and(|host| host.is_none()),
            season: Season::of(&media, &title),
            title,
            progress: entry.map_or(0, |e| e.progress),
            have: index.episodes(rule.media_id).into_iter().collect(),
            media,
            results,
        })
    }

    /// The episodes the rule wants that aren't here or on their way.
    fn missing(&self, rule: &Rule) -> Vec<i32> {
        let first = match rule.episode_type {
            Wanted::Recent => self.progress + 1,
            Wanted::All => 1,
        };
        let all = first..=self.media.length().unwrap_or(0);
        all.filter(|n| !self.have.contains(n) && !self.grabbed.contains_key(n))
            .collect()
    }

    /// The file a release is a fixed one of, if it was downloaded by a rule
    /// and is still called as it was.
    fn file_to_fix(&self, result: &TorrentResult) -> Option<&LocalFile> {
        let episode = result.episode_number?;
        let before = self.grabbed.get(&episode)?;
        let version = fixes::version(&result.name);
        let is_newer = version > fixes::version(before);
        let is_known = !result.info_hash.is_empty();
        let is_tried = self.tried.contains(&result.info_hash.to_lowercase());
        let is_it = is_newer && is_known && !is_tried && self.is_here;
        if !is_it || !fixes::is_same_release(&result.name, before) {
            return None;
        }
        self.files.iter().find(|file| {
            let name = file.name();
            file.episode == episode
                && fixes::is_same_release(&name, before)
                && fixes::version(&name) < version
        })
    }
}

impl AutoDownloader {
    /// When each of the releases came out: its date, or when it was first
    /// seen here. A test leaves no trace.
    fn first_seen(&self, results: &[TorrentResult], remember: bool) -> Vec<i64> {
        let now = unix_now();
        let mut seen = self
            .first_seen
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        seen.retain(|_, at| now - *at < FORGET_AFTER);
        let when = |r: &TorrentResult| {
            r.published().unwrap_or_else(|| {
                let key = first_non_empty([r.info_hash.as_str(), &r.name]);
                let at = seen.get(key).copied().unwrap_or(now);
                if remember {
                    seen.insert(key.to_owned(), at);
                }
                at
            })
        };
        results.iter().map(when).collect()
    }
}

/// Picks a release of each episode the rule wants: of those that fit, the one
/// whose group and then resolution comes first in the rule, then the one most
/// people have. The result is in the episodes' order, what's picked first.
fn choose(rule: &Rule, search: &Search, published: &[i64], now: i64) -> Vec<Candidate> {
    let results = &search.results;
    let last = last_episode(&search.media, now);
    let skipped: Vec<_> = results
        .iter()
        .map(|r| skip(rule, search, last, r))
        .collect();

    let mut best: BTreeMap<i32, usize> = BTreeMap::new();
    let mut fixed: BTreeMap<i32, usize> = BTreeMap::new();
    let mut first_out: HashMap<i32, i64> = HashMap::new();
    for (index, result) in results.iter().enumerate() {
        let (None, Some(episode)) = (&skipped[index], result.episode_number) else {
            continue;
        };
        if search.have.contains(&episode) || search.grabbed.contains_key(&episode) {
            // It's a fix.
            let current = fixed.entry(episode).or_insert(index);
            if fixes::version(&result.name) > fixes::version(&results[*current].name) {
                *current = index;
            }
            continue;
        }
        let out = first_out.entry(episode).or_insert(published[index]);
        *out = (*out).min(published[index]);
        let current = best.entry(episode).or_insert(index);
        if rank(rule, result) < rank(rule, &results[*current]) {
            *current = index;
        }
    }

    let mut candidates: Vec<Candidate> = results
        .iter()
        .zip(skipped)
        .enumerate()
        .map(|(index, (result, skipped))| {
            let episode = result.episode_number.unwrap_or(0);
            let waited = now - first_out.get(&episode).copied().unwrap_or(now);
            let left = rule.delay_minutes * 60 - waited;
            let verdict = match skipped {
                Some(reason) => Verdict::Skip(reason),
                None if fixed.get(&episode) == Some(&index) => Verdict::Grab(Take::Fix),
                None if fixed.contains_key(&episode) => Verdict::Skip("Worse release".into()),
                None if rule.delay_minutes > 0 && left > 0 => {
                    Verdict::Skip(format!("Waiting ({} min)", (left + 59) / 60))
                }
                None if best.get(&episode) == Some(&index) => Verdict::Grab(Take::Episode),
                None => Verdict::Skip("Worse release".into()),
            };
            Candidate {
                result: result.clone(),
                verdict,
            }
        })
        .collect();
    candidates.sort_by_key(|c| (c.result.episode_number, !c.verdict.is_grab()));
    candidates
}

/// Finds one torrent for all that's missing of a finished anime, and says so
/// in the verdicts. The episodes one by one aren't wanted then.
fn find_batch(
    rule: &Rule,
    search: &Search,
    candidates: &mut [Candidate],
    get: impl Fn(&TorrentResult) -> Result<Vec<u8>>,
) -> Option<Batch> {
    /// How many of the best are looked into.
    const TRIED: usize = 3;
    let missing = search.missing(rule);
    if !rule.batches || search.media.status != "FINISHED" || missing.len() < 2 {
        return None;
    }
    let mut fitting = Vec::new();
    for (index, candidate) in candidates.iter_mut().enumerate() {
        if candidate.result.is_batch {
            match unfit(rule, search, &candidate.result) {
                Some(reason) => candidate.verdict = Verdict::Skip(reason),
                None => fitting.push(index),
            }
        }
    }
    fitting.sort_by_key(|index| rank(rule, &candidates[*index].result));
    let limits = [rule.min_size_mb * MB, rule.max_size_mb * MB];
    let mut found = None;
    for index in fitting.into_iter().take(TRIED) {
        let Candidate { result, verdict } = &mut candidates[index];
        let batch = get(result)
            .map_err(|_| "No torrent file")
            .and_then(|torrent| batch::read(torrent, &search.media, &missing, limits));
        match batch {
            Ok(batch) if batch.is_whole || (search.is_here && !result.info_hash.is_empty()) => {
                *verdict = Verdict::Grab(Take::Season);
                found = Some(batch);
                break;
            }
            Ok(_) => *verdict = Verdict::Skip("Has more than what's missing".into()),
            Err(reason) => *verdict = Verdict::Skip(reason.into()),
        }
    }
    if found.is_some() {
        for Candidate { result, verdict } in candidates {
            let is_in_it = result.episode_number.is_some_and(|n| missing.contains(&n));
            if is_in_it && *verdict == Verdict::Grab(Take::Episode) {
                *verdict = Verdict::Skip("In the batch".into());
            }
        }
    }
    found
}

/// Why a release isn't one the rule is for, whatever is in it.
fn unfit(rule: &Rule, search: &Search, result: &TorrentResult) -> Option<String> {
    let because = |reason: &str| Some(reason.to_owned());
    if result.seeders < rule.min_seeders {
        return because("Too few seeders");
    }
    let release = library::parse_release(&result.name);
    let is_in_name =
        || normalize_title(&result.name).contains(normalize_title(&search.title).as_str());
    if similarity(&release.title, &search.title) < 0.75 && !is_in_name() {
        return because("Other title");
    }
    if search.season.as_ref().is_some_and(|s| s.is_other(&release)) {
        return because("Other season");
    }
    if group_rank(rule, result).is_none() {
        return because("Other group");
    }
    if resolution_rank(rule, result).is_none() {
        return because("Other resolution");
    }
    let name = result.name.to_lowercase();
    let is_in = |term: &&String| name.contains(&term.to_lowercase());
    if let Some(term) = rule.additional_terms.iter().find(|t| !is_in(t)) {
        return Some(format!("Missing {term}"));
    }
    if let Some(term) = rule.exclude_terms.iter().find(is_in) {
        return Some(format!("Has {term}"));
    }
    None
}

/// Why the rule doesn't want a release for an episode, or `None` when it does.
fn skip(rule: &Rule, search: &Search, last: i32, result: &TorrentResult) -> Option<String> {
    let because = |reason: &str| Some(reason.to_owned());
    if result.is_batch {
        return because("Batch");
    }
    let Some(episode) = result.episode_number else {
        return because("No episode number");
    };
    if let Some(reason) = unfit(rule, search, result) {
        return Some(reason);
    }
    // One whose size isn't known (0) passes.
    if result.size > 0 && result.size < rule.min_size_mb * MB {
        return because("Too small");
    }
    if rule.max_size_mb > 0 && result.size > rule.max_size_mb * MB {
        return because("Too large");
    }
    if last > 0 && episode > last {
        return because("Not out yet");
    }
    if rule.episode_type == Wanted::Recent && episode <= search.progress {
        return because("Watched");
    }
    if search.file_to_fix(result).is_some() {
        return None;
    }
    if search.have.contains(&episode) {
        return because("In library");
    }
    if search.grabbed.contains_key(&episode) {
        return because("Already grabbed");
    }
    let version = fixes::version(&result.name);
    let is_fixed = search.results.iter().any(|other| {
        fixes::version(&other.name) > version
            && fixes::is_same_release(&other.name, &result.name)
            && unfit(rule, search, other).is_none()
    });
    if is_fixed {
        return because("Newer version out");
    }
    None
}

/// Lower is better.
fn rank(rule: &Rule, result: &TorrentResult) -> (Option<usize>, Option<usize>, i32) {
    let (group, resolution) = (group_rank(rule, result), resolution_rank(rule, result));
    (group, resolution, -result.seeders)
}

/// Which of the rule's groups it's from; the same for all without any.
fn group_rank(rule: &Rule, result: &TorrentResult) -> Option<usize> {
    if rule.release_groups.is_empty() {
        return Some(0);
    }
    let mut groups = rule.release_groups.iter();
    groups.position(|g| g.eq_ignore_ascii_case(&result.release_group))
}

fn resolution_rank(rule: &Rule, result: &TorrentResult) -> Option<usize> {
    if rule.resolutions.is_empty() {
        return Some(0);
    }
    let mut resolutions = rule.resolutions.iter();
    resolutions.position(|r| plain_resolution(r) == result.resolution)
}

/// The last episode that can be out; 0 when that's not known. What's known of
/// the anime may be a day old, and its next episode out since.
fn last_episode(media: &Media, now: i64) -> i32 {
    let known = media.total_episodes();
    match &media.next_airing_episode {
        Some(next) if media.episodes.is_none_or(|n| n <= 0) && next.airing_at <= now => {
            known.max(next.episode)
        }
        _ => known,
    }
}

#[cfg(test)]
mod tests {
    use std::slice;

    use super::*;
    use crate::torrents::files::tests::torrent;
    use crate::torrents::release::describe;
    use crate::torrents::season::tests::anime;

    const NOW: i64 = 1_700_000_000;

    fn release(name: &str, seeders: i32) -> TorrentResult {
        let mut result = TorrentResult {
            name: name.into(),
            info_hash: name.into(),
            seeders,
            ..TorrentResult::default()
        };
        describe(&mut result);
        result
    }

    fn search(results: Vec<TorrentResult>) -> Search {
        let media = anime(&["Sousou no Frieren", "Frieren"], 12, None);
        Search {
            season: Season::of(&media, "Frieren"),
            media: Arc::new(media),
            title: "Frieren".into(),
            progress: 1,
            have: HashSet::from([3]),
            grabbed: HashMap::from([(4, "[A] Frieren - 04 [1080p]".to_owned())]),
            files: Vec::new(),
            tried: HashSet::new(),
            is_here: true,
            results,
        }
    }

    fn verdicts(rule: &Rule, results: Vec<TorrentResult>) -> Vec<(String, String)> {
        let published = vec![NOW - 600; results.len()];
        choose(rule, &search(results), &published, NOW)
            .into_iter()
            .map(|c| {
                let verdict = match c.verdict {
                    Verdict::Grab(_) => "Grab".to_owned(),
                    Verdict::Skip(reason) => reason,
                };
                (c.result.name, verdict)
            })
            .collect()
    }

    fn verdict_of(rule: &Rule, name: &str) -> String {
        verdicts(rule, vec![release(name, 5)]).remove(0).1
    }

    #[test]
    fn says_why_not() {
        let rule = Rule {
            resolutions: vec!["1080".into(), "720".into()],
            exclude_terms: vec!["hevc".into()],
            ..Rule::default()
        };
        for (name, expected) in [
            ("[A] Frieren - 02 [1080p]", "Grab"),
            ("[A] Frieren - 01 [1080p]", "Watched"),
            ("[A] Frieren - 03 [1080p]", "In library"),
            ("[A] Frieren - 04 [1080p]", "Already grabbed"),
            ("[A] Frieren - 13 [1080p]", "Not out yet"),
            ("[A] Frieren - 02 [480p]", "Other resolution"),
            ("[A] Frieren - 02 [1080p HEVC]", "Has hevc"),
            ("[A] Frieren (01-12) [1080p]", "Batch"),
            ("[A] Frieren [1080p]", "No episode number"),
            ("[A] Bleach - 02 [1080p]", "Other title"),
            ("Frieren S01E02 1080p WEB H264-A", "Grab"),
            ("[A] Frieren S2 - 02 [1080p]", "Other season"),
            (
                "[A] Sousou no Frieren 2nd Season - 02 [1080p]",
                "Other season",
            ),
        ] {
            assert_eq!(verdict_of(&rule, name), expected, "{name}");
        }
    }

    #[test]
    fn picks_the_best_release_of_each_episode() {
        let rule = Rule {
            release_groups: vec!["B".into(), "A".into()],
            resolutions: vec!["1080".into(), "720".into()],
            ..Rule::default()
        };
        let results = vec![
            release("[A] Frieren - 05 [1080p]", 500),
            release("[B] Frieren - 05 [720p]", 2),
            release("[B] Frieren - 05 [1080p]", 1),
            release("[A] Frieren - 02 [720p]", 9),
            release("[A] Frieren - 02 [720p] v2", 20),
            release("[C] Frieren - 02 [1080p]", 99),
        ];
        let grabbed: Vec<_> = verdicts(&rule, results)
            .into_iter()
            .filter(|(_, verdict)| verdict == "Grab")
            .map(|(name, _)| name)
            .collect();
        assert_eq!(
            grabbed,
            ["[A] Frieren - 02 [720p] v2", "[B] Frieren - 05 [1080p]"]
        );
    }

    #[test]
    fn waits_for_a_better_release() {
        let mut rule = Rule {
            delay_minutes: 30,
            ..Rule::default()
        };
        let name = "[A] Frieren - 02 [1080p]";
        assert_eq!(verdict_of(&rule, name), "Waiting (20 min)");
        rule.delay_minutes = 10;
        assert_eq!(verdict_of(&rule, name), "Grab");
    }

    #[test]
    fn keeps_rules_as_aniko_does() {
        let db = Db::in_memory();
        let raw = r#"{"id":7,"enabled":true,"mediaId":154587,"title":"Frieren","releaseGroups":["SubsPlease"],
            "resolutions":["1080"],"additionalTerms":[],"episodeType":"all","minSeeders":3,"provider":"nyaa"}"#;
        let rule: Rule = serde_json::from_str(raw).unwrap();
        assert_eq!((rule.episode_type, rule.min_seeders), (Wanted::All, 3));
        save_rule(&db, &Rule { id: 0, ..rule }).unwrap();
        let mut saved = rules(&db).unwrap().remove(0);
        assert_eq!((saved.id, saved.media_id), (1, 154_587));
        saved.enabled = false;
        save_rule(&db, &saved).unwrap();
        assert_eq!(rules(&db).unwrap(), [saved.clone()]);
        assert!(saved.batches);
        for episode in [2, 3] {
            remember(&db, &saved, &key(154_587, episode), "two").unwrap();
        }
        remember(&db, &saved, &fix_key("AB"), "three").unwrap();
        let of = |episode| grabbed_as(&db, &key(154_587, episode));
        assert_eq!((of(2), of(4)), (Some("two".into()), None));
        assert!(grabbed_as(&db, "fix:ab").is_some());
        let names = || -> Vec<_> { grabbed(&db).unwrap().into_iter().map(|g| g.name).collect() };
        assert_eq!(names(), ["two"]);
        rename_grabbed(&db, (154_587, 2), "two v2").unwrap();
        assert_eq!((names().len(), of(2)), (2, Some("two v2".into())));
        delete_rule(&db, 1).unwrap();
        assert!(rules(&db).unwrap().is_empty());
    }

    fn local(name: &str, episode: i32) -> LocalFile {
        LocalFile {
            path: format!("/anime/Frieren/{name}").into(),
            media_id: 1,
            episode,
            ..LocalFile::default()
        }
    }

    fn takes(rule: &Rule, search: &Search) -> Vec<(String, Take)> {
        let published = vec![NOW - 600; search.results.len()];
        let candidates = choose(rule, search, &published, NOW).into_iter();
        candidates
            .filter_map(|c| match c.verdict {
                Verdict::Grab(take) => Some((c.result.name, take)),
                Verdict::Skip(_) => None,
            })
            .collect()
    }

    #[test]
    fn takes_a_fixed_release_for_the_file_it_fixes() {
        let rule = Rule::default();
        let fix = "[A] Frieren - 04v2 [1080p] [99999999].mkv";
        let results = vec![
            release("[A] Frieren - 04 [1080p]", 50),
            release(fix, 5),
            release("[A] Frieren - 04v2 [720p]", 50),
            release("[B] Frieren - 04v3 [1080p]", 50),
            release("[A] Frieren - 03v2 [1080p]", 50),
            release("[A] Frieren - 02 [1080p]", 50),
            release("[A] Frieren - 02 REPACK [1080p]", 1),
        ];
        let mut search = search(results);
        let first = ("[A] Frieren - 02 REPACK [1080p]".to_owned(), Take::Episode);
        // It isn't here yet, or was renamed.
        assert_eq!(takes(&rule, &search), slice::from_ref(&first));
        search.files = vec![local("Frieren 4.mkv", 4)];
        assert_eq!(takes(&rule, &search), slice::from_ref(&first));

        search.files = vec![local("[A] Frieren - 04 [1080p][ABCD1234].mkv", 4)];
        let both = [first.clone(), (fix.to_owned(), Take::Fix)];
        assert_eq!(takes(&rule, &search), both);
        // Not again, nor for one that's watched or on another computer.
        let mut tried = Search {
            tried: HashSet::from([fix.to_lowercase()]),
            ..search
        };
        assert_eq!(takes(&rule, &tried), slice::from_ref(&first));
        tried.tried.clear();
        tried.is_here = false;
        assert_eq!(takes(&rule, &tried), [first]);
        tried.is_here = true;
        tried.progress = 4;
        assert!(takes(&rule, &tried).is_empty());
    }

    #[test]
    fn takes_one_torrent_for_a_finished_season() {
        let files = |numbers: std::ops::RangeInclusive<i32>| -> Vec<(String, u64)> {
            numbers
                .map(|n| (format!("[A] Frieren - {n:02}.mkv"), 700 << 20))
                .collect()
        };
        let get = |result: &TorrentResult| match result.name.as_str() {
            "[A] Frieren (01-12) [1080p]" => Ok(torrent("Frieren", &files(1..=12))),
            "[A] Frieren (01-06) [1080p]" => Ok(torrent("Frieren", &files(1..=6))),
            _ => Err(Error::new("404")),
        };
        let results = vec![
            release("[A] Frieren - 02 [1080p]", 500),
            release("[A] Frieren (01-06) [1080p]", 100),
            release("[A] Frieren (01-12) [1080p]", 50),
            release("[A] Frieren (01-12) [1080p][HEVC]", 70),
            release("[A] Frieren S2 (01-12) [1080p]", 90),
            release("[B] Frieren (01-12) [1080p]", 90),
        ];
        let mut rule = Rule {
            release_groups: vec!["A".into()],
            ..Rule::default()
        };
        let mut found = search(results);
        let look = |rule: &Rule, search: &Search| {
            let published = vec![NOW - 600; search.results.len()];
            let mut candidates = choose(rule, search, &published, NOW);
            let batch = find_batch(rule, search, &mut candidates, get);
            let verdicts = candidates.into_iter().map(|c| match c.verdict {
                Verdict::Grab(take) => format!("{take:?}"),
                Verdict::Skip(reason) => reason,
            });
            (batch, verdicts.collect::<Vec<_>>())
        };
        // Those that air come one by one.
        assert_eq!(look(&rule, &found).1[5], "Episode");
        Arc::make_mut(&mut found.media).status = "FINISHED".into();
        let (batch, verdicts) = look(&rule, &found);
        assert_eq!(
            verdicts,
            [
                "Not all that's missing",
                "Season",
                "No torrent file",
                "Other season",
                "Other group",
                "In the batch"
            ]
        );
        // The first is watched, the third here, the fourth on its way.
        let batch = batch.unwrap();
        let wanted = batch
            .files
            .iter()
            .filter(|(_, is_wanted)| *is_wanted)
            .count();
        assert!(!batch.is_whole && wanted == 9);
        // Another computer only takes all of a torrent.
        found.is_here = false;
        assert!(look(&rule, &found).0.is_none());
        found.is_here = true;
        rule.batches = false;
        assert_eq!(look(&rule, &found).1[5], "Episode");
    }
}
