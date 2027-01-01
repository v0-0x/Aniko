//! Finding torrents, and having the user's torrent client download them.

pub mod animetosho;
pub mod auto;
mod batch;
pub mod client;
mod files;
mod fixes;
mod nyaa;
pub mod release;
pub mod search;
pub mod season;
pub mod serve;
pub mod stream;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use self::animetosho::AnimeTosho;
use self::client::{ClientError, Part, TorrentClient};
use self::nyaa::Nyaa;
use self::stream::Streamer;
use crate::anilist::{Media, MediaId};
use crate::backend::{Backend, NoticeKind};
use crate::downloads;
use crate::providers::{TorrentProvider, TorrentQuery, TorrentResult};
use crate::settings::{Settings, TorrentClientConfig, TorrentClientKind};
use crate::share::TorrentsWish;
use crate::util::format::count;
use crate::util::process::{detach, find_program};
use crate::util::{Error, Result};

/// The choice of searching with every provider.
pub const ALL: &str = "all";

/// How long a client gets to start: a Flatpak's first start takes a while.
const START_TIMEOUT: Duration = Duration::from_secs(30);

/// How often it's looked at how many torrents are downloading.
const COUNT_EVERY: Duration = Duration::from_secs(10);
/// How long the auto downloader waits after the start: the list and the
/// network may not be there right away.
const FIRST_CHECK_AFTER: Duration = Duration::from_secs(60);

pub struct Torrents {
    /// The client in use, and the settings it was made with.
    client: Mutex<Option<Connected>>,
    /// The one of the computer that downloads go to, when that's another.
    elsewhere: OnceLock<Arc<dyn TorrentClient>>,
    active: AtomicUsize,
    pub auto: auto::AutoDownloader,
    pub streamer: Arc<Streamer>,
}

struct Connected {
    kind: TorrentClientKind,
    config: TorrentClientConfig,
    client: Arc<dyn TorrentClient>,
}

impl Torrents {
    /// `dir` is for torrents that are played.
    pub fn new(dir: PathBuf) -> Self {
        Self {
            client: Mutex::default(),
            elsewhere: OnceLock::new(),
            active: AtomicUsize::default(),
            auto: auto::AutoDownloader::default(),
            streamer: Arc::new(Streamer::new(dir)),
        }
    }

    /// Asks this one while downloads go to another computer.
    pub fn use_elsewhere(&self, client: impl TorrentClient + 'static) {
        // Set once, at the start.
        let _ = self.elsewhere.set(Arc::new(client));
    }

    /// The client that torrents go to.
    pub fn client(&self, settings: &Settings) -> Result<Arc<dyn TorrentClient>> {
        match self.elsewhere.get() {
            Some(client) if !settings.sharing.download_to.is_empty() => Ok(Arc::clone(client)),
            _ => self.own_client(settings),
        }
    }

    /// This computer's own.
    pub fn own_client(&self, settings: &Settings) -> Result<Arc<dyn TorrentClient>> {
        let (kind, config) = client::chosen(settings).ok_or_else(|| {
            Error::new(
                "There's no torrent client yet. Choose one in Settings › Streaming & torrents.",
            )
        })?;
        let mut connected = self.client.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(c) = &*connected
            && (c.kind, &c.config) == (kind, config)
        {
            return Ok(Arc::clone(&c.client));
        }
        let client: Arc<dyn TorrentClient> = client::connect(kind, config.clone()).into();
        *connected = Some(Connected {
            kind,
            config: config.clone(),
            client: Arc::clone(&client),
        });
        Ok(client)
    }

    /// Uses this one with these settings.
    #[cfg(test)]
    pub fn connect(&self, settings: &Settings, client: Arc<dyn TorrentClient>) {
        let (kind, config) = client::chosen(settings).unwrap();
        *self.client.lock().unwrap() = Some(Connected {
            kind,
            config: config.clone(),
            client,
        });
    }

    /// How many torrents were downloading a moment ago.
    pub fn active_count(&self) -> usize {
        self.active.load(Ordering::Relaxed)
    }
}

/// Counts the torrents and runs the auto downloader, for as long as the app
/// runs.
pub fn start(backend: &Arc<Backend>) {
    let backend = Arc::downgrade(backend);
    let work = move || {
        let started = Instant::now();
        let mut checked = None;
        while let Some(backend) = backend.upgrade() {
            update_count(&backend);
            let settings = &backend.settings().torrent;
            let every = Duration::from_secs(60 * u64::from(settings.auto_download_minutes.max(5)));
            let is_due = is_due(
                started.elapsed(),
                checked.as_ref().map(Instant::elapsed),
                every,
            );
            if settings.auto_downloader && is_due {
                if let Err(e) = auto::run(&backend) {
                    crate::log!("auto downloader: {e}");
                }
                checked = Some(Instant::now());
            }
            if let Err(e) = auto::advance_fixes(&backend) {
                crate::log!("auto downloader: {e}");
            }
            drop(backend);
            thread::sleep(COUNT_EVERY);
        }
    };
    if let Err(e) = thread::Builder::new().name("torrents".into()).spawn(work) {
        crate::log!("torrents: {e}");
    }
}

