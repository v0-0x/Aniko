//! Where Sabiko keeps its files.

use std::path::{Path, PathBuf};
use std::{env, fs};

/// Sabiko's data folder: `$SABIKO_DATA_DIR`, or the platform's usual place
/// (`~/.local/share/sabiko` on Linux).
pub fn data_dir() -> PathBuf {
    env_dir("SABIKO_DATA_DIR").unwrap_or_else(|| app_data("sabiko", "Sabiko"))
}

/// Downloaded artwork; safe to delete at any time.
pub fn image_cache_dir() -> PathBuf {
    data_dir().join("images")
}

/// What Sabiko can make again, large things among it.
pub fn cache_dir() -> PathBuf {
    env_dir("XDG_CACHE_HOME")
        .unwrap_or_else(|| home().join(".cache"))
        .join("sabiko")
}

/// The database of the Electron Aniko on this computer, if there is one.
pub fn aniko_db() -> Option<PathBuf> {
    let dir = env_dir("ANIKO_DATA_DIR").unwrap_or_else(|| app_data("aniko", "Aniko"));
    Some(dir.join("aniko.db")).filter(|p| p.is_file())
}

pub fn home() -> PathBuf {
    env_dir("HOME")
        .or_else(|| env_dir("USERPROFILE"))
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Where programs keep their settings.
pub fn config_dir() -> PathBuf {
    env_dir("XDG_CONFIG_HOME").unwrap_or_else(|| home().join(".config"))
}

/// Where the user's pictures go.
pub fn pictures_dir() -> PathBuf {
    env_dir("XDG_PICTURES_DIR").unwrap_or_else(|| home().join("Pictures"))
}

/// Creates a folder only this user can read (it holds the AniList token).
pub fn create_private_dir(dir: &Path) -> std::io::Result<()> {
    fs::create_dir_all(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

fn env_dir(name: &str) -> Option<PathBuf> {
    env::var_os(name)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

fn app_data(unix_name: &str, display_name: &str) -> PathBuf {
    if cfg!(target_os = "windows") {
        env_dir("APPDATA").unwrap_or_else(home).join(display_name)
    } else if cfg!(target_os = "macos") {
        home()
            .join("Library/Application Support")
            .join(display_name)
    } else {
        env_dir("XDG_DATA_HOME")
            .unwrap_or_else(|| home().join(".local/share"))
            .join(unix_name)
    }
}
