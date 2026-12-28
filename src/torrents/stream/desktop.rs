//! Playing a torrent while it downloads. The torrent and its files go once
//! something else is played: nothing of it stays.

use std::cmp::Reverse;
use std::collections::BTreeSet;
use std::future::Future;
use std::io::{self, SeekFrom};
use std::net::Ipv6Addr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use librqbit::api::TorrentIdOrHash;
use librqbit::{
    AddTorrent, AddTorrentOptions, AddTorrentResponse, DhtSessionConfig, ListOnlyResponse,
    ListenerOptions, ManagedTorrent, Session, SessionOptions,
};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncSeek, AsyncSeekExt};
use tokio::runtime::{Handle, Runtime};
use tokio::sync::{Notify, watch};

use super::{Opened, PROTOCOL, Status, Wanted};
use crate::library::{self, Kind, Parsed};
use crate::player::Source;
use crate::torrents::serve::Served;
use crate::util::http::check_online;
use crate::util::{Error, Result};

/// How long to wait for someone to tell what's in a torrent.
const DETAILS_TIMEOUT: Duration = Duration::from_secs(90);

/// How long the engine's last work may take once it's over.
const LAST_WORK: Duration = Duration::from_secs(10);

pub struct Streamer {
    /// Where torrents are kept while they're played.
    dir: PathBuf,
    /// Made when a torrent is first played.
    engine: Mutex<Option<Arc<Engine>>>,
    /// How often one was to be opened or stopped: only the last counts.
    asked: watch::Sender<u64>,
}

/// One that's being opened, until something else is asked for.
struct Turn {
    number: u64,
    newest: watch::Receiver<u64>,
}

impl Turn {
    fn new(asked: &watch::Sender<u64>) -> Self {
        let mut number = 0;
        asked.send_modify(|newest| {
            *newest += 1;
            number = *newest;
        });
        Self {
            number,
            newest: asked.subscribe(),
        }
    }

    fn check(&self) -> Result<()> {
        if *self.newest.borrow() == self.number {
            Ok(())
        } else {
            Err(Error::new("Stopped."))
        }
    }

    async fn is_over(&self) {
        let mut newest = self.newest.clone();
        // It fails when there's nobody left to ask.
        let _ = newest.wait_for(|newest| *newest != self.number).await;
    }
}

struct Engine {
    runtime: Threads,
    session: Arc<Session>,
    playing: Mutex<Option<Playing>>,
    /// Held while another takes its place.
    changing: tokio::sync::Mutex<()>,
}

/// What an engine runs on. The last one to let go of it may be a thread that
/// serves browsers, which isn't allowed to wait for these to end.
struct Threads {
    handle: Handle,
    /// Until it's over.
    runtime: Option<Runtime>,
}

impl Threads {
    fn block_on<F: Future>(&self, work: F) -> F::Output {
        self.handle.block_on(work)
    }

    /// Ends them, and waits until nothing uses a file any more.
    fn end(mut self) {
        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown_timeout(LAST_WORK);
        }
    }
}

impl Drop for Threads {
    fn drop(&mut self) {
        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown_background();
        }
    }
}

struct Playing {
    hash: String,
    torrent: Arc<ManagedTorrent>,
    files: Vec<File>,
    /// Which of the files is played.
    index: usize,
}

impl Playing {
    fn url(&self) -> String {
        url_of(&self.hash, self.index)
    }
}

/// The address of a torrent's file.
fn url_of(hash: &str, index: usize) -> String {
    format!("{PROTOCOL}://{hash}/{index}")
}

