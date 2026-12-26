//! Speaking to a browser: Chrome's devtools protocol over a websocket.

use std::collections::HashMap;
use std::net::TcpStream;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use tungstenite::protocol::Role;
use tungstenite::{Message, WebSocket};

use crate::extensions::lock;
use crate::util::{Error, Result};

/// How long an answer may take, unless something else is said.
pub const TIMEOUT: Duration = Duration::from_secs(30);

/// Gets the name of an event, and what it's about.
type Listener = Arc<dyn Fn(&str, &Value) + Send + Sync>;

pub struct Connection {
    /// Only for writing: another one reads.
    socket: Mutex<WebSocket<TcpStream>>,
    shared: Arc<Shared>,
    last_id: AtomicU64,
}

/// What the thread that reads has too.
#[derive(Default)]
struct Shared {
    /// By the numbers of the calls; none after the end.
    waiting: Mutex<HashMap<u64, Sender<Result<Value>>>>,
    /// By their sessions, each of a page.
    listeners: Mutex<HashMap<String, Listener>>,
}

impl Connection {
    /// Connects to the address the browser says it listens at.
    pub fn open(url: &str) -> Result<Self> {
        let address = url.strip_prefix("ws://").and_then(|u| u.split('/').next());
        let address = address.ok_or_else(|| Error::new("The browser can't be spoken to."))?;
        let stream = TcpStream::connect(address)?;
        stream.set_nodelay(true)?;
        let failed = |e: String| Error(format!("The browser can't be spoken to: {e}"));
        let (reading, _) = tungstenite::client(url, stream).map_err(|e| failed(e.to_string()))?;
        // Chrome only speaks when spoken to: nothing of it is lost here.
        let stream = reading.get_ref().try_clone()?;
        let writing = WebSocket::from_raw_socket(stream, Role::Client, None);
        let shared = Arc::<Shared>::default();
        let reader = Arc::clone(&shared);
        std::thread::Builder::new()
            .name("browser events".to_owned())
            .spawn(move || reader.read(reading))?;
        Ok(Self {
            socket: Mutex::new(writing),
            shared,
            last_id: AtomicU64::new(0),
        })
    }

    /// Has the browser do something, in a session if one is given.
    pub fn call(
        &self,
        session: Option<&str>,
        method: &str,
        params: Value,
        timeout: Duration,
    ) -> Result<Value> {
        let (reply, answer) = mpsc::channel();
        let id = self.send(session, method, params, Some(reply))?;
        match answer.recv_timeout(timeout) {
            Ok(answer) => answer,
            Err(e) => {
                lock(&self.shared.waiting).remove(&id);
                Err(match e {
                    RecvTimeoutError::Timeout => Error::new("The browser took too long."),
                    RecvTimeoutError::Disconnected => Error::new("The browser was closed."),
                })
            }
        }
    }

    /// The same without waiting for how it goes.
    pub fn tell(&self, session: Option<&str>, method: &str, params: Value) {
        // Nothing is lost with a browser that's gone.
        let _ = self.send(session, method, params, None);
    }

    fn send(
        &self,
        session: Option<&str>,
        method: &str,
        params: Value,
        reply: Option<Sender<Result<Value>>>,
    ) -> Result<u64> {
        let id = self.last_id.fetch_add(1, Ordering::Relaxed) + 1;
        let mut call = json!({ "id": id, "method": method, "params": params });
        if let Some(session) = session {
            call["sessionId"] = session.into();
        }
        if let Some(reply) = reply {
            lock(&self.shared.waiting).insert(id, reply);
        }
        let sent = lock(&self.socket).send(Message::text(call.to_string()));
        sent.map_err(|_| {
            lock(&self.shared.waiting).remove(&id);
            Error::new("The browser was closed.")
        })?;
        Ok(id)
    }

    /// Has a session's events told to `listener`, on the thread that reads:
    /// it mustn't wait for the browser itself.
    pub fn listen(&self, session: &str, listener: impl Fn(&str, &Value) + Send + Sync + 'static) {
        lock(&self.shared.listeners).insert(session.to_owned(), Arc::new(listener));
    }

    pub fn stop_listening(&self, session: &str) {
        let listener = lock(&self.shared.listeners).remove(session);
        // What it holds is let go without the lock.
        drop(listener);
    }
}

impl Shared {
    fn read(&self, mut socket: WebSocket<TcpStream>) {
        while let Ok(message) = socket.read() {
            let Message::Text(text) = message else {
                continue;
            };
            if let Ok(message) = serde_json::from_str(&text) {
                self.take(message);
            }
        }
        // Whoever still waits is told so by this.
        lock(&self.waiting).clear();
        lock(&self.listeners).clear();
    }

    fn take(&self, mut message: Value) {
        if let Some(id) = message["id"].as_u64() {
            let answer = match message["error"]["message"].as_str() {
                Some(e) => Err(Error(e.to_owned())),
                None => Ok(message["result"].take()),
            };
            if let Some(reply) = lock(&self.waiting).remove(&id) {
                let _ = reply.send(answer);
            }
            return;
        }
        let session = message["sessionId"].as_str().unwrap_or("");
        let listener = lock(&self.listeners).get(session).cloned();
        if let (Some(listener), Some(method)) = (listener, message["method"].as_str()) {
            listener(method, &message["params"]);
        }
    }
}
