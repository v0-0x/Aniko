//! Releases that fix an earlier one of the same group: a v2, a REPACK or a
//! PROPER. Each is downloaded into a hidden folder next to the file it's for,
//! which goes to the trash once the new one is complete.

use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};
use std::{fs, iter};

use regex::Regex;
use serde::{Deserialize, Serialize};

use super::client::{ClientError, State, Torrent, TorrentClient, is_hash, no_hash};
use super::files::is_video;
use super::{auto, start_own_client};
use crate::anilist::MediaKind;
use crate::backend::{Backend, NoticeKind};
use crate::db::Db;
use crate::library::{LocalFile, Moves, identity};
use crate::notifications::{self, News, Topic};
use crate::playlists;
use crate::util::text::regex;
use crate::util::{Result, files, unix_now};

/// Where the database has those that aren't done.
const LIST: &str = "auto:fixes";
/// How the hidden folders are called, before the torrent's hash.
const FOLDER: &str = ".sabiko-fix-";

/// How long one may take.
const GIVE_UP_AFTER: i64 = 14 * 24 * 3600;
/// How long its client may not have it, or take to move it.
const PATIENCE: i64 = 10 * 60;
/// How long after it was last watched a file isn't touched.
const WATCHED_FOR: i64 = 3600;

static VERSION: LazyLock<Regex> =
    LazyLock::new(|| regex(r"(?i)(\b|\d)v([2-9])\b|\b(?:repack|rerip|proper)([2-9])?\b"));
static CHECKSUM: LazyLock<Regex> = LazyLock::new(|| regex(r"[\[(][0-9A-Fa-f]{8}[\])]"));

/// Which version a release is by its name.
pub fn version(name: &str) -> u32 {
    let versions = VERSION.captures_iter(name).map(|found| {
        let number = |group| found.get(group)?.as_str().parse::<u32>().ok();
        // The first REPACK is the second version.
        number(2).unwrap_or_else(|| number(3).unwrap_or(1) + 1)
    });
    versions.max().unwrap_or(1)
}

/// Whether two names are of the same release, whichever version each is.
pub fn is_same_release(a: &str, b: &str) -> bool {
    let plain = |name: &str| {
        let ends = [".mkv", ".mp4", ".avi"];
        let stem = ends.iter().find_map(|end| name.strip_suffix(end));
        let name = CHECKSUM.replace_all(stem.unwrap_or(name), " ");
        let name = VERSION.replace_all(&name, "$1 ");
        let words = name.split(|c: char| !c.is_alphanumeric());
        let words = words.filter(|word| !word.is_empty());
        words.collect::<Vec<_>>().join(" ").to_lowercase()
    };
    let (a, b) = (plain(a), plain(b));
    !a.is_empty() && a == b
}

/// A release on its way to replace a file.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Fix {
    /// The torrent's.
    hash: String,
    name: String,
    /// What the anime is called.
    title: String,
    /// The file it's for, as the library had it.
    old: LocalFile,
    started_at: i64,
    /// Set from when the files are being exchanged, with where the new one was
    /// in its folder, and how many bytes it has.
    exchange: Option<Exchange>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Exchange {
    file: PathBuf,
    size: u64,
    began_at: i64,
}

/// What's to become of one.
#[derive(Debug, PartialEq, Eq)]
enum Next {
    Wait,
    Done,
    /// It isn't wanted any more, and goes with all it has.
    Drop,
    /// The user has done something else with it: it's theirs.
    Forget,
}

impl Fix {
    fn dir(&self) -> &Path {
        self.old.path.parent().unwrap_or(Path::new(""))
    }

    fn folder(&self) -> PathBuf {
        self.dir()
            .join(format!("{FOLDER}{}", &self.hash[..self.hash.len().min(12)]))
    }
}

fn load(db: &Db) -> Vec<Fix> {
    db.get_kv(LIST).unwrap_or_default()
}

