//! Where Aniko keeps its files: in folders called Sabiko, the name this program
//! had before it took the place of the Electron Aniko, whose own folder stays as
//! it was.

use std::path::{Path, PathBuf};
use std::{env, fs};

#[cfg_attr(target_os = "android", path = "android.rs")]
#[cfg_attr(target_os = "linux", path = "linux.rs")]
#[cfg_attr(target_os = "macos", path = "macos.rs")]
#[cfg_attr(windows, path = "windows.rs")]
mod system;

/// Aniko's data folder: `$SABIKO_DATA_DIR`, or the system's usual place
/// (`~/.local/share/sabiko` on Linux, `%APPDATA%\Sabiko` on Windows).
pub fn data_dir() -> PathBuf {
    env_dir("SABIKO_DATA_DIR").unwrap_or_else(|| system::data("Sabiko"))
}

/// Downloaded artwork; safe to delete at any time.
pub fn image_cache_dir() -> PathBuf {
    data_dir().join("images")
}

/// The programs Aniko installed for itself, where there are no packages.
#[cfg(any(windows, target_os = "macos"))]
pub fn programs_dir() -> PathBuf {
    data_dir().join("bin")
}

/// What Aniko can make again, large things among it.
pub fn cache_dir() -> PathBuf {
    system::cache()
}

/// The database of the Electron Aniko on this computer, if there is one.
pub fn aniko_db() -> Option<PathBuf> {
    let dir = env_dir("ANIKO_DATA_DIR").unwrap_or_else(|| system::data("Aniko"));
    Some(dir.join("aniko.db")).filter(|p| p.is_file())
}

pub fn home() -> PathBuf {
    env::home_dir().unwrap_or_else(|| PathBuf::from("."))
}

/// Where the user's pictures go.
pub fn pictures_dir() -> PathBuf {
    system::pictures()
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
