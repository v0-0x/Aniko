//! Messages the system shows, wherever the user is.

#[cfg_attr(target_os = "android", path = "android.rs")]
#[cfg_attr(target_os = "linux", path = "linux.rs")]
#[cfg_attr(target_os = "macos", path = "macos.rs")]
#[cfg_attr(windows, path = "windows.rs")]
mod system;

/// Shows a message. A click on it does `on_click`.
pub fn show(title: &str, text: &str, on_click: impl FnOnce() + Send + 'static) {
    if let Err(e) = system::show(title, text, on_click) {
        crate::log!("notifications: {e}");
    }
}
