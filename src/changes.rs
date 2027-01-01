//! What's new in Aniko, the newest first: shown once after an update. New
//! notes get the next id.

use crate::routes::{Route, Section, ToolsTab};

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
        id: 5,
        title: "Aniko, all new inside",
        changes: &[
            Change {
                title: "One fast program",
                text: "Aniko was written again from the ground up and runs without Electron: it starts at once, takes less memory, and plays videos with mpv in its own window.",
                page: Some(Route::Home),
            },
            Change {
                title: "Everything came along",
                text: "Your folders, matches, history, lists, login, settings, extensions and the devices you share with were copied from the Aniko you had. What that one kept is still where it was.",
                page: Some(Route::Library),
            },
            Change {
                title: "ani-cli first, more behind it",
                text: "ani-cli stays what Aniko watches online with. When it doesn't find something, there are six sources built in, and your extensions.",
                page: Some(Route::SettingsAt(Section::Online)),
            },
        ],
    },
    Release {
        id: 4,
        title: "Beta 4",
        changes: &[
            Change {
                title: "Many repairs",
                text: "Every part of Aniko was gone through, and what was broken or missing next to the old Aniko was fixed or added. The main things are below.",
                page: None,
            },
            Change {
                title: "Your progress is safe",
                text: "Watching an episode never takes AniList back when you're further on another device. What you change offline, while AniList is down or after your login ended is kept and sent later.",
                page: Some(Route::Lists),
            },
            Change {
                title: "Sources of its own",
                text: "Next to ani-cli and your extensions there are now \"Aniko\", KickAssAnime, AniPM, Anikoto, MKissa and Reanime for watching online, and MangaBats and MangaFreak for manga. \"Aniko\" goes by the anime's number instead of its title, so it can't find the wrong one.",
                page: Some(Route::SettingsAt(Section::Online)),
            },
            Change {
                title: "Easier on your drive",
                text: "The library isn't read again at each start or while something downloads any more. Aniko only looks into the folders where something changed.",
                page: Some(Route::Library),
            },
            Change {
                title: "Move files and drives freely",
                text: "Files and folders you move or rename keep their match, also while Aniko is closed. When a drive that was away is back, the library catches up by itself.",
                page: Some(Route::LibraryTools(ToolsTab::Folders)),
            },
            Change {
                title: "Downloads that go on",
                text: "One that was cut off continues where it was, also after a restart, and you can pause it. Manga chapters continue too, with the pages they have.",
                page: Some(Route::Downloads),
            },
            Change {
                title: "A smarter auto downloader",
                text: "When a group fixes an episode, the new one replaces it and the old file goes to the trash. Finished shows can come as one torrent, with only the episodes you're missing. AnimeTosho finds releases by resolution again.",
                page: Some(Route::AutoDownloader),
            },
            Change {
                title: "Subtitles for episodes without any",
                text: "\"Find subtitles…\" in the player's subtitle menu lists what the releases on AnimeTosho have, in every language, and says which fit your video. They're saved next to it.",
                page: Some(Route::Library),
            },
            Change {
                title: "Episodes on your phone",
                text: "The Android app saves episodes from your computer's library and plays them without a connection. Open an anime and choose Save. It goes on with the screen off, and after the connection broke.",
                page: None,
            },
            Change {
                title: "Backups by themselves",
                text: "Aniko makes one every week and keeps the last eight. How often and where is up to you, and your logins aren't in them.",
                page: Some(Route::SettingsAt(Section::Data)),
            },
            Change {
                title: "Posters with the arrow keys",
                text: "The arrow keys go from poster to poster on every page, Enter opens one, and going back leads to the same one.",
                page: Some(Route::Home),
            },
            Change {
                title: "No more web page",
                text: "Aniko can't be opened in a browser any more, and its network password is gone with that. Your other devices use Aniko's own app, and sharing between them stays as it was.",
                page: Some(Route::SettingsAt(Section::Devices)),
            },
            Change {
                title: "Better matching",
                text: "More episode names are recognized. Matches made by hand stay with a drive that wasn't connected, unmatching can be undone, and new files show up while a download still runs.",
                page: Some(Route::LibraryTools(ToolsTab::Unmatched)),
            },
            Change {
                title: "Downloads you can trust",
                text: "One with a part missing fails instead of being saved. Torrents play the season you asked for, and the auto downloader leaves other seasons alone.",
                page: Some(Route::AutoDownloader),
            },
            Change {
                title: "A steadier player",
                text: "A video that's cut off no longer counts as watched, and goes on where it stopped, also in mpv's own window. Subtitles in separate files follow your language, and the screen stays on in Sway too.",
                page: Some(Route::SettingsAt(Section::Playback)),
            },
            Change {
                title: "Everything within reach",
                text: "Rows move with a touchpad, Shift and the wheel, or Tab. Dialogs and the bar fit when everything is shown larger, and what you typed in the settings is kept when you leave.",
                page: Some(Route::Home),
            },
            Change {
                title: "Is this device yours?",
                text: "Aniko asks before it keeps in step with another device that says it's on your AniList account. Cleared history stays cleared, and parental controls stay when a device is removed.",
                page: Some(Route::SettingsAt(Section::Devices)),
            },
            Change {
                title: "Plugins keep to what you allowed",
                text: "Their pictures, links and pages only reach the sites they asked for, and they see your lists and files only if you let them. If something of one is missing, its log says which site it lacks.",
                page: Some(Route::Extensions),
            },
        ],
    },
    Release {
        id: 3,
        title: "Beta 3",
        changes: &[
            Change {
                title: "Looks like Aniko",
                text: "Every page, menu and dialog has Aniko's design, name and logo, in the window and on Android.",
                page: Some(Route::Home),
            },
            Change {
                title: "Aniko's themes",
                text: "Black, White, Graphite, Paper, Phosphor, Amber, Ice and Rose. The theme you had is now the one closest to it.",
                page: Some(Route::SettingsAt(Section::Appearance)),
            },
            Change {
                title: "Quick updates on Arch",
                text: "They download the finished package instead of building it on your computer.",
                page: Some(Route::SettingsAt(Section::Updates)),
            },
        ],
    },
    Release {
        id: 2,
        title: "Beta 2",
        changes: &[
            Change {
                title: "Windows, macOS, phones and TVs",
                text: "Aniko has an installer for Windows, an app for Macs and one for Android phones, tablets and TVs, which plays what your computers share. Its player comes with each.",
                page: None,
            },
            Change {
                title: "Your other computers and your TV",
                text: "Share your library with other Anikos at home, and watch, download and upload across them. Your history, lists and playlists stay in step. Each device gets only what you turn on, with parental controls if you like.",
                page: Some(Route::SettingsAt(Section::Devices)),
            },
            Change {
                title: "A better player",
                text: "Switch source, quality and sub or dub while watching; one that breaks is replaced by the next. There are chapters and pictures on the seek bar, an episode list, subtitle styles, a sleep timer and the next episode with a countdown.",
                page: Some(Route::SettingsAt(Section::Playback)),
            },
            Change {
                title: "Watch while you do something else",
                text: "The video goes on in the corner while you browse, or in a small window on top of the others. Media keys work, videos open with Aniko from your files, and mpv can have a window of its own.",
                page: Some(Route::SettingsAt(Section::Playback)),
            },
            Change {
                title: "Plugins",
                text: "Extensions can have trays, dialogs and pages of their own, and only do what you allow. Those that need a browser use the Chrome you have.",
                page: Some(Route::Extensions),
            },
            Change {
                title: "A library that sorts itself out",
                text: "See what was added lately, sort it, and see it as a list. The library tools find missing episodes, fix matches and episode numbers, and clean up.",
                page: Some(Route::Library),
            },
            Change {
                title: "Your AniList profile",
                text: "Favourites, numbers, activity and who you follow, there and for others.",
                page: Some(Route::Profile(None)),
            },
            Change {
                title: "More to discover",
                text: "Picks for the holidays, manga, and what's like the anime you watched.",
                page: Some(Route::Discover),
            },
            Change {
                title: "Every search filter",
                text: "Genres and tags to have or leave out, seasons, years, formats, countries, scores and more, and searches you can keep.",
                page: Some(Route::Search),
            },
            Change {
                title: "Holiday looks",
                text: "Halloween, Christmas and four more, with decorations. They're off until you turn them on.",
                page: Some(Route::SettingsAt(Section::Appearance)),
            },
            Change {
                title: "Fuller numbers",
                text: "More charts and tables in your statistics, and a longer look back at the year.",
                page: Some(Route::Stats),
            },
            Change {
                title: "In the tray",
                text: "Aniko can keep running when its window is closed, and start when you log in.",
                page: Some(Route::SettingsAt(Section::Desktop)),
            },
            Change {
                title: "It updates itself",
                text: "New versions show on Home with what's new in them, and are a click away.",
                page: Some(Route::SettingsAt(Section::Updates)),
            },
            Change {
                title: "Every setting, and a search for them",
                text: "Any accent color, more languages, what's kept on the disk, the log, and the programs Aniko uses.",
                page: Some(Route::Settings),
            },
            Change {
                title: "Lighter and harder to stop",
                text: "It takes less memory when its window is opened again or the computer is locked, fits in narrow windows, and says what's wrong if it can't start.",
                page: None,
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
