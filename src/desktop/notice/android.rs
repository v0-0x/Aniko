//! What's new is only told in the page.

use std::convert::Infallible;

pub fn show(_: &str, _: &str, _: impl FnOnce() + Send + 'static) -> Result<(), Infallible> {
    Ok(())
}
