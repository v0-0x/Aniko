//! Keeps the library's index in step with its folders.

use std::collections::{HashMap, HashSet};
use std::fs::{self, Metadata};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use super::matcher::{Catalogue, MATCHER_VERSION, Matcher};
use super::parse::is_video;
use super::{LocalFile, Store};
use crate::db::Db;
use crate::settings::LibrarySettings;
use crate::util::text::folded;
use crate::util::{Error, Result, files};

const VERSION_KEY: &str = "library:matcher-version";

/// Where the drives begin that the library's folders were on when they last
/// had videos.
const DRIVES_KEY: &str = "library:drives";

type Drives = HashMap<PathBuf, PathBuf>;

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
    /// Folders that look like a drive that isn't there.
    pub missing: Vec<PathBuf>,
}

/// Indexes the library folders and matches what's new in them; everything
/// not matched by hand is matched again when `full`.
pub fn scan(
    db: &Db,
    store: &Store,
    catalogue: &impl Catalogue,
    settings: &LibrarySettings,
    full: bool,
    mut progress: impl FnMut(ScanProgress),
) -> Result<ScanResult> {
    progress(ScanProgress {
        message: "Looking for videos…".into(),
        ..ScanProgress::default()
    });
    let mut found = Walk::default();
    let mut read = Vec::new();
    for root in &settings.folders {
        if found.add_dir(root, &settings.ignore_patterns) {
            read.push(root.clone());
        }
    }
    if read.is_empty() {
        return Err(Error::new(
            "No library folder found. Add one in Settings › Library.",
        ));
    }

    let before: HashMap<PathBuf, LocalFile> = store
        .all()?
        .into_iter()
        .map(|f| (f.path.clone(), f))
        .collect();
    let respelled = respelled(&before, &found);
    let matched_with = db.get_kv::<u32>(VERSION_KEY).unwrap_or(0);
    let rematch = full || matched_with < MATCHER_VERSION;

    let mut result = ScanResult::default();
    let mut changed = Vec::new();
    for (path, meta) in &found.files {
        let respelled = respelled.get(path);
        let old = before.get(path).or(respelled);
        let (size, mod_time) = (meta.len() as i64, modified(meta));
        let same = old.is_some_and(|f| f.size == size && f.mod_time == mod_time);
        let settled = old.is_some_and(|f| f.locked || f.ignored || f.media_id != 0 && !rematch);
        if same && settled && respelled.is_none() {
            continue;
        }
        result.added += usize::from(old.is_none());
        let mut file = LocalFile::found(path.clone(), meta, &settings.folders);
        if let Some(old) = old.filter(|f| f.locked || f.ignored) {
            file = LocalFile {
                path: file.path,
                size,
                mod_time,
                parsed: file.parsed,
                ..old.clone()
            };
        }
        changed.push(file);
    }
    changed.sort_by(|a, b| a.path.cmp(&b.path));

    let (mut to_match, mut files): (Vec<_>, Vec<_>) =
        changed.into_iter().partition(|f| !f.locked && !f.ignored);
    let mut matcher = Matcher::new(
        catalogue,
        settings.match_threshold,
        settings.match_outside_list,
    );
    matcher.match_files(&mut to_match, |done, total, title| {
        progress(ScanProgress {
            message: format!("Matching {title}"),
            done,
            total,
        });
    });
    if matcher.incomplete {
        keep_earlier_matches(&mut to_match, &before, &respelled);
    }
    files.append(&mut to_match);

    let drives = db.get_kv::<Drives>(DRIVES_KEY).unwrap_or_default();
    let gone = Removed::find(&before, &found, &settings.folders, &read, &drives);
    store.save_scanned(&files, &before, &gone.files)?;
    db.set_kv(DRIVES_KEY, &drives_now(&settings.folders, &found, drives))?;
    if !matcher.incomplete {
        db.set_kv(VERSION_KEY, &MATCHER_VERSION)?;
    }
    result.removed = gone.files.len();
    result.missing = gone.missing_roots;
    Ok(result)
}

/// The drives of the folders, where those without videos had theirs.
fn drives_now(roots: &[PathBuf], found: &Walk, mut before: Drives) -> Drives {
    let drive = |root: &PathBuf| {
        let known = before.remove(root);
        let drive = if found.has_videos(root) {
            files::drive_of(root)
        } else {
            known
        };
        Some((root.clone(), drive?))
    };
    roots.iter().filter_map(drive).collect()
}

/// The files whose names, or whose folders', are only written otherwise since:
/// in capitals, or with their accents apart. By how they're written now.
fn respelled(before: &HashMap<PathBuf, LocalFile>, found: &Walk) -> HashMap<PathBuf, LocalFile> {
    let fold = |path: &Path| folded(&path.to_string_lossy());
    let new = |path: &&PathBuf| !before.contains_key(*path);
    let mut new: HashMap<_, _> = found
        .files
        .keys()
        .filter(new)
        .map(|p| (fold(p), p))
        .collect();
    if new.is_empty() {
        return HashMap::new();
    }
    let gone = before
        .iter()
        .filter(|(path, _)| !found.files.contains_key(*path));
    gone.filter_map(|(path, file)| Some((new.remove(&fold(path))?.clone(), file.clone())))
        .collect()
}

