//! Everything behind the window: the one place that ties the parts together.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock};
use std::thread;

use serde_json::json;

use crate::anicli::AniCli;
use crate::anilist::{AniList, EntryUpdate, Media, MediaId, SearchParams, Status};
use crate::db::Db;
use crate::desktop::{Awake, LockScreen, MediaKeys, Request, Requests, Tray, Window};
use crate::discord::Discord;
use crate::downloads::{self, Downloads};
use crate::extensions::{self, Extensions};
use crate::history::{History, Source};
use crate::jobs::{Pool, Task};
use crate::library::folders::{self, Folder};
use crate::library::trash::{Item, Outcome, Trash};
use crate::library::{
    self, Catalogue, Index, LocalFile, Moves, Numbering, ScanProgress, ScanResult, Scope, Watcher,
};
use crate::manga::{self, MangaDownloads};
use crate::notifications::{self, News, Notifications, Topic};
use crate::player::TrackStore;
use crate::player::outside::Outside;
use crate::programs::Installer;
use crate::saved::{self, Saved};
use crate::server::Server;
use crate::settings::{LibrarySettings, Settings};
use crate::share::{OthersAniCli, OthersClient, Sharing};
use crate::torrents::{self, Torrents};
use crate::updates::{self, Updates};
use crate::util::drives::Drives;
use crate::util::format::{count, file_size};
use crate::util::{Error, Result, http};
use crate::{backup, import, paths, playlists};

/// Enough for a page's requests at once, without asking AniList too much.
const WORKERS: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoticeKind {
    Success,
    /// Something was begun, and shows later.
    Info,
    Error,
}

/// Something to tell the user in passing.
pub struct Notice {
    pub kind: NoticeKind,
    pub text: String,
    /// What can be done about it right there.
    pub offer: Option<Offer>,
    /// Shown even with pop-ups muted.
    pub is_always_shown: bool,
}

impl Notice {
    pub fn new(kind: NoticeKind, text: impl Into<String>) -> Self {
        Self {
            kind,
            text: text.into(),
            offer: None,
            is_always_shown: false,
        }
    }
}

/// A button on a notice, like "Undo".
pub struct Offer {
    pub label: &'static str,
    pub accept: Accept,
}

/// What a notice's button does.
type Accept = Box<dyn FnOnce(&Arc<Backend>) + Send>;

pub struct Backend {
    pub db: Arc<Db>,
    pub anilist: AniList,
    pub library: library::Store,
    pub trash: Trash,
    pub history: History,
    pub tracks: TrackStore,
    pub anicli: AniCli,
    pub downloads: Arc<Downloads>,
    pub extensions: Extensions,
    pub manga_downloads: MangaDownloads,
    pub torrents: Torrents,
    pub notifications: Notifications,
    pub discord: Discord,
    pub outside: Arc<Outside>,
    pub awake: Awake,
    pub media_keys: MediaKeys,
    pub lock_screen: LockScreen,
    pub updates: Updates,
    pub installer: Installer,
    pub server: Server,
    pub sharing: Sharing,
    /// What's kept here of the others' libraries.
    pub saved: Arc<Saved>,
    /// Sabiko is to start again: it closes, and does so then.
    restarts: AtomicBool,
    is_quitting: AtomicBool,
    tray: Mutex<Option<Tray>>,
    settings: RwLock<Arc<Settings>>,
    /// Held while settings are changed: what another one changes meanwhile
    /// mustn't be undone.
    changing_settings: Mutex<()>,
    files: RwLock<Arc<Index>>,
    /// Goes up with every change to the list, library or history: what was
    /// made of them before is out of date.
    revision: AtomicU64,
    scan: Mutex<Scan>,
    watcher: Mutex<Option<Watcher>>,
    notices: Mutex<Vec<Notice>>,
    pool: Pool,
    window: Window,
    requests: Arc<Requests>,
}

#[derive(Default)]
struct Scan {
    is_running: bool,
    /// While there's something to see of it.
    progress: Option<ScanProgress>,
    /// What changed while scanning: that's looked at after.
    next: Option<Scope>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn read<T>(lock: &RwLock<Arc<T>>) -> Arc<T> {
    Arc::clone(&lock.read().unwrap_or_else(PoisonError::into_inner))
}

fn replace<T>(lock: &RwLock<Arc<T>>, value: T) {
    *lock.write().unwrap_or_else(PoisonError::into_inner) = Arc::new(value);
}

fn asker(requests: &Arc<Requests>, window: &Window) -> impl Fn(Request) + Send + Sync + use<> {
    let (requests, window) = (Arc::clone(requests), window.clone());
    move |request| {
        requests.add(request);
        window.redraw();
    }
}

impl Backend {
    pub fn open() -> Result<Arc<Self>> {
        Self::open_in(&paths::data_dir())
    }

