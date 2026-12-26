//! Programs aren't installed from inside Sabiko on macOS yet: what's in
//! `download` is for that.

use super::download::Work;
use crate::backend::Backend;
use crate::util::{Error, Result};

pub fn can_install(_: &str) -> bool {
    false
}

pub fn install(backend: &Backend, program: &'static str) -> Result<()> {
    Work::new(backend, program)?;
    Err(Error(format!(
        "{program} can't be installed from here yet."
    )))
}
