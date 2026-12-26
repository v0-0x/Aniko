//! Keeps the screen on while a video plays, and the computer awake while
//! another device plays one from here.

#[cfg_attr(target_os = "linux", path = "linux.rs")]
#[cfg_attr(target_os = "macos", path = "macos.rs")]
#[cfg_attr(windows, path = "windows.rs")]
mod system;

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError, Weak};

use system::Kept;

use crate::backend::Backend;

#[derive(Default)]
pub struct Awake {
    is_wanted: AtomicBool,
    /// How many videos are being sent to other devices.
    sending: AtomicUsize,
    kept: Mutex<Option<Kept>>,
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
        if !is_wanted {
            *kept = None;
        } else if kept.is_none() {
            *kept = Kept::start()
                .inspect_err(|e| crate::log!("screen: {e}"))
                .ok();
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