#[derive(Debug, Clone, PartialEq)]
struct File {
    path: PathBuf,
    size: u64,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Streamer {
    /// Whether torrents can be played by this device itself.
    pub const IS_HERE: bool = true;

    pub fn new(dir: PathBuf) -> Self {
        // What's there is from a run that ended badly.
        let _ = std::fs::remove_dir_all(&dir);
        Self {
            dir,
            engine: Mutex::default(),
            asked: watch::Sender::default(),
        }
    }

    fn engine(&self, turn: &Turn) -> Result<Arc<Engine>> {
        let mut engine = lock(&self.engine);
        // Nobody would stop it.
        turn.check()?;
        if let Some(engine) = &*engine {
            return Ok(Arc::clone(engine));
        }
        let new = Arc::new(Engine::start(&self.dir, true)?);
        Ok(Arc::clone(engine.insert(new)))
    }

    /// Finds out what's in a torrent, and starts downloading what's wanted of
    /// it. Gives up once another is opened, or all is stopped, even while
    /// `magnet` still finds its address.
    pub fn open(&self, magnet: impl FnOnce() -> Result<String>, wanted: &Wanted) -> Result<Opened> {
        let turn = Turn::new(&self.asked);
        check_online()?;
        let magnet = magnet()?;
        let engine = self.engine(&turn)?;
        let link = AddTorrent::from_url(magnet);
        engine.runtime.block_on(async {
            tokio::select! {
                opened = engine.open(link, wanted, None, &turn) => opened,
                () = engine.session.cancellation_token().cancelled() => {
                    Err(Error::new("Stopped."))
                }
            }
        })
    }

    /// Opens what [`Self::open`] gave the address of, for mpv to read.
    pub fn reader(&self, url: &str) -> Option<Reader> {
        let engine = Arc::clone(lock(&self.engine).as_ref()?);
        engine.reader(url)
    }

    /// Whether what [`Self::open`] gave the address of is still played, and
    /// whether something reads it.
    pub fn plays(&self, url: &str) -> Option<bool> {
        let engine = lock(&self.engine);
        let engine = engine.as_ref()?;
        let playing = lock(&engine.playing);
        let is_it = playing.as_ref().is_some_and(|p| p.url() == url);
        is_it.then(|| Arc::strong_count(engine) > 1)
    }

    /// Serves the same at an address other programs can read.
    pub fn serve(self: &Arc<Self>, url: &str) -> Result<Served> {
        let (streamer, url) = (Arc::clone(self), url.to_owned());
        Served::start(Box::new(move || Some(Arc::new(streamer.reader(&url)?))))
    }

    /// Never waits, unlike the others.
    pub fn status(&self) -> Option<Status> {
        self.engine.try_lock().ok()?.as_ref()?.status()
    }

    /// Forgets the torrent that was played, and stops downloading.
    pub fn stop(&self) {
        self.asked.send_modify(|newest| *newest += 1);
        // Held until it's over: a new one would use the same folder.
        let mut engine = lock(&self.engine);
        if let Some(engine) = engine.take() {
            engine.stop();
            // Windows keeps folders whose files are open.
            if let Some(engine) = Arc::into_inner(engine) {
                engine.runtime.end();
            }
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }
}

impl Engine {
    fn start(dir: &Path, with_dht: bool) -> Result<Self> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("torrent")
            .enable_all()
            .build()?;
        let dht = DhtSessionConfig {
            persistence: None,
            ..DhtSessionConfig::default()
        };
        let has_ipv6 = has_ipv6();
        let options = SessionOptions {
            ipv4_only: !has_ipv6,
            dht: with_dht.then_some(dht),
            listen: Some(ListenerOptions {
                ipv4_only: !has_ipv6,
                ..ListenerOptions::default()
            }),
            // Nobody in the same network is told what's watched.
            disable_local_service_discovery: true,
            ..SessionOptions::default()
        };
        let session = runtime
            .block_on(Session::new_with_opts(dir.to_owned(), options))
            .map_err(|e| Error(format!("Torrents can't be played: {e:#}")))?;
        let runtime = Threads {
            handle: runtime.handle().clone(),
            runtime: Some(runtime),
        };
        Ok(Self {
            runtime,
            session,
            playing: Mutex::default(),
            changing: tokio::sync::Mutex::default(),
        })
    }

    async fn open(
        &self,
        link: AddTorrent<'_>,
        wanted: &Wanted,
        peers: Option<Vec<std::net::SocketAddr>>,
        turn: &Turn,
    ) -> Result<Opened> {
        let failed = |e| Error(format!("The torrent can't be played: {e:#}"));
        let details = AddTorrentOptions {
            list_only: true,
            initial_peers: peers,
            ..AddTorrentOptions::default()
        };
        let details = self.session.add_torrent(link, Some(details));
        let details = tokio::select! {
            details = tokio::time::timeout(DETAILS_TIMEOUT, details) => details,
            () = turn.is_over() => return Err(Error::new("Stopped.")),
        };
        let details = details
            .map_err(|_| {
                Error::new("Nobody told in time what's in this torrent. It may have no one left who has it: try another.")
            })?
            .map_err(failed)?;
        let AddTorrentResponse::ListOnly(details) = details else {
            return Err(Error::new("The torrent is played already."));
        };
        let hash = details.info_hash.as_string();
        let files = files_of(&details);
        let index = pick(&files, wanted)?;
        let name = files[index].path.file_name().unwrap_or_default();
        let opened = Opened {
            url: url_of(&hash, index),
            name: name.to_string_lossy().into_owned(),
            size: files[index].size,
            episodes: episodes_of(&files, wanted)
                .into_iter()
                .map(|(n, _)| n)
                .collect(),
        };

        let _changing = self.changing.lock().await;
        turn.check()?;
        let before = lock(&self.playing).take();
        if let Some(before) = before {
            if before.hash == hash {
                // Another of its files: what's here of the torrent stays.
                let only = [index].into_iter().collect();
                self.session
                    .update_only_files(&before.torrent, &only)
                    .await
                    .map_err(failed)?;
                *lock(&self.playing) = Some(Playing { index, ..before });
                return Ok(opened);
            }
            self.forget(&before).await;
        }
        let options = AddTorrentOptions {
            only_files: Some(vec![index]),
            overwrite: true,
            sub_folder: Some(hash.clone()),
            initial_peers: Some(details.seen_peers),
            ..AddTorrentOptions::default()
        };
        let torrent = AddTorrent::from_bytes(details.torrent_bytes);
        let added = self.session.add_torrent(torrent, Some(options));
        let torrent = added.await.map_err(failed)?.into_handle();
        *lock(&self.playing) = torrent.map(|torrent| Playing {
            hash,
            torrent,
            files,
            index,
        });
        Ok(opened)
    }

    async fn forget(&self, playing: &Playing) {
        let id = TorrentIdOrHash::Id(playing.torrent.id());
        if let Err(e) = self.session.delete(id, true).await {
            crate::log!("torrents: {e:#}");
        }
    }

    fn stop(&self) {
        let playing = lock(&self.playing).take();
        self.runtime.block_on(async {
            if let Some(playing) = playing {
                self.forget(&playing).await;
            }
            self.session.stop().await;
        });
    }

    fn reader(self: Arc<Self>, url: &str) -> Option<Reader> {
        let (torrent, index, size) = {
            let playing = lock(&self.playing);
            let playing = playing.as_ref()?;
            let index = playing.index;
            if url != playing.url() {
                return None;
            }
            let size = playing.files.get(index)?.size;
            (Arc::clone(&playing.torrent), index, size)
        };
        let stream = self.runtime.block_on(torrent.stream(index));
        let stream = stream
            .inspect_err(|e| crate::log!("torrents: {e:#}"))
            .ok()?;
        Some(Reader {
            engine: self,
            stream: Mutex::new(Box::new(stream)),
            size,
            canceled: Canceled::default(),
        })
    }

    fn status(&self) -> Option<Status> {
        let playing = lock(&self.playing);
        let playing = playing.as_ref()?;
        let stats = playing.torrent.stats();
        let size = playing.files.get(playing.index)?.size.max(1);
        let here = stats.file_progress.get(playing.index).copied();
        let live = stats.live.as_ref();
        Some(Status {
            progress: here.unwrap_or(0) as f32 / size as f32,
            speed: live.map_or(0, |l| l.download_speed.as_bytes()),
            peers: live.map_or(0, |l| l.snapshot.peer_stats.live as usize),
        })
    }
}

/// A torrent's file, read as it comes in.
pub struct Reader {
    engine: Arc<Engine>,
    stream: Mutex<Box<dyn Stream>>,
    size: u64,
    canceled: Canceled,
}

trait Stream: AsyncRead + AsyncSeek + Send + Unpin {}

impl<T: AsyncRead + AsyncSeek + Send + Unpin> Stream for T {}

#[derive(Default)]
struct Canceled {
    is_set: AtomicBool,
    told: Notify,
}

impl Source for Reader {
    fn size(&self) -> u64 {
        self.size
    }