/// A file AniList couldn't confirm a match for this time keeps its old one.
fn keep_earlier_matches(
    files: &mut [LocalFile],
    before: &HashMap<PathBuf, LocalFile>,
    respelled: &HashMap<PathBuf, LocalFile>,
) {
    for file in files.iter_mut().filter(|f| f.media_id == 0) {
        let old = before.get(&file.path).or(respelled.get(&file.path));
        if let Some(old) = old.filter(|f| f.media_id != 0) {
            file.media_id = old.media_id;
            file.episode = old.episode;
            file.kind = old.kind;
            file.match_score = old.match_score;
        }
    }
}

pub(super) fn modified(meta: &Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs() as i64)
}

/// The videos in the library folders. Links are followed, but paths stay as
/// they are below the folder the user chose.
#[derive(Default)]
pub(super) struct Walk {
    files: HashMap<PathBuf, Metadata>,
    pub(super) dirs: Vec<PathBuf>,
    /// Folders that couldn't be read: their files may well still be there.
    failed: Vec<PathBuf>,
    /// Real paths of the folders walked, so that links can't loop.
    seen: HashSet<PathBuf>,
}

impl Walk {
    /// Walks a folder. Says whether it could be read.
    pub(super) fn add_dir(&mut self, dir: &Path, ignore: &[String]) -> bool {
        let entries = fs::canonicalize(dir).and_then(|real| {
            let entries = fs::read_dir(dir)?;
            Ok(self.seen.insert(real).then_some(entries))
        });
        let entries = match entries {
            Ok(Some(entries)) => entries,
            Ok(None) => return true,
            Err(_) => {
                self.failed.push(dir.to_owned());
                return false;
            }
        };
        self.dirs.push(dir.to_owned());
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name();
            let Some(name) = name.to_str() else {
                // It couldn't be kept, or told to a player.
                crate::log!("library: skipped {}: its name isn't text", path.display());
                continue;
            };
            if name.starts_with('.') || is_ignored(name, ignore) {
                continue;
            }
            // Follows links; one that leads nowhere may be to a drive that
            // isn't connected.
            let Ok(meta) = fs::metadata(&path) else {
                self.failed.push(path);
                continue;
            };
            if meta.is_dir() {
                self.add_dir(&path, ignore);
            } else if meta.is_file() && is_video(&path) {
                self.files.insert(path, meta);
            }
        }
        true
    }

    fn has_videos(&self, dir: &Path) -> bool {
        self.files.keys().any(|path| path.starts_with(dir))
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
    fn find(
        before: &HashMap<PathBuf, LocalFile>,
        found: &Walk,
        roots: &[PathBuf],
        read: &[PathBuf],
        drives: &Drives,
    ) -> Self {
        let is_under = |path: &Path, dirs: &[PathBuf]| dirs.iter().any(|d| path.starts_with(d));
        // A folder that can be read but is suddenly empty is most likely
        // where a drive should be mounted, unless its drive is there.
        let (present, missing_roots): (Vec<_>, Vec<_>) = read.iter().cloned().partition(|root| {
            found.has_videos(root)
                || !before.keys().any(|p| p.starts_with(root))
                || drives.get(root).is_some_and(|drive| files::is_drive(drive))
        });
        let files = before
            .keys()
            .filter(|path| !found.files.contains_key(*path) && !is_under(path, &found.failed))
            .filter(|path| {
                let left_library = !is_under(path, roots);
                left_library || is_under(path, &present) && is_gone(path)
            })
            .cloned()
            .collect();
        Self {
            files,
            missing_roots,
        }
    }
}

fn is_gone(path: &Path) -> bool {
    fs::symlink_metadata(path).is_err_and(|e| e.kind() == ErrorKind::NotFound)
        // Still there, but ignored by a pattern added since.
        || path.exists()
}

fn is_ignored(name: &str, patterns: &[String]) -> bool {
    ignored_by(name, patterns).is_some()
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

        fn scan(&self, online: bool, full: bool) -> Result<ScanResult> {
            let catalogue = OneAnime { online };
            scan(
                &self.db,
                &self.store,
                &catalogue,
                &self.settings,
                full,
                |_| {},
            )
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
        assert!(f.scan(true, false).is_err());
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
        let ignored = |name| is_ignored(name, &["*NCOP*".into(), "?.mkv".into()]);
        assert!(ignored("Show ncop 1.mkv") && ignored("a.mkv"));
        assert!(!ignored("ab.mkv"));
    }
}
