//! Plugins: extensions that run all the time, and add something to the
//! window. They're made for Seanime, and get what of its API makes sense here.

mod board;
mod gate;
mod host;
mod style;
#[cfg(test)]
mod tests;
mod tree;

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub use self::board::{Board, Button, Message, Shown, Tray, WebPage, Wish, changes, count_change};
pub use self::gate::Gate;
pub use self::host::{Host, collection};
pub use self::style::{Length, Place, Style};
pub use self::tree::{
    ButtonLook, ButtonSize, Field, FieldKind, Intent, Node, Part, is_true, plain,
};
use super::runtime::Runtime;
use crate::db::to_json;

pub const PRELUDE: &str = include_str!("plugin.js");

/// One that runs.
pub struct Plugin {
    pub id: String,
    pub name: String,
    pub icon: String,
    /// Whether it may know the user's lists.
    pub reads_lists: bool,
    pub runtime: Arc<Runtime>,
    pub board: Arc<Board>,
}

/// Something that happened in what a plugin shows.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Event {
    Handler {
        name: String,
        payload: Value,
    },
    /// Something was typed or chosen.
    Field {
        field: String,
        value: Value,
        /// Told of it too.
        handler: String,
    },
    TrayOpened {
        id: String,
    },
    TrayClosed {
        id: String,
    },
    TrayClicked {
        id: String,
    },
    /// One of its buttons was pressed on the page of an anime or manga.
    Action {
        id: String,
        media: Value,
    },
    PageLoaded {
        id: String,
    },
    PageClosed {
        id: String,
    },
    PageSent {
        id: String,
        name: String,
        payload: Value,
    },
    /// Another page was opened, by its path in Seanime.
    #[serde(rename_all = "camelCase")]
    Navigated {
        pathname: String,
        search_params: Value,
    },
}

impl Plugin {
    /// Tells it what happened in the window.
    pub fn send(&self, event: &Event) {
        self.board.used(false);
        self.runtime.event(to_json(event));
    }

    /// The same, of what happened in a browser.
    pub fn send_from_browser(&self, event: &Event) {
        self.board.used(true);
        self.runtime.event(to_json(event));
    }

    /// Runs what the plugin has for when something happened to the user's
    /// lists, when it may know them.
    pub fn hook(&self, name: &'static str, about: &Value) {
        if self.reads_lists {
            self.runtime.hook(name, about.to_string());
        }
    }

    /// Gives it the user's anime, for which plugins wait.
    pub fn tell_lists(&self, lists: &Value) {
        let about = json!({ "animeCollection": lists });
        self.hook("onGetAnimeCollection", &about);
        self.hook("onGetRawAnimeCollection", &about);
    }
}