    /// With its data in another folder than the usual one.
    pub fn open_in(dir: &Path) -> Result<Arc<Self>> {
        let window = Window::default();
        let db = Arc::new(Db::open(&dir.join("sabiko.db"))?);
        let mut notices = Vec::new();
        match import::import_once(&db, paths::aniko_db().as_deref()) {
            Ok(true) => notices.push(Notice::new(
                NoticeKind::Success,
                "Copied your library, history and settings from Aniko",
            )),
            Ok(false) => {}
            Err(e) => notices.push(Notice::new(
                NoticeKind::Error,
                format!("Aniko's data couldn't be copied: {e}"),
            )),
        }
        let library = library::Store::new(Arc::clone(&db));
        let settings = Settings::load(&db);
        http::set_offline(settings.offline);
        let outside = Arc::<Outside>::default();
        let requests = Arc::<Requests>::default();
        let backend = Arc::new(Self {
            trash: Trash::new(Arc::clone(&db)),
            anilist: AniList::new(Arc::clone(&db)),
            history: History::new(Arc::clone(&db)),
            tracks: TrackStore::new(Arc::clone(&db)),
            anicli: AniCli::new(dir.join("ani-cli")),
            downloads: Arc::new(Downloads::new(Arc::clone(&db), window.clone())),
            extensions: Extensions::new(Arc::clone(&db)),
            manga_downloads: MangaDownloads::new(Arc::clone(&db)),
            torrents: Torrents::new(dir.join("streams")),
            notifications: Notifications::default(),
            discord: Discord::default(),
            media_keys: MediaKeys::new(
                window.clone(),
                Arc::clone(&outside),
                asker(&requests, &window),
            ),
            outside,
            awake: Awake::default(),
            lock_screen: LockScreen::default(),
            updates: Updates::default(),
            installer: Installer::default(),
            server: Server::new(dir.join("converted")),
            sharing: Sharing::load(&db, dir.join("streams-for-others"))?,
            saved: Arc::new(Saved::load(&db, dir.join("saved"))),
            restarts: AtomicBool::new(false),
            is_quitting: AtomicBool::new(false),
            tray: Mutex::default(),
            settings: RwLock::new(Arc::new(settings)),
            changing_settings: Mutex::default(),
            files: RwLock::default(),
            revision: AtomicU64::new(1),
            scan: Mutex::default(),
            watcher: Mutex::default(),
            notices: Mutex::new(notices),
            pool: Pool::new("worker", WORKERS, window.clone()),
            library,
            db,
            window,
            requests,
        });
        backend
            .anicli
            .use_elsewhere(OthersAniCli(Arc::downgrade(&backend)));
        backend
            .torrents
            .use_elsewhere(OthersClient(Arc::downgrade(&backend)));
        // Also shows the files that are here.
        backend.sharing.follow_rules(&backend);
        Ok(backend)
    }

    /// Brings everything up to date, in the background.
    pub fn start(self: &Arc<Self>) {
        self.start_library();
        self.update_tray();
        self.run(|b| {
            b.server.follow(b);
            b.sharing.follow(b);
        });
        self.follow_drives();
        downloads::start(self);
        manga::go_on(self);
        saved::start(self);
        torrents::start(self);
        notifications::start(self);
        updates::start(self);
        // On a phone they'd go with the app: nothing else can get at them.
        if cfg!(not(target_os = "android")) {
            backup::schedule::start(self);
        }
        extensions::start(self);
        if self.settings().extensions.auto_update {
            self.run(|b| extensions::update_all(b));
        }
        self.run(|b| {
            b.db.prune_cache();
            b.report(b.trash.purge());
            b.sync_list();
            if b.settings().manga.enabled && manga::look_for_new_chapters(b) {
                b.changed();
            }
        });
    }

    /// Does something on a worker.
    pub fn run<T: Send + 'static>(
        self: &Arc<Self>,
        job: impl FnOnce(&Arc<Self>) -> T + Send + 'static,
    ) -> Task<T> {
        let backend = Arc::clone(self);
        self.pool.run(move || job(&backend))
    }

    /// The same for what can fail: the user is told, and the task whether it
    /// worked.
    pub fn attempt(
        self: &Arc<Self>,
        job: impl FnOnce(&Arc<Self>) -> Result<()> + Send + 'static,
    ) -> Task<bool> {
        self.run(move |b| b.report(job(b)).is_some())
    }

    /// The window that's open, for who draws it.
    pub fn window(&self) -> &Window {
        &self.window
    }

    /// What was asked of Sabiko from outside its window.
    pub fn requests(&self) -> &Requests {
        &self.requests
    }

