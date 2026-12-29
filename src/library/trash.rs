//! Library files put away: in a hidden folder on their own drive, from where
//! they can be put back until the trash is emptied, or for [`KEEP`].

use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use serde::{Deserialize, Serialize};

use super::{LocalFile, Moves, Store, is_subtitles, is_video};
use crate::db::Db;
use crate::util::text::composed;
use crate::util::{Error, Result, files, unix_now};

/// How long files stay, in seconds.
pub const KEEP: i64 = 30 * 24 * 3600;

const FOLDER: &str = ".sabiko-trash";
const LIST: &str = "library:trash";
const NOTE: &str = "README.txt";
const NOTE_TEXT: &str = "Sabiko's trash: episodes put away under Library › Clean up.\n\
    Put them back or delete them for good there. They're deleted by themselves after 30 days.\n";

/// A file in the trash, with the subtitle files that belong to it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Item {
    /// What the library knew of it, which is put back with it.
    pub file: LocalFile,
    pub deleted_at: i64,
    /// Where it is now.
    is_at: PathBuf,
    /// Where its subtitle files were, and where they are.
    subtitles: BTreeMap<PathBuf, PathBuf>,
    /// Where the drive it's on begins; not known of older ones.
    drive: Option<PathBuf>,
}

/// What became of some files: how many it went well for, and why it didn't
/// for the first of the others.
#[derive(Debug, Default)]
pub struct Outcome {
    pub done: usize,
    pub bytes: i64,
    pub failed: usize,
    pub error: Option<Error>,
}

impl Outcome {
    fn note(&mut self, bytes: i64, result: Result<()>) -> bool {
        match result {
            Ok(()) => {
                self.done += 1;
                self.bytes += bytes;
                return true;
            }
            Err(e) => {
                self.failed += 1;
                self.error.get_or_insert(e);
            }
        }
        false
    }
}

pub struct Trash {
    db: Arc<Db>,
    /// Held while files are moved.
    busy: Mutex<()>,
}

impl Trash {
    pub fn new(db: Arc<Db>) -> Self {
        let busy = Mutex::default();
        Self { db, busy }
    }

    /// What's in it, the last put away first.
    pub fn items(&self) -> Vec<Item> {
        let mut items = self.load();
        items.sort_by_key(|item| std::cmp::Reverse(item.deleted_at));
        items
    }

    /// Puts files of the library away. `roots` are its folders.
    pub fn put(&self, store: &Store, roots: &[PathBuf], paths: &[PathBuf]) -> Result<Outcome> {
        let _busy = self.lock();
        let files = store.all()?;
        let mut items = self.load();
        let mut outcome = Outcome::default();
        for path in paths {
            let file = check(&files, &items, path);
            let size = file.as_ref().map_or(0, |file| file.size);
            let moved = file.and_then(|file| {
                self.put_away(file, roots, &mut items)?;
                store.forget(path)
            });
            outcome.note(size, moved);
        }
        Ok(outcome)
    }

    fn put_away(&self, file: &LocalFile, roots: &[PathBuf], items: &mut Vec<Item>) -> Result<()> {
        let path = &file.path;
        // In the library folder it's in, or next to it if that's another drive.
        let roots = roots.iter().filter(|root| path.starts_with(root));
        let root = roots.max_by_key(|root| root.components().count());
        let mut result = Err(Error::new("It isn't in a folder."));
        for dir in root.map(PathBuf::as_path).into_iter().chain(path.parent()) {
            result = self.move_to(file, &dir.join(FOLDER), items);
            if result.is_ok() {
                break;
            }
        }
        result.map_err(|e| Error(format!("{} couldn't be moved: {e}", file.name())))
    }

