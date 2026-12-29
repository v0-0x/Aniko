//! The library's folders as they are on the disk, for matching them by hand.
//! Unlike the index, they say why a folder has nothing to match.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};

use super::scanner::ignored_by;
use super::{LocalFile, Store, is_video, natural_order};
use crate::anilist::{Media, MediaId};
use crate::settings::LibrarySettings;
use crate::util::format::count;
use crate::util::text::normalize_title;
use crate::util::{Error, Result};

const MOST: usize = 5000;

/// What downloads that aren't done end in: of torrent clients, browsers,
/// yt-dlp and aria2.
const UNFINISHED: &[&str] = &[
    "!qb",
    "!ut",
    "bc!",
    "part",
    "partial",
    "crdownload",
    "download",
    "ytdl",
    "aria2",
];

const ARCHIVES: &[&str] = &["rar", "zip", "7z", "tar", "gz", "tgz", "xz", "zst", "bz2"];

/// A folder below one of the library's.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Folder {
    pub dir: PathBuf,
    /// Its path below the library's folder.
    pub label: String,
    /// Its videos that are in the index, by name. Not those below it.
    pub files: Vec<LocalFile>,
    /// How many videos no scan has added yet.
    pub new: usize,
    /// Why there's nothing to match in it.
    pub problem: String,
}

impl Folder {
    /// Whether there's something in it to match.
    pub fn is_usable(&self) -> bool {
        !self.files.is_empty() || self.new > 0
    }

    pub fn size(&self) -> i64 {
        self.files.iter().map(|f| f.size).sum()
    }

    /// The anime its files are matched to, that of most files first.
    pub fn matches(&self) -> Vec<(MediaId, usize)> {
        let mut counts: BTreeMap<MediaId, usize> = BTreeMap::new();
        for file in self.files.iter().filter(|f| f.media_id != 0) {
            *counts.entry(file.media_id).or_default() += 1;
        }
        let mut counts: Vec<_> = counts.into_iter().collect();
        counts.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
        counts
    }

    pub fn unmatched(&self) -> usize {
        self.files.iter().filter(|f| f.media_id == 0).count()
    }

    /// The title to look its anime up by.
    pub fn title(&self) -> String {
        let name = self.dir.file_name().unwrap_or_default().to_string_lossy();
        let titles = self.files.iter().map(LocalFile::title);
        let title = titles.into_iter().find(|t| !t.is_empty());
        title.map_or_else(|| without_brackets(&name), str::to_owned)
    }

    /// How much of an anime's titles is in its name, 0 to 1.
    pub fn likeness(&self, media: &Media) -> f32 {
        let name = normalize_title(&format!("{} {}", self.label, self.title()));
        let words: HashSet<&str> = name.split_whitespace().collect();
        let titles = media.all_titles().into_iter().map(normalize_title);
        let share = titles.map(|title| {
            let all = title.split_whitespace().count().max(1);
            let same = title.split_whitespace().filter(|w| words.contains(w));
            same.count() as f32 / all as f32
        });
        share.fold(0.0, f32::max)
    }
}

/// "[Group] Title [1080p]" as "Title".
fn without_brackets(name: &str) -> String {
    let mut depth = 0;
    let mut text = String::new();
    for c in name.chars() {
        match c {
            '[' | '(' | '{' => depth += 1,
            ']' | ')' | '}' => depth = (depth - 1).max(0),
            '.' | '_' if depth == 0 => text.push(' '),
            c if depth == 0 => text.push(c),
            _ => {}
        }
    }
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.is_empty() {
        name.to_owned()
    } else {
        text
    }
}

