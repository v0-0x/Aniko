//! Recognizes files that were moved or renamed, by their size and when they
//! were last written to. What isn't clear is left alone.

use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use super::{LocalFile, Parsed};
use crate::util::text::{folded, normalize_title};

/// How far apart two times of the same file can be, in seconds: some drives
/// round them.
const ROUNDED: i64 = 2;

/// Finds which of `old` files each of the `new` ones was, by its path now.
/// `are_gone` says that the old ones aren't where they were any more: only then
/// can a file with another name be one of them.
pub fn origins<'o>(
    new: &[&LocalFile],
    old: impl Iterator<Item = &'o LocalFile>,
    are_gone: bool,
) -> HashMap<PathBuf, &'o LocalFile> {
    let mut by_path: HashMap<String, &LocalFile> = HashMap::new();
    let mut by_size: HashMap<i64, Vec<&LocalFile>> = HashMap::new();
    for file in old {
        by_path.insert(written_alike(&file.path), file);
        // Empty files are all the same.
        if file.size > 0 {
            by_size.entry(file.size).or_default().push(file);
        }
    }
    let mut origins = HashMap::new();
    let mut taken: HashSet<&Path> = HashSet::new();
    for file in new {
        let alike = by_size.get(&file.size).map_or(&[][..], Vec::as_slice);
        // Its name, or its folder's, may only be written otherwise since.
        let respelled = by_path.get(&written_alike(&file.path)).copied();
        let origin = respelled
            .filter(|old| are_gone && old.path != file.path)
            .or_else(|| with_same_name(file, alike, &taken));
        if let Some(origin) = origin {
            taken.insert(&origin.path);
            origins.insert(file.path.clone(), origin);
        }
    }
    if !are_gone {
        return origins;
    }
    let mut renamed: HashMap<(i64, i64), Vec<&LocalFile>> = HashMap::new();
    for file in new.iter().filter(|f| !origins.contains_key(&f.path)) {
        let same = renamed.entry((file.size, file.mod_time)).or_default();
        same.push(file);
    }
    for ((size, mod_time), new) in renamed {
        let alike = by_size.get(&size).into_iter().flatten();
        let mut alike = alike.filter(|f| f.mod_time == mod_time && !taken.contains(&*f.path));
        if let ([file], Some(origin), None) = (&*new, alike.next(), alike.next())
            && mod_time > 0
        {
            origins.insert(file.path.clone(), *origin);
        }
    }
    origins
}

/// The one of these files of the same size that a file was before it was
/// moved. When several fit, its folder's name tells, or they're all matched
/// the same.
fn with_same_name<'o>(
    file: &LocalFile,
    alike: &[&'o LocalFile],
    taken: &HashSet<&Path>,
) -> Option<&'o LocalFile> {
    let name = folded(&file.name());
    let apart = |other: &LocalFile| other.mod_time.abs_diff(file.mod_time);
    let mut fitting = alike.to_vec();
    fitting.retain(|f| apart(f) <= ROUNDED as u64 && folded(&f.name()) == name);
    if fitting.iter().any(|f| apart(f) == 0) {
        fitting.retain(|f| apart(f) == 0);
    }
    if fitting.len() > 1 {
        let folder = |file: &LocalFile| file.dir().file_name().map(OsStr::to_owned);
        let mut nearest = fitting.iter().filter(|f| folder(f) == folder(file));
        if let (Some(only), None) = (nearest.next(), nearest.next()) {
            return Some(only);
        }
    }
    let first = *fitting.first()?;
    let is_clear = fitting.iter().all(|f| f.is_matched_as(first));
    let free = fitting.iter().find(|f| !taken.contains(&*f.path));
    is_clear.then(|| *free.unwrap_or(&first))
}

/// A path without what two spellings of it can differ in.
fn written_alike(path: &Path) -> String {
    folded(&path.to_string_lossy())
}

/// Whether two names say the same of the anime, and of which episode it is.
fn say_the_same(a: &Parsed, b: &Parsed) -> bool {
    let numbers = |p: &Parsed| (p.season, p.part, p.episode, p.year, p.kind);
    let titles = |p: &Parsed| (normalize_title(&p.title), normalize_title(&p.folder_title));
    numbers(a) == numbers(b) && titles(a) == titles(b)
}

impl LocalFile {
    /// Whether the user, or the matcher, made the same of both.
    pub(super) fn is_matched_as(&self, other: &Self) -> bool {
        let made = |f: &Self| (f.media_id, f.episode, f.kind, f.locked, f.ignored);
        made(self) == made(other)
    }

    /// Whether the user made something of it, and not the matcher.
    pub(super) fn is_by_hand(&self) -> bool {
        self.locked || self.ignored
    }

    /// Takes over what `old`, the same file at another path, was matched to.
    /// What it was matched to for a name that says something else isn't.
    pub(super) fn or_as(self, old: &Self) -> Self {
        let is_kept =
            old.is_by_hand() || old.media_id != 0 && say_the_same(&self.parsed, &old.parsed);
        if !is_kept {
            return self;
        }
        Self {
            path: self.path,
            size: self.size,
            mod_time: self.mod_time,
            parsed: self.parsed,
            ..old.clone()
        }
    }
}

/// Files that were moved: where they were, and where they are.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Moves {
    files: HashMap<PathBuf, PathBuf>,
    /// Folders that went as a whole.
    folders: HashMap<PathBuf, PathBuf>,
}