    fn read(&self, buffer: &mut [u8]) -> io::Result<usize> {
        let mut stream = lock(&self.stream);
        self.engine.runtime.block_on(async {
            if self.canceled.is_set.load(Ordering::Acquire) {
                return Err(io::ErrorKind::Interrupted.into());
            }
            tokio::select! {
                read = stream.read(buffer) => read,
                () = self.canceled.told.notified() => Err(io::ErrorKind::Interrupted.into()),
            }
        })
    }

    fn seek(&self, to: u64) -> io::Result<u64> {
        let mut stream = lock(&self.stream);
        let seek = stream.seek(SeekFrom::Start(to));
        self.engine.runtime.block_on(seek)
    }

    fn cancel(&self) {
        self.canceled.is_set.store(true, Ordering::Release);
        // Kept for a read that's about to wait.
        self.canceled.told.notify_one();
    }
}

fn has_ipv6() -> bool {
    std::net::TcpListener::bind((Ipv6Addr::UNSPECIFIED, 0)).is_ok()
}

// --- which file it is -------------------------------------------------------------

fn files_of(details: &ListOnlyResponse) -> Vec<File> {
    let files = details.info.iter_file_details();
    files
        .map(|f| File {
            path: f.filename.to_pathbuf(),
            size: f.len,
        })
        .collect()
}

fn is_video(path: &Path) -> bool {
    const VIDEOS: [&str; 13] = [
        "mkv", "mp4", "m4v", "avi", "webm", "mov", "ts", "m2ts", "wmv", "flv", "mpg", "mpeg", "ogv",
    ];
    let extension = path.extension().unwrap_or_default().to_string_lossy();
    VIDEOS.contains(&extension.to_lowercase().as_str())
}

/// What a file's name and folders say.
fn parsed(file: &File) -> Parsed {
    library::parse(&file.path, &[PathBuf::new()])
}

/// The episodes there are of the wanted season, with the first file of each.
fn episodes_of(files: &[File], wanted: &Wanted) -> Vec<(i32, usize)> {
    let videos = files.iter().enumerate().filter(|(_, f)| is_video(&f.path));
    let videos: Vec<_> = videos
        .map(|(index, file)| (index, parsed(file)))
        .filter(|(_, p)| p.episode >= 0)
        .collect();
    let of_kind = |kind| -> Vec<(i32, i32, usize)> {
        let found = videos.iter().filter(|(_, p)| p.kind == kind);
        found
            .map(|(index, p)| (p.season, p.episode, *index))
            .collect()
    };
    let mut found = of_kind(Kind::Main);
    if found.is_empty() {
        found = of_kind(Kind::Special);
    }
    let seasons = found.iter().map(|(season, ..)| *season);
    let named: BTreeSet<i32> = seasons.filter(|season| *season > 0).collect();
    let last = found.iter().map(|(_, episode, _)| *episode).max();
    let is_across = named.iter().all(|season| *season == 1)
        && wanted.before > 0
        && wanted.length > 0
        && last == Some(wanted.before + wanted.length);
    if is_across {
        // "Show - 13" is the first of the second season.
        found.retain(|(_, episode, _)| *episode > wanted.before);
        for (_, episode, _) in &mut found {
            *episode -= wanted.before;
        }
    } else if let Some(season) = wanted.season.filter(|_| !named.is_empty()) {
        let has_unnamed = found.iter().any(|(of, ..)| *of == 0);
        // Not everyone gives later seasons the same number.
        let is_only_other = named.len() == 1 && !named.contains(&1) && season > 1 && !has_unnamed;
        found.retain(|(of, ..)| {
            if named.contains(&season) {
                *of == season || (*of == 0 && season == 1)
            } else {
                *of == 0 || is_only_other
            }
        });
    }
    let mut episodes: Vec<_> = found.into_iter().map(|(_, n, index)| (n, index)).collect();
    episodes.sort_unstable();
    episodes.dedup_by_key(|(episode, _)| *episode);
    episodes
}

/// The file of what's wanted: the episode's, or the only one there is.
fn pick(files: &[File], wanted: &Wanted) -> Result<usize> {
    let episode = wanted.episode;
    let episodes = episodes_of(files, wanted);
    if let Some((_, index)) = episodes.iter().find(|(n, _)| episode > 0 && *n == episode) {
        return Ok(*index);
    }
    let all = files.iter().enumerate().filter(|(_, f)| is_video(&f.path));
    let (extras, mut videos): (Vec<_>, Vec<_>) =
        all.partition(|(_, file)| parsed(file).kind == Kind::Extra);
    if videos.is_empty() {
        videos = extras;
    }
    videos.sort_by_key(|(_, file)| Reverse(file.size));
    let Some((largest, rest)) = videos.split_first() else {
        return Err(Error::new("There's no video in this torrent."));
    };
    // There can be samples and the like next to a film.
    let has_numbers = videos.iter().any(|(_, file)| parsed(file).episode >= 0);
    let stands_out = rest.iter().all(|(_, file)| file.size < largest.1.size / 4);
    let is_only_one = rest.is_empty() || (stands_out && !has_numbers);
    if is_only_one || episode <= 0 || wanted.is_movie {
        return Ok(largest.0);
    }
    Err(Error(format!(
        "Episode {episode} isn't in this torrent. Try another one."
    )))
}

#[cfg(test)]
mod tests {
    use std::net::{Ipv4Addr, SocketAddr};

