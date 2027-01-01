//! Notices videos and folders coming and going in the library's folders, and
//! videos that were written to.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use notify::event::{AccessKind, ModifyKind};
use notify::{
    Config, ErrorKind, Event, EventKind, EventKindMask, PathOp, RecommendedWatcher, RecursiveMode,
    WatchPathConfig, Watcher as _,
};

use super::is_video;
use super::look::{Memory, Scope, is_under};
use super::scanner::ignored_by;
use crate::settings::LibrarySettings;

/// macOS and Windows tell of all that's in a folder as easily. macOS only
/// watches so many, and Windows doesn't let one be renamed when a folder in it
/// is watched.
const IS_WHOLE: bool = cfg!(any(windows, target_os = "macos"));

/// How long it has to be quiet about a video before its folder is read.
#[derive(Clone, Copy)]
struct Pace {
    /// About one that's new or gone: changes come in bursts, and a video that's
    /// copied is written to all the time.
    new: Duration,
    /// About one that's only written to. A download does so for hours, with
    /// pauses, and there's little to see of it.
    written: Duration,
    /// What's due this soon after something else goes along with it.
    together: Duration,
}

const PACE: Pace = Pace {
    new: Duration::from_secs(4),
    written: Duration::from_secs(60),
    together: Duration::from_millis(500),
};

/// Watches the library's folders until it's dropped.
pub struct Watcher {
    /// Holds the channel's only sender: dropping it ends the thread.
    watcher: RecommendedWatcher,
    folders: Arc<Mutex<Folders>>,
    rules: Rules,
}

/// The folders that are watched, or below one that is.
#[derive(Default)]
struct Folders {
    known: HashSet<PathBuf>,
    /// Those that went since they were last followed: what's still watched
    /// below them is elsewhere now.
    left: Vec<PathBuf>,
}

/// What scans don't look at.
#[derive(Clone, PartialEq)]
struct Rules {
    roots: Vec<PathBuf>,
    ignored: Vec<String>,
}

/// Something in the library's folders.
enum News {
    /// It came or went. It may be a folder.
    Moved(PathBuf),
    /// A video was written to.
    Written(PathBuf),
    /// The system had more to tell than it could.
    Lost,
}

impl Watcher {
    /// Calls `changed`, on a thread of its own, after the folders have.
    pub fn start(
        settings: &LibrarySettings,
        changed: impl Fn(Scope) + Send + 'static,
    ) -> notify::Result<Self> {
        Self::start_at(PACE, settings, changed)
    }

    fn start_at(
        pace: Pace,
        settings: &LibrarySettings,
        changed: impl Fn(Scope) + Send + 'static,
    ) -> notify::Result<Self> {
        let (sender, receiver) = mpsc::channel();
        let rules = Rules::of(settings);
        let folders = Arc::<Mutex<Folders>>::default();
        let (told, known) = (rules.clone(), Arc::clone(&folders));
        // Not of files that are only read.
        let kinds = EventKindMask::CREATE
            | EventKindMask::REMOVE
            | EventKindMask::MODIFY_NAME
            | EventKindMask::MODIFY_DATA
            | EventKindMask::ACCESS_CLOSE;
        let watcher = RecommendedWatcher::new(
            move |event: notify::Result<Event>| {
                for news in event.map_or_else(|_| Vec::new(), read) {
                    if told.concerns(&news) {
                        // Fails only once nobody waits for it any more.
                        let _ = sender.send(news);
                    }
                }
            },
            Config::default().with_event_kinds(kinds),
        )?;
        let roots = rules.roots.clone();
        thread::spawn(move || report(&receiver, pace, &roots, &known, changed));
        Ok(Self {
            watcher,
            folders,
            rules,
        })
    }

    /// Whether it's for these settings.
    pub fn is_for(&self, settings: &LibrarySettings) -> bool {
        self.rules == Rules::of(settings)
    }

