//! Small helpers shared across the app.

#[cfg(not(target_os = "linux"))]
pub mod checksum;
pub mod files;
pub mod format;
pub mod http;
#[cfg(target_os = "android")]
mod interfaces;
pub mod log;
#[cfg(target_os = "macos")]
pub mod macos;
pub mod picture;
pub mod process;
pub mod socket;
pub mod text;
pub mod trust;
#[cfg(windows)]
pub mod windows;

use std::time::{SystemTime, UNIX_EPOCH};

pub type Result<T, E = Error> = std::result::Result<T, E>;

/// The app-wide error for everything that ends up as a message to the user.
/// Modules whose callers need to tell failures apart have their own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error(pub String);

impl Error {
    pub fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

impl From<rusqlite::Error> for Error {
    fn from(e: rusqlite::Error) -> Self {
        Self(format!("database: {e}"))
    }
}

impl From<ureq::Error> for Error {
    fn from(e: ureq::Error) -> Self {
        match e {
            ureq::Error::Other(e) => Self(e.to_string()),
            ureq::Error::Io(e) => Self(e.to_string()),
            e => Self(e.to_string()),
        }
    }
}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Self(e.to_string())
    }
}

/// Seconds since the Unix epoch.
pub fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}