    pub fn ask(&self, request: Request) {
        self.asker()(request);
    }

    /// The same for who has no link to this.
    pub fn asker(&self) -> impl Fn(Request) + Send + Sync + use<> {
        asker(&self.requests, &self.window)
    }

    /// Shows the icon in the tray, or takes it away.
    fn update_tray(self: &Arc<Self>) {
        self.run(|b| {
            let mut tray = lock(&b.tray);
            if !b.settings().desktop.keep_running {
                *tray = None;
            } else if tray.is_none() {
                *tray = Tray::show(b);
            }
        });
    }

    /// Whether Sabiko was used on this computer before.
    pub fn was_used(&self) -> bool {
        self.anilist.viewer().is_some() || Settings::are_saved(&self.db)
    }

    /// Stops downloading what was played from a torrent, unless someone still
    /// plays it.
    pub fn forget_torrent(&self) {
        let streamer = &self.torrents.streamer;
        if !self.server.plays_torrent(streamer) {
            streamer.stop();
        }
    }

    /// Ends Sabiko, also if it's to keep running without its window.
    pub fn quit(&self) {
        self.is_quitting.store(true, Ordering::Release);
    }

    pub fn is_ending(&self) -> bool {
        self.is_quitting.load(Ordering::Acquire) || self.is_restarting()
    }

    pub fn restart(&self) {
        self.restarts.store(true, Ordering::Release);
        self.ask(Request::Quit);
    }

    pub fn is_restarting(&self) -> bool {
        self.restarts.load(Ordering::Acquire)
    }

    // --- what the window shows ---------------------------------------------

    pub fn revision(&self) -> u64 {
        self.revision.load(Ordering::Acquire)
    }

    /// Says that what's shown is out of date.
    pub fn changed(&self) {
        self.revision.fetch_add(1, Ordering::AcqRel);
        self.window.redraw();
    }

    /// Draws the window again: something small in it changed.
    pub fn redraw(&self) {
        self.window.redraw();
    }

    /// Says something in the window's corner. What went wrong is also kept
    /// with the news.
    pub fn notify(&self, kind: NoticeKind, text: impl Into<String>) {
        let notice = Notice::new(kind, text);
        if kind == NoticeKind::Error {
            let news = News {
                title: "Error".to_owned(),
                text: notice.text.clone(),
                topic: Topic::Error,
                ..News::default()
            };
            notifications::record(self, news, false);
        }
        self.tell_of(notice);
    }

    /// Says that something was done, with a button that does more about it.
    pub fn offer(
        &self,
        text: impl Into<String>,
        label: &'static str,
        accept: impl FnOnce(&Arc<Self>) + Send + 'static,
    ) {
        self.tell_of(Notice {
            offer: Some(Offer {
                label,
                accept: Box::new(accept),
            }),
            ..Notice::new(NoticeKind::Success, text)
        });
    }

    pub fn tell_of(&self, notice: Notice) {
        lock(&self.notices).push(notice);
        self.window.redraw();
    }

    /// Tells what went wrong, if something did.
    pub fn report<T>(&self, result: Result<T>) -> Option<T> {
        result
            .inspect_err(|e| self.notify(NoticeKind::Error, e.0.clone()))
            .ok()
    }

    pub fn take_notices(&self) -> Vec<Notice> {
        std::mem::take(&mut lock(&self.notices))
    }

    // --- settings -----------------------------------------------------------

    pub fn settings(&self) -> Arc<Settings> {
        read(&self.settings)
    }

    /// Puts these settings in place of all there are.
    pub fn save_settings(self: &Arc<Self>, settings: Settings) {
        self.change_settings(|now| *now = settings);
    }

    /// Saves what was changed in `edited`, a copy of `before`. What else
    /// changed since that copy was made stays.
    pub fn save_edited_settings(self: &Arc<Self>, before: &Settings, edited: Settings) {
        self.change_settings(|now| *now = now.with_edits(before, edited));
    }

