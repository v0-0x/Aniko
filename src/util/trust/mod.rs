//! Whom to believe that they're the site they say they are.

#[cfg_attr(target_os = "android", path = "android.rs")]
#[cfg_attr(not(target_os = "android"), path = "desktop.rs")]
mod system;

pub use system::{certificates, roots};
