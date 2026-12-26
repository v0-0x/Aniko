//! What Sabiko serves to browsers and to other computers, while the settings
//! ask for it.

mod guard;

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::{Arc, Mutex, PoisonError};

use axum::Router;
use tokio::net::TcpListener;
use tokio::runtime::Runtime;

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
    runtime: Option<Runtime>,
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
        runtime.spawn(async move {
            if let Err(e) = axum::serve(listener, service).await {
                crate::log!("the server stopped: {e}");
            }
        });
        Ok(Self {
            address,
            runtime: Some(runtime),
        })
    }
}

impl Drop for Listening {
    fn drop(&mut self) {
        // Doesn't wait for a video that's being sent.
        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown_background();
        }
    }
}

#[derive(Default)]
pub struct Server {
    listening: Mutex<Option<Listening>>,
}

impl Server {
    /// Listens where the settings say now, or nowhere.
    pub fn follow(&self, backend: &Arc<Backend>) {
        let mut listening = self
            .listening
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let wanted = wanted(&backend.settings());
        if listening.as_ref().map(|l| l.address) == wanted {
            return;
        }
        *listening = None;
        let Some(address) = wanted else { return };
        match Listening::start(backend, address) {
            Ok(new) => *listening = Some(new),
            Err(e) => {
                let text = format!("Port {} can't be used: {e}", address.port());
                backend.notify(NoticeKind::Error, text);
            }
        }
    }

    pub fn stop(&self) {
        *self
            .listening
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = None;
    }
}