/// Lists the folders with videos, and those directly in the library's that
/// have none. `files` is the index with what's ignored.
pub fn look(settings: &LibrarySettings, files: Vec<LocalFile>) -> Vec<Folder> {
    let mut look = Look {
        settings,
        ignored: HashSet::new(),
        by_dir: HashMap::new(),
        known: HashSet::new(),
        seen: HashSet::new(),
        found: Vec::new(),
    };
    for file in files {
        look.known.insert(file.path.clone());
        if file.ignored {
            look.ignored.insert(file.path);
        } else {
            look.by_dir.entry(file.dir()).or_default().push(file);
        }
    }
    for root in &settings.folders {
        look.folder(root, root, 0);
    }
    // Those a drive that isn't connected has.
    for (dir, files) in std::mem::take(&mut look.by_dir) {
        let mut roots = settings.folders.iter();
        let label = roots.find_map(|root| label(root, &dir));
        look.found.push(Folder {
            label: label.unwrap_or_else(|| dir.to_string_lossy().into_owned()),
            dir,
            files,
            ..Folder::default()
        });
    }
    for folder in &mut look.found {
        folder
            .files
            .sort_by(|a, b| natural_order(&a.name(), &b.name()));
    }
    look.found.sort_by(|a, b| natural_order(&a.label, &b.label));
    look.found
}

/// A folder's path below `root`, and the name of `root` itself.
fn label(root: &Path, dir: &Path) -> Option<String> {
    let below = dir.strip_prefix(root).ok()?;
    let label = if below.as_os_str().is_empty() {
        root.file_name().unwrap_or(root.as_os_str())
    } else {
        below.as_os_str()
    };
    Some(label.to_string_lossy().into_owned())
}

struct Look<'a> {
    settings: &'a LibrarySettings,
    ignored: HashSet<PathBuf>,
    by_dir: HashMap<PathBuf, Vec<LocalFile>>,
    known: HashSet<PathBuf>,
    /// Real paths, so that links can't loop.
    seen: HashSet<PathBuf>,
    found: Vec<Folder>,
}

impl Look<'_> {
    /// Looks at a folder and those below it. Says whether any is listed.
    fn folder(&mut self, root: &Path, dir: &Path, depth: usize) -> bool {
        let mut folder = Folder {
            label: label(root, dir).unwrap_or_default(),
            files: self.by_dir.remove(dir).unwrap_or_default(),
            dir: dir.to_owned(),
            ..Folder::default()
        };
        let entries = fs::canonicalize(dir).and_then(|real| Ok((real, fs::read_dir(dir)?)));
        let entries = match entries {
            Ok((real, entries)) if self.found.len() < MOST => {
                if !self.seen.insert(real) {
                    return false;
                }
                entries
            }
            Ok(_) => return false,
            Err(e) => {
                folder.problem = why_unreadable(&e);
                self.found.push(folder);
                return true;
            }
        };

        let mut contents = Contents::default();
        let mut below = Vec::new();
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let path = entry.path();
            let is_dir = match entry.file_type() {
                // Its drive may not be there.
                Ok(kind) if kind.is_symlink() => match fs::metadata(&path) {
                    Ok(meta) => meta.is_dir(),
                    Err(_) => continue,
                },
                kind => kind.is_ok_and(|kind| kind.is_dir()),
            };
            if name.starts_with('.') {
                // Hidden, but for Sabiko's own downloads.
                let is_download = is_dir && name.starts_with(".sabiko-download-");
                contents.unfinished += usize::from(is_download);
                continue;
            }
            contents.is_empty = false;
            let pattern = ignored_by(&name, &self.settings.ignore_patterns);
            if is_dir {
                match pattern {
                    // One inside a show, for samples say, is meant to be skipped.
                    Some(pattern) if depth == 0 => self.found.push(Folder {
                        label: label(root, &path).unwrap_or_default(),
                        problem: format!(
                            "Its name is one to ignore: “{pattern}” in Settings › Library"
                        ),
                        dir: path,
                        ..Folder::default()
                    }),
                    Some(_) => {}
                    None => below.push(path),
                }
                continue;
            }
            if is_video(&path) {
                match pattern {
                    Some(pattern) => _ = contents.patterns.insert(pattern.to_owned()),
                    None if self.ignored.contains(&path) => contents.ignored += 1,
                    None if !self.known.contains(&path) => folder.new += 1,
                    None => {}
                }
            } else {
                contents.add_other(&path);
            }
        }
        contents.has_folders = !below.is_empty();
        let mut is_listed = false;
        for path in below {
            is_listed |= self.folder(root, &path, depth + 1);
        }
        if !folder.is_usable() {
            // What a show's own subfolders are for is no problem.
            folder.problem = contents.problem(depth == 1 && !is_listed);
        }
        if folder.is_usable() || !folder.problem.is_empty() {
            self.found.push(folder);
            is_listed = true;
        }
        is_listed
    }
}

