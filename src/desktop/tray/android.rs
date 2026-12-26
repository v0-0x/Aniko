//! Android has no tray.

use crate::backend::Backend;

pub struct Tray;

impl Tray {
    pub fn show(_: &Backend) -> Option<Self> {
        None
    }
}
