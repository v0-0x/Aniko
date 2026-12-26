//! Where files go in the app, which says so when it starts Sabiko.

use std::path::PathBuf;

use super::{env_dir, home};

/// Where a program called that keeps its data.
pub fn data(program: &str) -> PathBuf {
    home().join(program.to_lowercase())
}

pub fn cache() -> PathBuf {
    env_dir("XDG_CACHE_HOME")
        .unwrap_or_else(|| home().join("cache"))
        .join("sabiko")
}

pub fn pictures() -> PathBuf {
    home().join("pictures")
}