/// What a folder has besides videos to use.
struct Contents {
    is_empty: bool,
    has_folders: bool,
    /// Videos ignored by hand.
    ignored: usize,
    /// Downloads that aren't done.
    unfinished: usize,
    archives: BTreeSet<String>,
    discs: usize,
    /// Those that videos are skipped for.
    patterns: BTreeSet<String>,
    /// How many other files there are, by what they end in.
    others: BTreeMap<String, usize>,
}

impl Default for Contents {
    fn default() -> Self {
        Self {
            is_empty: true,
            has_folders: false,
            ignored: 0,
            unfinished: 0,
            archives: BTreeSet::new(),
            discs: 0,
            patterns: BTreeSet::new(),
            others: BTreeMap::new(),
        }
    }
}

impl Contents {
    fn add_other(&mut self, path: &Path) {
        let end = path.extension().unwrap_or_default();
        let end = end.to_string_lossy().to_lowercase();
        // An archive in parts: .r00, .r01, or .001, .002.
        let digits = end.strip_prefix('r').unwrap_or(&end);
        let is_part = digits.len() >= 2 && digits.chars().all(|c| c.is_ascii_digit());
        if UNFINISHED.contains(&&*end) {
            self.unfinished += 1;
        } else if is_part || ARCHIVES.contains(&&*end) {
            let end = if is_part { "rar" } else { &end };
            self.archives.insert(format!(".{end}"));
        } else if end == "iso" {
            self.discs += 1;
        } else {
            *self.others.entry(end).or_default() += 1;
        }
    }

    /// Why there's nothing to match; empty when that's as it should be.
    /// `needs_videos` for a show's own folder.
    fn problem(&self, needs_videos: bool) -> String {
        let list = |items: &BTreeSet<String>| {
            let items: Vec<_> = items.iter().map(String::as_str).collect();
            items.join(", ")
        };
        if self.ignored > 0 {
            let videos = count(self.ignored, "video");
            return format!("You ignore its {videos}. The Ignored tab has them.");
        }
        if self.unfinished > 0 {
            let files = count(self.unfinished, "unfinished file");
            return format!("Still downloading: {files}.");
        }
        if !needs_videos {
            return String::new();
        }
        if !self.archives.is_empty() {
            let archives = list(&self.archives);
            return format!("Its videos are packed in archives ({archives}). Unpack them first.");
        }
        if self.discs > 0 {
            return "It only has disc images (.iso). Take the videos out first.".to_owned();
        }
        if !self.patterns.is_empty() {
            let patterns = list(&self.patterns);
            return format!("Its videos have names to ignore: {patterns} in Settings › Library.");
        }
        if !self.others.is_empty() {
            return format!("No videos in it, only {}.", self.other_files());
        }
        match (self.has_folders, self.is_empty) {
            (true, _) => "No videos in it or its folders.".to_owned(),
            (false, true) => "It's empty.".to_owned(),
            _ => "No videos in it.".to_owned(),
        }
    }

    /// The three commonest other kinds of files.
    fn other_files(&self) -> String {
        let mut others: Vec<_> = self.others.iter().collect();
        others.sort_by_key(|(_, count)| std::cmp::Reverse(**count));
        let kinds = others.iter().take(3).map(|(end, n)| match end.as_str() {
            "" => count(**n, "other file"),
            end => format!("{n} .{end}"),
        });
        let mut text = kinds.collect::<Vec<_>>().join(", ");
        if others.len() > 3 {
            text += " and more";
        }
        text
    }
}

fn why_unreadable(e: &std::io::Error) -> String {
    match e.kind() {
        ErrorKind::PermissionDenied => "Aniko isn't allowed to read it.".to_owned(),
        ErrorKind::NotFound => "It isn't there. Is its drive connected?".to_owned(),
        _ => format!("It can't be read: {e}"),
    }
}