    use librqbit::{CreateTorrentOptions, Magnet};

    use super::*;

    fn file(path: &str, size: u64) -> File {
        File {
            path: path.into(),
            size,
        }
    }

    fn episode(episode: i32) -> Wanted {
        Wanted {
            episode,
            ..Wanted::default()
        }
    }

    /// Of a second season, after one that's as long.
    fn of_second(n: i32) -> Wanted {
        Wanted {
            season: Some(2),
            length: 12,
            before: 12,
            ..episode(n)
        }
    }

    fn numbers(files: &[File], wanted: &Wanted) -> Vec<i32> {
        let episodes = episodes_of(files, wanted).into_iter();
        episodes.map(|(n, _)| n).collect()
    }

    /// Files called like this, `#` being their numbers.
    fn files(name: &str, numbers: std::ops::RangeInclusive<i32>) -> Vec<File> {
        numbers
            .map(|n| file(&name.replace('#', &format!("{n:02}")), 9))
            .collect()
    }

    #[test]
    fn picks_the_episode() {
        let files = [
            file("[A] Show/[A] Show - 01.mkv", 5),
            file("[A] Show/[A] Show - 02.mkv", 6),
            file("[A] Show/[A] Show - 02.ass", 1),
            file("[A] Show/Extras/[A] Show - NCOP 03.mkv", 1),
            file("[A] Show/[A] Show - Movie.mkv", 50),
        ];
        assert_eq!(pick(&files, &episode(2)).unwrap(), 1);
        assert!(pick(&files, &episode(3)).is_err());
        assert_eq!(pick(&files, &episode(0)).unwrap(), 4);
        assert_eq!(numbers(&files, &episode(1)), [1, 2]);
        assert!(pick(&[file("a.txt", 9)], &episode(1)).is_err());
    }

