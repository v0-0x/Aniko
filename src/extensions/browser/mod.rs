//! A browser for the extensions that need one: Chrome or one like it that's
//! installed. It has a profile of its own, only runs while it's used, and
//! only reaches the internet.

mod connection;
mod find;
mod guard;
mod page;
mod remote;
mod tab;

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, LazyLock, Mutex, Weak, mpsc};
use std::time::Duration;

use serde_json::json;
use tempfile::TempDir;

use self::connection::{Connection, TIMEOUT};
use self::guard::{Guard, Way};
pub use self::page::{Looks, Mouse, News, Page, Pressed, in_frame};
pub use self::remote::{Answer, Remote};
use super::lock;
use crate::util::process::{Running, command};
use crate::util::{Error, Result};

/// How long it gets to start.
const START: Duration = Duration::from_secs(20);
/// How long it stays after its last page: often another one follows.
const LINGER: Duration = Duration::from_secs(20);

/// Also what's on this computer goes to a guard, which stops it.
const NO_BYPASS: &str = "<-loopback>";

/// Said where one is needed.
pub const NEEDED: &str = "This needs Chrome, Chromium, Edge or Brave on this computer.";

/// The one that runs without a window, and the one with.
static RUNNING: [Mutex<Weak<Browser>>; 2] = [Mutex::new(Weak::new()), Mutex::new(Weak::new())];

static PROGRAM: LazyLock<Option<PathBuf>> = LazyLock::new(find::installed);

pub fn is_installed() -> bool {
    PROGRAM.is_some()
}

struct Browser {
    connection: Connection,
    /// What it's called to sites, which don't answer one without a window.
    user_agent: String,
    /// Taken when it's to stop.
    rest: Mutex<Option<Rest>>,
}

/// What there's of it on this computer.
struct Rest {
    process: Running,
    _guard: Guard,
    /// With all that pages kept in it, which goes with it.
    _profile: TempDir,
}

/// Held by tests while they use one: each closes it when it's done.
#[cfg(test)]
static IN_USE: Mutex<()> = Mutex::new(());

/// Closes those that run, and waits for that.
pub fn close() {
    for running in &RUNNING {
        let browser = lock(running).upgrade();
        if let Some(mut rest) = browser.and_then(|browser| lock(&browser.rest).take()) {
            rest.process.stop();
        }
    }
}

impl Browser {
    /// The browser that runs, or a new one. It closes when nobody uses it.
    fn get(is_seen: bool) -> Result<Arc<Self>> {
        // Held while it starts, so that there's only one.
        let mut running = lock(&RUNNING[usize::from(is_seen)]);
        if let Some(browser) = running.upgrade().filter(|browser| browser.is_there()) {
            return Ok(browser);
        }
        let program = PROGRAM.as_ref().ok_or_else(|| Error::new(NEEDED))?;
        let browser = Arc::new(Self::start(program, is_seen)?);
        *running = Arc::downgrade(&browser);
        Ok(browser)
    }

    fn is_there(&self) -> bool {
        let timeout = Duration::from_secs(5);
        self.connection
            .call(None, "Browser.getVersion", json!({}), timeout)
            .is_ok()
    }

    fn start(program: &Path, is_seen: bool) -> Result<Self> {
        let guard = Guard::start(Way::default())?;
        let profile = tempfile::Builder::new()
            .prefix("sabiko-browser")
            .tempdir()?;
        let mut command = command(program);
        command.arg("--remote-debugging-port=0");
        command.arg(format!("--user-data-dir={}", profile.path().display()));
        command.arg(format!("--proxy-server=http://127.0.0.1:{}", guard.port));
        command.arg(format!("--proxy-bypass-list={NO_BYPASS}"));
        command.args([
            "--force-webrtc-ip-handling-policy=disable_non_proxied_udp",
            "--disable-quic",
            "--disable-features=OptimizationGuideModelDownloading,Translate",
            "--no-first-run",
            "--no-default-browser-check",
            "--disable-background-networking",
            "--disable-component-update",
            "--disable-default-apps",
            "--disable-extensions",
            "--disable-sync",
            "--mute-audio",
            "--password-store=basic",
            "--use-mock-keychain",
        ]);
        if !is_seen {
            // Pictures of its pages are at most this large, whatever each asks
            // for itself.
            command.args(["--headless=new", "--force-device-scale-factor=2"]);
        }
        // Its own sandbox doesn't work for the administrator.
        #[cfg(unix)]
        // SAFETY: only asks who runs this.
        if unsafe { libc::geteuid() } == 0 {
            command.arg("--no-sandbox");
        }
        command.arg("about:blank");
        command.stdin(Stdio::null()).stdout(Stdio::null());
        command.stderr(Stdio::piped());
        let (mut process, url) = launch(command)?;
        let connected = Connection::open(&url).and_then(|connection| {
            let version = connection.call(None, "Browser.getVersion", json!({}), TIMEOUT)?;
            Ok((connection, version))
        });
        let (connection, version) = match connected {
            Ok(connected) => connected,
            Err(e) => {
                process.stop();
                return Err(e);
            }
        };
        let user_agent = version["userAgent"].as_str().unwrap_or("");
        Ok(Self {
            connection,
            user_agent: user_agent.replace("HeadlessChrome", "Chrome"),
            rest: Mutex::new(Some(Rest {
                process,
                _guard: guard,
                _profile: profile,
            })),
        })
    }
}

impl Drop for Browser {
    fn drop(&mut self) {
        if let Some(mut rest) = lock(&self.rest).take() {
            // It takes a moment, which the last to use it needn't wait for.
            std::thread::spawn(move || rest.process.stop());
        }
    }
}

/// Starts it, and waits for the address it listens at.
fn launch(mut command: Command) -> Result<(Running, String)> {
    let process = Arc::new(Mutex::new(None));
    let (listening, listens) = mpsc::channel();
    let started = Arc::clone(&process);
    // It ends with the thread that started it (see `Running`), so that has to
    // stay as long as it does.
    let run = move || {
        let errors = match Running::start(&mut command) {
            Ok(mut running) => {
                let errors = running.child().stderr.take();
                *lock(&started) = Some(running);
                errors
            }
            Err(e) => return drop(listening.send(Err(Error::from(e)))),
        };
        // Read to its end, or the browser would wait for that.
        for line in errors.into_iter().flat_map(|e| BufReader::new(e).lines()) {
            let Ok(line) = line else { return };
            if let Some(url) = line.strip_prefix("DevTools listening on ") {
                let _ = listening.send(Ok(url.trim().to_owned()));
            }
        }
    };
    std::thread::Builder::new()
        .name("browser".to_owned())
        .spawn(run)?;
    let failed = |_| Err(Error::new("The browser didn't start."));
    let url = listens.recv_timeout(START).unwrap_or_else(failed);
    let process = lock(&process).take();
    match (url, process) {
        (Ok(url), Some(process)) => Ok((process, url)),
        (url, process) => {
            if let Some(mut process) = process {
                process.stop();
            }
            Err(url
                .err()
                .unwrap_or_else(|| Error::new("The browser didn't start.")))
        }
    }
}
