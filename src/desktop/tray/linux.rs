//! The icon as Linux desktops know it: something they ask over D-Bus.

use ksni::blocking::{Handle, TrayMethods};
use ksni::menu::StandardItem;
use ksni::{Icon, MenuItem, ToolTip};

use crate::backend::Backend;
use crate::desktop::{self, Request};

/// The icon, there as long as this lives.
pub struct Tray(Handle<Menu>);

struct Menu {
    ask: Box<dyn Fn(Request) + Send + Sync>,
    icon: Icon,
}

impl Tray {
    /// Also without a tray: a desktop's may start after Sabiko.
    pub fn show(backend: &Backend) -> Option<Self> {
        let logo = desktop::logo().ok()?;
        let menu = Menu {
            ask: Box::new(backend.asker()),
            icon: Icon {
                width: logo.width().cast_signed(),
                height: logo.height().cast_signed(),
                // The tray wants the opacity first.
                data: logo
                    .pixels()
                    .flat_map(|p| [p[3], p[0], p[1], p[2]])
                    .collect(),
            },
        };
        menu.assume_sni_available(true)
            .spawn()
            .inspect_err(|e| crate::log!("the tray icon can't be shown: {e}"))
            .ok()
            .map(Self)
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        self.0.shutdown().wait();
    }
}

impl ksni::Tray for Menu {
    fn id(&self) -> String {
        "sabiko".into()
    }

    fn title(&self) -> String {
        "Sabiko".into()
    }

    // Not by its name: that only works once Sabiko is installed.
    fn icon_pixmap(&self) -> Vec<Icon> {
        vec![self.icon.clone()]
    }

    fn tool_tip(&self) -> ToolTip {
        ToolTip {
            title: "Sabiko".into(),
            ..ToolTip::default()
        }
    }

    fn activate(&mut self, _: i32, _: i32, _: Option<String>) {
        (self.ask)(Request::Open(None));
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let item = |label: &str, request: Request| {
            StandardItem {
                label: label.to_owned(),
                activate: Box::new(move |menu: &mut Self, _| (menu.ask)(Request::clone(&request))),
                ..StandardItem::default()
            }
            .into()
        };
        vec![
            item("Open Sabiko", Request::Open(None)),
            MenuItem::Separator,
            item("Quit Sabiko", Request::Quit),
        ]
    }
}
