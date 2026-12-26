//! The programs Sabiko uses of what's on the computer, and how to get those
//! that aren't.

#[cfg_attr(target_os = "linux", path = "linux.rs")]
#[cfg_attr(target_os = "macos", path = "macos.rs")]
#[cfg_attr(windows, path = "windows.rs")]
mod system;

mod install;

pub use install::{Installer, Progress, install};

use crate::anicli::AniCli;
use crate::settings::Settings;
use crate::util::process::find_program;

pub struct Program {
    pub name: &'static str,
    pub about: &'static str,
    /// Where it says how to install it.
    pub page: &'static str,
}

pub const ANI_CLI: Program = Program {
    name: "ani-cli",
    about: "Watching and downloading from its sites.",
    page: "https://github.com/pystardust/ani-cli#install",
};

pub const FFMPEG: Program = Program {
    name: "ffmpeg",
    about: "Downloads where yt-dlp isn't there, and telling which files have a dub.",
    page: "https://ffmpeg.org/download.html",
};

pub const ALL: [Program; 5] = [
    ANI_CLI,
    Program {
        name: "yt-dlp",
        about: "Faster downloads.",
        page: "https://github.com/yt-dlp/yt-dlp/wiki/Installation",
    },
    FFMPEG,
    Program {
        name: "mpv",
        about: "Playing in a window of its own.",
        page: "https://mpv.io/installation/",
    },
    Program {
        name: "GitHub CLI",
        about: "Updates from a private repository.",
        page: "https://cli.github.com/",
    },
];

impl Program {
    pub fn is_installed(&self, settings: &Settings) -> bool {
        let command = match self.name {
            "ani-cli" => return AniCli::is_installed(&settings.ani_cli),
            "mpv" => &settings.mpv.path,
            "GitHub CLI" => "gh",
            name => name,
        };
        find_program(command).is_some()
    }

    /// Whether Sabiko can install it here.
    pub fn can_install(&self) -> bool {
        install::can_install(self.name)
    }

    /// What installs it here, if this system's packages have it.
    pub fn install_command(&self) -> Option<String> {
        system::install_command(self.name)
    }
}