/// Has the client download a release for a file. `false` when the client has
/// it already: then it's the user's own.
pub fn start(
    backend: &Backend,
    title: &str,
    release: (&str, &str),
    link: &str,
    old: &LocalFile,
) -> Result<bool, ClientError> {
    let (hash, name) = release;
    if !is_hash(hash) {
        return Err(no_hash(name));
    }
    let client = own_client(backend)?;
    let list = match client.list() {
        Err(ClientError::Unreachable(_)) => {
            start_own_client(backend)?;
            client.list()?
        }
        list => list?,
    };
    if list.iter().any(|t| t.hash.eq_ignore_ascii_case(hash)) {
        return Ok(false);
    }
    let fix = Fix {
        hash: hash.to_lowercase(),
        name: name.to_owned(),
        title: title.to_owned(),
        old: old.clone(),
        started_at: unix_now(),
        exchange: None,
    };
    let folder = fix.folder();
    let made = fs::create_dir_all(&folder).map_err(|e| ClientError::Other(e.to_string()));
    made?;
    files::hide(&folder);
    // In the list before the client has it: one that isn't would stay there.
    let mut fixes = load(&backend.db);
    fixes.push(fix);
    backend.db.set_kv(LIST, &fixes)?;
    let added = client.add(&[link.to_owned()], &folder.to_string_lossy());
    if added.is_err() {
        fixes.pop();
        backend.db.set_kv(LIST, &fixes)?;
        let _ = fs::remove_dir(&folder);
    }
    added.map(|()| true)
}

fn own_client(backend: &Backend) -> Result<Arc<dyn TorrentClient>, ClientError> {
    Ok(backend.torrents.own_client(&backend.settings())?)
}

/// Looks how those on their way are doing, and exchanges the files of those
/// that are complete.
pub fn advance(backend: &Backend) -> Result<()> {
    let mut fixes = load(&backend.db);
    if fixes.is_empty() {
        return Ok(());
    }
    let client = own_client(backend)?;
    let list = client.list()?;
    for index in (0..fixes.len()).rev() {
        let fix = &mut fixes[index];
        let before = fix.exchange.is_some();
        let torrent = list.iter().find(|t| t.hash.eq_ignore_ascii_case(&fix.hash));
        let is_watched = backend
            .history
            .of(fix.old.media_id)
            .get(&fix.old.episode)
            .is_some_and(|watched| unix_now() - watched.updated_at < WATCHED_FOR);
        let next = match torrent {
            _ if unix_now() - fix.started_at > GIVE_UP_AFTER => Next::Drop,
            // The drive may be back later.
            _ if !fix.dir().is_dir() => Next::Wait,
            None if unix_now() - fix.started_at < PATIENCE => Next::Wait,
            None => Next::Drop,
            Some(_) if is_watched && fix.exchange.is_none() => Next::Wait,
            Some(torrent) if fix.exchange.is_none() => begin(backend, fix, torrent),
            Some(torrent) => exchange(backend, &*client, fix, torrent, &list),
        };
        match next {
            // Saved before anything is moved: it goes on from there.
            Next::Wait if before != fix.exchange.is_some() => {}
            Next::Wait => continue,
            Next::Done => {
                finish(backend, fix)?;
                fixes.remove(index);
            }
            Next::Drop => {
                if torrent.is_some()
                    && let Err(e) = client.remove(&fix.hash, true)
                {
                    crate::log!("auto downloader: {}: {e}", fix.name);
                }
                give_up(backend, fix);
                fixes.remove(index);
            }
            Next::Forget => _ = fixes.remove(index),
        }
        backend.db.set_kv(LIST, &fixes)?;
    }
    Ok(())
}

/// Whether a file is still where it was, and what it was.
fn is_there(backend: &Backend, old: &LocalFile) -> bool {
    let index = backend.files();
    let is_known = index
        .find(&old.path)
        .is_some_and(|file| (file.media_id, file.episode) == (old.media_id, old.episode));
    is_known && fs::symlink_metadata(&old.path).is_ok_and(|meta| meta.is_file())
}