    /// Changes settings as they are now, and does what that calls for.
    /// Settings that can't be saved stay as they were.
    pub fn change_settings(self: &Arc<Self>, change: impl FnOnce(&mut Settings)) {
        // Parental controls come from who shares with this computer.
        let is_shared = self.sharing.controls().is_some();
        let (old, library) = {
            let _changing = lock(&self.changing_settings);
            let old = self.settings();
            let mut settings = (*old).clone();
            change(&mut settings);
            settings.sharing.enabled |= is_shared;
            if *old == settings || self.report(settings.save(&self.db)).is_none() {
                return;
            }
            let library = settings.library.clone();
            http::set_offline(settings.offline);
            replace(&self.settings, settings);
            (old, library)
        };
        self.changed();
        if library.off != old.library.off {
            self.reload_files();
        }
        let is_followed = |library: &LibrarySettings| library.auto_refresh && !library.off;
        if is_followed(&library) && !is_followed(&old.library) || old.library.off && !library.off {
            // Much may have changed while nobody looked.
            self.look(Scope {
                check: library.folders,
                ..Scope::default()
            });
        } else if library.folders != old.library.folders
            || library.ignore_patterns != old.library.ignore_patterns
        {
            self.look(Scope::default());
        } else if is_followed(&library) != is_followed(&old.library) {
            self.run(|b| b.watch_folders(&[]));
        }
        if old.desktop.keep_running != self.settings().desktop.keep_running {
            self.update_tray();
        }
        if (&old.server, &old.sharing) != (&self.settings().server, &self.settings().sharing) {
            self.run(|b| {
                b.server.follow(b);
                b.sharing.follow(b);
            });
        }
        if old.updates != self.settings().updates {
            self.run(|b| updates::check(b));
        }
        if old.offline && !self.settings().offline {
            // What was changed meanwhile goes to AniList.
            self.run(|b| b.sync_list());
        }
    }

    // --- the library ----------------------------------------------------------

    pub fn files(&self) -> Arc<Index> {
        read(&self.files)
    }

    /// Every file there is to watch: those here, and those others share.
    pub fn reload_files(&self) {
        let own = if self.settings().library.off {
            Some(Vec::new())
        } else {
            self.report(self.library.all())
        };
        let Some(own) = own else { return };
        let all = own.into_iter().chain(self.files_of_others());
        let all = all.filter(|f| self.anilist.is_allowed(f.media_id));
        replace(&self.files, Index::new(all));
        self.changed();
    }

    /// What others share, and what's saved here of it: also while they're off.
    pub fn files_of_others(&self) -> Vec<LocalFile> {
        self.saved.with_copies(self.sharing.files())
    }

    pub fn scan_progress(&self) -> Option<ScanProgress> {
        lock(&self.scan).progress.clone()
    }

    /// Looks for what's new in all of the library, because the user asked to.
    /// Also matches everything again when `full`.
    pub fn scan(self: &Arc<Self>, full: bool) {
        self.look(Scope {
            everything: true,
            rematch: full,
            ..Scope::default()
        });
    }

    /// Brings the library up to date with some of its folders on a thread of
    /// its own, or after the scan that's running.
    pub fn look(self: &Arc<Self>, scope: Scope) {
        if self.settings().library.off {
            return;
        }
        {
            let mut scan = lock(&self.scan);
            if scope.everything {
                scan.progress.get_or_insert_default();
            }
            if scan.is_running {
                scan.next.get_or_insert_default().add(scope);
                return;
            }
            scan.is_running = true;
        }
        let backend = Arc::clone(self);
        thread::spawn(move || {
            let mut scope = scope;
            // From before it's looked at: nothing that changes meanwhile is
            // missed.
            backend.watch_folders(&[]);
            loop {
                backend.scan_now(&scope);
                backend.watch_folders(&[]);
                let mut scan = lock(&backend.scan);
                if let Some(next) = scan.next.take() {
                    scope = next;
                } else {
                    *scan = Scan::default();
                    break;
                }
            }
            backend.redraw();
        });
    }

    fn scan_now(&self, scope: &Scope) {
        let settings = self.settings();
        let result = library::scan(
            &self.db,
            &self.library,
            &OnAniList {
                anilist: &self.anilist,
                refresh: scope.rematch,
            },
            &settings.library,
            scope,
            |progress| {
                lock(&self.scan).progress = Some(progress);
                self.window.redraw();
            },
            |folder| {
                if let Some(watcher) = &mut *lock(&self.watcher) {
                    watcher.add(folder);
                }
            },
        );
        match result {
            Ok(result) => {
                self.follow_moves(&result.moves);
                if let Some(text) = describe(&result) {
                    let news = News {
                        title: "Library".to_owned(),
                        text: text.clone(),
                        topic: Topic::Scan,
                        ..News::default()
                    };
                    let is_said = result.added > 0 && settings.notify.downloads;
                    notifications::record(self, news, is_said);
                    self.notify(NoticeKind::Success, format!("Library: {text}"));
                }
                for root in &result.missing {
                    let root = root.display();
                    let text = format!("{root} is empty or gone. Is its drive connected?");
                    self.notify(NoticeKind::Error, text);
                }
                if result.has_changed {
                    self.reload_files();
                }
            }
            Err(e) => {
                let news = News {
                    title: "The library couldn't be scanned".to_owned(),
                    text: e.0.clone(),
                    topic: Topic::ScanFailed,
                    ..News::default()
                };
                notifications::record(self, news, false);
                self.tell_of(Notice::new(NoticeKind::Error, e.0));
            }
        }
    }

