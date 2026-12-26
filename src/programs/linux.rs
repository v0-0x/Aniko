//! What installs programs on Linux: its packages.

use std::sync::LazyLock;

use crate::util::process::find_program;

pub fn install_command(program: &str) -> Option<String> {
    let tool = (*PACKAGE_TOOL)?;
    let package = match (program, tool) {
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

/// What this system's packages are installed with.
static PACKAGE_TOOL: LazyLock<Option<&'static str>> = LazyLock::new(|| {
    let mut known = ["paru", "yay", "pacman", "apt", "dnf", "brew"].into_iter();
    known.find(|tool| find_program(tool).is_some())
});
