//! What the settings are divided into: pages of the sidebar, and the parts
//! that each of them has.

use lucide_icons::Icon;

use crate::ui::cx::Section;

pub struct Part {
    pub section: Section,
    pub icon: Icon,
    pub name: &'static str,
    pub about: &'static str,
    /// Other words it's looked for by.
    pub words: &'static str,
}

const fn part(
    section: Section,
    icon: Icon,
    name: &'static str,
    about: &'static str,
    words: &'static str,
) -> Part {
    Part {
        section,
        icon,
        name,
        about,
        words,
    }
}

/// In the order they're found in when something is looked for.
#[rustfmt::skip]
pub static PARTS: [Part; 18] = [
    part(Section::Account, Icon::UserRound, "Account", "Your AniList account", "login log in anilist sign"),
    part(Section::Appearance, Icon::Palette, "Appearance", "Themes, colors and what's shown", "ui theme color dark classic look titles spoilers card size"),
    part(Section::Alerts, Icon::Bell, "Notifications", "Alerts for new episodes and finished downloads", "alerts notify"),
    part(Section::Updates, Icon::RefreshCw, "Updates & about", "Version, updates and beta", "version beta about what's new"),
    part(Section::Playback, Icon::Clapperboard, "Playback", "Player, progress, audio and subtitles", "player video subtitles audio dub sub skip"),
    part(Section::Mpv, Icon::MonitorPlay, "mpv player", "Play in mpv, a desktop media player", "external player"),
    part(Section::Conversion, Icon::Cpu, "Video conversion", "Convert video a browser or a TV can't play", "transcoding direct play ffmpeg hardware gpu hevc"),
    part(Section::Discord, Icon::Gamepad2, "Discord", "Show what you're watching on Discord", "rich presence status"),
    part(Section::Library, Icon::LibraryBig, "Local library", "Your anime folders and how they're scanned", "folder files scan matching downloads"),
    part(Section::Online, Icon::Tv, "Online streaming", "ani-cli and streaming extensions", "ani-cli anicli sub dub stream"),
    part(Section::Torrents, Icon::Magnet, "Torrents", "Torrent search, client and auto downloader", "qbittorrent transmission nyaa rss provider client"),
    part(Section::Manga, Icon::BookOpen, "Manga", "Read manga with extensions", "reader"),
    part(Section::Extensions, Icon::Puzzle, "Extensions", "Where extensions come from", "marketplace plugins"),
    part(Section::Devices, Icon::MonitorSmartphone, "Other devices", "Share, wake and sync with your other computers and TVs", "share sharing tv fire library wake sync"),
    part(Section::Network, Icon::Wifi, "Network & web UI", "Use Aniko from a browser or other devices at home", "lan port password browser web"),
    part(Section::Desktop, Icon::AppWindow, "Desktop app & programs", "Window, tray, start at login and installed programs", "tray background startup login ffmpeg yt-dlp mpv install"),
    part(Section::Data, Icon::DatabaseBackup, "Backup & data", "Back up, restore and the data folder", "restore export import folder automatic schedule"),
    part(Section::Logs, Icon::FileClock, "Logs & cache", "Logs and cached data", "debug clear"),
];

impl Part {
    pub fn of(section: Section) -> &'static Self {
        let found = PARTS.iter().find(|part| part.section == section);
        found.unwrap_or(&PARTS[0])
    }

    /// Whether a page of several names it: not where its first setting's
    /// heading says the same.
    pub fn is_named(&self) -> bool {
        !matches!(
            self.section,
            Section::Account
                | Section::Playback
                | Section::Library
                | Section::Online
                | Section::Manga
                | Section::Extensions
                | Section::Mpv
        )
    }
}

pub struct Page {
    pub icon: Icon,
    pub name: &'static str,
    pub about: &'static str,
    pub sections: &'static [Section],
}

const fn page(
    icon: Icon,
    name: &'static str,
    about: &'static str,
    sections: &'static [Section],
) -> Page {
    Page {
        icon,
        name,
        about,
        sections,
    }
}

#[rustfmt::skip]
pub static PAGES: [Page; 10] = [
    page(Icon::UserRound, "Account", "Your AniList account and notifications", &[Section::Account, Section::Alerts]),
    page(Icon::Palette, "Appearance", "Themes, colors and what's shown", &[Section::Appearance]),
    page(Icon::Clapperboard, "Playback", "Player, progress, audio, subtitles and Discord", &[Section::Playback, Section::Discord]),
    page(Icon::MonitorPlay, "Players & conversion", "The mpv player and video conversion", &[Section::Mpv, Section::Conversion]),
    page(Icon::LibraryBig, "Library", "Your anime folders and how they're scanned", &[Section::Library]),
    page(Icon::Tv, "Streaming & torrents", "ani-cli, streaming extensions, torrent search and client", &[Section::Online, Section::Torrents]),
    page(Icon::BookOpen, "Manga & extensions", "Manga reader and extension sources", &[Section::Manga, Section::Extensions]),
    page(Icon::MonitorSmartphone, "Devices & network", "Your other computers and TVs, and browser access", &[Section::Devices, Section::Network]),
    page(Icon::AppWindow, "App & data", "Window, programs, backups, logs and cache", &[Section::Desktop, Section::Data, Section::Logs]),
    page(Icon::RefreshCw, "Updates & about", "Version, updates and beta", &[Section::Updates]),
];

impl Page {
    /// The one that has this part.
    pub fn of(section: Section) -> &'static Self {
        let found = PAGES.iter().find(|page| page.sections.contains(&section));
        found.unwrap_or(&PAGES[0])
    }

    /// Its first part, which opens it at its top.
    pub fn first(&self) -> Section {
        self.sections.first().copied().unwrap_or_default()
    }
}

/// The part that a link calls `name`, as `/settings?tab=torrents`.
pub fn named(name: &str) -> Option<Section> {
    Some(match name {
        "account" | "app" => Section::Account,
        "appearance" | "ui" | "look" => Section::Appearance,
        "notifications" => Section::Alerts,
        "updates" | "about" => Section::Updates,
        "playback" => Section::Playback,
        "mpv" => Section::Mpv,
        "transcode" => Section::Conversion,
        "discord" => Section::Discord,
        "library" | "downloads" => Section::Library,
        "streaming" | "online" | "anicli" | "online-streaming" => Section::Online,
        "torrents" | "torrent-provider" | "torrent-client" => Section::Torrents,
        "manga" => Section::Manga,
        "extensions" => Section::Extensions,
        "devices" => Section::Devices,
        "network" => Section::Network,
        "desktop" => Section::Desktop,
        "backup" | "data" => Section::Data,
        "logs" => Section::Logs,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_part_is_on_one_page() {
        for part in &PARTS {
            let pages = PAGES
                .iter()
                .filter(|page| page.sections.contains(&part.section));
            assert_eq!(pages.count(), 1, "{}", part.name);
            assert_eq!(Part::of(part.section).name, part.name);
        }
        let count: usize = PAGES.iter().map(|page| page.sections.len()).sum();
        assert_eq!(count, PARTS.len());
    }

    #[test]
    fn links_name_a_part() {
        assert_eq!(named("torrent-client"), Some(Section::Torrents));
        assert_eq!(Page::of(Section::Torrents).name, "Streaming & torrents");
        assert_eq!(named("nothing"), None);
        assert_eq!(PAGES[0].first(), Section::default());
    }
}
