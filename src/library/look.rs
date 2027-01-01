//! Finds the videos in the library's folders. What the folders looked like is
//! remembered, for the next look to only read those that changed.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ffi::OsString;
use std::fs::{self, DirEntry, Metadata};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use super::LocalFile;
use super::parse::is_video;
use super::scanner::ignored_by;
use crate::settings::LibrarySettings;
use crate::util::files;

/// How long a video may still grow after it was last written to, in seconds:
/// that doesn't show in its folder. A download can be stopped for days.
const MAY_GROW: i64 = 7 * 24 * 3600;

/// Which folders to look into. Those that aren't known yet always are.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Scope {
    /// All of them.
    pub everything: bool,
    /// Also match all files again that weren't matched by hand.
    pub rematch: bool,
    /// Those of these, and of the ones below them, that look different.
    pub check: Vec<PathBuf>,
    /// These: something in them changed.
    pub changed: HashSet<PathBuf>,
}

impl Scope {
    pub fn add(&mut self, other: Self) {
        self.everything |= other.everything;
        self.rematch |= other.rematch;
        self.check.extend(other.check);
        self.changed.extend(other.changed);
    }
}

/// What's remembered of a folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Known {
    /// Where it is when links are followed.
    pub real: PathBuf,
    /// When something last came into it, went or was renamed. `None` when only
    /// reading it can tell whether something did since.
    pub changed: Option<i64>,
    /// A drive begins in it.
    pub is_drive: bool,
}

/// Every folder there is to look into, by its path as the library has it: links
/// are followed, but paths stay as they are below the folder the user chose.
pub type Memory = BTreeMap<PathBuf, Known>;

/// What tells a file from others without reading it: its size, and when it was
/// last written to.
pub type Identity = (i64, i64);

pub fn identity(file: &Metadata) -> Identity {
    let written = file.modified().ok();
    let written = written.and_then(|time| time.duration_since(UNIX_EPOCH).ok());
    let written = written.map_or(0, |since| since.as_secs() as i64);
    (file.len() as i64, written)
}

/// A folder that isn't known yet.
struct New {
    path: PathBuf,
    is_link: bool,
}

pub struct Look<'a> {
    settings: &'a LibrarySettings,
    pub memory: Memory,
    /// The videos known in each folder.
    videos: HashMap<PathBuf, HashSet<OsString>>,
    /// The videos in the folders that were read, and those that grew.
    pub found: HashMap<PathBuf, Identity>,
    /// Those that were read.
    pub read: HashSet<PathBuf>,
    /// Those that are there, read or not.
    pub present: HashSet<PathBuf>,
    /// What couldn't be read: it may well still be there.
    pub failed: Vec<PathBuf>,
    pub gone: Vec<PathBuf>,
    /// Whether files that may still have grown were looked at.
    pub looked_at_files: bool,
    new: Vec<New>,
    /// Real paths, so that links can't loop.
    seen: HashSet<PathBuf>,
}

impl<'a> Look<'a> {
    pub fn new(
        settings: &'a LibrarySettings,
        memory: Memory,
        files: impl Iterator<Item = &'a LocalFile>,
    ) -> Self {
        let mut videos: HashMap<PathBuf, HashSet<OsString>> = HashMap::new();
        for file in files {
            let name = file.path.file_name().unwrap_or_default().to_owned();
            videos.entry(file.dir()).or_default().insert(name);
        }
        Self {
            settings,
            memory,
            videos,
            found: HashMap::new(),
            read: HashSet::new(),
            present: HashSet::new(),
            failed: Vec::new(),
            gone: Vec::new(),
            looked_at_files: false,
            new: Vec::new(),
            seen: HashSet::new(),
        }
    }

    /// Looks into the folders. `coming` is told of those that weren't known
    /// before they're read.
    pub fn run(&mut self, scope: &Scope, mut coming: impl FnMut(&Path)) {
        let roots = &self.settings.folders;
        self.memory.retain(|dir, _| is_under(dir, roots));
        let changed = scope.changed.iter().filter_map(|dir| self.nearest(dir));
        let changed: HashSet<PathBuf> = changed.map(Path::to_owned).collect();
        // Those that others are in come before them.
        let known: Vec<PathBuf> = self.memory.keys().cloned().collect();
        for dir in known {
            let is_wanted = scope.everything || changed.contains(&dir);
            if (is_wanted || is_under(&dir, &scope.check))
                && !is_under(&dir, &self.gone)
                && !is_under(&dir, &self.failed)
            {
                self.visit(&dir, is_wanted);
            }
        }
        let gone = &self.gone;
        self.memory.retain(|dir, _| !is_under(dir, gone));
        for root in roots.iter().rev() {
            if !self.memory.contains_key(root) {
                self.new.push(New {
                    path: root.clone(),
                    is_link: true,
                });
            }
        }
        self.seen = self.memory.values().map(|dir| dir.real.clone()).collect();
        while let Some(new) = self.new.pop() {
            coming(&new.path);
            self.enter(&new);
        }
    }