    /// Watches a folder that's about to be read for the first time.
    pub fn add(&mut self, dir: &Path) {
        if !IS_WHOLE || self.rules.roots.iter().any(|root| root == dir) {
            self.apply(vec![watch(dir)]);
        }
        lock(&self.folders).known.insert(dir.to_owned());
    }

    /// Watches these folders, and no others. Those on drives that came are
    /// watched again: the system forgot them when the drives went.
    pub fn follow(&mut self, memory: &Memory, came: &[PathBuf]) {
        let left = {
            let mut folders = lock(&self.folders);
            folders.known = memory.keys().cloned().collect();
            std::mem::take(&mut folders.left)
        };
        let is_wanted = |dir: &Path| {
            let is_link = || {
                let parent = dir.parent().and_then(|parent| memory.get(parent));
                let place = parent.and_then(|parent| Some(parent.real.join(dir.file_name()?)));
                memory.get(dir).map(|known| &known.real) != place.as_ref()
            };
            !IS_WHOLE || is_link()
        };
        let watched = self.watcher.watched_paths().unwrap_or_default();
        let mut watched: HashSet<PathBuf> = watched.into_iter().map(|w| w.path).collect();
        let mut changes = Vec::new();
        watched.retain(|dir| {
            let is_kept = memory.contains_key(dir) && !is_under(dir, came) && !is_under(dir, &left);
            if !is_kept {
                changes.push(PathOp::unwatch(dir));
            }
            is_kept
        });
        let new = memory.keys().filter(|dir| !watched.contains(*dir));
        changes.extend(new.filter(|dir| is_wanted(dir)).map(|dir| watch(dir)));
        self.apply(changes);
    }

    fn apply(&mut self, mut changes: Vec<PathOp>) {
        while let Err(e) = self.watcher.update_paths(changes) {
            // One that isn't there is watched once it is.
            if matches!(e.source.kind, ErrorKind::MaxFilesWatch) {
                crate::log!("library: too many folders to watch them all: {e}");
                return;
            }
            changes = e.remaining;
        }
    }
}

fn watch(dir: &Path) -> PathOp {
    let mode = if IS_WHOLE {
        RecursiveMode::Recursive
    } else {
        // Folder by folder, as they're looked into: links are followed, and
        // ignored folders aren't watched.
        RecursiveMode::NonRecursive
    };
    PathOp::Watch(dir.to_owned(), WatchPathConfig::new(mode))
}

fn lock(folders: &Mutex<Folders>) -> MutexGuard<'_, Folders> {
    folders.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Rules {
    fn of(settings: &LibrarySettings) -> Self {
        Self {
            roots: settings.folders.clone(),
            ignored: settings.ignore_patterns.clone(),
        }
    }

    /// Whether scans look at something at its path.
    fn concerns(&self, news: &News) -> bool {
        let path = match news {
            News::Lost => return true,
            News::Written(path) if !is_video(path) => return false,
            News::Moved(path) | News::Written(path) => path,
        };
        let below = self.roots.iter().find_map(|r| path.strip_prefix(r).ok());
        let mut names = below.unwrap_or(path).iter().map(|name| name.to_str());
        names.all(|name| {
            let is_skipped =
                |name: &str| name.starts_with('.') || ignored_by(name, &self.ignored).is_some();
            name.is_some_and(|name| !is_skipped(name))
        })
    }
}

/// What an event is about.
fn read(event: Event) -> Vec<News> {
    if event.need_rescan() {
        return vec![News::Lost];
    }
    // A drive that comes or goes takes no file from the library.
    if matches!(event.info(), Some("mount" | "unmount")) {
        return Vec::new();
    }
    let news = match event.kind {
        EventKind::Create(_) | EventKind::Remove(_) | EventKind::Modify(ModifyKind::Name(_)) => {
            News::Moved
        }
        EventKind::Modify(ModifyKind::Data(_) | ModifyKind::Any)
        | EventKind::Access(AccessKind::Close(_)) => News::Written,
        _ => return Vec::new(),
    };
    event.paths.into_iter().map(news).collect()
}

