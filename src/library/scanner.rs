//! Keeps the library's index in step with its folders.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::look::{Look, Memory, Scope, is_under};
use super::matcher::{Catalogue, MATCHER_VERSION, Matcher};
use super::moves::{Moves, origins};
use super::store::Found;
use super::{LocalFile, Store};
use crate::db::Db;
use crate::settings::LibrarySettings;
use crate::util::{Error, Result, files, unix_now};

const VERSION_KEY: &str = "library:matcher-version";

/// Where the drives begin that the library's folders were on when they last
/// had videos.
const DRIVES_KEY: &str = "library:drives";

/// The library's folders whose drives aren't there, as the user was told.
const MISSING_KEY: &str = "library:missing";

const LAST_KEY: &str = "library:last-look";

/// Goes up when other files are looked for than before: all folders are then
/// read again, once.
const LOOK_VERSION: u32 = 1;

type Drives = HashMap<PathBuf, PathBuf>;

/// How the folders were last looked into.
#[derive(Default, PartialEq, Serialize, Deserialize)]
struct Last {
    version: u32,
    ignored: Vec<String>,
    at: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScanProgress {
    pub message: String,
    pub done: usize,
    /// 0 while it isn't known.
    pub total: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScanResult {
    pub added: usize,
    pub removed: usize,
    pub moves: Moves,
    /// Whether anything about the library's files is different now.
    pub has_changed: bool,
    /// Folders whose drives aren't there, but for those that were told of
    /// before.
    pub missing: Vec<PathBuf>,
}

/// Brings the index up to date with the folders in `scope`, and matches what's
/// new in them. `coming` is told of folders that weren't known, before they're
/// read.
pub fn scan(
    db: &Db,
    store: &Store,
    catalogue: &impl Catalogue,
    settings: &LibrarySettings,
    scope: &Scope,
    mut progress: impl FnMut(ScanProgress),
    coming: impl FnMut(&Path),
) -> Result<ScanResult> {
    let nothing = || Error::new("No library folder found. Add one in Settings › Library.");
    if settings.folders.is_empty() {
        return Err(nothing());
    }
    let mut last = db.get_kv::<Last>(LAST_KEY).unwrap_or_default();
    let is_same = last.version == LOOK_VERSION && last.ignored == settings.ignore_patterns;
    let mut scope = scope.clone();
    scope.everything |= !is_same;
    if scope.everything {
        progress(ScanProgress {
            message: "Looking for videos…".into(),
            ..ScanProgress::default()
        });
    }

    let before = by_path(store.all()?);
    let memory = store.folders()?;
    let mut look = Look::new(settings, memory.clone(), before.values());
    look.run(&scope, coming);
    look.look_at_files(before.values(), &scope, last.at);
    let is_unreadable = settings.folders.iter().all(|r| look.failed.contains(r));
    if is_unreadable && before.is_empty() {
        return Err(nothing());
    }

    let drives = db.get_kv::<Drives>(DRIVES_KEY).unwrap_or_default();
    let gone = Removed::find(&before, &mut look, &memory, &settings.folders, &drives);
    if !is_same {
        // What couldn't be read now is to be, once it can.
        for (dir, known) in &mut look.memory {
            if !look.present.contains(dir) {
                known.changed = None;
            }
        }
    }
    let mut result = save(store, &before, &look, &gone.files, settings)?;
    if !is_same || look.looked_at_files {
        last = Last {
            version: LOOK_VERSION,
            ignored: settings.ignore_patterns.clone(),
            at: unix_now(),
        };
        db.set_kv(LAST_KEY, &last)?;
    }
    // After the files: what's remembered as read isn't read again.
    if look.memory != memory {
        store.save_folders(&look.memory, &memory)?;
    }
    let now = drives_now(&settings.folders, &look, drives.clone());
    if now != drives {
        db.set_kv(DRIVES_KEY, &now)?;
    }
    result.missing = missing(db, &look, gone.missing_roots, &scope)?;

    let has_matched = match_files(db, store, catalogue, settings, &scope, &look, progress)?;
    result.has_changed |= has_matched;
    Ok(result)
}

fn by_path(files: Vec<LocalFile>) -> HashMap<PathBuf, LocalFile> {
    files.into_iter().map(|f| (f.path.clone(), f)).collect()
}

/// Takes in the files that came, went, moved or were written to.
fn save(
    store: &Store,
    before: &HashMap<PathBuf, LocalFile>,
    look: &Look<'_>,
    gone: &[PathBuf],
    settings: &LibrarySettings,
) -> Result<ScanResult> {
    let mut new = Vec::new();
    let mut written = Vec::new();
    let mut unmatched = Vec::new();
    for (path, &(size, mod_time)) in &look.found {
        match before.get(path) {
            // One that was added without a scan may have come from elsewhere.
            Some(old) if (old.size, old.mod_time) == (size, mod_time) => {
                if !gone.is_empty() && !old.is_by_hand() && old.media_id == 0 {
                    unmatched.push(old.clone());
                }
            }
            Some(old) => written.push(LocalFile {
                size,
                mod_time,
                ..old.clone()
            }),
            None => {
                let identity = (size, mod_time);
                let file = LocalFile::found(path.clone(), identity, &settings.folders);
                new.push(file);
            }
        }
    }
    if new.is_empty() && written.is_empty() && gone.is_empty() {
        return Ok(ScanResult::default());
    }

    let gone_files: Vec<_> = gone.iter().filter_map(|path| before.get(path)).collect();
    // Those another file, or more of the same, is at the path of now.
    let replaced = written.iter().filter_map(|file| before.get(&file.path));
    let replaced: Vec<_> = replaced.filter(|f| f.is_by_hand()).collect();
    let by_hand = gone_files.iter().filter(|f| f.is_by_hand());
    let by_hand = by_hand.chain(&replaced).copied();
    let mut of_written = origins(&written.iter().collect::<Vec<_>>(), by_hand.clone(), true);
    let of_unmatched = origins(&unmatched.iter().collect::<Vec<_>>(), by_hand, false);
    unmatched.retain(|file| of_unmatched.contains_key(&file.path));
    written.append(&mut unmatched);
    of_written.extend(of_unmatched);
    let taken: HashSet<&PathBuf> = of_written.values().map(|file| &file.path).collect();
    let left = gone_files.iter().chain(&replaced).copied();
    let left = left.filter(|file| !taken.contains(&file.path));
    let mut origin_of = origins(&new.iter().collect::<Vec<_>>(), left, true);
    let added = new.len() - origin_of.len();
    let moves = origin_of.iter().chain(&of_written);
    let moves = Moves::new(moves.map(|(to, from)| (from.path.clone(), to.clone())));

    let forgotten = if added > 0 {
        store.forgotten()?
    } else {
        Vec::new()
    };
    let is_back: HashSet<&PathBuf> = forgotten.iter().map(|file| &file.path).collect();
    let others = |known: &HashMap<PathBuf, &LocalFile>| -> Vec<&LocalFile> {
        let others = new.iter().filter(|f| !known.contains_key(&f.path));
        // Those that are back are as they were in any case.
        others.filter(|f| !is_back.contains(&f.path)).collect()
    };
    origin_of.extend(origins(&others(&origin_of), forgotten.iter(), true));
    let gone_paths: HashSet<&PathBuf> = gone.iter().collect();
    let there = before.values().filter(|f| f.is_by_hand());
    let there = there.filter(|f| !gone_paths.contains(&f.path));
    origin_of.extend(origins(&others(&origin_of), there, false));
    origin_of.extend(of_written);

    // Another file at the path of one that was moved is a new one.
    let mut replaced = Vec::new();
    for file in &mut written {
        if moves.of(&file.path).is_some() && !origin_of.contains_key(&file.path) {
            replaced.push(file.path.clone());
            let identity = (file.size, file.mod_time);
            *file = LocalFile::found(file.path.clone(), identity, &settings.folders);
        }
    }
    let mut found: Vec<Found<'_>> = new
        .into_iter()
        .chain(written)
        .map(|file| Found {
            origin: origin_of.get(&file.path).copied(),
            file,
        })
        .collect();
    found.sort_by(|a, b| a.file.path.cmp(&b.file.path));
    replaced.extend(gone.iter().cloned());
    store.save_found(&found, &replaced)?;
    let removed = gone.iter().filter(|path| moves.of(path).is_none());
    Ok(ScanResult {
        added,
        removed: removed.count(),
        moves,
        has_changed: true,
        missing: Vec::new(),
    })
}

/// Matches the files that are new or, unless it's only about some folders, all
/// that aren't matched. Says whether that changed any.
fn match_files(
    db: &Db,
    store: &Store,
    catalogue: &impl Catalogue,
    settings: &LibrarySettings,
    scope: &Scope,
    look: &Look<'_>,
    mut progress: impl FnMut(ScanProgress),
) -> Result<bool> {
    let matched_with = db.get_kv::<u32>(VERSION_KEY).unwrap_or(0);
    let rematch = scope.rematch || matched_with < MATCHER_VERSION;
    let tries_all = scope.changed.is_empty() || scope.everything || !scope.check.is_empty();
    let before: HashMap<PathBuf, LocalFile> = store
        .all()?
        .into_iter()
        .filter(|f| !f.is_by_hand())
        .filter(|f| rematch || f.media_id == 0 && (tries_all || look.found.contains_key(&f.path)))
        .map(|f| (f.path.clone(), f))
        .collect();
    let to_match = before.values().cloned();
    let mut files: Vec<_> = to_match
        .map(|file| {
            let identity = (file.size, file.mod_time);
            LocalFile::found(file.path, identity, &settings.folders)
        })
        .collect();
    files.sort_by(|a, b| a.path.cmp(&b.path));
    let mut is_incomplete = false;
    if !files.is_empty() {
        let mut matcher = Matcher::new(
            catalogue,
            settings.match_threshold,
            settings.match_outside_list,
        );
        matcher.match_files(&mut files, |done, total, title| {
            progress(ScanProgress {
                message: format!("Matching {title}"),
                done,
                total,
            });
        });
        is_incomplete = matcher.incomplete;
    }
    if is_incomplete {
        keep_earlier_matches(&mut files, &before);
    }
    files.retain(|file| before.get(&file.path) != Some(file));
    if !files.is_empty() {
        store.save_matches(&files, &before)?;
    }
    if !is_incomplete && matched_with != MATCHER_VERSION {
        db.set_kv(VERSION_KEY, &MATCHER_VERSION)?;
    }
    Ok(!files.is_empty())
}

/// Notices missing folders that are back without a new drive telling so: on
/// Windows, those in the network, on a card in a reader that has its letter in
/// any case, or on a drive that's in a folder. Only looks at those.
#[derive(Default)]
pub struct Back {
    there: HashSet<PathBuf>,
}

impl Back {
    pub fn look(&mut self, db: &Db) -> Vec<PathBuf> {
        if !cfg!(windows) {
            return Vec::new();
        }
        let missing = db.get_kv::<Vec<PathBuf>>(MISSING_KEY).unwrap_or_default();
        let has_any = |root: &PathBuf| fs::read_dir(root).is_ok_and(|mut e| e.next().is_some());
        let there: HashSet<PathBuf> = missing.into_iter().filter(has_any).collect();
        let back = there.difference(&self.there).cloned().collect();
        self.there = there;
        back
    }
}

/// Which folders to tell of that their drives aren't there: each once, until
/// they're back, or when the user asked to look everywhere.
fn missing(db: &Db, look: &Look<'_>, now: Vec<PathBuf>, scope: &Scope) -> Result<Vec<PathBuf>> {
    let told = db.get_kv::<Vec<PathBuf>>(MISSING_KEY).unwrap_or_default();
    let mut still = told.clone();
    still.retain(|root| look.memory.contains_key(root) && !look.present.contains(root));
    let new = now.iter().filter(|root| !still.contains(root));
    let new: Vec<PathBuf> = new.cloned().collect();
    still.extend(new.iter().cloned());
    if still != told {
        db.set_kv(MISSING_KEY, &still)?;
    }
    Ok(if scope.everything { now } else { new })
}

/// The drives of the folders, where those without videos had theirs.
fn drives_now(roots: &[PathBuf], look: &Look<'_>, mut before: Drives) -> Drives {
    let drive = |root: &PathBuf| {
        let known = before.remove(root);
        let has_videos = || look.found.keys().any(|path| path.starts_with(root));
        let drive = if look.read.contains(root) && has_videos() {
            files::drive_of(root)
        } else {
            known
        };
        Some((root.clone(), drive?))
    };
    roots.iter().filter_map(drive).collect()
}

/// A file AniList couldn't confirm a match for this time keeps its old one.
fn keep_earlier_matches(files: &mut [LocalFile], before: &HashMap<PathBuf, LocalFile>) {
    for file in files.iter_mut().filter(|f| f.media_id == 0) {
        let old = before.get(&file.path);
        if let Some(old) = old.filter(|f| f.media_id != 0) {
            file.media_id = old.media_id;
            file.episode = old.episode;
            file.kind = old.kind;
            file.match_score = old.match_score;
        }
    }
}

#[derive(Default)]
struct Removed {
    files: Vec<PathBuf>,
    missing_roots: Vec<PathBuf>,
}

impl Removed {
    /// The indexed files that are really gone: a drive that isn't connected,
    /// or a folder that can't be read, never costs the matches made in it.
    /// What `look` has of folders on a drive that isn't there becomes what it
    /// was before.
    fn find(
        before: &HashMap<PathBuf, LocalFile>,
        look: &mut Look<'_>,
        memory: &Memory,
        roots: &[PathBuf],
        drives: &Drives,
    ) -> Self {
        let is_gone_from = |path: &PathBuf| {
            let was_read = |dir: &Path| look.read.contains(dir);
            !look.found.contains_key(path)
                && !is_under(path, &look.failed)
                && (is_under(path, &look.gone) || look.nearest(path).is_some_and(was_read))
        };
        let (gone, kept): (Vec<&PathBuf>, Vec<&PathBuf>) =
            before.keys().partition(|path| is_gone_from(path));
        // A folder that can be read but is suddenly empty is most likely
        // where a drive should be mounted, unless its drive is there.
        let is_missing = |root: &&PathBuf| {
            let has = |files: &[&PathBuf]| files.iter().any(|path| path.starts_with(root));
            look.failed.contains(root) && has(&kept)
                || has(&gone)
                    && !has(&kept)
                    && !look.found.keys().any(|path| path.starts_with(root))
                    && !drives
                        .get(*root)
                        .is_some_and(|drive| files::is_drive(drive))
        };
        let missing_roots: Vec<PathBuf> = roots.iter().filter(is_missing).cloned().collect();
        let left_library = before.keys().filter(|path| !is_under(path, roots));
        let gone = gone.into_iter().filter(|path| {
            is_under(path, roots) && !is_under(path, &missing_roots) && is_gone(path)
        });
        let files: HashSet<PathBuf> = gone.chain(left_library).cloned().collect();
        for (dir, known) in memory {
            if is_under(dir, &missing_roots) {
                look.memory.insert(dir.clone(), known.clone());
            }
        }
        look.present.retain(|dir| !is_under(dir, &missing_roots));
        Self {
            files: files.into_iter().collect(),
            missing_roots,
        }
    }
}

fn is_gone(path: &Path) -> bool {
    fs::symlink_metadata(path).is_err_and(|e| e.kind() == ErrorKind::NotFound)
        // Still there, but ignored by a pattern added since.
        || path.exists()
}

/// The first pattern a name is skipped for.
pub(super) fn ignored_by<'a>(name: &str, patterns: &'a [String]) -> Option<&'a str> {
    let name: Vec<char> = name.to_lowercase().chars().collect();
    let is_match = |p: &&String| wildcard(&p.to_lowercase().chars().collect::<Vec<_>>(), &name);
    patterns.iter().find(is_match).map(String::as_str)
}