    /// Has all that's saved of files know where they are now.
    fn follow_moves(&self, moves: &Moves) {
        if moves.is_empty() {
            return;
        }
        self.report(playlists::follow(&self.db, moves));
        self.report(self.trash.follow(moves));
        self.downloads.follow(moves);
    }

    /// Looks for what changed in the library while Sabiko was closed, and
    /// notices what does from now on.
    fn start_library(self: &Arc<Self>) {
        let library = &self.settings().library;
        if library.folders.is_empty() || library.off {
            return;
        }
        let is_known = || self.library.folders().is_ok_and(|known| !known.is_empty());
        if library.refresh_on_startup || library.auto_refresh && !is_known() {
            self.look(Scope {
                check: library.folders.clone(),
                ..Scope::default()
            });
        } else {
            self.run(|b| b.watch_folders(&[]));
        }
    }

    /// Watches the folders that are known, if that's wanted. Those on drives
    /// that `came` are watched again.
    fn watch_folders(self: &Arc<Self>, came: &[PathBuf]) {
        let library = &self.settings().library;
        let mut watcher = lock(&self.watcher);
        if !library.auto_refresh || library.off {
            *watcher = None;
            return;
        }
        if !watcher.as_ref().is_some_and(|w| w.is_for(library)) {
            // The watcher is the backend's own: a strong link would keep both.
            let backend = Arc::downgrade(self);
            let started = Watcher::start(library, move |scope| {
                if let Some(backend) = backend.upgrade() {
                    backend.look(scope);
                }
            });
            *watcher = started
                .inspect_err(|e| crate::log!("library: its folders can't be watched: {e}"))
                .ok();
        }
        match (&mut *watcher, self.library.folders()) {
            (Some(watcher), Ok(known)) => watcher.follow(&known, came),
            (_, Err(e)) => crate::log!("library: {e}"),
            (None, _) => {}
        }
    }

    /// Brings the library up to date with drives when they come back.
    fn follow_drives(self: &Arc<Self>) {
        let backend = Arc::downgrade(self);
        let follow = move || -> Result<()> {
            let mut drives = Drives::now()?;
            let mut back = library::Back::default();
            loop {
                let mut came = drives.wait()?;
                let Some(backend) = backend.upgrade() else {
                    return Ok(());
                };
                let library = &backend.settings().library;
                if library.auto_refresh && !library.off {
                    came.extend(back.look(&backend.db));
                    backend.drives_came(&came)?;
                }
            }
        };
        thread::spawn(move || {
            if let Err(e) = follow() {
                crate::log!("library: drives that come aren't noticed: {e}");
            }
        });
    }

    fn drives_came(self: &Arc<Self>, places: &[PathBuf]) -> Result<()> {
        let folders = self.settings().library.folders.clone();
        let folders = library::folders_on(places, &folders, &self.library.folders()?);
        if !folders.is_empty() {
            self.watch_folders(&folders);
            self.look(Scope {
                check: folders,
                ..Scope::default()
            });
        }
        Ok(())
    }

    /// Saves what's known of files.
    pub fn save_files(&self, files: &[LocalFile]) -> Result<()> {
        self.library.save(files)?;
        self.reload_files();
        Ok(())
    }

    /// Matches files to an anime by hand. Scans leave them alone from then on.
    pub fn match_files(
        self: &Arc<Self>,
        files: Vec<LocalFile>,
        media: Arc<Media>,
        numbering: Numbering,
    ) {
        self.attempt(move |b| {
            let matched = files.len();
            b.save_matched(files, &media, numbering)?;
            let title = media.title(b.settings().ui.title_language);
            let text = format!("Matched {} to {title}", count(matched, "file"));
            b.notify(NoticeKind::Success, text);
            Ok(())
        });
    }

    pub fn save_matched(
        &self,
        files: Vec<LocalFile>,
        media: &Media,
        numbering: Numbering,
    ) -> Result<()> {
        let episodes = numbering.episodes(&files, media);
        let matched = files.into_iter().zip(episodes);
        let matched = matched.map(|(file, episode)| file.matched(media.id, episode));
        self.save_files(&matched.collect::<Vec<_>>())
    }

    /// Takes files off their anime. They stay off it, until they're matched
    /// again by hand.
    pub fn unmatch_files(self: &Arc<Self>, files: Vec<LocalFile>) {
        self.attempt(move |b| {
            let text = format!("Unmatched {}", count(files.len(), "file"));
            b.save_unmatched(files.clone())?;
            b.offer(text, "Undo", move |b| {
                b.attempt(move |b| b.save_files(&files));
            });
            Ok(())
        });
    }