    /// Looks at the files in `checked` that were still written to not long
    /// before `last`: their folders don't show it when they grow.
    pub fn look_at_files<'f>(
        &mut self,
        files: impl Iterator<Item = &'f LocalFile>,
        scope: &Scope,
        last: i64,
    ) {
        for file in files {
            if file.mod_time + MAY_GROW > last
                && is_under(&file.path, &scope.check)
                && !self.found.contains_key(&file.path)
                && self.present.contains(&file.dir())
                && !self.read.contains(&file.dir())
            {
                self.looked_at_files = true;
                if let Ok(meta) = fs::metadata(&file.path) {
                    self.found.insert(file.path.clone(), identity(&meta));
                }
            }
        }
    }

    /// The closest folder that's known, from this one up.
    pub fn nearest<'p>(&self, dir: &'p Path) -> Option<&'p Path> {
        dir.ancestors().find(|dir| self.memory.contains_key(*dir))
    }

    /// Looks whether a folder that's known changed, and reads it if so.
    fn visit(&mut self, dir: &Path, is_wanted: bool) {
        let Some(known) = self.memory.get(dir).cloned() else {
            return;
        };
        let meta = match fs::metadata(dir) {
            Ok(meta) if meta.is_dir() => meta,
            // Its drive isn't there.
            Err(_) => return self.fail(dir, known.real),
            // A link that's to a file now.
            Ok(_) => {
                self.memory.remove(dir);
                if let Some(parent) = dir.parent().filter(|dir| self.memory.contains_key(*dir)) {
                    self.visit(parent, true);
                }
                return;
            }
        };
        if known.is_drive && !begins_drive(&known.real, &meta) && is_empty(dir) {
            return self.fail(dir, known.real);
        }
        if !is_wanted {
            let changed = files::time_of_change(&meta);
            if changed.is_some() && changed == known.changed {
                self.present.insert(dir.to_owned());
                return;
            }
            if known.changed.is_none() && self.has_same_names(dir) {
                self.present.insert(dir.to_owned());
                return self.remember(dir, known.real, &meta);
            }
        }
        let is_link = dir.parent().and_then(|parent| self.memory.get(parent));
        let is_link = is_link.is_none_or(|parent| {
            Some(&*known.real)
                != dir
                    .file_name()
                    .map(|name| parent.real.join(name))
                    .as_deref()
        });
        let real = if is_link { real_path(dir) } else { known.real };
        self.read(dir, real, &meta);
    }

    /// Reads a folder that isn't known, unless it is by another path.
    fn enter(&mut self, new: &New) {
        let dir = &new.path;
        let Ok(meta) = fs::metadata(dir) else {
            return self.fail(dir, dir.clone());
        };
        let parent = dir.parent().and_then(|parent| self.memory.get(parent));
        let real = match (parent, dir.file_name()) {
            (Some(parent), Some(name)) if !new.is_link => parent.real.join(name),
            _ => real_path(dir),
        };
        if self.seen.insert(real.clone()) {
            self.read(dir, real, &meta);
        }
    }

    fn read(&mut self, dir: &Path, real: PathBuf, meta: &Metadata) {
        let Ok(entries) = fs::read_dir(dir) else {
            return self.fail(dir, real);
        };
        let mut folders = HashSet::new();
        for entry in entries.flatten() {
            if !self.is_wanted(&entry) {
                continue;
            }
            let path = entry.path();
            let kind = entry.file_type();
            let is_link = kind.as_ref().is_ok_and(fs::FileType::is_symlink);
            let is_folder = kind.is_ok_and(|kind| kind.is_dir());
            if !is_link && !is_folder && !is_video(&path) {
                continue;
            }
            if !is_folder {
                match fs::metadata(&path) {
                    Ok(meta) if meta.is_dir() => {}
                    Ok(meta) => {
                        if meta.is_file() && is_video(&path) {
                            self.found.insert(path, identity(&meta));
                        }
                        continue;
                    }
                    // It may be to a drive that isn't connected.
                    Err(_) if is_link => {
                        let to = fs::read_link(&path).unwrap_or_default();
                        self.fail(&path, dir.join(to));
                    }
                    Err(_) => {
                        self.failed.push(path);
                        continue;
                    }
                }
            }
            if !self.memory.contains_key(&path) {
                self.new.push(New {
                    path: path.clone(),
                    is_link,
                });
            }
            folders.insert(path);
        }
        let gone = self.below(dir).filter(|known| !folders.contains(*known));
        let gone: Vec<PathBuf> = gone.map(Path::to_owned).collect();
        self.gone.extend(gone);
        self.present.insert(dir.to_owned());
        self.read.insert(dir.to_owned());
        self.remember(dir, real, meta);
    }

    /// Whether something in a folder isn't to be skipped.
    fn is_wanted(&self, entry: &DirEntry) -> bool {
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            // It couldn't be kept, or told to a player.
            let path = entry.path();
            crate::log!("library: skipped {}: its name isn't text", path.display());
            return false;
        };
        !name.starts_with('.') && ignored_by(name, &self.settings.ignore_patterns).is_none()
    }

    /// Whether a folder has the videos and folders that are known in it, going
    /// by their names: that takes less than looking at each.
    fn has_same_names(&self, dir: &Path) -> bool {
        let Ok(entries) = fs::read_dir(dir) else {
            return false;
        };
        let mut folders: HashSet<_> = self.below(dir).filter_map(Path::file_name).collect();
        let mut videos = self.videos.get(dir).cloned().unwrap_or_default();
        let mut is_known = |entry: DirEntry| {
            let (name, path) = (entry.file_name(), entry.path());
            let is_folder = match entry.file_type() {
                Ok(kind) if kind.is_symlink() => path.is_dir(),
                kind => kind.is_ok_and(|kind| kind.is_dir()),
            };
            folders.remove(&*name) || !is_folder && (videos.remove(&name) || !is_video(&path))
        };
        let mut wanted = entries.flatten().filter(|entry| self.is_wanted(entry));
        wanted.all(&mut is_known) && folders.is_empty() && videos.is_empty()
    }

    /// The folders known right in one.
    fn below<'m>(&'m self, dir: &'m Path) -> impl Iterator<Item = &'m Path> {
        let all = self.memory.range(dir.to_owned()..);
        let all = all
            .map(|(path, _)| path.as_path())
            .take_while(move |p| p.starts_with(dir));
        all.filter(move |path| path.parent() == Some(dir))
    }

    /// `meta` is from before the folder was read: what changed meanwhile shows
    /// the next time.
    fn remember(&mut self, dir: &Path, real: PathBuf, meta: &Metadata) {
        let known = Known {
            changed: files::time_of_change(meta)
                .filter(|time| files::is_past(*time) && files::dates_folders(dir)),
            is_drive: begins_drive(&real, meta),
            real,
        };
        self.memory.insert(dir.to_owned(), known);
    }

    /// Keeps what's known of a folder that can't be read now. One that never
    /// could is remembered for when it can: its drive may come.
    fn fail(&mut self, dir: &Path, real: PathBuf) {
        self.failed.push(dir.to_owned());
        self.memory.entry(dir.to_owned()).or_insert(Known {
            real,
            changed: None,
            is_drive: false,
        });
    }
}