    /// Moves a file to a trash folder. It's in the list before it's moved: one
    /// that isn't would be lost there.
    fn move_to(&self, file: &LocalFile, trash: &Path, items: &mut Vec<Item>) -> Result<()> {
        make_trash(trash)?;
        let item = Item::new(file, trash)?;
        items.push(item.clone());
        let moved = self
            .save(items)
            .and_then(|()| Ok(fs::rename(&file.path, &item.is_at)?));
        if let Err(e) = moved {
            items.pop();
            self.save(items)?;
            remove_if_empty(trash);
            return Err(e);
        }
        for (from, to) in &item.subtitles {
            if let Err(e) = fs::rename(from, to) {
                crate::log!("trash: {}: {e}", from.display());
            }
        }
        Ok(())
    }

    /// Puts files back where they were, matched as they were.
    pub fn restore(&self, store: &Store, items: &[Item]) -> Result<Outcome> {
        let _busy = self.lock();
        let mut left = self.load();
        let mut outcome = Outcome::default();
        for item in items {
            let Some(index) = left.iter().position(|i| i.is_at == item.is_at) else {
                continue;
            };
            let result = put_back(&left[index])
                .and_then(|()| store.save(std::slice::from_ref(&left[index].file)));
            if outcome.note(item.file.size, result) {
                left.remove(index);
                self.save(&left)?;
            }
        }
        Ok(outcome)
    }

    /// Has what's in it go back to where its folder is now, and know where it
    /// is itself if that folder had the trash too.
    pub fn follow(&self, moves: &Moves) -> Result<()> {
        let _busy = self.lock();
        let before = self.load();
        let items: Vec<Item> = before.iter().map(|item| item.moved(moves)).collect();
        if items != before {
            self.save(&items)?;
        }
        Ok(())
    }

    /// Deletes what's in it for good.
    pub fn empty(&self) -> Result<Outcome> {
        self.delete(|_| true)
    }

    /// Deletes what has been in it for [`KEEP`].
    pub fn purge(&self) -> Result<Outcome> {
        let oldest = unix_now() - KEEP;
        self.delete(|item| item.deleted_at < oldest)
    }

    fn delete(&self, is_meant: impl Fn(&Item) -> bool) -> Result<Outcome> {
        let _busy = self.lock();
        let mut outcome = Outcome::default();
        let mut items = self.load();
        let count = items.len();
        items.retain(|item| !is_meant(item) || !outcome.note(item.file.size, delete(item)));
        if items.len() < count {
            self.save(&items)?;
        }
        Ok(outcome)
    }

    fn lock(&self) -> MutexGuard<'_, ()> {
        self.busy.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn load(&self) -> Vec<Item> {
        self.db.get_kv(LIST).unwrap_or_default()
    }

    fn save(&self, items: &[Item]) -> Result<()> {
        self.db.set_kv(LIST, items)
    }
}

/// The library's file at `path`, if it can go: a real file, and not another
/// one's too, reached another way, which would go with it.
fn check<'f>(files: &'f [LocalFile], gone: &[Item], path: &Path) -> Result<&'f LocalFile> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let file = files.iter().find(|f| f.path == path);
    let file = file.ok_or_else(|| Error(format!("{name} isn't in the library.")))?;
    let is_file = fs::symlink_metadata(path).is_ok_and(|meta| meta.is_file());
    if !is_file {
        return Err(Error(format!("{name} isn't there any more.")));
    }
    let is_gone = |other: &LocalFile| gone.iter().any(|item| item.file.path == other.path);
    let twin = files.iter().find(|other| {
        other.path != path
            && (other.media_id, other.episode) == (file.media_id, file.episode)
            && !is_gone(other)
            && files::is_same(&other.path, path)
    });
    match twin {
        Some(twin) => Err(Error(format!(
            "{name} is the same file as {}: that one would go too.",
            twin.path.display()
        ))),
        None => Ok(file),
    }
}

impl Item {
    /// A file as it will be in a trash folder.
    fn new(file: &LocalFile, trash: &Path) -> Result<Self> {
        let mut id = [0; 6];
        getrandom::fill(&mut id).map_err(|e| Error(e.to_string()))?;
        let id: String = id.iter().map(|byte| format!("{byte:02x}")).collect();
        let place = |path: &Path| {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            trash.join(format!("{id}-{name}"))
        };
        // The list can't have names that aren't text: those stay where they are.
        let subtitles = subtitles_of(&file.path).into_iter();
        let subtitles = subtitles.filter(|path| path.to_str().is_some());
        Ok(Self {
            is_at: place(&file.path),
            subtitles: subtitles.map(|from| (from.clone(), place(&from))).collect(),
            file: file.clone(),
            deleted_at: unix_now(),
            drive: files::drive_of(trash),
        })
    }

