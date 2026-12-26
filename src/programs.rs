//! The programs Sabiko uses of what's on the computer, and how to get those
//! that aren't.

use std::sync::LazyLock;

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
            "ani-cli" => &settings.ani_cli.path,
            "mpv" => &settings.mpv.path,
            "GitHub CLI" => "gh",
            name => name,
        };
        find_program(command).is_some()
    }

    /// What installs it here, if this system's packages have it.
    pub fn install_command(&self) -> Option<String> {
        let tool = (*PACKAGE_TOOL)?;
        let package = match (self.name, tool) {
            ("GitHub CLI", "pacman" | "paru" | "yay") => "github-cli",
            ("GitHub CLI", _) => "gh",
            ("ffmpeg", "dnf") => "ffmpeg-free",
            (name, _) => name,
        };
        Some(match (package, tool) {
            // It's in the AUR.
            ("ani-cli", "pacman") => return None,
            ("ani-cli", "dnf") => {
                "sudo dnf copr enable derisis13/ani-cli && sudo dnf install ani-cli".to_owned()
            }
            (_, "pacman") => format!("sudo pacman -S {package}"),
            (_, "paru" | "yay") => format!("{tool} -S {package}"),
            (_, "brew") => format!("brew install {package}"),
            _ => format!("sudo {tool} install {package}"),
        })
    }
}

/// The names of those the user doesn't want to hear of.
const HIDDEN: &str = "programs-notice-hidden";

fn names(programs: &[Program]) -> String {
    let names: Vec<_> = programs.iter().map(|p| p.name).collect();
    names.join(",")
}

/// Those without which something can't be watched or downloaded, unless the
/// user hid that.
pub fn missing(backend: &Backend) -> Vec<Program> {
    let settings = backend.settings();
    if !settings.online_stream.enabled {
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
pub fn hide(db: &Db, missing: &[Program]) -> Result<()> {
    db.set_kv(HIDDEN, &names(missing))
}

/// What this system's packages are installed with.
static PACKAGE_TOOL: LazyLock<Option<&'static str>> = LazyLock::new(|| {
    let mut known = ["paru", "yay", "pacman", "apt", "dnf", "brew"].into_iter();
    known.find(|tool| find_program(tool).is_some())
});
