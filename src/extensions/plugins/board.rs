//! What a plugin shows now, and what it asks the window for.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use serde_json::Value;

use super::style::points;
use super::tree::{Node, is_true, plain};

/// More than this isn't what a tray needs.
const MAX_STATE: usize = 8 << 20;

/// Everything a plugin shows.
#[derive(Debug, Default, PartialEq)]
pub struct Shown {
    pub trays: Vec<Tray>,
    pub buttons: Vec<Button>,
    pub pages: Vec<WebPage>,
    /// Dialogs that are open, by their ids.
    pub modals: Vec<(String, Node)>,
}

/// An icon in the bar.
#[derive(Debug, PartialEq)]
pub struct Tray {
    pub id: String,
    pub icon: String,
    pub hint: String,
    /// Whether something opens below it.
    pub has_content: bool,
    pub width: f32,
    pub min_height: f32,
    /// What's written on it.
    pub badge: String,
    pub tree: Option<Node>,
}

/// Something to press on the page of an anime or manga.
#[derive(Debug, PartialEq)]
pub struct Button {
    pub id: String,
    pub place: String,
    /// "anime" or "manga", when it's not for both.
    pub only_for: String,
    pub label: String,
    pub hint: String,
    pub is_disabled: bool,
    pub is_loading: bool,
}

/// A web page of the plugin's own.
#[derive(Debug, PartialEq)]
pub struct WebPage {
    pub id: String,
    /// The part of Seanime's pages it's shown in.
    pub slot: String,
    /// What it's called in the bar, when it's a page of its own there.
    pub in_bar: Option<String>,
    pub height: f32,
    pub max_width: Option<f32>,
    pub is_hidden: bool,
    pub html: Arc<str>,
}

impl Shown {
    fn read(state: &Value) -> Self {
        fn each<T>(list: &Value, read: impl Fn(&Value) -> T) -> Vec<T> {
            list.as_array().into_iter().flatten().map(read).collect()
        }
        let text = |of: &Value, name: &str| plain(&of[name]);
        let length = |of: &Value, name: &str| points(&plain(&of[name]));
        let tray = |tray: &Value| {
            let badge = &tray["badge"]["number"];
            Tray {
                id: text(tray, "id"),
                icon: text(tray, "icon"),
                hint: text(tray, "tooltip"),
                has_content: is_true(&tray["hasContent"]),
                width: length(tray, "width").unwrap_or(416.0),
                min_height: length(tray, "minHeight").unwrap_or(0.0),
                badge: if is_true(badge) {
                    plain(badge)
                } else {
                    String::new()
                },
                tree: Node::read(&tray["tree"]),
            }
        };
        let button = |button: &Value| Button {
            id: text(button, "id"),
            place: text(button, "kind"),
            only_for: text(button, "for"),
            label: text(button, "label"),
            hint: text(button, "tooltipText"),
            is_disabled: is_true(&button["disabled"]),
            is_loading: is_true(&button["loading"]),
        };
        let page = |page: &Value| {
            let usual = if is_true(&page["autoHeight"]) {
                560.0
            } else {
                420.0
            };
            let height = length(page, "height").unwrap_or(usual);
            let most = length(page, "maxHeight").unwrap_or(f32::INFINITY);
            let in_bar = &page["sidebar"];
            WebPage {
                id: text(page, "id"),
                slot: text(page, "slot"),
                in_bar: is_true(in_bar).then(|| text(in_bar, "label")),
                height: height.min(most).max(40.0),
                max_width: length(page, "maxWidth"),
                is_hidden: is_true(&page["hidden"]),
                html: text(page, "html").into(),
            }
        };
        let modal = |modal: &Value| Some((text(modal, "id"), Node::read(&modal["tree"])?));
        Self {
            modals: each(&state["modals"], modal)
                .into_iter()
                .flatten()
                .collect(),
            trays: each(&state["trays"], tray),
            buttons: each(&state["actions"], button),
            pages: each(&state["webviews"], page),
        }
    }

    #[cfg(test)]
    pub fn summary(&self) -> String {
        let drawn = self.trays.iter().filter(|tray| tray.tree.is_some()).count();
        let (trays, buttons, pages) = (self.trays.len(), self.buttons.len(), self.pages.len());
        format!("{drawn} of {trays} trays drawn, {buttons} buttons, {pages} pages")
    }

    pub fn page(&self, id: &str) -> Option<&WebPage> {
        self.pages.iter().find(|page| page.id == id)
    }
}

