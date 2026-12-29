//! The programs Sabiko uses of what's on the computer, and how to get those
//! that aren't.

#[cfg_attr(target_os = "android", path = "android.rs")]
#[cfg_attr(target_os = "linux", path = "linux.rs")]
#[cfg_attr(target_os = "macos", path = "macos.rs")]
#[cfg_attr(windows, path = "windows.rs")]
mod system;

mod install;

pub use install::{Installer, Progress, install};

use crate::anicli::AniCli;
use crate::backend::Backend;
use crate::db::Db;
use crate::settings::Settings;
use crate::util::Result;
use crate::util::process::find_program;

pub struct Program {
    pub name: &'static str,
    pub about: &'static str,
    /// Where it says how to install it.
    pub page: &'static str,
}

pub const ANI_CLI: Program = Program {
    name: "ani-cli",
    about: if cfg!(windows) {
        "Sub/dub streaming and downloads. Needs Git Bash"
    } else {
        "Sub/dub streaming and downloads"
    },
    page: "https://github.com/pystardust/ani-cli#install",
};

pub const FFMPEG: Program = Program {
    name: "ffmpeg",
    about: "Episode downloads, and converting video for your other devices",
    page: "https://ffmpeg.org/download.html",
};

pub const MPV: Program = Program {
    name: "mpv",
    about: "External player",
    page: "https://mpv.io/installation/",
};

pub const ALL: [Program; 5] = [
    FFMPEG,
    ANI_CLI,
    MPV,
    Program {
        name: "yt-dlp",
        about: "Faster, more reliable episode downloads",
        page: "https://github.com/yt-dlp/yt-dlp/wiki/Installation",
    },
    Program {
        name: "GitHub CLI",
        about: "Updates from a private repository",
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

/// The names of those the user doesn't want to hear of.
const HIDDEN: &str = "programs-notice-hidden";

fn names<'p>(programs: impl IntoIterator<Item = &'p Program>) -> String {
    let names: Vec<_> = programs.into_iter().map(|p| p.name).collect();
    names.join(",")
}

/// Those without which something can't be watched or downloaded, unless the
/// user hid that.
pub fn missing(backend: &Backend) -> Vec<Program> {
    let settings = backend.settings();
    // Android lets nobody install them.
    if !settings.online_stream.enabled || cfg!(target_os = "android") {
        return Vec::new();
    }
    // Another computer's ani-cli does too.
    let ani_cli = backend.sharing.lacks_ani_cli(backend).then_some(ANI_CLI);
    let ffmpeg = (!FFMPEG.is_installed(&settings)).then_some(FFMPEG);
    let missing: Vec<_> = ani_cli.into_iter().chain(ffmpeg).collect();
    let hidden: String = backend.db.get_kv(HIDDEN).unwrap_or_default();
    if hidden == names(&missing) {
        Vec::new()
    } else {
        missing
    }
}

/// Doesn't say that these are missing again.
pub fn hide<'p>(db: &Db, missing: impl IntoIterator<Item = &'p Program>) -> Result<()> {
    db.set_kv(HIDDEN, &names(missing))
}
