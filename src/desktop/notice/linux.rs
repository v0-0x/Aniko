//! Through the desktop's notification service.

use std::thread;

use notify_rust::Notification;
use notify_rust::error::Result;

pub fn show(title: &str, text: &str, on_click: impl FnOnce() + Send + 'static) -> Result<()> {
    let shown = Notification::new()
        .appname("Sabiko")
        .icon("sabiko")
        .summary(title)
        .body(text)
        .action("default", "Open")
        .show()?;
    thread::spawn(move || {
        shown.wait_for_action(|action| {
            if action == "default" {
                on_click();
            }
        });
    });
    Ok(())
}