/// Sees whether a release is complete, and its file still there to replace.
fn begin(backend: &Backend, fix: &mut Fix, torrent: &Torrent) -> Next {
    if torrent.progress < 1.0 || torrent.state == State::Checking {
        return Next::Wait;
    }
    let folder = fix.folder();
    let path = Path::new(&torrent.path);
    if !path.starts_with(&folder) {
        return Next::Forget;
    }
    let Some((video, size)) = video_in(path) else {
        return Next::Drop;
    };
    if video == path && i64::try_from(size) != Ok(torrent.size) {
        return Next::Wait;
    }
    let Ok(file) = video.strip_prefix(&folder) else {
        return Next::Forget;
    };
    let target = fix.dir().join(file);
    let is_taken = target != fix.old.path && target.exists();
    if is_taken || !is_there(backend, &fix.old) {
        return Next::Drop;
    }
    fix.exchange = Some(Exchange {
        file: file.to_owned(),
        size,
        began_at: unix_now(),
    });
    Next::Wait
}

/// The only video of a torrent, with its size.
fn video_in(path: &Path) -> Option<(PathBuf, u64)> {
    let size = |path: &Path| Some(fs::metadata(path).ok()?.len());
    if path.is_file() {
        let size = size(path)?;
        return is_video(path).then(|| (path.to_owned(), size));
    }
    let entries = fs::read_dir(path).ok()?.flatten().map(|entry| entry.path());
    let mut videos = entries.filter(|path| path.is_file() && is_video(path));
    let video = videos.next()?;
    let size = size(&video)?;
    videos.next().is_none().then_some((video, size))
}

/// Puts the old file away and the new one in its place. Can be done again
/// wherever it was cut off.
fn exchange(
    backend: &Backend,
    client: &dyn TorrentClient,
    fix: &mut Fix,
    torrent: &Torrent,
    list: &[Torrent],
) -> Next {
    let Some(exchange) = &fix.exchange else {
        return Next::Wait;
    };
    let old = &fix.old.path;
    let target = fix.dir().join(&exchange.file);
    let is_moved = !fix.folder().join(&exchange.file).exists();
    if is_moved && fs::metadata(&target).is_ok_and(|meta| meta.len() == exchange.size) {
        return if torrent.state == State::Checking {
            Next::Wait
        } else {
            Next::Done
        };
    }
    if unix_now() - exchange.began_at > PATIENCE {
        return Next::Drop;
    }
    if is_moved {
        return Next::Wait;
    }
    let step = || -> Result<()> {
        if old.exists() {
            // Its torrent would download it again.
            for torrent in list.iter().filter(|t| {
                is_same_release(&t.name, &fix.old.name())
                    && !t.path.is_empty()
                    && old.starts_with(&t.path)
            }) {
                client.remove(&torrent.hash, false)?;
            }
            let roots = &backend.settings().library.folders;
            let outcome = backend
                .trash
                .put(&backend.library, roots, std::slice::from_ref(old))?;
            if let Some(e) = outcome.error {
                return Err(e);
            }
            backend.reload_files();
        }
        client.move_to(&fix.hash, &fix.dir().to_string_lossy())?;
        Ok(())
    };
    // It's tried again, until it took too long.
    if let Err(e) = step() {
        crate::log!("auto downloader: {}: {e}", fix.name);
    }
    Next::Wait
}

