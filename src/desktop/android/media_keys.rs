//! The app hears the keys itself, and tells its page.

use std::sync::Arc;

use crate::desktop::{Request, Window};
use crate::player::outside::Outside;

pub struct MediaKeys;

impl MediaKeys {
    pub fn new(_: Window, _: Arc<Outside>, _: impl Fn(Request) + Send + Sync + 'static) -> Self {
        Self
    }
}
