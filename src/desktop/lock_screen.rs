//! Knows when the computer has been locked for a while, for the window to
//! let go of the memory nobody needs then.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Weak};
use std::thread;
use std::time::Duration;

use zbus::blocking::{Connection, MessageIterator};
use zbus::message::Type;
use zbus::{MatchRule, message::Message};

use crate::backend::Backend;

/// It has to be locked for this long.
const AFTER: Duration = Duration::from_secs(5 * 60);

#[derive(Default)]
pub struct LockScreen {
    /// Goes up whenever it's locked or unlocked.
    changes: AtomicU64,
    is_away: AtomicBool,
}

impl LockScreen {
    /// Listens for as long as Sabiko runs.
    pub fn watch(backend: &Arc<Backend>) {
        let backend = Arc::downgrade(backend);
        thread::spawn(move || {
            if let Err(e) = listen(&backend) {
                crate::log!("lock screen: {e}");
            }
        });
    }

    /// Whether it's time to let go of memory. Says so once each time.
    pub fn take_away(&self) -> bool {
        self.is_away.swap(false, Ordering::Relaxed)
    }

    fn changed(backend: &Arc<Backend>, is_locked: bool) {
        let this = &backend.lock_screen;
        let number = this.changes.fetch_add(1, Ordering::SeqCst) + 1;
        this.is_away.store(false, Ordering::Relaxed);
        if !is_locked {
            return;
        }
        let backend = Arc::downgrade(backend);
        thread::spawn(move || {
            thread::sleep(AFTER);
            let Some(backend) = backend.upgrade() else {
                return;
            };
            let this = &backend.lock_screen;
            let is_same = this.changes.load(Ordering::SeqCst) == number;
            if is_same && backend.settings().desktop.free_when_locked {
                this.is_away.store(true, Ordering::Relaxed);
                backend.redraw();
            }
        });
    }
}

/// Every desktop's screen saver tells it the same way, under another name.
fn listen(backend: &Weak<Backend>) -> zbus::Result<()> {
    let connection = Connection::session()?;
    let rule = MatchRule::builder()
        .msg_type(Type::Signal)
        .member("ActiveChanged")?
        .build();
    for message in MessageIterator::for_match_rule(rule, &connection, None)? {
        let Some(is_locked) = is_locked(&message?) else {
            continue;
        };
        match backend.upgrade() {
            Some(backend) => LockScreen::changed(&backend, is_locked),
            None => break,
        }
    }
    Ok(())
}

fn is_locked(message: &Message) -> Option<bool> {
    let header = message.header();
    let from = header.interface()?;
    let is_screen_saver = from.ends_with(".ScreenSaver");
    is_screen_saver.then(|| message.body().deserialize().ok())?
}