    #[test]
    fn plays_what_is_alone_whatever_its_number() {
        let film = [
            file(
                "Film.2016.1080p.BluRay-GRP/Film.2016.1080p.BluRay-GRP.mkv",
                900,
            ),
            file("Film.2016.1080p.BluRay-GRP/Sample/sample.mkv", 9),
            file("Film.2016.1080p.BluRay-GRP/Extras/Trailer.mkv", 800),
        ];
        assert_eq!(pick(&film, &episode(1)).unwrap(), 0);
        let across = [file("[SubsPlease] Jujutsu Kaisen - 30 (1080p).mkv", 9)];
        assert_eq!(pick(&across, &of_second(6)).unwrap(), 0);
        let films = [file("Films/First.mkv", 8), file("Films/Second.mkv", 9)];
        assert!(pick(&films, &episode(1)).is_err());
        let is_movie = Wanted {
            is_movie: true,
            ..episode(1)
        };
        assert_eq!(pick(&films, &is_movie).unwrap(), 1);
        let ovas = files("[A] Show OVA - #.mkv", 1..=2);
        assert_eq!(pick(&ovas, &episode(2)).unwrap(), 1);
    }

    #[test]
    fn picks_from_the_right_season() {
        let first = |n| Wanted {
            season: Some(1),
            ..episode(n)
        };
        let named = [
            files("Show.S01E#.1080p.BluRay.mkv", 1..=12),
            files("Show.S02E#.1080p.BluRay.mkv", 1..=11),
        ]
        .concat();
        let in_folders = [
            files("Season 1/Show - #.mkv", 1..=12),
            files("Season 2/Show - #.mkv", 1..=11),
        ]
        .concat();
        let first_unnamed = [
            files("[A] Show/[A] Show - #.mkv", 1..=12),
            files("[A] Show S2/[A] Show S2 - #.mkv", 1..=11),
        ]
        .concat();
        for files in [named, in_folders, first_unnamed] {
            assert_eq!(pick(&files, &of_second(5)).unwrap(), 16);
            assert_eq!(pick(&files, &first(5)).unwrap(), 4);
            assert_eq!(numbers(&files, &of_second(5)), Vec::from_iter(1..=11));
            // Not known: as they come.
            assert_eq!(pick(&files, &episode(5)).unwrap(), 4);
            assert!(pick(&files, &of_second(12)).is_err());
        }
    }