/// Whether a folder is one of the library's, or below one.
pub fn is_in(settings: &LibrarySettings, dir: &Path) -> bool {
    // `..` leads out of it.
    let is_plain = !dir.components().any(|part| part == Component::ParentDir);
    is_plain && settings.folders.iter().any(|root| dir.starts_with(root))
}

/// Adds the videos right in these folders to the index, without waiting for a
/// scan. Gives all of their files.
pub fn index(
    store: &Store,
    settings: &LibrarySettings,
    dirs: &HashSet<PathBuf>,
) -> Result<Vec<LocalFile>> {
    let mut found = Vec::new();
    for dir in dirs {
        if !is_in(settings, dir) {
            return Err(Error(format!("{} isn't in the library.", dir.display())));
        }
        let entries = fs::read_dir(dir)
            .map_err(|e| Error(format!("{}: {}", dir.display(), why_unreadable(&e))))?;
        for path in entries.flatten().map(|entry| entry.path()) {
            let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            let is_skipped = name.starts_with('.')
                || !is_video(&path)
                || ignored_by(name, &settings.ignore_patterns).is_some();
            if is_skipped {
                continue;
            }
            if let Ok(meta) = fs::metadata(&path)
                && meta.is_file()
            {
                found.push(LocalFile::found(path, &meta, &settings.folders));
            }
        }
    }
    // What's known of a file already stays.
    store.save_scanned(&found, &HashMap::new(), &[])?;
    let mut files = store.all()?;
    files.retain(|f| !f.ignored && dirs.contains(&f.dir()));
    Ok(files)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::db::Db;

    fn library(files: &[&str]) -> (tempfile::TempDir, LibrarySettings) {
        let dir = tempfile::tempdir().unwrap();
        for file in files {
            let path = dir.path().join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, "x").unwrap();
        }
        let settings = LibrarySettings {
            folders: vec![dir.path().to_owned()],
            ..LibrarySettings::default()
        };
        (dir, settings)
    }

    #[test]
    fn says_why_a_folder_has_nothing_to_match() {
        let (dir, settings) = library(&[
            "Good/1.mkv",
            "Good/Fonts/a.ttf",
            "Packed/show.r00",
            "Packed/show.rar",
            "Loading/1.mkv.part",
            "Pictures/1.jpg",
            "Pictures/2.jpg",
        ]);
        fs::create_dir(dir.path().join("Empty")).unwrap();
        let found = look(&settings, Vec::new());
        let found: Vec<_> = found
            .iter()
            .map(|f| (&*f.label, f.new, &*f.problem))
            .collect();
        let packed = "Its videos are packed in archives (.rar). Unpack them first.";
        assert_eq!(
            found,
            [
                ("Empty", 0, "It's empty."),
                ("Good", 1, ""),
                ("Loading", 0, "Still downloading: 1 unfinished file."),
                ("Packed", 0, packed),
                ("Pictures", 0, "No videos in it, only 2 .jpg."),
            ]
        );
    }

    #[test]
    fn indexes_folders_without_a_scan() {
        let (dir, settings) = library(&["Show/2.mkv", "Show/10.mkv", "Show/a.txt", "Other/1.mkv"]);
        let store = Store::new(Arc::new(Db::in_memory()));
        let show = HashSet::from([dir.path().join("Show")]);
        assert_eq!(index(&store, &settings, &show).unwrap().len(), 2);
        let found = look(&settings, store.all().unwrap());
        let show = found.iter().find(|f| f.label == "Show").unwrap();
        let names: Vec<_> = show.files.iter().map(LocalFile::name).collect();
        assert_eq!(names, ["2.mkv", "10.mkv"]);
        assert_eq!((show.new, show.unmatched()), (0, 2));

        for outside in [PathBuf::from("/"), dir.path().join("..")] {
            assert!(index(&store, &settings, &HashSet::from([outside])).is_err());
        }
    }

    #[test]
    fn takes_the_title_out_of_a_folders_name() {
        assert_eq!(without_brackets("[Group] A.Show (2020) [1080p]"), "A Show");
        assert_eq!(without_brackets("[Group]"), "[Group]");
    }
}
