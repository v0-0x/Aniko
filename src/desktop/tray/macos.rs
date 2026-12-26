//! The icon in the menu bar isn't there yet: `native::show` makes it, but has
//! to be called on the main thread, which has to handle events also while
//! there's no window.

use crate::backend::Backend;

/// The icon, there as long as this lives.
pub struct Tray;

impl Tray {
    pub fn show(_: &Backend) -> Option<Self> {
        None
    }
}