/// Has the library know the new file as it did the old one.
fn finish(backend: &Backend, fix: &Fix) -> Result<()> {
    let Some(exchange) = &fix.exchange else {
        return Ok(());
    };
    let path = fix.dir().join(&exchange.file);
    let meta = fs::metadata(&path)?;
    let folders = &backend.settings().library.folders;
    let old = &fix.old;
    let new = LocalFile {
        media_id: old.media_id,
        episode: old.episode,
        kind: old.kind,
        locked: old.locked,
        match_score: old.match_score,
        ..LocalFile::found(path.clone(), identity(&meta), folders)
    };
    backend.library.save(&[new])?;
    let moved = Moves::new(iter::once((old.path.clone(), path)));
    playlists::follow(&backend.db, &moved)?;
    auto::rename_grabbed(&backend.db, (old.media_id, old.episode), &fix.name)?;
    let _ = fs::remove_dir(fix.folder());
    backend.reload_files();
    backend.changed();
    let (title, episode) = (&fix.title, old.episode);
    let text =
        format!("Episode {episode} was replaced by a fixed release. The old file is in the trash.");
    let news = News {
        title: title.clone(),
        text: text.clone(),
        topic: Topic::AutoDownload,
        media: Some((MediaKind::Anime, old.media_id)),
        ..News::default()
    };
    notifications::record(backend, news, backend.settings().notify.downloads);
    backend.notify(NoticeKind::Success, format!("{title}: {text}"));
    Ok(())
}