/// Whether the auto downloader is to look again, or for the first time.
fn is_due(running: Duration, checked: Option<Duration>, every: Duration) -> bool {
    checked.map_or(running >= FIRST_CHECK_AFTER, |ago| ago >= every)
}

fn update_count(backend: &Backend) {
    let settings = backend.settings();
    let count = if settings.torrent.show_active_count {
        let client = backend.torrents.client(&settings);
        let list = client.map(|c| c.list().unwrap_or_default());
        let list = list.unwrap_or_default();
        list.iter().filter(|t| t.state.is_active()).count()
    } else {
        0
    };
    if backend.torrents.active.swap(count, Ordering::Relaxed) != count {
        backend.redraw();
    }
}

// --- searching ----------------------------------------------------------------

/// The ids and names of what there is to search with.
pub fn providers(backend: &Backend) -> Vec<(String, String)> {
    let all = every_provider(backend);
    all.iter()
        .map(|p| (p.id().to_owned(), p.name().to_owned()))
        .collect()
}

fn every_provider(backend: &Backend) -> Vec<Arc<dyn TorrentProvider>> {
    let mut all: Vec<Arc<dyn TorrentProvider>> = vec![Arc::new(Nyaa), Arc::new(AnimeTosho)];
    all.extend(backend.extensions.torrent_providers());
    all
}

/// The provider of that name, or Nyaa when it's gone.
fn provider(backend: &Backend, id: &str) -> Arc<dyn TorrentProvider> {
    let found = every_provider(backend).into_iter().find(|p| p.id() == id);
    found.unwrap_or_else(|| Arc::new(Nyaa))
}

/// Searches with one provider, or with all of them at once.
pub fn search(
    backend: &Backend,
    provider_id: &str,
    query: &TorrentQuery,
) -> Result<Vec<TorrentResult>> {
    if provider_id != ALL {
        return provider(backend, provider_id).smart_search(query);
    }
    let providers = every_provider(backend);
    let answers: Vec<_> = thread::scope(|scope| {
        let searches: Vec<_> = providers
            .iter()
            .map(|p| scope.spawn(|| p.smart_search(query)))
            .collect();
        let crashed = |_| Err(Error::new("The search crashed."));
        let answers = searches
            .into_iter()
            .map(|s| s.join().unwrap_or_else(crashed));
        answers.collect()
    });
    let mut results = Vec::new();
    let mut error = None;
    for answer in answers {
        match answer {
            Ok(found) => results.extend(found),
            Err(e) => error = Some(e),
        }
    }
    match error {
        Some(e) if results.is_empty() => Err(e),
        _ => Ok(search::sorted(results)),
    }
}

/// The link to give to a torrent client.
pub fn magnet(backend: &Backend, result: &TorrentResult) -> Result<String> {
    let link = provider(backend, &result.provider).magnet(result)?;
    let is_link = ["magnet:?", "https://", "http://"]
        .iter()
        .any(|start| link.starts_with(start));
    is_link
        .then_some(link)
        .ok_or_else(|| Error(format!("{}: it has no magnet link", result.name)))
}

// --- downloading ----------------------------------------------------------------

/// Has the torrent client download results, to the anime's folder.
pub fn download(backend: &Backend, media: &Media, results: &[TorrentResult]) -> Result<()> {
    let links = results.iter().map(|r| magnet(backend, r));
    let links: Vec<String> = links.collect::<Result<_>>()?;
    let to = send(backend, media.id, links)?;
    let text = format!("Sent {} to {to}", count(results.len(), "torrent"));
    backend.notify(NoticeKind::Success, text);
    Ok(())
}

/// Gives links to the torrent client: this computer's, or that of the one
/// that downloads go to. Says whose.
fn send(backend: &Backend, id: MediaId, links: Vec<String>) -> Result<String> {
    if let Some(host) = backend.sharing.download_host(backend)? {
        let wish = TorrentsWish {
            media_id: id,
            uris: links,
        };
        backend.sharing.send_torrents(backend, &host, &wish)?;
        return Ok(host.name);
    }
    add_here(backend, id, &links)?;
    Ok("the torrent client".to_owned())
}

/// Has this computer's client download links of an anime, or of none in
/// particular with 0. Returns the folder they go to.
pub fn add_here(backend: &Backend, id: MediaId, links: &[String]) -> Result<String> {
    let folder = if id > 0 {
        folder_for(backend, id, &*backend.media(id)?)
    } else {
        let folder = downloads::download_dir(&backend.settings().library);
        folder.map_or(String::new(), |f| f.to_string_lossy().into_owned())
    };
    add(backend, links, &folder)?;
    Ok(folder)
}

/// Where an anime's torrents go; empty for where the client puts them.
fn folder_for(backend: &Backend, id: MediaId, media: &Media) -> String {
    let settings = backend.settings();
    let folder = if settings.torrent.create_subfolder {
        let title = media.title(settings.ui.title_language);
        downloads::folder_for(backend, id, title)
    } else {
        downloads::download_dir(&settings.library)
    };
    folder.map_or(String::new(), |f| f.to_string_lossy().into_owned())
}

