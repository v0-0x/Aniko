//! What the main thread does: it shows the window, and without one waits for
//! something to be asked of Sabiko.

#[cfg(not(target_os = "linux"))]
mod events;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;

#[cfg(not(target_os = "linux"))]
pub use events::MainThread;
#[cfg(target_os = "linux")]
pub use linux::MainThread;
#[cfg(target_os = "macos")]
pub use macos::picked_keys;
