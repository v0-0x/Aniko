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