    #[test]
    fn numbers_across_seasons_and_other_ways_to_count() {
        for name in ["[A] Show - #.mkv", "Show S01E#.mkv"] {
            let across = files(name, 1..=24);
            assert_eq!(pick(&across, &of_second(5)).unwrap(), 16);
            assert_eq!(numbers(&across, &of_second(5)), Vec::from_iter(1..=12));
        }
        let second_half = files("[A] Show - #.mkv", 13..=24);
        assert_eq!(pick(&second_half, &of_second(5)).unwrap(), 4);
        // The torrent's name says the season, or nobody does.
        let unnamed = files("[A] Show - #.mkv", 1..=12);
        assert_eq!(pick(&unnamed, &of_second(5)).unwrap(), 4);
        // It's the third for others, but never the first.
        let third = files("Show S03E#.mkv", 1..=12);
        assert_eq!(pick(&third, &of_second(5)).unwrap(), 4);
        let first = files("Show S01E#.mkv", 1..=12);
        assert!(pick(&first, &of_second(5)).is_err());
    }

    #[test]
    fn only_the_last_one_asked_for_is_opened() {
        let dir = tempfile::tempdir().unwrap();
        let streamer = Streamer::new(dir.path().join("torrents"));
        let first = Turn::new(&streamer.asked);
        assert!(first.check().is_ok());
        let second = Turn::new(&streamer.asked);
        assert!(first.check().is_err() && second.check().is_ok());
        assert!(streamer.engine(&first).is_err());
        streamer.stop();
        // It was closed before the torrent was even looked up.
        assert!(streamer.engine(&second).is_err());
        assert!(lock(&streamer.engine).is_none());
    }

