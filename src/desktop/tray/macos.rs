//! The Dock has Sabiko's icon also while there's no window, and a click on it
//! opens one: there's no need for another one in the menu bar.

use crate::backend::Backend;

pub struct Tray;

impl Tray {
    pub fn show(_: &Backend) -> Option<Self> {
        None
    }
}
