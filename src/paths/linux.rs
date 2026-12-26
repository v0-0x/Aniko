//! Where files go on Linux.

use std::path::PathBuf;

use super::{env_dir, home};

/// Where a program called that keeps its data.
pub fn data(program: &str) -> PathBuf {
    env_dir("XDG_DATA_HOME")
        .unwrap_or_else(|| home().join(".local/share"))
        .join(program.to_lowercase())
}

pub fn cache() -> PathBuf {
    env_dir("XDG_CACHE_HOME")
        .unwrap_or_else(|| home().join(".cache"))
        .join("sabiko")
}

pub fn pictures() -> PathBuf {
    env_dir("XDG_PICTURES_DIR").unwrap_or_else(|| home().join("Pictures"))
}