/// Something a plugin asks the window for.
#[derive(Debug, Clone, PartialEq)]
pub enum Wish {
    /// Open one of its trays, or close it.
    Tray(String, bool),
    /// Go to one of Seanime's paths.
    Go {
        path: String,
        query: Value,
    },
    /// Load the page that's open anew.
    Reload,
    OpenUrl(String),
    Copy(String),
}

impl Wish {
    pub fn read(kind: &str, value: Value) -> Option<Self> {
        Some(match kind {
            "tray-open" => Self::Tray(plain(&value), true),
            "tray-close" => Self::Tray(plain(&value), false),
            "navigate" => Self::Go {
                path: plain(&value["path"]),
                query: value["searchParams"].clone(),
            },
            "reload" => Self::Reload,
            "open-url" => {
                let url = plain(&value);
                let is_web = url.starts_with("https://") || url.starts_with("http://");
                return is_web.then_some(Self::OpenUrl(url));
            }
            "clipboard" => Self::Copy(plain(&value)),
            _ => return None,
        })
    }
}

/// What a plugin sends one of its web pages.
#[derive(Debug, Clone, PartialEq)]
pub struct Message {
    pub page: String,
    pub name: String,
    pub payload: Value,
}

#[derive(Default)]
struct Inside {
    /// What `shown` was made from.
    state: String,
    shown: Arc<Shown>,
    wishes: Vec<Wish>,
    messages: Vec<Message>,
}

/// Where a plugin puts what it shows, and the window looks.
#[derive(Default)]
pub struct Board(Mutex<Inside>);

impl Board {
    /// So that a plugin can't fill the memory when nobody looks.
    const MOST: usize = 200;

    fn lock(&self) -> MutexGuard<'_, Inside> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn shown(&self) -> Arc<Shown> {
        Arc::clone(&self.lock().shown)
    }

    /// Puts up what a plugin shows now. Says whether that's something else
    /// than before.
    pub fn show(&self, state: String) -> Result<bool, String> {
        if self.lock().state == state {
            return Ok(false);
        }
        if state.len() > MAX_STATE {
            return Err("what the plugin shows is too much".to_owned());
        }
        let shown = serde_json::from_str(&state).map_err(|e| e.to_string())?;
        let shown = Arc::new(Shown::read(&shown));
        let mut inside = self.lock();
        inside.state = state;
        inside.shown = shown;
        Ok(true)
    }

    pub fn wish(&self, wish: Wish) {
        let mut inside = self.lock();
        if inside.wishes.len() < Self::MOST {
            inside.wishes.push(wish);
        }
    }

    pub fn take_wishes(&self) -> Vec<Wish> {
        std::mem::take(&mut self.lock().wishes)
    }

    pub fn send(&self, message: Message) {
        let mut inside = self.lock();
        if inside.messages.len() < Self::MOST {
            inside.messages.push(message);
        }
    }

    /// What was sent since it was last asked for.
    pub fn take_messages(&self) -> Vec<Message> {
        std::mem::take(&mut self.lock().messages)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shows_what_changed() {
        let board = Board::default();
        let state = r#"{
            "trays": [{ "id": "tray1", "hasContent": true, "width": "20rem", "badge": { "number": 3 },
                        "tree": { "type": "text", "props": { "text": "Hi" } } }],
            "actions": [{ "id": "action1", "kind": "anime-page-button", "label": "Do", "loading": true }],
            "webviews": [{ "id": "webview1", "slot": "screen", "height": "300px", "hidden": false,
                           "sidebar": { "label": "Mine" }, "html": "<p>Hi" }]
        }"#;
        assert_eq!(board.show(state.to_owned()), Ok(true));
        assert_eq!(board.show(state.to_owned()), Ok(false));
        let shown = board.shown();
        let tray = &shown.trays[0];
        assert_eq!((tray.width, &*tray.badge), (320.0, "3"));
        assert!(tray.tree.is_some() && shown.buttons[0].is_loading);
        let page = shown.page("webview1").unwrap();
        assert_eq!((page.height, page.in_bar.as_deref()), (300.0, Some("Mine")));
        assert!(board.show("{".to_owned()).is_err());
        assert_eq!(board.shown(), shown);
    }

    #[test]
    fn only_opens_websites() {
        let open = |url: &str| Wish::read("open-url", url.into());
        assert!(open("https://a.example/").is_some());
        assert!(open("file:///etc/passwd").is_none() && open("steam://run/1").is_none());
    }
}