    /// The same after folders were moved.
    fn moved(&self, moves: &Moves) -> Self {
        let mut item = self.clone();
        let place = |path: &PathBuf| moves.along(path).unwrap_or_else(|| path.clone());
        item.file.path = place(&item.file.path);
        let is_at = place(&self.is_at);
        let went_along = is_at != self.is_at && is_at.exists();
        if went_along {
            item.drive = files::drive_of(&is_at);
            item.is_at = is_at;
        }
        let subtitles = self.subtitles.iter().map(|(from, at)| {
            let at = if went_along { place(at) } else { at.clone() };
            (place(from), at)
        });
        item.subtitles = subtitles.collect();
        item
    }

    /// Whether the drive it's on is there.
    fn has_drive(&self) -> bool {
        match &self.drive {
            Some(drive) => files::is_drive(drive),
            None => self.is_at.parent().is_some_and(Path::exists),
        }
    }
}

fn make_trash(trash: &Path) -> Result<()> {
    fs::create_dir_all(trash)?;
    files::hide(trash);
    let note = trash.join(NOTE);
    if !note.exists() {
        fs::write(&note, NOTE_TEXT)?;
    }
    Ok(())
}

fn put_back(item: &Item) -> Result<()> {
    let path = &item.file.path;
    if fs::symlink_metadata(path).is_ok() {
        let path = path.display();
        return Err(Error(format!("There's another file at {path} now.")));
    }
    // Before any folder is made where its drive should be.
    if fs::symlink_metadata(&item.is_at).is_err() && !item.has_drive() {
        let name = item.file.name();
        return Err(Error(format!(
            "{name} couldn't be moved back: its drive isn't connected."
        )));
    }
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    fs::rename(&item.is_at, path)
        .map_err(|e| Error(format!("{} couldn't be moved back: {e}", item.file.name())))?;
    for (from, to) in &item.subtitles {
        if fs::symlink_metadata(from).is_err()
            && fs::symlink_metadata(to).is_ok()
            && let Err(e) = fs::rename(to, from)
        {
            crate::log!("trash: {}: {e}", from.display());
        }
    }
    item.is_at.parent().inspect(|dir| remove_if_empty(dir));
    Ok(())
}

fn delete(item: &Item) -> Result<()> {
    let name = item.file.name();
    match fs::remove_file(&item.is_at) {
        Ok(()) => {}
        // Its drive may only be unplugged: it stays in the list until then.
        Err(e) if e.kind() == ErrorKind::NotFound && !item.has_drive() => {
            let text = format!("{name} couldn't be deleted: its drive isn't connected.");
            return Err(Error(text));
        }
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(e) => return Err(Error(format!("{name} couldn't be deleted: {e}"))),
    }
    for place in item.subtitles.values() {
        if let Err(e) = fs::remove_file(place)
            && e.kind() != ErrorKind::NotFound
        {
            crate::log!("trash: {}: {e}", place.display());
        }
    }
    item.is_at.parent().inspect(|dir| remove_if_empty(dir));
    Ok(())
}

/// Removes a trash folder that has nothing but its note left.
fn remove_if_empty(trash: &Path) {
    let Ok(mut entries) = fs::read_dir(trash) else {
        return;
    };
    let is_note = |entry: std::io::Result<fs::DirEntry>| entry.is_ok_and(|e| e.file_name() == NOTE);
    if trash.ends_with(FOLDER) && entries.all(is_note) {
        // Either may be gone already.
        let _ = fs::remove_file(trash.join(NOTE));
        let _ = fs::remove_dir(trash);
    }
}

