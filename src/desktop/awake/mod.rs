//! Keeps the screen on while a video plays.

#[cfg_attr(target_os = "android", path = "android.rs")]
#[cfg_attr(target_os = "linux", path = "linux.rs")]
#[cfg_attr(target_os = "macos", path = "macos.rs")]
#[cfg_attr(windows, path = "windows.rs")]
mod system;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use system::Kept;

use crate::backend::Backend;

#[derive(Default)]
pub struct Awake {
    is_wanted: AtomicBool,
    kept: Mutex<Option<Kept>>,
}

impl Awake {
    /// Can be called for every frame.
    pub fn keep(backend: &Arc<Backend>, is_wanted: bool) {
        if backend.awake.is_wanted.swap(is_wanted, Ordering::Relaxed) != is_wanted {
            backend.run(|b| b.awake.update());
        }
    }

    /// Without a desktop that knows how, the screen does as it does.
    fn update(&self) {
        let mut kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        if !self.is_wanted.load(Ordering::Relaxed) {
            *kept = None;
        } else if kept.is_none() {
            *kept = Kept::start()
                .inspect_err(|e| crate::log!("screen: {e}"))
                .ok();
        }
    }
}