/// Adds links that aren't of any anime in particular.
pub fn add_link(backend: &Backend, link: &str) -> Result<()> {
    send(backend, 0, vec![link.trim().to_owned()])?;
    Ok(())
}

/// Adds links to the client, started first if it isn't running.
fn add(backend: &Backend, links: &[String], folder: &str) -> Result<()> {
    let client = backend.torrents.own_client(&backend.settings())?;
    match client.add(links, folder) {
        Err(ClientError::Unreachable(_)) => {
            start_own_client(backend)?;
            Ok(client.add(links, folder)?)
        }
        result => Ok(result?),
    }
}

/// Has this computer's client download some of a torrent's files, unless it has
/// the torrent already.
fn add_part(backend: &Backend, media: &Media, part: &Part<'_>) -> Result<(), ClientError> {
    if !client::is_hash(part.hash) {
        return Err(client::no_hash(&media.title.romaji));
    }
    let client = backend.torrents.own_client(&backend.settings())?;
    let list = match client.list() {
        Err(ClientError::Unreachable(_)) => {
            start_own_client(backend)?;
            client.list()?
        }
        list => list?,
    };
    if list.iter().any(|t| t.hash.eq_ignore_ascii_case(part.hash)) {
        return Ok(());
    }
    client.add_some(part, &folder_for(backend, media.id, media))
}

/// Starts the client that torrents go to, and waits until it answers.
pub fn start_client(backend: &Backend) -> Result<()> {
    match backend.sharing.download_host(backend)? {
        Some(host) => backend.sharing.start_client_on(backend, &host),
        None => start_own_client(backend),
    }
}

pub fn start_own_client(backend: &Backend) -> Result<()> {
    let settings = backend.settings();
    let client = backend.torrents.own_client(&settings)?;
    let (_, config) = client::chosen(&settings).ok_or_else(|| Error::new("No torrent client"))?;
    match client.version() {
        Ok(_) => return Ok(()),
        Err(ClientError::Unreachable(_)) => {}
        // It's running: starting it again would only bring up its window.
        Err(e) => return Err(e.into()),
    }
    let (program, arguments) = split_command(&config.executable)?;
    detach(Command::new(program).args(arguments))
        .map_err(|e| Error(format!("{} couldn't be started: {e}", config.executable)))?;
    let started = Instant::now();
    while started.elapsed() < START_TIMEOUT {
        thread::sleep(Duration::from_millis(500));
        match client.version() {
            Ok(_) => return Ok(()),
            Err(ClientError::Unreachable(_)) => {}
            Err(e) => return Err(e.into()),
        }
    }
    Err(Error::new(
        "The torrent client started, but doesn't answer. Is its web interface on, at the address in Settings › Streaming & torrents?",
    ))
}

/// A command as a program and its arguments. The program is as much of its
/// start as there's a file of: a path may have spaces in it.
fn split_command(command: &str) -> Result<(PathBuf, Vec<&str>)> {
    let command = command.trim();
    if command.is_empty() {
        return Err(Error::new(
            "Say what starts the torrent client in Settings › Streaming & torrents.",
        ));
    }
    let spaces = command.match_indices(char::is_whitespace).map(|(i, _)| i);
    let mut ends: Vec<usize> = spaces.chain([command.len()]).collect();
    ends.reverse();
    ends.into_iter()
        .find_map(|end| {
            let program = find_program(&command[..end])?;
            Some((program, command[end..].split_whitespace().collect()))
        })
        .ok_or_else(|| Error(format!("{command} isn't installed.")))
}

/// Shows where a torrent's files are.
pub fn open_folder(path: &str) -> Result<()> {
    let path = Path::new(path);
    let is_folder = path.is_dir();
    let folder = if is_folder { Some(path) } else { path.parent() };
    let folder = folder
        .filter(|f| f.is_dir())
        .ok_or_else(|| Error::new("Its folder isn't on this computer."))?;
    crate::util::process::open_folder(folder)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn looks_for_episodes_soon_after_the_start() {
        let minutes = |n: u64| Duration::from_secs(60 * n);
        assert!(!is_due(minutes(0), None, minutes(20)));
        assert!(is_due(minutes(1), None, minutes(20)));
        assert!(!is_due(minutes(30), Some(minutes(19)), minutes(20)));
        assert!(is_due(minutes(30), Some(minutes(20)), minutes(20)));
    }

    #[test]
    fn splits_commands() {
        let dir = tempfile::tempdir().unwrap();
        let program = dir
            .path()
            .join(format!("My Client{}", std::env::consts::EXE_SUFFIX));
        std::fs::write(&program, "").unwrap();
        let command = format!("{} --profile x", program.display());
        assert_eq!(
            split_command(&command).unwrap(),
            (program.clone(), vec!["--profile", "x"])
        );
        let shell = if cfg!(windows) { "cmd" } else { "sh" };
        let command = format!("{shell} -c true");
        assert_eq!(split_command(&command).unwrap().1, ["-c", "true"]);
        assert!(split_command(" ").is_err());
        assert!(split_command("/nowhere/client").is_err());
    }
}
