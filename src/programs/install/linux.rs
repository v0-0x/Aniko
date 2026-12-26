//! Linux has packages for that, and Android has no programs.

use crate::backend::Backend;
use crate::util::{Error, Result};

pub fn can_install(_: &str) -> bool {
    false
}

pub fn install(_: &Backend, program: &'static str) -> Result<()> {
    Err(Error(format!("{program} comes as a package.")))
}