/// When to look at something that was in the news.
struct Due {
    at: Instant,
    is_new: bool,
    /// What a file had by then. Windows and macOS tell of what's written to it
    /// only once it's closed.
    size: Option<u64>,
}

impl Due {
    fn new(path: &Path, is_new: bool, pace: Pace) -> Self {
        let wait = if is_new { pace.new } else { pace.written };
        Self {
            at: Instant::now() + wait,
            is_new,
            size: size(path),
        }
    }
}

fn size(path: &Path) -> Option<u64> {
    let about = path.metadata().ok()?;
    about.is_file().then_some(about.len())
}

fn report(
    news: &Receiver<News>,
    pace: Pace,
    roots: &[PathBuf],
    folders: &Mutex<Folders>,
    changed: impl Fn(Scope),
) {
    let mut due: HashMap<PathBuf, Due> = HashMap::new();
    let mut lost: Option<Instant> = None;
    loop {
        let next = due.values().map(|due| due.at).chain(lost).min();
        let told = match next {
            None => news.recv().map_err(|_| RecvTimeoutError::Disconnected),
            Some(at) => news.recv_timeout(at.saturating_duration_since(Instant::now())),
        };
        match told {
            Ok(News::Moved(path)) if concerns_library(&path, folders) => {
                let soon = Due::new(&path, true, pace);
                due.insert(path, soon);
            }
            Ok(News::Moved(_)) | Err(RecvTimeoutError::Timeout) => {}
            Ok(News::Written(path)) => {
                let is_new = due.get(&path).is_some_and(|due| due.is_new);
                let soon = Due::new(&path, is_new, pace);
                due.insert(path, soon);
            }
            Ok(News::Lost) => lost = Some(Instant::now() + pace.new),
            Err(RecvTimeoutError::Disconnected) => return,
        }
        let now = Instant::now();
        if next.is_none_or(|at| at > now) {
            continue;
        }
        let mut scope = Scope::default();
        if lost.take_if(|at| *at <= now).is_some() {
            scope.check = roots.to_vec();
        }
        due.retain(|path, due| {
            if due.at > now + pace.together {
                return true;
            }
            if due.size != size(path) {
                *due = Due::new(path, due.is_new, pace);
                return true;
            }
            let is_root = roots.contains(path);
            let dir = path.parent().filter(|_| !is_root).unwrap_or(path);
            scope.changed.insert(dir.to_owned());
            false
        });
        if scope != Scope::default() {
            changed(scope);
        }
    }
}

/// Whether something that came or went is a video or a folder.
fn concerns_library(path: &Path, folders: &Mutex<Folders>) -> bool {
    let is_dir = path.is_dir();
    let mut folders = lock(folders);
    let was_dir = folders.known.contains(path);
    if was_dir {
        folders.left.push(path.to_owned());
    }
    is_dir || was_dir || is_video(path)
}

#[cfg(test)]
mod tests {
    use std::fs::{self, File};
    use std::io::Write;

    use super::super::look::Look;
    use super::*;

    const QUICK: Pace = Pace {
        new: Duration::from_millis(500),
        written: Duration::from_millis(900),
        together: Duration::from_millis(50),
    };

    struct Library {
        dir: tempfile::TempDir,
        settings: LibrarySettings,
        watcher: Watcher,
        changes: Receiver<Scope>,
    }

    impl Library {
        /// With a folder, "Show", that has a video.
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            fs::create_dir(dir.path().join("Show")).unwrap();
            fs::write(dir.path().join("Show/1.mkv"), "x").unwrap();
            let settings = LibrarySettings {
                folders: vec![dir.path().to_owned()],
                ..LibrarySettings::default()
            };
            let (sender, changes) = mpsc::channel();
            let told = move |scope| _ = sender.send(scope);
            let watcher = Watcher::start_at(QUICK, &settings, told).unwrap();
            let mut library = Self {
                dir,
                settings,
                watcher,
                changes,
            };
            library.follow();
            library
        }

