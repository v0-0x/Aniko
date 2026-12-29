//! What Sabiko serves: to the user's other computers and TVs while it shares
//! with them, and in the app for Android the page that this shows.

mod api;
pub mod body;
mod guard;
pub mod home;
mod keys;
mod page;
mod proxy;
mod reply;
#[cfg(test)]
mod tests;
pub mod transcode;
mod videos;

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use axum::Router;
use tempfile::TempDir;
use tokio::net::TcpListener;
use tokio::runtime::Runtime;
use tokio::task::JoinHandle;

pub use self::keys::random_key;

use self::transcode::{Embedded, Hls, Thumbs, Unsure};
use self::videos::Videos;
use crate::backend::{Backend, NoticeKind};
use crate::share;
use crate::util::Result;

/// The threads that wait for the network. What takes long, like reading a
/// file, isn't done on them.
const THREADS: usize = 2;

/// Whether this program has the page: the one in the app for Android does, and
/// those built for trying things out. What's released for computers doesn't.
pub const HAS_PAGE: bool = cfg!(any(feature = "android", debug_assertions, test));

/// Every address that's served. A computer only has those of sharing.
fn router(backend: &Arc<Backend>) -> Router {
    let mut router = Router::new().merge(share::routes(backend));
    if HAS_PAGE && backend.server.page().is_some() {
        router = router.merge(api::routes()).merge(page::routes());
    }
    router
        .layer(axum::middleware::from_fn_with_state(
            Arc::clone(backend),
            guard::check,
        ))
        .with_state(Arc::clone(backend))
}

/// Serves until it's dropped.
struct Listening {
    address: SocketAddr,
    /// Both until it's dropped.
    serving: Option<(Runtime, JoinHandle<()>)>,
}

impl Listening {
    fn start(backend: &Arc<Backend>, address: SocketAddr) -> Result<Self> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .thread_name("server")
            .worker_threads(THREADS)
            .enable_all()
            .build()?;
        let listener = runtime.block_on(TcpListener::bind(address))?;
        let service = router(backend).into_make_service_with_connect_info::<SocketAddr>();
        let task = runtime.spawn(async move {
            if let Err(e) = axum::serve(listener, service).await {
                crate::log!("the server stopped: {e}");
            }
        });
        Ok(Self {
            address,
            serving: Some((runtime, task)),
        })
    }
}

impl Drop for Listening {
    fn drop(&mut self) {
        if let Some((runtime, task)) = self.serving.take() {
            // Only once that's over can something else use the port.
            task.abort();
            let _ = runtime.block_on(task);
            // Doesn't wait for a video that's being sent.
            runtime.shutdown_background();
        }
    }
}

/// How the page is served, which is only without a window.
#[derive(Default)]
pub struct Page {
    /// Instead of what the settings say.
    pub port: Option<u16>,
    /// What has to be shown to see it, by anything on this device.
    pub key: Option<String>,
}

pub struct Server {
    page: OnceLock<Page>,
    listening: Mutex<Option<Listening>>,
    /// Why it isn't, although it should.
    trouble: Mutex<Option<String>>,
    videos: Videos,
    pub hls: Hls,
    pub thumbs: Thumbs,
    pub embedded: Embedded,
    pub unsure: Unsure,
    dir: PathBuf,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Server {
    /// `dir` is for what's only needed while something plays.
    pub fn new(dir: PathBuf) -> Self {
        // What's there is from an earlier run.
        let _ = std::fs::remove_dir_all(&dir);
        Self {
            page: OnceLock::new(),
            listening: Mutex::default(),
            trouble: Mutex::default(),
            videos: Videos::default(),
            hls: Hls::new(dir.join("parts")),
            thumbs: Thumbs::default(),
            embedded: Embedded::default(),
            unsure: Unsure::default(),
            dir,
        }
    }

    /// Has the page served too. To be called before anything is.
    pub fn show_page(&self, page: Page) {
        // Only the first counts.
        let _ = self.page.set(page);
    }

    fn page(&self) -> Option<&Page> {
        self.page.get()
    }

    /// What the page's requests have to show, if anything.
    fn key(&self) -> Option<&str> {
        self.page()?.key.as_deref()
    }

    /// Where it's to listen, whether it does or not.
    pub fn port(&self, backend: &Backend) -> u16 {
        let given = self.page().and_then(|page| page.port);
        given.unwrap_or_else(|| backend.settings().server.port)
    }

    /// Where to listen, if at all: other devices only reach it for sharing.
    fn wanted(&self, backend: &Backend) -> Option<SocketAddr> {
        let shares = backend.settings().sharing.enabled;
        let ip = if shares {
            Ipv4Addr::UNSPECIFIED
        } else {
            Ipv4Addr::LOCALHOST
        };
        let is_needed = shares || self.page().is_some();
        is_needed.then(|| SocketAddr::new(IpAddr::V4(ip), self.port(backend)))
    }

    /// Listens where the settings say now, or nowhere.
    pub fn follow(&self, backend: &Arc<Backend>) {
        let mut listening = lock(&self.listening);
        let wanted = self.wanted(backend);
        let before = listening.as_ref().map(|l| l.address);
        if before == wanted {
            return;
        }
        *lock(&self.trouble) = None;
        // It may be the same port.
        *listening = None;
        let Some(address) = wanted else { return };
        match Listening::start(backend, address) {
            Ok(new) => *listening = Some(new),
            Err(e) => {
                let text = format!("Port {} can't be used: {e}", address.port());
                *lock(&self.trouble) = Some(text.clone());
                backend.notify(NoticeKind::Error, text);
                // Better where it was than nowhere.
                *listening = before.and_then(|before| Listening::start(backend, before).ok());
            }
        }
    }

    pub fn stop(&self) {
        *lock(&self.listening) = None;
    }

    /// Where it listens, if it does.
    pub fn address(&self) -> Option<SocketAddr> {
        lock(&self.listening).as_ref().map(|l| l.address)
    }

    /// Why it doesn't listen where the settings say.
    pub fn trouble(&self) -> Option<String> {
        lock(&self.trouble).clone()
    }

    /// A folder for a video's fonts, which goes once that's forgotten.
    fn make_fonts_dir(&self) -> Result<TempDir> {
        let dir = self.dir.join("fonts");
        std::fs::create_dir_all(&dir)?;
        Ok(tempfile::tempdir_in(dir)?)
    }
}
