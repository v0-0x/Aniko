//! The small parts every page is made of, as large and in the colors Aniko has
//! them.

mod arrange;
mod buttons;
mod chips;
mod dialog;
mod fields;
mod menus;
mod note;
mod paint;
mod words;

pub use arrange::*;
pub use buttons::*;
pub use chips::*;
pub use dialog::*;
pub use fields::*;
pub use menus::*;
pub use note::*;
pub use paint::*;
pub use words::*;

/// Space between a page's content and the window's edge.
pub const PAGE_MARGIN: f32 = 40.0;
/// How high the bar at the top is. It lies over the pages.
pub const BAR_HEIGHT: f32 = 64.0;