    pub fn save_unmatched(&self, files: Vec<LocalFile>) -> Result<()> {
        let unmatched = files.into_iter().map(|file| LocalFile {
            match_score: 0.0,
            ..file.matched(0, 0)
        });
        self.save_files(&unmatched.collect::<Vec<_>>())
    }

    /// Leaves files out of the library, on the disk as they are.
    pub fn ignore_files(self: &Arc<Self>, files: Vec<LocalFile>) {
        self.attempt(move |b| {
            b.save_ignored(&files)?;
            let text = format!("Ignoring {}", count(files.len(), "file"));
            b.offer(text, "Undo", move |b| b.restore_files(files));
            Ok(())
        });
    }

    pub fn save_ignored(&self, files: &[LocalFile]) -> Result<()> {
        let ignored = files.iter().cloned().map(|file| LocalFile {
            ignored: true,
            ..file
        });
        self.save_files(&ignored.collect::<Vec<_>>())
    }

    /// Takes ignored files back in, as they were. Those that aren't of an
    /// anime are matched again.
    pub fn restore_files(self: &Arc<Self>, files: Vec<LocalFile>) {
        self.attempt(move |b| b.save_restored(files));
    }

    pub fn save_restored(self: &Arc<Self>, files: Vec<LocalFile>) -> Result<()> {
        let restored = files.into_iter().map(|file| LocalFile {
            ignored: false,
            locked: file.locked && file.media_id != 0,
            ..file
        });
        let restored: Vec<_> = restored.collect();
        self.save_files(&restored)?;
        if restored.iter().any(|f| f.media_id == 0) {
            self.look(Scope::default());
        }
        Ok(())
    }

    /// Keeps what the user made of a file. Scans leave it so.
    pub fn edit_file(self: &Arc<Self>, file: LocalFile) {
        self.attempt(move |b| b.save_edited(file));
    }

    pub fn save_edited(&self, file: LocalFile) -> Result<()> {
        self.save_files(&[LocalFile {
            locked: file.media_id != 0,
            ..file
        }])
    }

    /// The library's folders, with what's in them and why there's nothing to
    /// match in some.
    pub fn folders(&self) -> Result<Vec<Folder>> {
        let library = &self.settings().library;
        if library.off {
            return Ok(Vec::new());
        }
        Ok(folders::look(library, self.library.all()?))
    }

    /// Every file of these folders, also those no scan has added yet.
    pub fn files_in(&self, dirs: &HashSet<PathBuf>) -> Result<Vec<LocalFile>> {
        let files = folders::index(&self.library, &self.settings().library, dirs)?;
        self.reload_files();
        Ok(files)
    }

    /// Moves files of the library to its trash.
    pub fn put_in_trash(self: &Arc<Self>, paths: Vec<PathBuf>) -> Task<bool> {
        self.attempt(move |b| {
            let folders = &b.settings().library.folders;
            let outcome = b.trash.put(&b.library, folders, &paths)?;
            b.tell(outcome, |done| {
                format!("{} moved to the trash", count(done.done, "file"))
            })
        })
    }

    pub fn restore_from_trash(self: &Arc<Self>, items: Vec<Item>) -> Task<bool> {
        self.attempt(move |b| {
            let outcome = b.trash.restore(&b.library, &items)?;
            b.tell(outcome, |done| {
                format!("{} back in the library", count(done.done, "file"))
            })
        })
    }

    pub fn empty_trash(self: &Arc<Self>) -> Task<bool> {
        self.attempt(|b| {
            let outcome = b.trash.empty()?;
            b.tell(outcome, |done| {
                format!("Deleted: {} freed", file_size(done.bytes))
            })
        })
    }

    /// Says what became of files, `describe` for those it went well for.
    fn tell(&self, outcome: Outcome, describe: impl Fn(&Outcome) -> String) -> Result<()> {
        self.reload_files();
        if outcome.done > 0 {
            self.notify(NoticeKind::Success, describe(&outcome));
        }
        match outcome.error {
            Some(e) if outcome.failed > 1 => {
                let others = count(outcome.failed - 1, "other");
                Err(Error(format!("{e} And {others}.")))
            }
            Some(e) => Err(e),
            None => Ok(()),
        }
    }

    // --- the list ---------------------------------------------------------------

    /// Remembers where an episode was left, here and on the others.
    pub fn save_position(
        &self,
        episode: (MediaId, i32),
        position: f64,
        duration: f64,
        source: Source,
    ) {
        match self.history.save(episode, position, duration, source) {
            Ok(Some(entry)) => self.sharing.watched(self, &entry),
            Ok(None) => {}
            Err(e) => crate::log!("history: {e}"),
        }
    }

