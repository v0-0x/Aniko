//! What's being watched, on the user's Discord profile: said to the Discord
//! app on this computer, over its socket.

use std::io::{self, Read, Write};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

use serde_json::{Value, json};

use crate::util::{Error, Result, unix_now};

/// Discord takes a few changes in a row, then none for a while.
const PAUSE: Duration = Duration::from_secs(4);

/// How often it's said again: Discord may have been restarted.
const AGAIN: Duration = Duration::from_secs(20);

/// How long it's left alone when it isn't running.
const RETRY: Duration = Duration::from_secs(30);

const HELLO: u32 = 0;
const COMMAND: u32 = 1;
const CLOSE: u32 = 2;

/// "Watching".
const WATCHING: u8 = 3;

/// The status shows the anime's name, not the application's.
const SHOWS_DETAILS: u8 = 2;

const LONGEST: usize = 120;
const LARGEST_ANSWER: usize = 1 << 20;

#[derive(Debug, Clone, PartialEq)]
pub struct Activity {
    /// The Discord application it's shown as.
    pub application: String,
    pub title: String,
    pub detail: String,
    pub image: String,
    /// When it started and when it ends, as things are; none while paused.
    pub times: Option<(i64, i64)>,
}

impl Activity {
    /// The times are worked out from where playing it is at: they're never
    /// quite the same.
    fn is_like(&self, other: &Self) -> bool {
        let is_near = match (self.times, other.times) {
            (Some(a), Some(b)) => (a.0 - b.0).abs() < 4 && (a.1 - b.1).abs() < 4,
            (a, b) => a == b,
        };
        let without = |a: &Self| Self {
            times: None,
            ..a.clone()
        };
        is_near && without(self) == without(other)
    }

    fn to_json(&self, shows_details: bool) -> Value {
        let mut activity = json!({
            "type": WATCHING,
            "details": fitting(&self.title),
            "state": fitting(&self.detail),
        });
        if shows_details {
            activity["status_display_type"] = SHOWS_DETAILS.into();
        }
        if !self.image.is_empty() {
            activity["assets"] = json!({
                "large_image": self.image,
                "large_text": fitting(&self.title),
            });
        }
        if let Some((start, end)) = self.times {
            activity["timestamps"] = json!({ "start": start * 1000, "end": end * 1000 });
        }
        activity
    }
}

/// When something started and ends, for where playing it is at in seconds.
pub fn times(position: f64, duration: f64) -> (i64, i64) {
    let start = unix_now() - position as i64;
    (start, start + duration as i64)
}

/// Discord wants from 2 to 128 characters.
fn fitting(text: &str) -> String {
    let mut text: String = text.chars().take(LONGEST).collect();
    if text.chars().count() == 1 {
        text.push(' ');
    }
    text
}

