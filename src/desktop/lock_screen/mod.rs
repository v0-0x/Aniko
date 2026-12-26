//! Knows when the computer has been locked for a while, for the window to
//! let go of the memory nobody needs then.

#[cfg_attr(target_os = "linux", path = "linux.rs")]
#[cfg_attr(target_os = "macos", path = "macos.rs")]
#[cfg_attr(windows, path = "windows.rs")]
mod system;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread;
use std::time::Duration;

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
            let told = system::listen(|is_locked| {
                let backend = backend.upgrade();
                let told = backend.map(|b| Self::changed(&b, is_locked));
                told.is_some()
            });
            if let Err(e) = told {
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
