//! What's new in Sabiko, the newest first: shown once after an update. New
//! notes get the next id.

use crate::ui::cx::{Route, Section};

pub struct Release {
    pub id: u32,
    pub title: &'static str,
    pub changes: &'static [Change],
}

pub struct Change {
    pub title: &'static str,
    pub text: &'static str,
    /// Where it is, to go there from its title.
    pub page: Option<Route>,
}

pub const RELEASES: &[Release] = &[
    Release {
        id: 2,
        title: "Beta 2",
        changes: &[
            Change {
                title: "In the tray",
                text: "Sabiko keeps running when its window is closed, with an icon in the tray, and can start when you log in. Settings › Desktop app has both.",
                page: Some(Route::SettingsAt(Section::Desktop)),
            },
            Change {
                title: "It updates itself",
                text: "New versions show on Home, with what's new in them. Installed from the Arch package, they're a click away.",
                page: Some(Route::SettingsAt(Section::Updates)),
            },
            Change {
                title: "Every search filter",
                text: "Genres and tags to have or leave out, seasons, years, formats, countries, scores and more, and searches you can keep.",
                page: Some(Route::Search),
            },
            Change {
                title: "Every setting, and a search for them",
                text: "Play in an mpv window of its own, any accent color, more languages, what's kept on the disk, the log, and what's installed.",
                page: Some(Route::Settings),
            },
        ],
    },
    Release {
        id: 1,
        title: "Beta 1",
        changes: &[Change {
            title: "Aniko without Electron",
            text: "One native program in Rust: a window that's there at once, a fraction of the memory, and mpv playing right in it.",
            page: None,
        }],
    },
];