/// Matches `*` (anything) and `?` (any one character).
fn wildcard(pattern: &[char], text: &[char]) -> bool {
    match pattern.split_first() {
        None => text.is_empty(),
        Some(('*', rest)) => (0..=text.len()).any(|i| wildcard(rest, &text[i..])),
        Some((c, rest)) => text
            .split_first()
            .is_some_and(|(t, text)| (*c == '?' || c == t) && wildcard(rest, text)),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::anilist::{Media, MediaId};

    struct OneAnime {
        online: bool,
    }

    impl Catalogue for OneAnime {
        fn listed(&self) -> Vec<Arc<Media>> {
            Vec::new()
        }
        fn search(&self, _title: &str) -> Option<Vec<Arc<Media>>> {
            let media =
                serde_json::json!({"id": 1, "format": "TV", "title": {"romaji": "Mushishi"}});
            self.online
                .then(|| vec![serde_json::from_value(media).unwrap()])
        }
        fn details(&self, _id: MediaId) -> Option<Arc<Media>> {
            None
        }
    }

    struct Fixture {
        dir: tempfile::TempDir,
        db: Arc<Db>,
        store: Store,
        settings: LibrarySettings,
    }

    impl Fixture {
        fn new(files: &[&str]) -> Self {
            let dir = tempfile::tempdir().unwrap();
            let db = Arc::new(Db::in_memory());
            let fixture = Self {
                store: Store::new(Arc::clone(&db)),
                settings: LibrarySettings {
                    folders: vec![dir.path().join("lib")],
                    ..LibrarySettings::default()
                },
                db,
                dir,
            };
            files.iter().for_each(|f| fixture.write(f));
            fixture
        }

        fn path(&self, name: &str) -> PathBuf {
            self.dir.path().join("lib").join(name)
        }

        fn write(&self, name: &str) {
            fs::create_dir_all(self.path(name).parent().unwrap()).unwrap();
            fs::write(self.path(name), name).unwrap();
        }

        /// As the user asks for it.
        fn scan(&self, online: bool, full: bool) -> Result<ScanResult> {
            self.look(
                online,
                &Scope {
                    everything: true,
                    rematch: full,
                    ..Scope::default()
                },
            )
        }

        /// As at the start: only what changed is read.
        fn check(&self) -> ScanResult {
            let scope = Scope {
                check: self.settings.folders.clone(),
                ..Scope::default()
            };
            self.look(true, &scope).unwrap()
        }

        /// The folders that this reads, below the library's.
        fn read_by(&self, scope: &Scope) -> Vec<String> {
            let files = self.files();
            let memory = self.store.folders().unwrap();
            let mut look = Look::new(&self.settings, memory, files.iter());
            look.run(scope, |_| {});
            let root = &self.settings.folders[0];
            let read = look.read.iter();
            let read = read.map(|dir| dir.strip_prefix(root).unwrap_or(dir));
            let mut read: Vec<_> = read.map(on_any_system).collect();
            read.sort();
            read
        }

        fn look(&self, online: bool, scope: &Scope) -> Result<ScanResult> {
            let catalogue = OneAnime { online };
            scan(
                &self.db,
                &self.store,
                &catalogue,
                &self.settings,
                scope,
                |_| {},
                |_| {},
            )
        }

        /// As if nothing had changed in the folders for a while.
        fn settle(&self) {
            let before = self.store.folders().unwrap();
            let mut settled = before.clone();
            for (dir, known) in &mut settled {
                if let Ok(meta) = fs::metadata(dir) {
                    known.changed = files::time_of_change(&meta);
                }
            }
            self.store.save_folders(&settled, &before).unwrap();
        }

        fn files(&self) -> Vec<LocalFile> {
            self.store.all().unwrap()
        }
    }

    #[test]
    fn finds_matches_and_forgets() {
        let f = Fixture::new(&[
            "Mushishi/Mushishi - 01.mkv",
            "Mushishi/Mushishi - 02.mkv",
            "Mushishi/sample.mkv",
            "Mushishi/.hidden.mkv",
            "Mushishi/notes.txt",
        ]);
        assert_eq!(f.scan(true, false).unwrap().added, 2);
        let matched: Vec<_> = f.files().iter().map(|x| (x.media_id, x.episode)).collect();
        assert_eq!(matched, [(1, 1), (1, 2)]);

        fs::remove_file(f.path("Mushishi/Mushishi - 02.mkv")).unwrap();
        let result = f.scan(true, false).unwrap();
        assert_eq!((result.added, result.removed), (0, 1));
    }

    #[test]
    fn a_missing_drive_keeps_its_matches() {
        let f = Fixture::new(&["Mushishi/Mushishi - 01.mkv"]);
        f.scan(true, false).unwrap();
        // As if one had been mounted there, or before that was kept.
        let root = f.settings.folders[0].clone();
        let of_its_own = Drives::from([(root.clone(), root)]);
        fs::remove_dir_all(f.path("Mushishi")).unwrap();
        for drives in [of_its_own, Drives::new()] {
            f.db.set_kv(DRIVES_KEY, &drives).unwrap();
            for _ in 0..2 {
                let result = f.scan(true, false).unwrap();
                assert_eq!(result.missing, f.settings.folders);
                assert_eq!(f.files().len(), 1);
            }
        }

        fs::remove_dir(f.path("")).unwrap();
        let result = f.scan(true, false).unwrap();
        assert_eq!(result.missing, f.settings.folders);
        assert_eq!(f.files().len(), 1);
    }

    #[test]
    fn an_emptied_folder_is_empty() {
        let f = Fixture::new(&["Mushishi/Mushishi - 01.mkv"]);
        f.scan(true, false).unwrap();
        fs::remove_dir_all(f.path("Mushishi")).unwrap();
        let result = f.scan(true, false).unwrap();
        assert_eq!((result.removed, result.missing), (1, Vec::new()));
        assert!(f.files().is_empty());
    }

    #[test]
    fn what_the_user_made_of_files_comes_back_with_them() {
        let names = [
            "A/A - 01.mkv",
            "A/A - 02.mkv",
            "A/A - 03.mkv",
            "B/B - 01.mkv",
        ];
        let f = Fixture::new(&names);
        f.scan(true, false).unwrap();
        let mut files = f.files();
        files[0] = files[0].clone().matched(42, 7);
        files[1].ignored = true;
        f.store.save(&files[..2]).unwrap();
        // Its drive isn't mounted in the library's folder.
        let away = f.dir.path().join("away");
        fs::rename(f.path("A"), &away).unwrap();
        fs::create_dir(f.path("A")).unwrap();
        assert_eq!(f.scan(true, false).unwrap().removed, 3);
        assert_eq!(f.files().len(), 1);

        fs::remove_dir(f.path("A")).unwrap();
        fs::rename(&away, f.path("A")).unwrap();
        assert_eq!(f.scan(true, false).unwrap().added, 3);
        let files = f.files();
        let first = &files[0];
        assert_eq!((first.media_id, first.episode, first.locked), (42, 7, true));
        assert!(files[1].ignored && !files[2].ignored && !files[2].locked);
        assert_eq!(f.scan(true, false).unwrap(), ScanResult::default());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn skips_names_that_arent_text() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;

        let f = Fixture::new(&["Mushishi/Mushishi - 01.mkv"]);
        let odd = OsStr::from_bytes(b"Mushishi - \xe902.mkv");
        fs::write(f.path("Mushishi").join(odd), "x").unwrap();
        for added in [1, 0, 0] {
            assert_eq!(f.scan(true, false).unwrap().added, added);
            assert_eq!(f.files().len(), 1);
        }
    }

    #[test]
    fn offline_scans_keep_matches_and_try_again() {
        let f = Fixture::new(&["Mushishi/Mushishi - 01.mkv"]);
        f.scan(false, false).unwrap();
        assert_eq!(f.files()[0].media_id, 0);
        f.scan(true, false).unwrap();
        assert_eq!(f.files()[0].media_id, 1);
        f.scan(false, true).unwrap();
        assert_eq!(f.files()[0].media_id, 1);
    }

    #[test]
    fn matches_made_by_hand_survive_a_full_scan() {
        let f = Fixture::new(&["Mushishi/Mushishi - 01.mkv"]);
        f.scan(true, false).unwrap();
        let by_hand = f.files()[0].clone().matched(42, 1);
        f.store.save(&[by_hand]).unwrap();
        f.scan(true, true).unwrap();
        assert_eq!(f.files()[0].media_id, 42);
    }

    #[test]
    fn matches_stay_when_a_name_is_written_otherwise() {
        let f = Fixture::new(&["Pokémon/pokémon - 01.mkv"]);
        f.scan(true, false).unwrap();
        let by_hand = f.files()[0].clone().matched(42, 1);
        f.store.save(&[by_hand]).unwrap();
        fs::remove_dir_all(f.path("Pokémon")).unwrap();
        f.write("Poke\u{301}mon/Poke\u{301}mon - 01.mkv");
        f.scan(false, false).unwrap();
        let files = f.files();
        assert_eq!((files.len(), files[0].media_id), (1, 42));
        assert_eq!(
            files[0].path,
            f.path("Poke\u{301}mon/Poke\u{301}mon - 01.mkv")
        );
    }

    #[test]
    fn reads_only_folders_that_changed() {
        let f = Fixture::new(&["A/1.mkv", "B/1.mkv", "B/Extra/2.mkv", "C/1.srt"]);
        let check = Scope {
            check: f.settings.folders.clone(),
            ..Scope::default()
        };
        assert_eq!(f.read_by(&check).len(), 5);
        assert_eq!(f.check().added, 3);
        f.settle();
        assert!(f.read_by(&check).is_empty());
        assert_eq!(f.check(), ScanResult::default());

        f.write("B/New/Deep/3.mkv");
        assert_eq!(f.read_by(&check), ["B", "B/New", "B/New/Deep"]);
        assert_eq!(f.check().added, 1);
        f.settle();
        fs::remove_dir_all(f.path("B/New")).unwrap();
        fs::remove_file(f.path("A/1.mkv")).unwrap();
        // Only one of them is known to have changed.
        let of_a = Scope {
            changed: HashSet::from([f.path("A")]),
            ..Scope::default()
        };
        assert_eq!(f.read_by(&of_a), ["A"]);
        assert_eq!(f.look(true, &of_a).unwrap().removed, 1);
        assert_eq!(f.check().removed, 1);
        assert_eq!(f.files().len(), 2);
    }

    #[test]
    fn a_folder_that_cant_say_that_it_changed_is_compared() {
        let f = Fixture::new(&["A/1.mkv", "A/1.srt", "B/Deep/1.mkv"]);
        f.check();
        let forget = || {
            let before = f.store.folders().unwrap();
            let mut memory = before.clone();
            memory.values_mut().for_each(|known| known.changed = None);
            f.store.save_folders(&memory, &before).unwrap();
        };
        let check = Scope {
            check: f.settings.folders.clone(),
            ..Scope::default()
        };
        forget();
        f.write("A/2.srt");
        assert!(f.read_by(&check).is_empty());
        f.write("A/2.mkv");
        fs::remove_dir_all(f.path("B/Deep")).unwrap();
        assert_eq!(f.read_by(&check), ["A", "B"]);
        let result = f.check();
        assert_eq!((result.added, result.removed), (1, 1));
    }

    #[test]
    fn notices_a_video_that_grew() {
        let f = Fixture::new(&["A/1.mkv"]);
        f.check();
        f.settle();
        fs::write(f.path("A/1.mkv"), "longer than before").unwrap();
        assert!(f.check().has_changed);
        assert_eq!(f.files()[0].size, 18);
    }

    #[test]
    fn a_new_pattern_has_all_read_again() {
        let mut f = Fixture::new(&["A/1.mkv", "A/2.mkv"]);
        f.check();
        f.settle();
        f.settings.ignore_patterns = vec!["2.*".into()];
        let result = f.look(true, &Scope::default()).unwrap();
        assert_eq!(result.removed, 1);
        f.settings.ignore_patterns.clear();
        assert_eq!(f.look(true, &Scope::default()).unwrap().added, 1);
    }

    #[test]
    fn a_folder_of_the_library_is_added_without_reading_others() {
        let mut f = Fixture::new(&["A/1.mkv"]);
        f.check();
        f.settle();
        let second = f.dir.path().join("second");
        fs::create_dir(&second).unwrap();
        fs::write(second.join("2.mkv"), "x").unwrap();
        f.settings.folders.push(second);
        assert_eq!(f.read_by(&Scope::default()).len(), 1);
        assert_eq!(f.look(true, &Scope::default()).unwrap().added, 1);
        f.settings.folders.remove(0);
        assert_eq!(f.look(true, &Scope::default()).unwrap().removed, 1);
        assert_eq!(f.store.folders().unwrap().len(), 1);
    }

    fn on_any_system(path: &Path) -> String {
        path.display().to_string().replace('\\', "/")
    }

    /// Matches a file by hand.
    fn match_by_hand(f: &Fixture, name: &str, id: MediaId, episode: i32) {
        let files = f.files();
        let file = files.iter().find(|file| file.path == f.path(name)).unwrap();
        let file = file.clone().matched(id, episode);
        f.store.save(&[file]).unwrap();
    }

    fn matches(f: &Fixture) -> Vec<(String, MediaId, i32)> {
        let root = &f.settings.folders[0];
        let name = |file: &LocalFile| {
            let name = file.path.strip_prefix(root).unwrap_or(&file.path);
            on_any_system(name)
        };
        let files = f.files();
        files
            .iter()
            .map(|file| (name(file), file.media_id, file.episode))
            .collect()
    }

    #[test]
    fn files_that_moved_keep_their_match() {
        let f = Fixture::new(&["Mushishi/Mushishi - 01.mkv", "Mushishi/other thing.mkv"]);
        f.check();
        match_by_hand(&f, "Mushishi/other thing.mkv", 42, 7);
        let mut ignored = f.files()[0].clone();
        ignored.ignored = true;
        f.store.save(&[ignored]).unwrap();
        f.settle();

        fs::rename(f.path("Mushishi"), f.path("Elsewhere")).unwrap();
        let result = f.check();
        assert_eq!(
            (result.added, result.removed, result.moves.len()),
            (0, 0, 2)
        );
        assert!(f.files()[0].ignored);
        f.settle();
        fs::rename(
            f.path("Elsewhere/other thing.mkv"),
            f.path("Unlike Before - 03.mkv"),
        )
        .unwrap();
        assert_eq!(f.check().moves.len(), 1);
        let last = matches(&f).pop().unwrap();
        assert_eq!(last, ("Unlike Before - 03.mkv".into(), 42, 7));
        assert!(f.store.forgotten().unwrap().is_empty());
    }

    #[test]
    fn a_new_name_that_says_something_else_is_matched_again() {
        let f = Fixture::new(&["Mushishi/Mushishi - 01.mkv"]);
        f.check();
        let to = f.path("Mushishi/Mushishi - 02.mkv");
        fs::rename(f.path("Mushishi/Mushishi - 01.mkv"), to).unwrap();
        assert_eq!(f.check().moves.len(), 1);
        assert_eq!(matches(&f), [("Mushishi/Mushishi - 02.mkv".into(), 1, 2)]);
    }

    #[test]
    fn a_copy_is_matched_as_the_first() {
        let f = Fixture::new(&["A/odd.mkv"]);
        f.check();
        match_by_hand(&f, "A/odd.mkv", 42, 7);
        fs::create_dir(f.path("B")).unwrap();
        let written = fs::metadata(f.path("A/odd.mkv")).unwrap().modified();
        for name in ["B/odd.mkv", "B/another.mkv"] {
            fs::copy(f.path("A/odd.mkv"), f.path(name)).unwrap();
            let copy = fs::File::options().append(true).open(f.path(name));
            copy.unwrap()
                .set_modified(*written.as_ref().unwrap())
                .unwrap();
        }
        let result = f.check();
        assert_eq!((result.added, result.moves.len()), (2, 0));
        let ids: Vec<_> = matches(&f).iter().map(|(_, id, _)| *id).collect();
        assert_eq!(ids, [42, 0, 42]);
        // It was moved after all: from one drive to another, say.
        fs::remove_dir_all(f.path("A")).unwrap();
        assert_eq!(f.check().removed, 1);
        assert_eq!(matches(&f)[1], ("B/odd.mkv".into(), 42, 7));
    }

    #[test]
    fn a_file_that_was_away_is_known_at_its_new_place() {
        let f = Fixture::new(&["A/odd.mkv", "A/2.mkv"]);
        f.check();
        match_by_hand(&f, "A/odd.mkv", 42, 7);
        let away = f.dir.path().join("away.mkv");
        fs::rename(f.path("A/odd.mkv"), &away).unwrap();
        assert_eq!(f.check().removed, 1);
        fs::rename(&away, f.path("strange.mkv")).unwrap();
        assert_eq!(f.check().added, 1);
        assert_eq!(matches(&f)[1], ("strange.mkv".into(), 42, 7));
    }

    #[test]
    fn matches_go_along_when_names_are_swapped() {
        let f = Fixture::new(&["A/1.mkv", "A/22.mkv", "A/333.mkv"]);
        f.check();
        match_by_hand(&f, "A/1.mkv", 41, 1);
        match_by_hand(&f, "A/22.mkv", 42, 2);
        let swap = |a: &str, b: &str| {
            fs::rename(f.path(a), f.path("x")).unwrap();
            fs::rename(f.path(b), f.path(a)).unwrap();
            fs::rename(f.path("x"), f.path(b)).unwrap();
        };
        swap("A/1.mkv", "A/22.mkv");
        f.check();
        let ids = |f: &Fixture| matches(f).iter().map(|m| m.1).collect::<Vec<_>>();
        assert_eq!(ids(&f), [42, 41, 0]);
        // Another file takes the place of one that moved.
        fs::rename(f.path("A/1.mkv"), f.path("A/4.mkv")).unwrap();
        fs::rename(f.path("A/333.mkv"), f.path("A/1.mkv")).unwrap();
        f.check();
        assert_eq!(ids(&f), [0, 41, 42]);
    }

    #[test]
    fn a_folder_of_the_library_that_moved_keeps_its_matches() {
        let mut f = Fixture::new(&["A/odd.mkv", "B/2.mkv"]);
        f.check();
        match_by_hand(&f, "A/odd.mkv", 42, 7);
        let to = f.dir.path().join("new");
        fs::rename(&f.settings.folders[0], &to).unwrap();
        f.settings.folders = vec![to];
        let result = f.look(true, &Scope::default()).unwrap();
        assert_eq!((result.moves.len(), result.removed), (2, 0));
        assert_eq!(matches(&f)[0], ("A/odd.mkv".into(), 42, 7));
    }

    #[test]
    fn a_drive_that_is_away_is_told_of_once() {
        let f = Fixture::new(&["A/1.mkv"]);
        f.check();
        match_by_hand(&f, "A/1.mkv", 42, 7);
        f.settle();
        let before = f.store.folders().unwrap();
        let away = f.dir.path().join("away");
        fs::rename(&f.settings.folders[0], &away).unwrap();
        assert_eq!(f.check().missing, f.settings.folders);
        assert!(f.check().missing.is_empty());
        // Unless the user asks.
        assert_eq!(f.scan(true, false).unwrap().missing, f.settings.folders);
        assert_eq!(f.store.folders().unwrap(), before);

        fs::rename(&away, &f.settings.folders[0]).unwrap();
        assert!(f.check().missing.is_empty());
        assert_eq!(matches(&f), [("A/1.mkv".into(), 42, 7)]);
        fs::rename(&f.settings.folders[0], &away).unwrap();
        assert_eq!(f.check().missing, f.settings.folders);
    }

    #[cfg(unix)]
    #[test]
    fn a_link_to_a_drive_that_comes_is_followed() {
        let f = Fixture::new(&["A/1.mkv"]);
        let drive = f.dir.path().join("drive");
        std::os::unix::fs::symlink(&drive, f.path("Linked")).unwrap();
        f.check();
        f.settle();
        fs::create_dir(&drive).unwrap();
        fs::write(drive.join("2.mkv"), "x").unwrap();
        let places = super::super::folders_on(
            std::slice::from_ref(&drive),
            &f.settings.folders,
            &f.store.folders().unwrap(),
        );
        assert_eq!(places, [f.path("Linked")]);
        let scope = Scope {
            check: places,
            ..Scope::default()
        };
        assert_eq!(f.look(true, &scope).unwrap().added, 1);
        fs::remove_dir_all(&drive).unwrap();
        assert_eq!(f.check().removed, 0);
        assert_eq!(f.files().len(), 2);
    }

    #[cfg(not(target_os = "linux"))]
    #[test]
    fn walks_a_folder_written_in_two_ways_once() {
        let mut f = Fixture::new(&["Mushishi/Mushishi - 01.mkv"]);
        f.settings.folders.push(f.dir.path().join("LIB"));
        assert_eq!(f.scan(true, false).unwrap().added, 1);
    }

    #[cfg(unix)]
    #[test]
    fn follows_links_without_looping() {
        let f = Fixture::new(&["Mushishi/Mushishi - 01.mkv"]);
        let elsewhere = f.dir.path().join("elsewhere");
        fs::create_dir(&elsewhere).unwrap();
        fs::write(elsewhere.join("Mushishi - 02.mkv"), "x").unwrap();
        std::os::unix::fs::symlink(&elsewhere, f.path("More")).unwrap();
        std::os::unix::fs::symlink(f.path(""), f.path("Mushishi/loop")).unwrap();
        assert_eq!(f.scan(true, false).unwrap().added, 2);
    }

    #[test]
    fn wildcards() {
        let ignored = |name| ignored_by(name, &["*NCOP*".into(), "?.mkv".into()]).is_some();
        assert!(ignored("Show ncop 1.mkv") && ignored("a.mkv"));
        assert!(!ignored("ab.mkv"));
    }
}