        fn follow(&mut self) {
            let mut look = Look::new(&self.settings, Memory::new(), [].iter());
            look.run(&Scope::default(), |_| {});
            self.watcher.follow(&look.memory, &[]);
        }

        fn path(&self, name: &str) -> PathBuf {
            self.dir.path().join(name)
        }

        /// The folders that changed, if any do soon.
        fn changed(&self) -> Option<Vec<PathBuf>> {
            let scope = self.changes.recv_timeout(Duration::from_secs(3)).ok()?;
            let mut folders: Vec<_> = scope.changed.into_iter().collect();
            folders.sort();
            Some(folders)
        }
    }

    #[test]
    fn notices_videos_and_folders() {
        let mut library = Library::new();
        let show = library.path("Show");
        fs::write(library.path("Show/2.mkv"), "x").unwrap();
        assert_eq!(library.changed(), Some(vec![show.clone()]));
        fs::rename(library.path("Show/2.mkv"), library.path("3.mkv")).unwrap();
        let root = library.dir.path().to_owned();
        assert_eq!(library.changed(), Some(vec![root.clone(), show]));

        fs::rename(library.path("Show"), library.path("Moved")).unwrap();
        assert_eq!(library.changed(), Some(vec![root.clone()]));
        library.follow();
        fs::remove_file(library.path("Moved/1.mkv")).unwrap();
        assert_eq!(library.changed(), Some(vec![library.path("Moved")]));
        fs::remove_dir(library.path("Moved")).unwrap();
        assert_eq!(library.changed(), Some(vec![root]));
    }

    #[test]
    fn leaves_other_files_alone() {
        let library = Library::new();
        for name in ["1.srt", "1.mkv.part", ".hidden.mkv", "Show sample.mkv"] {
            fs::write(library.path("Show").join(name), "x").unwrap();
            fs::remove_file(library.path("Show").join(name)).unwrap();
        }
        fs::create_dir(library.path(".aniko-download-1")).unwrap();
        fs::read(library.path("Show/1.mkv")).unwrap();
        assert_eq!(library.changed(), None);
    }

    #[test]
    fn waits_until_a_video_is_written() {
        let mut library = Library::new();
        fs::create_dir(library.path("New")).unwrap();
        library.follow();
        // Each in a folder of its own: macOS and Windows may tell late of what
        // was done to another one.
        for (folder, name) in [("New", "2.mkv"), ("Show", "1.mkv")] {
            let folder = library.path(folder);
            let mut file = File::options()
                .append(true)
                .create(true)
                .open(folder.join(name))
                .unwrap();
            let started = Instant::now();
            while started.elapsed() < Duration::from_millis(1500) {
                file.write_all(b"x").unwrap();
                let written = Instant::now();
                thread::sleep(Duration::from_millis(20));
                let told = library.changes.try_recv();
                // A busy computer may sleep for longer than that.
                let was_quiet = written.elapsed() >= QUICK.new;
                assert!(was_quiet || !told.is_ok_and(|scope| scope.changed.contains(&folder)));
            }
            drop(file);
            let mut told = std::iter::from_fn(|| library.changed());
            assert!(told.any(|folders| folders.contains(&folder)));
        }
        let more = std::iter::from_fn(|| library.changed()).take(2).count();
        assert!(more <= usize::from(IS_WHOLE));
    }

    #[test]
    fn knows_what_scans_skip() {
        let rules = Rules {
            roots: vec!["/a/.anime".into()],
            ignored: vec!["*sample*".into()],
        };
        let concerns = |path: &str| rules.concerns(&News::Moved(path.into()));
        assert!(!concerns("/a/.anime/Show/.aniko-download-1/1.mp4"));
        assert!(!concerns("/a/.anime/Show/Samples/1.mp4"));
        assert!(concerns("/a/.anime/Show/1.mp4"));
        assert!(concerns("/a/.anime"));
    }
}
