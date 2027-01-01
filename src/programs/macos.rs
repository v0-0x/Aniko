//! What installs programs on macOS: Homebrew.

use crate::util::process::find_program;

pub fn install_command(program: &str) -> Option<String> {
    find_program("brew")?;
    let package = if program == "GitHub CLI" {
        "gh"
    } else {
        program
    };
    Some(format!("brew install {package}"))
}