/// Leaves everything as it was before.
fn give_up(backend: &Backend, fix: &Fix) {
    if let Some(exchange) = &fix.exchange
        && !fix.old.path.exists()
    {
        let items = backend.trash.items();
        let is_it = |item: &&crate::library::trash::Item| {
            item.file.path == fix.old.path && item.deleted_at >= exchange.began_at
        };
        if let Some(item) = items.iter().find(is_it) {
            let put_back = backend
                .trash
                .restore(&backend.library, std::slice::from_ref(item));
            if let Err(e) = put_back.and_then(|outcome| outcome.error.map_or(Ok(()), Err)) {
                crate::log!("auto downloader: {}: {e}", fix.old.name());
            }
            backend.reload_files();
            backend.changed();
        }
    }
    let _ = fs::remove_dir_all(fix.folder());
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;
    use crate::history::Entry;
    use crate::library::Kind;
    use crate::settings::TorrentClientKind;

    /// A client that has torrents of one file each, by where they are.
    #[derive(Default)]
    struct Fake {
        list: Mutex<Vec<Torrent>>,
        /// It takes the call, but moves nothing.
        is_stuck: Mutex<bool>,
    }

    impl TorrentClient for Fake {
        fn version(&self) -> Result<String, ClientError> {
            Ok("1".into())
        }

        fn list(&self) -> Result<Vec<Torrent>, ClientError> {
            Ok(self.list.lock().unwrap().clone())
        }

        fn add(&self, links: &[String], folder: &str) -> Result<(), ClientError> {
            let (hash, name) = links[0].split_once(' ').unwrap();
            self.list.lock().unwrap().push(Torrent {
                hash: hash.into(),
                name: name.into(),
                size: 3,
                progress: 0.5,
                state: State::Downloading,
                path: format!("{folder}/{name}"),
                ..Torrent::default()
            });
            Ok(())
        }

        fn pause(&self, _: &str) -> Result<(), ClientError> {
            Ok(())
        }

        fn resume(&self, _: &str) -> Result<(), ClientError> {
            Ok(())
        }

        fn remove(&self, hash: &str, with_files: bool) -> Result<(), ClientError> {
            let mut list = self.list.lock().unwrap();
            let index = list.iter().position(|t| t.hash == hash).unwrap();
            let torrent = list.remove(index);
            if with_files {
                let _ = fs::remove_file(torrent.path);
            }
            Ok(())
        }

        fn move_to(&self, hash: &str, folder: &str) -> Result<(), ClientError> {
            if *self.is_stuck.lock().unwrap() {
                return Ok(());
            }
            let mut list = self.list.lock().unwrap();
            let torrent = list.iter_mut().find(|t| t.hash == hash).unwrap();
            let to = format!("{folder}/{}", torrent.name);
            fs::rename(&torrent.path, &to).unwrap();
            torrent.path = to;
            Ok(())
        }
    }

    /// A library with an episode, and its torrent in the client.
    struct Desk {
        dir: tempfile::TempDir,
        backend: Arc<Backend>,
        client: Arc<Fake>,
        old: LocalFile,
    }

    const OLD: &str = "[A] Show - 05 [1080p].mkv";
    const NEW: &str = "[A] Show - 05v2 [1080p].mkv";
    const HASH: &str = "aabbccddeeff00112233445566778899aabbccdd";

    impl Desk {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let show = dir.path().join("library/Show");
            fs::create_dir_all(&show).unwrap();
            let backend = Backend::open_in(dir.path()).unwrap();
            backend.change_settings(|settings| {
                settings.library.folders = vec![dir.path().join("library")];
                settings.torrent.default_client = TorrentClientKind::Qbittorrent;
            });
            let client = Arc::new(Fake::default());
            backend
                .torrents
                .connect(&backend.settings(), client.clone());
            let path = show.join(OLD);
            fs::write(&path, "old").unwrap();
            let meta = fs::metadata(&path).unwrap();
            let old = LocalFile {
                kind: Kind::Special,
                ..LocalFile::found(path, identity(&meta), &[]).matched(7, 5)
            };
            backend.library.save(std::slice::from_ref(&old)).unwrap();
            backend.reload_files();
            let link = format!("old {OLD}");
            client.add(&[link], &show.to_string_lossy()).unwrap();
            Self {
                dir,
                backend,
                client,
                old,
            }
        }

        fn start(&self, name: &str) -> bool {
            let link = format!("{HASH} {name}");
            start(&self.backend, "Show", (HASH, name), &link, &self.old).unwrap()
        }

        /// The new release is complete.
        fn complete(&self) {
            let mut list = self.client.list.lock().unwrap();
            let torrent = list.last_mut().unwrap();
            fs::write(&torrent.path, "new").unwrap();
            torrent.progress = 1.0;
            torrent.state = State::Seeding;
        }

        /// A few rounds, each as after a new start.
        fn advance(&self) {
            for _ in 0..4 {
                advance(&self.backend).unwrap();
            }
        }

        /// What's in the show's folder.
        fn files(&self) -> Vec<(String, String)> {
            let entries = fs::read_dir(self.dir.path().join("library/Show")).unwrap();
            let mut files: Vec<_> = entries
                .flatten()
                .map(|entry| {
                    let text = fs::read_to_string(entry.path()).unwrap_or_default();
                    (entry.file_name().to_string_lossy().into_owned(), text)
                })
                .collect();
            files.sort();
            files
        }

        /// Lets everything have begun earlier.
        fn wait(&self, seconds: i64) {
            let mut fixes = load(&self.backend.db);
            for fix in &mut fixes {
                fix.started_at -= seconds;
                if let Some(exchange) = &mut fix.exchange {
                    exchange.began_at -= seconds;
                }
            }
            self.backend.db.set_kv(LIST, &fixes).unwrap();
        }
    }

    fn one(name: &str, text: &str) -> Vec<(String, String)> {
        vec![(name.to_owned(), text.to_owned())]
    }

    #[test]
    fn replaces_the_old_file_once_the_new_one_is_complete() {
        // A fixed release may be called just the same.
        for name in [NEW, OLD] {
            let desk = Desk::new();
            assert!(desk.start(name));
            assert!(!desk.start(name));
            desk.advance();
            assert_eq!(desk.files().len(), 2);
            assert_eq!(fs::read_to_string(&desk.old.path).unwrap(), "old");

            desk.complete();
            desk.advance();
            assert_eq!(desk.files(), one(name, "new"));
            let index = desk.backend.files();
            let files = index.files(7);
            assert_eq!(files.len(), 1);
            let new = &files[0];
            assert_eq!(
                (new.name().as_str(), new.episode, new.locked),
                (name, 5, true)
            );
            assert_eq!(new.kind, Kind::Special);
            let trash = desk.backend.trash.items();
            assert_eq!(trash.len(), 1);
            assert_eq!(trash[0].file, desk.old);
            let list = desk.client.list().unwrap();
            assert!(list.len() == 1 && list[0].hash == HASH);
            assert!(load(&desk.backend.db).is_empty());
        }
    }

    #[test]
    fn leaves_a_file_that_is_watched() {
        let desk = Desk::new();
        desk.start(NEW);
        desk.complete();
        let now = Entry {
            media_id: 7,
            episode: 5,
            position: 60.0,
            duration: 1400.0,
            updated_at: unix_now(),
            ..Entry::default()
        };
        desk.backend.history.merge(vec![now]).unwrap();
        desk.advance();
        assert!(desk.old.path.exists() && load(&desk.backend.db).len() == 1);
        desk.backend.history.clear().unwrap();
        desk.advance();
        assert_eq!(desk.files(), one(NEW, "new"));
    }

    #[test]
    fn brings_nothing_back_that_the_user_moved() {
        for is_deleted in [false, true] {
            let desk = Desk::new();
            desk.start(NEW);
            desk.complete();
            if is_deleted {
                fs::remove_file(&desk.old.path).unwrap();
            } else {
                fs::rename(&desk.old.path, desk.old.path.with_file_name("5.mkv")).unwrap();
            }
            desk.advance();
            let left = if is_deleted {
                vec![]
            } else {
                one("5.mkv", "old")
            };
            assert_eq!(desk.files(), left);
            assert_eq!(desk.client.list().unwrap().len(), 1);
            assert!(load(&desk.backend.db).is_empty());
        }
    }

    #[test]
    fn puts_the_old_file_back_when_the_new_one_cant_be_moved() {
        let desk = Desk::new();
        desk.start(NEW);
        desk.complete();
        *desk.client.is_stuck.lock().unwrap() = true;
        desk.advance();
        assert!(!desk.old.path.exists());
        desk.wait(PATIENCE + 1);
        desk.advance();
        assert_eq!(desk.files(), one(OLD, "old"));
        assert_eq!(desk.backend.files().files(7).len(), 1);
        assert!(desk.backend.trash.items().is_empty());
        assert!(load(&desk.backend.db).is_empty());
    }

    #[test]
    fn tells_versions_of_the_same_release() {
        for (name, expected) in [
            ("[SubsPlease] Show - 05 (1080p) [ABCD1234].mkv", 1),
            ("[SubsPlease] Show - 05v2 (1080p) [ABCD1234].mkv", 2),
            ("[Erai-raws] Show - 05 v3 [1080p]", 3),
            ("[A] Show - 05 [v2][1080p]", 2),
            ("Show.S01E05.REPACK.1080p.WEB.H264-GRP", 2),
            ("Show.S01E05.REPACK2.1080p.WEB.H264-GRP", 3),
            ("Show.S01E05.PROPER.1080p.WEB.H264-GRP.mkv", 2),
            ("Show S01E05v2 1080p", 2),
            ("[A] Eva2 - 05 [1080p]", 1),
        ] {
            assert_eq!(version(name), expected, "{name}");
        }
        let is_same = |a, b| is_same_release(a, b) && is_same_release(b, a);
        let first = "[SubsPlease] Show - 05 (1080p) [ABCD1234].mkv";
        assert!(is_same(
            first,
            "[SubsPlease] Show - 05v2 (1080p) [12345678].mkv"
        ));
        assert!(is_same(
            "Show.S01E05.1080p.WEB.H264-GRP.mkv",
            "Show.S01E05.REPACK.1080p.WEB.H264-GRP"
        ));
        for other in [
            "[SubsPlease] Show - 06v2 (1080p) [ABCD1234].mkv",
            "[SubsPlease] Show - 05v2 (720p) [ABCD1234].mkv",
            "[Other] Show - 05v2 (1080p) [ABCD1234].mkv",
            "Show - 05.mkv",
            "",
        ] {
            assert!(!is_same(first, other), "{other}");
        }
    }
}