/// The subtitle files of a video: "Show - 01.en.ass" is of "Show - 01.mkv",
/// unless there's a "Show - 01.en.mkv" too.
fn subtitles_of(video: &Path) -> Vec<PathBuf> {
    let (Some(stem), Some(dir)) = (stem(video), video.parent()) else {
        return Vec::new();
    };
    let entries = fs::read_dir(dir).into_iter().flatten().flatten();
    let near: Vec<PathBuf> = entries
        .map(|entry| entry.path())
        .filter(|path| path != video && belongs(path, &stem))
        .collect();
    let others = near.iter().filter(|path| is_video(path));
    let others: Vec<String> = others.filter_map(|path| self::stem(path)).collect();
    let is_other = |path: &PathBuf| others.iter().any(|stem| belongs(path, stem));
    let subtitles = near.iter().filter(|path| is_subtitles(path));
    subtitles.filter(|path| !is_other(path)).cloned().collect()
}

fn stem(path: &Path) -> Option<String> {
    Some(composed(&path.file_stem()?.to_string_lossy()).into_owned())
}

fn belongs(path: &Path, stem: &str) -> bool {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    composed(&name)
        .strip_prefix(stem)
        .is_some_and(|rest| rest.starts_with('.'))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Library {
        dir: tempfile::TempDir,
        store: Store,
        trash: Trash,
    }

    impl Library {
        fn new(names: &[&str]) -> Self {
            let dir = tempfile::tempdir().unwrap();
            let db = Arc::new(Db::in_memory());
            let store = Store::new(Arc::clone(&db));
            for name in names {
                let path = dir.path().join(name);
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(&path, name).unwrap();
                if is_video(&path) {
                    let file = LocalFile {
                        path,
                        media_id: 7,
                        episode: 1,
                        size: 10,
                        ..LocalFile::default()
                    };
                    store.save(std::slice::from_ref(&file)).unwrap();
                }
            }
            let trash = Trash::new(db);
            Self { dir, store, trash }
        }

        fn path(&self, name: &str) -> PathBuf {
            self.dir.path().join(name)
        }

        fn put(&self, name: &str) -> Outcome {
            let roots = [self.dir.path().to_owned()];
            let paths = [self.path(name)];
            self.trash.put(&self.store, &roots, &paths).unwrap()
        }
    }

    #[test]
    fn puts_files_away_and_back() {
        let library = Library::new(&[
            "Show/1.mkv",
            "Show/1.en.ass",
            "Show/1.v2.mkv",
            "Show/1.v2.ass",
        ]);
        assert_eq!(library.put("Show/1.mkv").done, 1);
        assert!(!library.path("Show/1.mkv").exists());
        assert!(!library.path("Show/1.en.ass").exists());
        assert!(library.path("Show/1.v2.ass").exists());
        assert_eq!(library.store.all().unwrap().len(), 1);

        let items = library.trash.items();
        assert_eq!(
            library.trash.restore(&library.store, &items).unwrap().done,
            1
        );
        assert_eq!(fs::read(library.path("Show/1.mkv")).unwrap(), b"Show/1.mkv");
        assert!(library.path("Show/1.en.ass").exists());
        assert!(!library.path(FOLDER).exists());
        assert_eq!(library.store.all().unwrap().len(), 2);
        assert_eq!(library.trash.items(), []);
    }

    #[test]
    fn follows_folders_that_move() {
        let library = Library::new(&["Old/Show/1.mkv", "Old/Show/1.en.ass", "Old/Show/2.mkv"]);
        let path = |name| library.path(name);
        let file = [path("Old/Show/1.mkv")];
        let put = library.trash.put(&library.store, &[path("Old")], &file);
        assert_eq!(put.unwrap().done, 1);
        fs::rename(path("Old"), path("New")).unwrap();
        let moves = [(path("Old/Show/2.mkv"), path("New/Show/2.mkv"))];
        library
            .trash
            .follow(&Moves::new(moves.into_iter()))
            .unwrap();
        let items = library.trash.items();
        assert_eq!(
            library.trash.restore(&library.store, &items).unwrap().done,
            1
        );
        assert!(path("New/Show/1.mkv").is_file() && path("New/Show/1.en.ass").is_file());
        assert!(!path("Old").exists());
        let files = library.store.all().unwrap();
        assert!(
            files
                .iter()
                .any(|f| f.path == path("New/Show/1.mkv") && f.media_id == 7)
        );
    }

    #[test]
    fn overwrites_nothing_when_putting_back() {
        let library = Library::new(&["1.mkv"]);
        library.put("1.mkv");
        fs::write(library.path("1.mkv"), "new").unwrap();
        let items = library.trash.items();
        let outcome = library.trash.restore(&library.store, &items).unwrap();
        assert_eq!((outcome.done, outcome.failed), (0, 1));
        assert_eq!(fs::read(library.path("1.mkv")).unwrap(), b"new");
        assert_eq!(library.trash.items(), items);
    }

    #[test]
    fn deletes_only_what_is_old_by_itself() {
        let library = Library::new(&["1.mkv", "2.mkv"]);
        library.put("1.mkv");
        assert_eq!(library.trash.purge().unwrap().done, 0);
        let mut items = library.trash.items();
        items[0].deleted_at -= KEEP + 1;
        library.trash.save(&items).unwrap();
        library.put("2.mkv");
        assert_eq!(library.trash.purge().unwrap().done, 1);
        assert_eq!(library.trash.items().len(), 1);
        assert_eq!(library.trash.empty().unwrap().bytes, 10);
        assert!(!library.path(FOLDER).exists());
    }

    #[test]
    fn keeps_whats_on_a_drive_that_isnt_there() {
        let library = Library::new(&["1.mkv", "2.mkv"]);
        library.put("1.mkv");
        library.put("2.mkv");
        let mut items = library.trash.load();
        // One is on a drive that belongs in this folder, the other is from
        // before that was kept.
        items[0].drive = Some(library.dir.path().to_owned());
        items[1].drive = None;
        library.trash.save(&items).unwrap();
        let away = library.path("away");
        fs::rename(library.path(FOLDER), &away).unwrap();

        let outcome = library.trash.empty().unwrap();
        assert_eq!((outcome.done, outcome.failed), (0, 2));
        let outcome = library.trash.restore(&library.store, &items).unwrap();
        assert_eq!((outcome.done, outcome.failed), (0, 2));

        fs::rename(&away, library.path(FOLDER)).unwrap();
        assert_eq!(library.trash.empty().unwrap().done, 2);
        assert_eq!(library.trash.items(), []);
    }

    #[test]
    fn forgets_what_was_deleted_elsewhere() {
        let library = Library::new(&["1.mkv"]);
        library.put("1.mkv");
        fs::remove_dir_all(library.path(FOLDER)).unwrap();
        assert_eq!(library.trash.empty().unwrap().done, 1);
        assert_eq!(library.trash.items(), []);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn leaves_subtitles_whose_name_isnt_text() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;

        let library = Library::new(&["1.mkv", "1.en.ass"]);
        let odd = library.dir.path().join(OsStr::from_bytes(b"1.\xe9.ass"));
        fs::write(&odd, "x").unwrap();
        assert_eq!(library.put("1.mkv").done, 1);
        assert!(odd.exists() && !library.path("1.en.ass").exists());
        assert_eq!(library.trash.items().len(), 1);
    }

    #[test]
    fn leaves_what_it_should_not_touch() {
        let library = Library::new(&["1.mkv", "other.txt"]);
        assert_eq!(library.put("other.txt").failed, 1);
        assert!(library.path("other.txt").exists());
        #[cfg(unix)]
        {
            // Another way to the same file.
            let link = library.path("link.mkv");
            fs::hard_link(library.path("1.mkv"), &link).unwrap();
            let file = library.store.all().unwrap().remove(0);
            library
                .store
                .save(&[LocalFile { path: link, ..file }])
                .unwrap();
            assert_eq!(library.put("1.mkv").failed, 1);
            assert!(library.path("1.mkv").exists());
        }
    }
}