pub fn is_under<'p>(path: &Path, folders: impl IntoIterator<Item = &'p PathBuf>) -> bool {
    folders.into_iter().any(|folder| path.starts_with(folder))
}

/// The library's folders, and those below them, that are on drives that begin
/// at `places`; without those in others of them.
pub fn folders_on(places: &[PathBuf], roots: &[PathBuf], memory: &Memory) -> Vec<PathBuf> {
    let is_on =
        |path: &Path, known: &Known| is_under(path, places) || is_under(&known.real, places);
    let known = memory.iter().filter(|(path, known)| is_on(path, known));
    let known = known.map(|(path, _)| path);
    let new = roots.iter().filter(|root| is_under(root, places));
    let mut folders: Vec<PathBuf> = Vec::new();
    for folder in new.chain(known) {
        if !is_under(folder, &folders) {
            folders.push(folder.clone());
        }
    }
    folders
}

/// Some drives can't say: then it's as it's written.
fn real_path(dir: &Path) -> PathBuf {
    fs::canonicalize(dir).unwrap_or_else(|_| dir.to_owned())
}

/// Whether a folder is on another drive than the one it's in.
fn begins_drive(real: &Path, meta: &Metadata) -> bool {
    let Some(parent) = real.parent() else {
        return true;
    };
    fs::metadata(parent).is_ok_and(|parent| files::device(&parent) != files::device(meta))
}

fn is_empty(dir: &Path) -> bool {
    fs::read_dir(dir).is_ok_and(|mut entries| entries.next().is_none())
}