    /// Sends what's waiting to AniList, and fetches the account's lists.
    pub fn sync_list(&self) {
        self.send_changes();
        // Offline, the list as it was is shown: nothing to say about that.
        if let Err(e) = self.anilist.refresh_lists() {
            crate::log!("anilist: {e}");
        }
        self.changed();
    }

    /// The same because the user asked for it, who's told how it went.
    pub fn sync_now(self: &Arc<Self>) {
        self.run(|b| {
            if b.report(b.sync()).is_some() {
                b.notify(NoticeKind::Success, "Synced with AniList");
            }
        });
    }

    /// Sends the list's changes, and asks for the lists.
    pub fn sync(&self) -> Result<()> {
        self.send_changes();
        let synced = self.anilist.refresh_lists();
        self.changed();
        synced
    }

    pub fn update_entry(self: &Arc<Self>, update: EntryUpdate) {
        self.change_list(move |b| b.anilist.update(update));
    }

    pub fn remove_entry(self: &Arc<Self>, id: MediaId) {
        self.change_list(move |b| b.anilist.remove(id));
    }

    /// Puts an anime or manga on one of the lists, or takes it off them all.
    /// Says so, with a way back.
    pub fn move_entry(self: &Arc<Self>, media: &Arc<Media>, status: Option<Status>) {
        let media = Arc::clone(media);
        self.change_list(move |b| {
            let title = media.title(b.settings().ui.title_language);
            let before = b.anilist.entry(media.id);
            let said = match status {
                Some(status) => {
                    b.anilist.update(EntryUpdate {
                        media_id: media.id,
                        status: Some(status),
                        progress: media.length().filter(|_| status == Status::Completed),
                        ..EntryUpdate::default()
                    })?;
                    format!("{title} is on your {} list", status.label(media.kind()))
                }
                None => {
                    b.anilist.remove(media.id)?;
                    format!("Removed {title} from your list")
                }
            };
            let id = media.id;
            b.offer(said, "Undo", move |b| match before {
                Some(entry) => b.update_entry(EntryUpdate::from(&entry)),
                None => b.remove_entry(id),
            });
            Ok(())
        });
    }

    fn change_list(self: &Arc<Self>, change: impl FnOnce(&Self) -> Result<()> + Send + 'static) {
        self.run(move |b| {
            b.report(change(b));
            b.changed();
            b.send_changes();
        });
    }

    fn send_changes(&self) {
        self.report(self.anilist.send_queued());
        // It may show more of an entry now, from another device.
        self.changed();
        notifications::note_waiting(self);
    }

    /// An episode got going: the anime is being watched now.
    pub fn started_watching(self: &Arc<Self>, id: MediaId) {
        if !self.settings().playback.auto_update_progress {
            return;
        }
        self.track_progress(move |b| {
            let changed = b.anilist.started_watching(id)?;
            if changed {
                let about = json!({ "mediaId": id });
                b.extensions.hook("onPostUpdateEntry", &about);
            }
            Ok(changed.then(|| "Added to your watching list".to_owned()))
        });
    }

    /// An episode was played to its end.
    pub fn finished_episode(self: &Arc<Self>, id: MediaId, episode: i32) {
        if self.settings().sharing.remove_watched {
            self.saved.watched(id, episode);
        }
        if self.settings().playback.auto_update_progress {
            self.mark_watched(id, episode);
        }
    }

    pub fn mark_watched(self: &Arc<Self>, id: MediaId, episode: i32) {
        self.track_progress(move |b| {
            let changed = b.anilist.finished_episode(id, episode)?;
            if changed {
                let about = json!({ "mediaId": id, "progress": episode });
                b.extensions.hook("onPostUpdateEntryProgress", &about);
            }
            Ok(changed.then(|| format!("Episode {episode} marked as watched")))
        });
    }

    /// A manga's chapter was opened: it's being read now.
    pub fn started_reading(self: &Arc<Self>, id: MediaId) {
        self.track_progress(move |b| {
            // It may have been opened offline, from its files.
            b.media(id)?;
            let changed = b.anilist.started_watching(id)?;
            Ok(changed.then(|| "Added to your reading list".to_owned()))
        });
    }

    /// A chapter was read.
    pub fn mark_read(self: &Arc<Self>, id: MediaId, chapter: i32) {
        self.track_progress(move |b| {
            let changed = b.anilist.finished_episode(id, chapter)?;
            Ok(changed.then(|| format!("Chapter {chapter} marked as read")))
        });
    }

    fn track_progress(
        self: &Arc<Self>,
        change: impl FnOnce(&Self) -> Result<Option<String>> + Send + 'static,
    ) {
        self.run(move |b| {
            if let Some(text) = b.report(change(b)).flatten() {
                b.notify(NoticeKind::Success, text);
                b.changed();
                b.send_changes();
            }
        });
    }