impl Moves {
    pub fn new(files: impl Iterator<Item = (PathBuf, PathBuf)>) -> Self {
        let files: HashMap<_, _> = files.collect();
        let folders = files.iter().filter_map(|(from, to)| whole_folder(from, to));
        let folders: HashMap<_, _> = folders.collect();
        let folders = folders.into_iter().filter(|(from, _)| !from.exists());
        Self {
            folders: folders
                .map(|(from, to)| (from.to_owned(), to.to_owned()))
                .collect(),
            files,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    pub fn len(&self) -> usize {
        self.files.len()
    }

    /// Where a file is that was at `path`.
    pub fn of(&self, path: &Path) -> Option<PathBuf> {
        self.files.get(path).cloned()
    }

    /// Where something is that was in a folder that moved as a whole.
    pub fn along(&self, path: &Path) -> Option<PathBuf> {
        let mut folders = path.ancestors().skip(1);
        folders.find_map(|from| {
            let to = self.folders.get(from)?;
            Some(to.join(path.strip_prefix(from).ok()?))
        })
    }
}

/// The folders two paths begin with before all that's the same in both.
fn whole_folder<'p>(from: &'p Path, to: &'p Path) -> Option<(&'p Path, &'p Path)> {
    let (mut a, mut b) = (from, to);
    while a.file_name().is_some() && a.file_name() == b.file_name() {
        (a, b) = (a.parent()?, b.parent()?);
    }
    (a != from).then_some((a, b))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &str, size: i64, mod_time: i64) -> LocalFile {
        LocalFile {
            path: path.into(),
            size,
            mod_time,
            ..LocalFile::default()
        }
    }

    /// Where each of `new` came from, for those that's clear of.
    fn found(new: &[LocalFile], old: &[LocalFile], are_gone: bool) -> Vec<(String, String)> {
        let new: Vec<_> = new.iter().collect();
        let origins = origins(&new, old.iter(), are_gone);
        let text = |path: &Path| path.to_string_lossy().into_owned();
        let mut found: Vec<_> = origins
            .iter()
            .map(|(to, from)| (text(&from.path), text(to)))
            .collect();
        found.sort();
        found
    }

    fn pair(from: &str, to: &str) -> (String, String) {
        (from.to_owned(), to.to_owned())
    }

    #[test]
    fn knows_a_file_by_its_size_and_time() {
        let old = [file("/a/1.mkv", 10, 100), file("/a/2.mkv", 11, 100)];
        let new = [file("/b/1.mkv", 10, 101), file("/a/two.mkv", 11, 100)];
        let expected = [pair("/a/1.mkv", "/b/1.mkv"), pair("/a/2.mkv", "/a/two.mkv")];
        assert_eq!(found(&new, &old, true), expected);
        // A copy has its name too.
        assert_eq!(found(&new, &old, false), expected[..1]);
        let other = [file("/b/1.mkv", 10, 200), file("/b/2.mkv", 12, 100)];
        assert!(found(&other, &old, true).is_empty());
        let empty = [file("/a/1.mkv", 0, 100)];
        assert!(found(&[file("/a/2.mkv", 0, 100)], &empty, true).is_empty());
    }

    #[test]
    fn leaves_what_isnt_clear() {
        let matched = |path, id| LocalFile {
            media_id: id,
            ..file(path, 10, 100)
        };
        let old = [matched("/a/A/01.mkv", 1), matched("/a/B/01.mkv", 2)];
        let expected = [
            pair("/a/A/01.mkv", "/b/A/01.mkv"),
            pair("/a/B/01.mkv", "/b/B/01.mkv"),
        ];
        let new = [file("/b/A/01.mkv", 10, 100), file("/b/B/01.mkv", 10, 100)];
        assert_eq!(found(&new, &old, true), expected);
        let new = [file("/b/C/01.mkv", 10, 100), file("/b/C/02.mkv", 10, 100)];
        assert!(found(&new, &old, true).is_empty());
        let same = [matched("/a/A/01.mkv", 1), matched("/a/B/01.mkv", 1)];
        assert_eq!(found(&new, &same, true).len(), 2);
    }

    #[test]
    fn keeps_a_match_unless_the_name_says_something_else() {
        let named = |path: &str| LocalFile {
            parsed: super::super::parse(Path::new(path), &["/a".into()]),
            ..file(path, 10, 100)
        };
        let old = LocalFile {
            media_id: 7,
            episode: 1,
            ..named("/a/Show/Show - 01.mkv")
        };
        let moved = |path, old: &LocalFile| named(path).or_as(old).media_id;
        assert_eq!(moved("/a/x/Show/Show 01 [1080p].mkv", &old), 7);
        assert_eq!(moved("/a/Show/Show - 02.mkv", &old), 0);
        assert_eq!(moved("/a/Other/Other - 01.mkv", &old), 0);
        let by_hand = old.matched(8, 3);
        assert_eq!(moved("/a/Other/Other - 01.mkv", &by_hand), 8);
    }

    #[test]
    fn what_is_in_a_moved_folder_goes_along() {
        let dir = tempfile::tempdir().unwrap();
        let path = |name: &str| dir.path().join(name);
        std::fs::create_dir_all(path("Kept")).unwrap();
        let moves = [
            (path("Old/Show/1.mkv"), path("New/Show/1.mkv")),
            (path("Kept/2.mkv"), path("New/2.mkv")),
        ];
        let moves = Moves::new(moves.into_iter());
        assert_eq!(moves.along(&path("Old/3.mkv")), Some(path("New/3.mkv")));
        assert_eq!(moves.along(&path("Kept/3.mkv")), None);
        assert_eq!(moves.of(&path("Kept/2.mkv")), Some(path("New/2.mkv")));
    }
}
