//! The icon and its menu, as they are on Windows and in the menu bar of macOS.

use std::error::Error;
use std::sync::Arc;

use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

use crate::desktop::{self, Request};

/// Whom to tell what was chosen.
pub type Ask = Arc<dyn Fn(Request) + Send + Sync>;

/// Shows the icon, for as long as what this returns is there. The thread has
/// to be one that handles the system's events.
pub fn show(ask: &Ask) -> Result<TrayIcon, Box<dyn Error>> {
    let logo = desktop::logo()?;
    let (width, height) = logo.dimensions();
    let open = MenuItem::new("Open Sabiko", true, None);
    let quit = MenuItem::new("Quit Sabiko", true, None);
    let menu = Menu::with_items(&[&open, &PredefinedMenuItem::separator(), &quit])?;
    let chosen = Arc::clone(ask);
    let quit = quit.id().clone();
    MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
        chosen(if event.id == quit {
            Request::Quit
        } else {
            Request::Open(None)
        });
    })));
    // On macOS a click opens the menu, as with all others there.
    let opens_menu = cfg!(target_os = "macos");
    let clicked = Arc::clone(ask);
    TrayIconEvent::set_event_handler(Some(move |event| {
        let is_click = matches!(
            event,
            TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            }
        );
        if is_click && !opens_menu {
            clicked(Request::Open(None));
        }
    }));
    let icon = TrayIconBuilder::new()
        .with_icon(Icon::from_rgba(logo.into_raw(), width, height)?)
        .with_tooltip("Sabiko")
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(opens_menu);
    Ok(icon.build()?)
}
