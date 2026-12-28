//! What Sabiko serves to browsers and to other computers, while the settings
//! ask for it.

mod api;
pub mod body;
mod guard;
pub mod home;
mod login;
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

pub use self::login::random_key;

use self::login::Tries;
use self::transcode::{Embedded, Hls, Thumbs, Unsure};
use self::videos::Videos;
use crate::backend::{Backend, NoticeKind};
use crate::settings::Settings;
use crate::share;
use crate::util::Result;

/// The threads that wait for the network. What takes long, like reading a
/// file, isn't done on them.
const THREADS: usize = 2;

/// Every address that's served.
fn router(backend: &Arc<Backend>) -> Router {
    Router::new()
        .merge(share::routes(backend))
        .merge(api::routes())
        .merge(page::routes())
        .layer(axum::middleware::from_fn_with_state(
            Arc::clone(backend),
            guard::check,
        ))
        .with_state(Arc::clone(backend))
}

/// Where to listen, if at all: only this computer reaches the first address.
fn wanted(settings: &Settings) -> Option<SocketAddr> {
    let network = &settings.server;
    let is_open = network.allow_lan || settings.sharing.enabled;
    let ip = if is_open {
        Ipv4Addr::UNSPECIFIED
    } else {
        Ipv4Addr::LOCALHOST
    };
    (network.web_ui || settings.sharing.enabled)
        .then_some(SocketAddr::new(IpAddr::V4(ip), network.port))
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

/// How it's served without a window, whatever the settings say: the page is
/// there then, as nothing else is.
#[derive(Default)]
pub struct Alone {
    pub port: Option<u16>,
    pub lan: bool,
    /// What everyone at this computer has to show then.
    pub key: Option<String>,
}

pub struct Server {
    alone: OnceLock<Alone>,
    listening: Mutex<Option<Listening>>,
    /// Why it isn't, although it should.
    trouble: Mutex<Option<String>>,
    /// What programs show that Sabiko started.
    own_key: String,
    /// A password, with what devices that gave it have.
    session: Mutex<Option<(String, String)>>,
    tries: Tries,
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
            alone: OnceLock::new(),
            listening: Mutex::default(),
            trouble: Mutex::default(),
            own_key: login::random_key().unwrap_or_default(),
            session: Mutex::default(),
            tries: Tries::default(),
            videos: Videos::default(),
            hls: Hls::new(dir.join("parts")),
            thumbs: Thumbs::default(),
            embedded: Embedded::default(),
            unsure: Unsure::default(),
            dir,
        }
    }

    /// To be called before anything is served.
    pub fn stand_alone(&self, alone: Alone) {
        // Only the first counts.
        let _ = self.alone.set(alone);
    }

    /// The settings to serve by.
    fn settings(&self, backend: &Backend) -> Arc<Settings> {
        let settings = backend.settings();
        let Some(alone) = self.alone.get() else {
            return settings;
        };
        let mut settings = Settings::clone(&settings);
        let server = &mut settings.server;
        server.web_ui = true;
        server.allow_lan |= alone.lan;
        server.port = self.port(backend);
        Arc::new(settings)
    }

    /// Where it's to listen, whether it does or not.
    pub fn port(&self, backend: &Backend) -> u16 {
        let given = self.alone.get().and_then(|alone| alone.port);
        given.unwrap_or_else(|| backend.settings().server.port)
    }

    /// Whether other programs of this computer have to show that they're
    /// Sabiko's: its other apps are strangers on a phone or TV.
    fn needs_key(&self) -> bool {
        self.key_given().is_some()
    }

    fn key_given(&self) -> Option<&str> {
        self.alone.get()?.key.as_deref()
    }

    /// Listens where the settings say now, or nowhere.
    pub fn follow(&self, backend: &Arc<Backend>) {
        let mut listening = lock(&self.listening);
        let wanted = wanted(&self.settings(backend));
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

    fn own_key(&self) -> &str {
        self.key_given().unwrap_or(&self.own_key)
    }

    fn is_own_key(&self, shown: &str) -> bool {
        let key = self.own_key();
        !key.is_empty() && !shown.is_empty() && login::is_same(shown, key)
    }

    /// What devices that gave the password have. `None` only if there can't
    /// be one: nobody gets in then.
    fn session(&self, backend: &Backend) -> Option<String> {
        let settings = backend.settings();
        let password = &settings.server.password;
        let mut known = lock(&self.session);
        if let Some((of, session)) = &*known
            && of == password
        {
            return Some(session.clone());
        }
        let session = login::session(&backend.db, password)
            .inspect_err(|e| crate::log!("server: {e}"))
            .ok()?;
        *known = Some((password.clone(), session.clone()));
        Some(session)
    }

    /// A folder for a video's fonts, which goes once that's forgotten.
    fn make_fonts_dir(&self) -> Result<TempDir> {
        let dir = self.dir.join("fonts");
        std::fs::create_dir_all(&dir)?;
        Ok(tempfile::tempdir_in(dir)?)
    }
}
