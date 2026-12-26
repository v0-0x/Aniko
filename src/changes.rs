//! What's new in Sabiko, the newest first: shown once after an update. New
//! notes get the next id.

pub struct Release {
    pub id: u32,
    pub title: &'static str,
    /// Each with what it's about, and what to say of it.
    pub changes: &'static [(&'static str, &'static str)],
}

pub const RELEASES: &[Release] = &[
    Release {
        id: 2,
        title: "Beta 2",
        changes: &[
            (
                "In the tray",
                "Sabiko keeps running when its window is closed, with an icon in the tray, and can start when you log in. Settings › Desktop app has both.",
            ),
            (
                "It updates itself",
                "New versions show on Home, with what's new in them. Installed from the Arch package, they're a click away.",
            ),
            (
                "Every search filter",
                "Genres and tags to have or leave out, seasons, years, formats, countries, scores and more, and searches you can keep.",
            ),
            (
                "Every setting, and a search for them",
                "Play in an mpv window of its own, any accent color, more languages, what's kept on the disk, the log, and what's installed.",
            ),
        ],
    },
    Release {
        id: 1,
        title: "Beta 1",
        changes: &[(
            "Aniko without Electron",
            "One native program in Rust: a window that's there at once, a fraction of the memory, and mpv playing right in it.",
        )],
    },
];
