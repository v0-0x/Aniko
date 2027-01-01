//! Notifications of Windows, which stay in its list until they're read.

use std::sync::{LazyLock, Mutex, PoisonError};
use std::{fs, io};

use tauri_winrt_notification::Toast;

use crate::desktop::LOGO;
use crate::paths;
use crate::util::windows::set_registry_text;

/// What Windows knows Aniko by here.
const ID: &str = "Aniko";

pub fn show(
    title: &str,
    text: &str,
    on_click: impl FnOnce() + Send + 'static,
) -> tauri_winrt_notification::Result<()> {
    static INTRODUCED: LazyLock<()> = LazyLock::new(|| {
        if let Err(e) = introduce() {
            crate::log!("notifications: {e}");
        }
    });
    LazyLock::force(&INTRODUCED);
    // Windows may call it again.
    let on_click = Mutex::new(Some(on_click));
    let clicked = move |_| {
        let mut on_click = on_click.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(on_click) = on_click.take() {
            on_click();
        }
        Ok(())
    };
    let toast = Toast::new(ID).title(title).text1(text);
    toast.on_activated(clicked).show()
}

/// Says Aniko's name and icon, also without a shortcut in the Start menu.
fn introduce() -> io::Result<()> {
    let dir = paths::cache_dir();
    fs::create_dir_all(&dir)?;
    let icon = dir.join("aniko.png");
    fs::write(&icon, LOGO)?;
    let key = format!(r"Software\Classes\AppUserModelId\{ID}");
    set_registry_text(&key, "DisplayName", "Aniko")?;
    set_registry_text(&key, "IconUri", icon)
}
