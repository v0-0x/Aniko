//! Starting with the computer.

#[cfg_attr(target_os = "android", path = "android.rs")]
#[cfg_attr(target_os = "linux", path = "linux.rs")]
#[cfg_attr(target_os = "macos", path = "macos.rs")]
#[cfg_attr(windows, path = "windows.rs")]
mod system;

#[cfg(windows)]
pub use system::take_over;

use crate::util::{Error, Result};

pub fn is_on() -> bool {
    system::is_on()
}

pub fn set(on: bool) -> Result<()> {
    system::set(on).map_err(|e| Error(format!("Starting at login couldn't be changed: {e}")))
}
