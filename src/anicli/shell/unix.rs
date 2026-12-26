//! How the script is found and run where scripts are programs.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::util::Result;
use crate::util::process::{command, find_program};

pub fn find(name: &str) -> Option<PathBuf> {
    find_program(name)
}

/// What runs the script.
pub fn run(script: &Path) -> Result<Command> {
    Ok(command(script))
}
