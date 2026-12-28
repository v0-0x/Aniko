//! Playing a torrent while it downloads. The torrent and its files go once
//! something else is played: nothing of it stays.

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
use tokio::sync::Notify;

use super::{Opened, PROTOCOL, Status};
use crate::library::{self, Kind};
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
}

struct Engine {
    runtime: Threads,
    session: Arc<Session>,
    playing: Mutex<Option<Playing>>,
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
        }
    }

    fn engine(&self) -> Result<Arc<Engine>> {
        let mut engine = lock(&self.engine);
        if let Some(engine) = &*engine {
            return Ok(Arc::clone(engine));
        }
        let new = Arc::new(Engine::start(&self.dir, true)?);
        Ok(Arc::clone(engine.insert(new)))
    }

    /// Finds out what's in a torrent, and starts downloading an episode of
    /// it, or its largest video when none is that episode's.
    pub fn open(&self, magnet: &str, episode: i32) -> Result<Opened> {
        check_online()?;
        let engine = self.engine()?;
        let link = AddTorrent::from_url(magnet);
        engine.runtime.block_on(async {
            tokio::select! {
                opened = engine.open(link, episode, None) => opened,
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
        })
    }

    async fn open(
        &self,
        link: AddTorrent<'_>,
        episode: i32,
        peers: Option<Vec<std::net::SocketAddr>>,
    ) -> Result<Opened> {
        let failed = |e| Error(format!("The torrent can't be played: {e:#}"));
        let details = AddTorrentOptions {
            list_only: true,
            initial_peers: peers,
            ..AddTorrentOptions::default()
        };
        let details = self.session.add_torrent(link, Some(details));
        let details = tokio::time::timeout(DETAILS_TIMEOUT, details)
            .await
            .map_err(|_| {
                Error::new("Nobody told in time what's in this torrent. It may have no one left who has it: try another.")
            })?
            .map_err(failed)?;
        let AddTorrentResponse::ListOnly(details) = details else {
            return Err(Error::new("The torrent is played already."));
        };
        let hash = details.info_hash.as_string();
        let files = files_of(&details);
        let index =
            pick(&files, episode).ok_or_else(|| Error::new("There's no video in this torrent."))?;
        let name = files[index].path.file_name().unwrap_or_default();
        let opened = Opened {
            url: url_of(&hash, index),
            name: name.to_string_lossy().into_owned(),
            size: files[index].size,
            episodes: episodes_of(&files),
        };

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

fn episode_of(file: &File) -> Option<i32> {
    let parsed = library::parse(&file.path, &[]);
    let is_episode = is_video(&file.path) && parsed.kind == Kind::Main && parsed.episode >= 0;
    is_episode.then_some(parsed.episode)
}

fn episodes_of(files: &[File]) -> Vec<i32> {
    let mut episodes: Vec<i32> = files.iter().filter_map(episode_of).collect();
    episodes.sort_unstable();
    episodes.dedup();
    episodes
}

/// The file of an episode, or the largest video.
fn pick(files: &[File], episode: i32) -> Option<usize> {
    let is_it = |f: &File| episode > 0 && episode_of(f) == Some(episode);
    files.iter().position(is_it).or_else(|| {
        let videos = files.iter().enumerate().filter(|(_, f)| is_video(&f.path));
        videos.max_by_key(|(_, f)| f.size).map(|(index, _)| index)
    })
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

    #[test]
    fn picks_the_episode() {
        let files = [
            file("[A] Show/[A] Show - 01.mkv", 5),
            file("[A] Show/[A] Show - 02.mkv", 6),
            file("[A] Show/[A] Show - 02.ass", 1),
            file("[A] Show/Extras/[A] Show - NCOP 03.mkv", 1),
            file("[A] Show/[A] Show - Movie.mkv", 50),
        ];
        assert_eq!(pick(&files, 2), Some(1));
        assert_eq!(pick(&files, 3), Some(4));
        assert_eq!(pick(&files, 0), Some(4));
        assert_eq!(episodes_of(&files), [1, 2]);
        assert_eq!(pick(&[file("a.txt", 9)], 1), None);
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
        let open = |episode| {
            let peers = vec![SocketAddr::from((Ipv4Addr::LOCALHOST, port))];
            let link = AddTorrent::from_url(magnet.as_str());
            let opened = engine.open(link, episode, Some(peers));
            engine.runtime.block_on(opened).unwrap()
        };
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

        let second = open(2);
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