    /// Logs in with what was pasted from AniList's page.
    pub fn login(self: &Arc<Self>, pasted: String) -> Task<Result<()>> {
        self.run(move |b| {
            let name = b.log_in(&pasted)?;
            b.notify(NoticeKind::Success, format!("Welcome, {name}"));
            Ok(())
        })
    }

    /// Logs in with what AniList showed the user, and says who that is.
    pub fn log_in(self: &Arc<Self>, pasted: &str) -> Result<String> {
        let viewer = self.anilist.login(pasted)?;
        self.sharing.account_changed(&self.db, true);
        self.changed();
        self.run(|b| b.sync_list());
        Ok(viewer.name)
    }

    pub fn logout(&self) {
        self.sharing.account_changed(&self.db, false);
        self.report(self.anilist.logout());
        self.changed();
    }

    /// Logs out without it being the user's own doing.
    pub fn drop_login(&self) {
        self.report(self.anilist.lose_login());
        self.changed();
    }

    /// Logs in with another computer's login.
    pub fn take_login(self: &Arc<Self>, token: &str) -> Result<()> {
        self.anilist.login(token)?;
        self.changed();
        self.run(|b| b.sync_list());
        Ok(())
    }

    /// The AniList account's id; 0 without one.
    pub fn account(&self) -> i64 {
        self.anilist.viewer().map_or(0, |viewer| viewer.id)
    }

    /// An anime known here, or as AniList has it.
    pub fn media(&self, id: MediaId) -> Result<Arc<Media>> {
        self.anilist
            .known_media(id)
            .or_else(|| self.anilist.media_batch(&[id]).remove(&id))
            .ok_or_else(|| Error::new("AniList can't be reached to look up this anime."))
    }
}

fn describe(result: &ScanResult) -> Option<String> {
    let part = |n, what| (n > 0).then(|| format!("{} {what}", count(n, "file")));
    let parts = [
        part(result.added, "added"),
        part(result.moves.len(), "moved"),
        part(result.removed, "removed"),
    ];
    let parts: Vec<String> = parts.into_iter().flatten().collect();
    (!parts.is_empty()).then(|| parts.join(", "))
}

/// The scanner's anime come from the user's list and AniList's search.
struct OnAniList<'a> {
    anilist: &'a AniList,
    /// Whether to ask again what was asked in the last days.
    refresh: bool,
}

impl Catalogue for OnAniList<'_> {
    fn listed(&self) -> Vec<Arc<Media>> {
        let list = self.anilist.list();
        list.entries()
            .iter()
            .map(|e| Arc::clone(&e.media))
            .collect()
    }

    fn search(&self, title: &str) -> Option<Vec<Arc<Media>>> {
        let params = SearchParams {
            search: Some(title.to_owned()),
            sort: vec!["SEARCH_MATCH".into()],
            page: 1,
            per_page: 10,
            ..SearchParams::default()
        };
        match self.anilist.search_for_files(&params, self.refresh) {
            Ok(page) => Some(page.media),
            Err(e) => {
                crate::log!("anilist: {e}");
                None
            }
        }
    }

    fn details(&self, id: MediaId) -> Option<Arc<Media>> {
        self.anilist.details(id, false).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_changed_at_once_all_stay() {
        let dir = tempfile::tempdir().unwrap();
        let backend = &Backend::open_in(dir.path()).unwrap();
        backend.change_settings(|s| s.library.off = true);
        let before = backend.settings();
        let folders: Vec<PathBuf> = (0..40).map(|n| format!("/anime/{n}").into()).collect();
        thread::scope(|scope| {
            for folders in folders.chunks(10) {
                scope.spawn(move || {
                    for folder in folders {
                        backend.change_settings(|s| _ = s.library.add_folder(folder.clone()));
                    }
                });
            }
        });
        let mut edited = (*before).clone();
        edited.ui.theme = "black".into();
        backend.save_edited_settings(&before, edited);

        let saved = Settings::load(&backend.db);
        assert_eq!(saved, *backend.settings());
        assert_eq!(saved.ui.theme, "black");
        assert_eq!(saved.library.folders.len(), folders.len());
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_whose_name_isnt_text_changes_nothing() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;

        let dir = tempfile::tempdir().unwrap();
        let backend = Backend::open_in(dir.path()).unwrap();
        let before = backend.settings();
        let odd = PathBuf::from(OsStr::from_bytes(b"/anime\xe9"));
        backend.change_settings(|s| s.library.download_dir = odd);
        assert_eq!(*backend.settings(), *before);
        assert_eq!(backend.take_notices().len(), 1);
    }
}
