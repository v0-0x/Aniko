//! The icon in the tray, while Sabiko keeps running without its window.

#[cfg(any(windows, target_os = "macos"))]
mod native;
#[cfg_attr(target_os = "android", path = "android.rs")]
#[cfg_attr(target_os = "linux", path = "linux.rs")]
#[cfg_attr(target_os = "macos", path = "macos.rs")]
#[cfg_attr(windows, path = "windows.rs")]
mod system;

pub use system::Tray;
