//! Notices drives coming and going, without touching any: one that sleeps goes
//! on sleeping.

#[cfg_attr(any(target_os = "linux", target_os = "android"), path = "linux.rs")]
#[cfg_attr(target_os = "macos", path = "macos.rs")]
#[cfg_attr(windows, path = "windows.rs")]
mod system;

use std::collections::HashSet;
use std::path::PathBuf;

use crate::util::Result;

/// The drives that are there.
pub struct Drives {
    system: system::Drives,
    /// Where each begins, with what tells it from one that's there later.
    known: HashSet<(PathBuf, String)>,
}

impl Drives {
    pub fn now() -> Result<Self> {
        let mut system = system::Drives::new()?;
        let known = system.list()?;
        Ok(Self { system, known })
    }

    /// Waits until one may have come or gone, and says where those that came
    /// begin. It can also have been none.
    pub fn wait(&mut self) -> Result<Vec<PathBuf>> {
        self.system.wait()?;
        let now = self.system.list()?;
        let came = now.difference(&self.known).map(|(place, _)| place.clone());
        let came = came.collect();
        self.known = now;
        Ok(came)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_where_drives_begin() {
        let drives = Drives::now().unwrap();
        assert!(!drives.known.is_empty());
        assert!(drives.known.iter().all(|(place, _)| place.is_absolute()));
    }
}