#[derive(Default)]
struct Shared {
    wanted: Mutex<Option<Activity>>,
    changed: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Option<Activity>> {
        self.wanted.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Keeps Discord told, on a thread of its own that runs from when there's
/// something to show.
#[derive(Default)]
pub struct Discord {
    shared: Mutex<Option<Arc<Shared>>>,
}

impl Discord {
    /// Has Discord show this, or nothing. Cheap when it does already.
    pub fn show(&self, activity: Option<Activity>) {
        let mut shared = self.shared.lock().unwrap_or_else(PoisonError::into_inner);
        if shared.is_none() && activity.is_none() {
            return;
        }
        let shared = shared.get_or_insert_with(start);
        let mut wanted = shared.lock();
        let is_shown = match (&*wanted, &activity) {
            (Some(a), Some(b)) => a.is_like(b),
            (a, b) => a.is_none() && b.is_none(),
        };
        if !is_shown {
            *wanted = activity;
            shared.changed.notify_all();
        }
    }
}

fn start() -> Arc<Shared> {
    let shared = Arc::new(Shared::default());
    let told = Arc::clone(&shared);
    let work = move || keep_told(&told);
    if let Err(e) = thread::Builder::new().name("discord".into()).spawn(work) {
        crate::log!("discord: {e}");
    }
    shared
}

fn keep_told(shared: &Shared) {
    let mut connection: Option<Connection> = None;
    let mut shown: Option<Activity> = None;
    loop {
        let wanted = {
            let wanted = shared.lock();
            let (wanted, _) = shared
                .changed
                .wait_timeout_while(wanted, AGAIN, |wanted| *wanted == shown)
                .unwrap_or_else(PoisonError::into_inner);
            wanted.clone()
        };
        if wanted.is_none() && shown.is_none() {
            continue;
        }
        match tell(&mut connection, wanted.as_ref()) {
            Ok(()) => {
                shown = wanted;
                thread::sleep(PAUSE);
            }
            // Mostly because it isn't running, which is no news.
            Err(_) => {
                connection = None;
                shown = None;
                thread::sleep(RETRY);
            }
        }
    }
}

fn tell(connection: &mut Option<Connection>, activity: Option<&Activity>) -> Result<()> {
    let Some(activity) = activity else {
        // Hanging up takes away what it shows.
        *connection = None;
        return Ok(());
    };
    let application = &activity.application;
    let mut open = match connection.take() {
        Some(open) if open.application == *application => open,
        _ => Connection::open(application)?,
    };
    open.show(activity)?;
    *connection = Some(open);
    Ok(())
}

struct Connection {
    socket: Socket,
    application: String,
    /// Not known by a Discord from before there was a choice.
    knows_details: bool,
}

impl Connection {
    fn open(application: &str) -> Result<Self> {
        let hello = json!({ "v": 1, "client_id": application });
        for path in socket_paths() {
            let Ok(mut socket) = connect(&path) else {
                continue;
            };
            ask(&mut socket, HELLO, &hello)?;
            return Ok(Self {
                socket,
                application: application.to_owned(),
                knows_details: true,
            });
        }
        Err(Error::new("Discord isn't running."))
    }

    fn show(&mut self, activity: &Activity) -> Result<()> {
        let result = self.send(activity);
        if result.is_err() && self.knows_details {
            self.knows_details = false;
            return self.send(activity);
        }
        result
    }

    fn send(&mut self, activity: &Activity) -> Result<()> {
        let command = json!({
            "cmd": "SET_ACTIVITY",
            "args": {
                "pid": std::process::id(),
                "activity": activity.to_json(self.knows_details),
            },
            "nonce": unix_now().to_string(),
        });
        ask(&mut self.socket, COMMAND, &command)
    }
}

/// Sends a message and reads the answer: a kind and a length, then JSON.
fn ask(socket: &mut (impl Read + Write), kind: u32, message: &Value) -> Result<()> {
    let text = message.to_string();
    let mut bytes = Vec::with_capacity(text.len() + 8);
    bytes.extend(kind.to_le_bytes());
    bytes.extend((text.len() as u32).to_le_bytes());
    bytes.extend(text.as_bytes());
    socket.write_all(&bytes)?;

    let mut word = [0; 4];
    socket.read_exact(&mut word)?;
    let kind = u32::from_le_bytes(word);
    socket.read_exact(&mut word)?;
    let length = u32::from_le_bytes(word) as usize;
    if length > LARGEST_ANSWER {
        return Err(Error::new("Discord's answer is too long."));
    }
    let mut answer = vec![0; length];
    socket.read_exact(&mut answer)?;
    let answer: Value = serde_json::from_slice(&answer).unwrap_or_default();
    if kind == CLOSE || answer["evt"] == "ERROR" {
        let reason = answer["data"]["message"]
            .as_str()
            .or(answer["message"].as_str());
        return Err(Error(format!("Discord: {}", reason.unwrap_or("no"))));
    }
    Ok(())
}

#[cfg(unix)]
type Socket = std::os::unix::net::UnixStream;

#[cfg(unix)]
fn connect(path: &str) -> io::Result<Socket> {
    let socket = Socket::connect(path)?;
    let patience = Some(Duration::from_secs(3));
    socket.set_read_timeout(patience)?;
    socket.set_write_timeout(patience)?;
    Ok(socket)
}

/// Where Discord may listen: itself, or as a Flatpak or Snap, and Vesktop.
#[cfg(unix)]
fn socket_paths() -> impl Iterator<Item = String> {
    let mut folders = Vec::new();
    if let Ok(run) = std::env::var("XDG_RUNTIME_DIR") {
        let within = [
            "",
            "/app/com.discordapp.Discord",
            "/.flatpak/dev.vencord.Vesktop/xdg-run",
            "/snap.discord",
        ];
        folders.extend(within.map(|folder| format!("{run}{folder}")));
    }
    folders.push(std::env::temp_dir().to_string_lossy().into_owned());
    folders.push("/tmp".to_owned());
    folders
        .into_iter()
        .flat_map(|folder| (0..10).map(move |n| format!("{folder}/discord-ipc-{n}")))
}

#[cfg(windows)]
type Socket = std::fs::File;

#[cfg(windows)]
fn connect(path: &str) -> io::Result<Socket> {
    std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)
}

#[cfg(windows)]
fn socket_paths() -> impl Iterator<Item = String> {
    (0..10).map(|n| format!(r"\\.\pipe\discord-ipc-{n}"))
}

#[cfg(all(test, unix))]
mod tests {
    use std::os::unix::net::UnixStream;

