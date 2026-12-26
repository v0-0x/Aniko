//! Keeps the screen on while a video plays, and the computer awake while
//! another device plays one from here.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError, Weak};

use zbus::blocking::Connection;

use crate::backend::Backend;

const SERVICE: &str = "org.freedesktop.ScreenSaver";
const PATH: &str = "/org/freedesktop/ScreenSaver";

#[derive(Default)]
pub struct Awake {
    is_wanted: AtomicBool,
    /// How many videos are being sent to other devices.
    sending: AtomicUsize,
    /// What the desktop gave to say that the screen may go off again.
    kept: Mutex<Option<(Connection, u32)>>,
}

impl Awake {
    /// Can be called for every frame.
    pub fn keep(backend: &Arc<Backend>, is_wanted: bool) {
        if backend.awake.is_wanted.swap(is_wanted, Ordering::Relaxed) != is_wanted {
            backend.run(|b| b.awake.update());
        }
    }

    /// The same for as long as what this returns is there.
    pub fn while_sending(backend: &Arc<Backend>) -> Sending {
        if backend.awake.sending.fetch_add(1, Ordering::Relaxed) == 0 {
            backend.run(|b| b.awake.update());
        }
        Sending(Arc::downgrade(backend))
    }

    /// Without a desktop that knows how, the screen does as it does.
    fn update(&self) {
        let mut kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        let is_wanted =
            self.is_wanted.load(Ordering::Relaxed) || self.sending.load(Ordering::Relaxed) > 0;
        if is_wanted && kept.is_none() {
            *kept = inhibit().inspect_err(|e| crate::log!("screen: {e}")).ok();
        } else if !is_wanted && let Some((connection, cookie)) = kept.take() {
            let told =
                connection.call_method(Some(SERVICE), PATH, Some(SERVICE), "UnInhibit", &cookie);
            if let Err(e) = told {
                crate::log!("screen: {e}");
            }
        }
    }
}

/// A video that's being sent to another device.
pub struct Sending(Weak<Backend>);

impl Drop for Sending {
    fn drop(&mut self) {
        if let Some(backend) = self.0.upgrade()
            && backend.awake.sending.fetch_sub(1, Ordering::Relaxed) == 1
        {
            backend.run(|b| b.awake.update());
        }
    }
}

fn inhibit() -> zbus::Result<(Connection, u32)> {
    let connection = Connection::session()?;
    let reason = ("Sabiko", "Playing a video");
    let answer = connection.call_method(Some(SERVICE), PATH, Some(SERVICE), "Inhibit", &reason)?;
    let cookie = answer.body().deserialize()?;
    Ok((connection, cookie))
}
