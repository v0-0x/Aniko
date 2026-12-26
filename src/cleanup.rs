//! What takes space in the library: episodes watched a while ago, and those
//! that are there more than once.

use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::anilist::{ListEntry, MediaId, Status};
use crate::backend::Backend;
use crate::library::trash::{self, Item};
use crate::library::{Index, Kind, LocalFile};

/// A file of an episode that was watched.
#[derive(Debug, Clone)]
pub struct WatchedFile {
    pub file: LocalFile,
    /// Unknown for some that were only marked as watched.
    pub at: Option<i64>,
}

/// The files of an episode there's more than one of, the biggest first.
#[derive(Debug, Clone)]
pub struct Copies {
    pub title: String,
    pub episode: i32,
    pub files: Vec<LocalFile>,
}

#[derive(Debug, Clone, Default)]
pub struct Overview {
    /// The size of the drive the first library folder is on, and what's free.
    pub drive: Option<(u64, u64)>,
    pub library_bytes: i64,
    /// By anime, in the order of their titles.
    pub watched: Vec<(MediaId, String, Vec<WatchedFile>)>,
    pub copies: Vec<Copies>,
    pub trash: Vec<Item>,
}

pub fn overview(backend: &Backend) -> Overview {
    let settings = backend.settings();
    // What's on other computers takes no room here.
    let files = backend.files();
    let index = Index::new(files.all().filter(|f| f.host.is_none()).cloned());
    let list = backend.anilist.list();
    let titles = backend
        .anilist
        .media_batch(&index.media_ids().collect::<Vec<_>>());
    let language = settings.ui.title_language;
    let mut overview = Overview {
        drive: settings.library.folders.first().and_then(|dir| space(dir)),
        library_bytes: index.unmatched.iter().map(|f| f.size).sum(),
        trash: backend.trash.items(),
        ..Overview::default()
    };
    for id in index.media_ids() {
        let files = index.files(id);
        overview.library_bytes += files.iter().map(|f| f.size).sum::<i64>();
        let title = titles.get(&id).map_or("", |m| m.title(language)).to_owned();
        let watched = watched(backend, list.find(id), id, files);
        if !watched.is_empty() {
            overview.watched.push((id, title.clone(), watched));
        }
        let copies = copies(files).into_iter().map(|(episode, files)| Copies {
            title: title.clone(),
            episode,
            files,
        });
        overview.copies.extend(copies);
    }
    overview
        .watched
        .sort_by_key(|(_, title, _)| title.to_lowercase());
    overview
        .copies
        .sort_by_key(|copies| (copies.title.to_lowercase(), copies.episode));
    overview
}

fn is_episode(file: &&LocalFile) -> bool {
    file.kind == Kind::Main && file.episode > 0
}

/// The files of episodes watched to the end here, or as far as the list says.
fn watched(
    backend: &Backend,
    entry: Option<&ListEntry>,
    id: MediaId,
    files: &[LocalFile],
) -> Vec<WatchedFile> {
    let enough = backend.settings().playback.completion_threshold;
    let history = backend.history.of(id);
    let listed = |episode: i32| {
        entry.filter(|entry| {
            entry.progress >= episode
                || entry.repeat > 0
                || matches!(entry.status, Status::Completed | Status::Repeating)
        })
    };
    let files = files.iter().filter(is_episode);
    let mut watched: Vec<WatchedFile> = files
        .filter_map(|file| {
            let here = history.get(&file.episode).filter(|w| w.share() >= enough);
            let at = match here {
                Some(watched) => watched.updated_at,
                None => listed(file.episode)?.updated_at,
            };
            let at = (at > 0).then_some(at);
            Some(WatchedFile {
                file: file.clone(),
                at,
            })
        })
        .collect();
    watched.sort_by_key(|w| w.file.episode);
    watched
}

/// The episodes that have several files, without other ways to one file:
/// putting "the other" away would take the only one.
fn copies(files: &[LocalFile]) -> Vec<(i32, Vec<LocalFile>)> {
    let mut by_episode: BTreeMap<i32, Vec<LocalFile>> = BTreeMap::new();
    for file in files.iter().filter(is_episode) {
        let same = by_episode.entry(file.episode).or_default();
        if !same
            .iter()
            .any(|f| trash::is_same_file(&f.path, &file.path))
        {
            same.push(file.clone());
        }
    }
    by_episode.retain(|_, files| files.len() > 1);
    for files in by_episode.values_mut() {
        files.sort_by(|a, b| (Reverse(a.size), &a.path).cmp(&(Reverse(b.size), &b.path)));
    }
    by_episode.into_iter().collect()
}

/// The paths of all but the biggest file of each.
pub fn all_but_the_biggest(copies: &[Copies]) -> impl Iterator<Item = PathBuf> {
    let others = copies.iter().flat_map(|copies| &copies.files[1..]);
    others.map(|file| file.path.clone())
}

/// The size of the drive a folder is on, and what's free, in bytes.
#[cfg(unix)]
pub fn space(folder: &Path) -> Option<(u64, u64)> {
    use std::os::unix::ffi::OsStrExt;
    let folder = std::ffi::CString::new(folder.as_os_str().as_bytes()).ok()?;
    let mut stats = std::mem::MaybeUninit::<libc::statvfs>::uninit();
    // SAFETY: the path ends in a zero, and `stats` is only read when the call
    // says that it was filled in.
    let stats = unsafe {
        if libc::statvfs(folder.as_ptr(), stats.as_mut_ptr()) != 0 {
            return None;
        }
        stats.assume_init()
    };
    let block = stats.f_frsize as u64;
    let bytes = (stats.f_blocks as u64 * block, stats.f_bavail as u64 * block);
    (bytes.0 > 0).then_some(bytes)
}

#[cfg(not(unix))]
pub fn space(_: &Path) -> Option<(u64, u64)> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_copies() {
        let file = |name: &str, episode, size, kind| LocalFile {
            path: name.into(),
            episode,
            size,
            kind,
            ..LocalFile::default()
        };
        let files = [
            file("/none/a", 1, 5, Kind::Main),
            file("/none/b", 1, 9, Kind::Main),
            file("/none/c", 2, 9, Kind::Main),
            file("/none/d", 1, 9, Kind::Special),
        ];
        let found = copies(&files);
        assert_eq!(found.len(), 1);
        let names: Vec<_> = found[0].1.iter().map(LocalFile::name).collect();
        assert_eq!(
            (found[0].0, names),
            (1, vec!["b".to_owned(), "a".to_owned()])
        );
        let copies = [Copies {
            title: String::new(),
            episode: 1,
            files: found[0].1.clone(),
        }];
        let others: Vec<_> = all_but_the_biggest(&copies).collect();
        assert_eq!(others, [PathBuf::from("/none/a")]);
    }
}
