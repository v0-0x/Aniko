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

pub const RELEASES: &[Release] = &[Release {
    id: 6,
    title: "Aniko 4.0",
    changes: &[
        Change {
            title: "Written again from the ground up",
            text: "Aniko is one native program now, without Electron and a server behind it. It looks like the Aniko you know, plays videos right in its window, and is a much smaller download on computers.",
            page: Some(Route::Home),
        },
        Change {
            title: "Everything came along",
            text: "Your folders, matches, history, lists, login, settings, extensions and paired devices were copied from the Aniko you had. What that one kept is still where it was.",
            page: Some(Route::Library),
        },
        Change {
            title: "More to watch from",
            text: "ani-cli stays what Aniko uses first. Next to it there are six sources built in: Aniko's own, KickAssAnime, AniPM, Anikoto, MKissa and Reanime. Your extensions work as before.",
            page: Some(Route::SettingsAt(Section::Online)),
        },
        Change {
            title: "Manga without extensions",
            text: "MangaBats and MangaFreak are built in. Chapters you download go on where they stopped, with the pages they have.",
            page: Some(Route::Manga),
        },
        Change {
            title: "Subtitles for episodes without any",
            text: "\"Find subtitles…\" in the player's subtitle menu lists what the releases on AnimeTosho have, and says which fit your video. They're saved next to it.",
            page: Some(Route::Library),
        },
        Change {
            title: "Episodes on your phone",
            text: "The Android app saves episodes from your computer's library and plays them without a connection. Open an anime there and choose Save.",
            page: None,
        },
        Change {
            title: "Easier on your drive",
            text: "The library isn't read again at each start any more. Aniko only looks into the folders where something changed.",
            page: Some(Route::Library),
        },
        Change {
            title: "Move files and drives freely",
            text: "Files and folders you move or rename keep their match, also while Aniko is closed. When a drive that was away is back, the library catches up by itself.",
            page: Some(Route::LibraryTools(ToolsTab::Folders)),
        },
        Change {
            title: "Downloads that go on",
            text: "One that was cut off continues where it was, also after a restart, and you can pause it.",
            page: Some(Route::Downloads),
        },
        Change {
            title: "A smarter auto-downloader",
            text: "When a group fixes an episode, the new one replaces it and the old file goes to the trash. Finished shows can come as one torrent, with only the episodes you're missing.",
            page: Some(Route::AutoDownloader),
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
    ],
}];
