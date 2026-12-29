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
mod steps;
mod words;

pub use arrange::*;
pub use buttons::*;
pub use chips::*;
pub use dialog::*;
pub use fields::*;
pub use menus::*;
pub use note::*;
pub use paint::*;
pub use steps::*;
pub use words::*;

/// Space between a page's content and the window's edge.
pub const PAGE_MARGIN: f32 = 40.0;
/// The same in this window: a small one has less.
pub fn page_margin(ctx: &egui::Context) -> f32 {
    match ctx.content_rect().width() {
        1280.0.. => PAGE_MARGIN,
        768.0.. => 32.0,
        _ => 24.0,
    }
}
/// How high the bar at the top is. It lies over the pages.
pub const BAR_HEIGHT: f32 = 64.0;