    use super::*;

    fn activity() -> Activity {
        Activity {
            application: "1".into(),
            title: "Frieren".into(),
            detail: "Episode 3".into(),
            image: String::new(),
            times: Some((100, 1500)),
        }
    }

    /// Answers like Discord does, one from before `status_display_type`, and
    /// gives back what it was asked to show.
    fn old_discord(mut socket: UnixStream) -> Vec<Value> {
        let mut shown = Vec::new();
        loop {
            let mut head = [0; 8];
            if socket.read_exact(&mut head).is_err() {
                return shown;
            }
            let length = u32::from_le_bytes([head[4], head[5], head[6], head[7]]);
            let mut body = vec![0; length as usize];
            socket.read_exact(&mut body).unwrap();
            let message: Value = serde_json::from_slice(&body).unwrap();
            let activity = message["args"]["activity"].clone();
            let answer = if activity["status_display_type"].is_null() {
                shown.push(activity);
                json!({ "evt": null })
            } else {
                json!({ "evt": "ERROR", "data": { "message": "not allowed" } })
            };
            let answer = answer.to_string();
            socket.write_all(&COMMAND.to_le_bytes()).unwrap();
            let length = (answer.len() as u32).to_le_bytes();
            socket.write_all(&length).unwrap();
            socket.write_all(answer.as_bytes()).unwrap();
        }
    }

    #[test]
    fn shows_what_is_watched_on_an_old_discord_too() {
        let (ours, theirs) = UnixStream::pair().unwrap();
        let discord = thread::spawn(move || old_discord(theirs));
        let mut connection = Connection {
            socket: ours,
            application: "1".into(),
            knows_details: true,
        };
        connection.show(&activity()).unwrap();
        connection.show(&activity()).unwrap();
        assert!(!connection.knows_details);
        drop(connection);
        let shown = discord.join().unwrap();
        assert_eq!(shown.len(), 2);
        assert_eq!(shown[0]["details"], "Frieren");
        assert_eq!(shown[0]["type"], WATCHING);
        assert_eq!(shown[0]["timestamps"]["end"], 1_500_000);
    }

    #[test]
    fn does_not_mind_times_that_are_off_by_a_little() {
        let at = |times| Activity {
            times,
            ..activity()
        };
        assert!(at(Some((100, 1500))).is_like(&at(Some((101, 1501)))));
        assert!(!at(Some((100, 1500))).is_like(&at(Some((160, 1560)))));
        assert!(!at(Some((100, 1500))).is_like(&at(None)));
        assert_eq!(fitting("K"), "K ");
    }
}
