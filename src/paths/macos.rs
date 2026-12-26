//! Where files go on macOS.

use std::path::PathBuf;

use super::home;

/// Where a program called that keeps its data.
pub fn data(program: &str) -> PathBuf {
    home().join("Library/Application Support").join(program)
}

pub fn cache() -> PathBuf {
    home().join("Library/Caches/Sabiko")
}

pub fn pictures() -> PathBuf {
    home().join("Pictures")
}
