//! Sabiko as a program of the desktop: it runs once, may go on without its
//! window, has an icon in the tray, and may start with the computer.

pub mod autostart;
mod awake;
mod instance;
mod lock_screen;
mod main_thread;
mod media_keys;
pub mod notice;
mod program;
mod tray;

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use crate::anilist::{MediaId, MediaKind};
use crate::backend::Backend;
use crate::notifications::{self, News};

pub use awake::Awake;
pub use instance::{Call, Instance};
pub use lock_screen::LockScreen;
pub use main_thread::MainThread;
#[cfg(target_os = "macos")]
pub use main_thread::picked_keys;
pub use media_keys::{MediaKeys, OnAir, Order};
pub use program::Program;
pub use tray::Tray;

/// Starts Sabiko without its window, if it's to keep running without one.
pub const IN_BACKGROUND: &str = "--background";

pub const LOGO: &[u8] = include_bytes!("../../packaging/icons/sabiko-128.png");

/// That the user was told Sabiko goes on without its window.
const TOLD: &str = "desktop:told";

pub fn logo() -> image::ImageResult<image::RgbaImage> {
    Ok(image::load_from_memory(LOGO)?.into_rgba8())
}

/// Says, the first time, that closing the window didn't end Sabiko.
pub fn say_it_goes_on(backend: &Backend) {
    if backend.db.get_kv::<bool>(TOLD).is_some() {
        return;
    }
    let news = News {
        title: "Sabiko keeps running".to_owned(),
        text: if cfg!(target_os = "macos") {
            "Click it in the Dock to open its window again. Command-Q quits it."
        } else {
            "Open or quit it from its icon in the tray. Starting it again brings its window back too."
        }
        .to_owned(),
        ..News::default()
    };
    notifications::say(backend, &news);
    if let Err(e) = backend.db.set_kv(TOLD, &true) {
        crate::log!("desktop: {e}");
    }
}

/// What's asked of the running Sabiko, from outside its window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    /// Show the window, maybe with something in it.
    Open(Option<Wanted>),
    Quit,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Wanted {
    /// The page of an anime or manga.
    Page(MediaKind, MediaId),
    /// A video of the user's.
    File(PathBuf),
}

/// The window that's open now, if one is. All copies are of the same.
#[derive(Clone, Default)]
pub struct Window(Arc<Mutex<Option<egui::Context>>>);

impl Window {
    pub fn set(&self, window: Option<egui::Context>) {
        *lock(&self.0) = window;
    }

    /// Draws it again.
    pub fn redraw(&self) {
        // Not while the lock is held: egui has locks of its own.
        let window = lock(&self.0).clone();
        if let Some(window) = window {
            window.request_repaint();
        }
    }

    /// Has it do something, if one is open.
    #[cfg(target_os = "macos")]
    pub fn command(&self, command: egui::ViewportCommand) {
        let window = lock(&self.0).clone();
        if let Some(window) = window {
            window.send_viewport_cmd(command);
        }
    }
}

/// Where requests wait: the window looks after each frame, and without one
/// [`MainThread`] waits for them.
#[derive(Default)]
pub struct Requests {
    waiting: Mutex<VecDeque<Request>>,
    /// Told of each.
    listener: OnceLock<Box<dyn Fn() + Send + Sync>>,
}

impl Requests {
    pub fn add(&self, request: Request) {
        lock(&self.waiting).push_back(request);
        if let Some(listener) = self.listener.get() {
            listener();
        }
    }

    /// Has `listener` told of each request. Only the first one is.
    pub fn on_new(&self, listener: impl Fn() + Send + Sync + 'static) {
        // Those that came before wait to be looked at.
        let _ = self.listener.set(Box::new(listener));
    }

    pub fn take(&self) -> Option<Request> {
        lock(&self.waiting).pop_front()
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Has all threads share a little pool of memory. With one each, what a closed
/// window leaves in them adds up. To be called before there are any.
pub fn share_memory() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    // SAFETY: only sets one of the allocator's limits.
    unsafe {
        libc::mallopt(libc::M_ARENA_MAX, 2);
    }
}

/// Gives what the window took back to the system, which `free` alone doesn't.
pub fn give_back_memory() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    // SAFETY: only has the allocator let go of what nobody uses.
    unsafe {
        libc::malloc_trim(0);
    }
}

/// Says why Sabiko can't run where nobody sees what a program prints.
pub fn say_it_failed(why: &str) {
    if cfg!(not(target_os = "linux")) {
        let text = format!("Sabiko can't go on: {why}");
        rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Error)
            .set_title("Sabiko")
            .set_description(text)
            .show();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_come_in_order() {
        let requests = Requests::default();
        requests.add(Request::Open(None));
        requests.add(Request::Quit);
        assert_eq!(requests.take(), Some(Request::Open(None)));
        assert_eq!(requests.take(), Some(Request::Quit));
        assert_eq!(requests.take(), None);
    }
}
