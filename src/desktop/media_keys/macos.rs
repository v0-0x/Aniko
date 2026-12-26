//! macOS isn't told what plays yet.

use std::sync::Arc;

use super::{Changes, Shared};

pub struct Remote;

impl Remote {
    pub fn start(_: &Arc<Shared>) -> std::io::Result<Self> {
        Ok(Self)
    }

    /// Says what changed.
    pub fn announce(&self, _: Changes) -> std::io::Result<()> {
        Ok(())
    }
}
