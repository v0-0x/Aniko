//! The auto downloader: rules for which releases of an anime to download as
//! they come out.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};

use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};

use super::release::plain_resolution;
use super::search::search_words;
use super::season::Season;
use super::{magnet, provider, send};
use crate::anilist::{Media, MediaId, MediaKind};
use crate::backend::{Backend, NoticeKind};
use crate::db::{Db, to_json};
use crate::library;
use crate::notifications::{self, News, Topic};
use crate::providers::TorrentResult;
use crate::util::text::{first_non_empty, normalize_title, similarity};
use crate::util::{Error, Result, unix_now};

/// How long it's remembered when a release without a date was first seen.
const FORGET_AFTER: i64 = 7 * 24 * 3600;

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
    Grab,
    Skip(String),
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
        "SELECT title, created_at FROM autodownload_items ORDER BY created_at DESC LIMIT 30",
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

fn was_grabbed(db: &Db, id: MediaId, episode: i32) -> bool {
    let sql = "SELECT 1 FROM autodownload_items WHERE key = ?1";
    let found = db
        .conn()
        .query_row(sql, [key(id, episode)], |_| Ok(()))
        .optional();
    // When it can't be told, rather not than twice.
    !matches!(found, Ok(None))
}

fn remember(db: &Db, rule: &Rule, episode: i32, name: &str) -> Result<()> {
    db.conn().execute(
        "INSERT OR IGNORE INTO autodownload_items(key, rule_id, title, created_at)
         VALUES(?1, ?2, ?3, ?4)",
        params![key(rule.media_id, episode), rule.id, name, unix_now()],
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

/// What a rule would do now, without doing it.
pub fn test(backend: &Backend, rule: &Rule) -> Result<Vec<Candidate>> {
    let search = Search::new(backend, rule)?;
    let first_seen = backend.torrents.auto.first_seen(&search.results, false);
    Ok(choose(rule, &search, &first_seen, unix_now()))
}

fn run_rule(backend: &Backend, rule: &Rule) -> Result<usize> {
    let search = Search::new(backend, rule)?;
    let first_seen = backend.torrents.auto.first_seen(&search.results, true);
    let candidates = choose(rule, &search, &first_seen, unix_now());
    let mut added = 0;
    for Candidate { result, .. } in candidates.iter().filter(|c| c.verdict == Verdict::Grab) {
        let Some(episode) = result.episode_number else {
            continue;
        };
        let link = match magnet(backend, result) {
            Ok(link) => link,
            Err(e) => {
                crate::log!("auto downloader: {e}");
                continue;
            }
        };
        // Without a client the other episodes would fail the same way.
        send(backend, rule.media_id, vec![link])?;
        remember(&backend.db, rule, episode, &result.name)?;
        let news = News {
            title: rule.title.clone(),
            text: format!("The auto downloader took {}", result.name),
            topic: Topic::AutoDownload,
            media: Some((MediaKind::Anime, rule.media_id)),
            ..News::default()
        };
        notifications::record(backend, news, backend.settings().notify.downloads);
        let text = format!("Auto downloader: added {}", result.name);
        backend.notify(NoticeKind::Success, text);
        added += 1;
    }
    Ok(added)
}

/// What a rule chooses from.
struct Search {
    media: Arc<Media>,
    title: String,
    season: Option<Season>,
    progress: i32,
    /// The episodes that are here, or were downloaded before.
    have: HashSet<i32>,
    grabbed: HashSet<i32>,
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
        let results = provider(backend, &rule.provider).search(&text)?;
        let numbers: HashSet<i32> = results.iter().filter_map(|r| r.episode_number).collect();
        Ok(Self {
            season: Season::of(&media, &title),
            title,
            progress: entry.map_or(0, |e| e.progress),
            have: backend
                .files()
                .episodes(rule.media_id)
                .into_iter()
                .collect(),
            grabbed: numbers
                .into_iter()
                .filter(|n| was_grabbed(&backend.db, rule.media_id, *n))
                .collect(),
            media,
            results,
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
    let mut first_out: HashMap<i32, i64> = HashMap::new();
    for (index, result) in results.iter().enumerate() {
        let (None, Some(episode)) = (&skipped[index], result.episode_number) else {
            continue;
        };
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
                None if rule.delay_minutes > 0 && left > 0 => {
                    Verdict::Skip(format!("Waiting ({} min)", (left + 59) / 60))
                }
                None if best.get(&episode) == Some(&index) => Verdict::Grab,
                None => Verdict::Skip("Worse release".into()),
            };
            Candidate {
                result: result.clone(),
                verdict,
            }
        })
        .collect();
    candidates.sort_by_key(|c| (c.result.episode_number, c.verdict != Verdict::Grab));
    candidates
}

/// Why the rule doesn't want a release, or `None` when it does.
fn skip(rule: &Rule, search: &Search, last: i32, result: &TorrentResult) -> Option<String> {
    const MB: i64 = 1 << 20;
    let because = |reason: &str| Some(reason.to_owned());
    if result.is_batch {
        return because("Batch");
    }
    let Some(episode) = result.episode_number else {
        return because("No episode number");
    };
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
    if search.have.contains(&episode) {
        return because("In library");
    }
    if search.grabbed.contains(&episode) {
        return because("Already grabbed");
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
    use super::*;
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
            grabbed: HashSet::from([4]),
            results,
        }
    }

    fn verdicts(rule: &Rule, results: Vec<TorrentResult>) -> Vec<(String, String)> {
        let published = vec![NOW - 600; results.len()];
        choose(rule, &search(results), &published, NOW)
            .into_iter()
            .map(|c| {
                let verdict = match c.verdict {
                    Verdict::Grab => "Grab".to_owned(),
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
        remember(&db, &saved, 2, "two").unwrap();
        assert!(was_grabbed(&db, 154_587, 2) && !was_grabbed(&db, 154_587, 3));
        assert_eq!(grabbed(&db).unwrap()[0].name, "two");
        delete_rule(&db, 1).unwrap();
        assert!(rules(&db).unwrap().is_empty());
    }
}