    #[test]
    fn plays_a_torrent_from_a_peer() {
        // Someone has two episodes.
        let shared = tempfile::tempdir().unwrap();
        let folder = shared.path().join("Show");
        std::fs::create_dir(&folder).unwrap();
        let content = |n: u8| (0..700_000_u32).map(move |i| (i % 251) as u8 ^ n);
        for n in [1, 2] {
            let bytes: Vec<u8> = content(n).collect();
            std::fs::write(folder.join(format!("Show - 0{n}.mkv")), bytes).unwrap();
        }
        let peer = match Engine::start(shared.path(), false) {
            // The BitTorrent library doesn't start without it.
            Err(_) if !has_ipv6() => return,
            peer => peer.unwrap(),
        };
        let options = CreateTorrentOptions::default();
        let sharing = peer.session.create_and_serve_torrent(&folder, options);
        let (torrent, handle) = peer.runtime.block_on(sharing).unwrap();
        peer.runtime
            .block_on(handle.wait_until_completed())
            .unwrap();
        let port = peer.session.listen_addr().unwrap().port();

        let cache = tempfile::tempdir().unwrap();
        let engine = Arc::new(Engine::start(cache.path(), false).unwrap());
        let magnet = Magnet::from_id20(torrent.info_hash(), Vec::new(), None).to_string();
        let asked = watch::Sender::default();
        let open_as = |n, turn: &Turn| {
            let peers = vec![SocketAddr::from((Ipv4Addr::LOCALHOST, port))];
            let link = AddTorrent::from_url(magnet.as_str());
            let wanted = episode(n);
            let opened = engine.open(link, &wanted, Some(peers), turn);
            engine.runtime.block_on(opened)
        };
        let open = |n| open_as(n, &Turn::new(&asked)).unwrap();
        let read = |reader: &Reader| {
            let mut bytes = vec![0; 1000];
            let n = reader.read(&mut bytes).unwrap();
            bytes.truncate(n);
            bytes
        };
        let first = open(1);
        assert_eq!(first.episodes, [1, 2]);
        let reader = Arc::clone(&engine).reader(&first.url).unwrap();
        assert_eq!(reader.size(), 700_000);
        reader.seek(500_000).unwrap();
        let bytes = read(&reader);
        assert!(!bytes.is_empty());
        assert!(content(1).skip(500_000).zip(&bytes).all(|(a, b)| a == *b));
        reader.cancel();
        assert!(reader.read(&mut [0; 10]).is_err());
        drop(reader);

        // One that's no longer wanted leaves what plays alone.
        let late = Turn::new(&asked);
        let second = open(2);
        assert!(open_as(1, &late).is_err());
        assert!(Arc::clone(&engine).reader(&first.url).is_none());
        let reader = Arc::clone(&engine).reader(&second.url).unwrap();
        let bytes = read(&reader);
        assert!(!bytes.is_empty());
        assert!(content(2).zip(&bytes).all(|(a, b)| a == *b));
        assert!(engine.status().unwrap().progress > 0.0);
        engine.stop();
        assert!(!cache.path().join(torrent.info_hash().as_string()).exists());
        assert!(reader.read(&mut [0; 10]).is_err());

        // What's left of it goes with a browser's request, on a thread that
        // may not wait.
        drop(engine);
        let server = Runtime::new().unwrap();
        let end = server.spawn(async move { drop(reader) });
        server.block_on(end).unwrap();
    }
}
