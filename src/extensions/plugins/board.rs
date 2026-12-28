//! What a plugin shows now, and what it asks the window for.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::Value;

use super::gate::Gate;
use super::style::points;
use super::tree::{Node, is_true, plain};

/// More than this isn't what a tray needs.
const MAX_STATE: usize = 8 << 20;

/// Counts what changed of all plugins, for the page in browsers.
static CHANGES: AtomicU64 = AtomicU64::new(0);

/// How many changes there were until now.
pub fn changes() -> u64 {
    CHANGES.load(Ordering::Acquire)
}

pub fn count_change() -> u64 {
    CHANGES.fetch_add(1, Ordering::AcqRel) + 1
}

/// Everything a plugin shows.
#[derive(Debug, Default, PartialEq, Serialize)]
pub struct Shown {
    pub trays: Vec<Tray>,
    pub buttons: Vec<Button>,
    pub pages: Vec<WebPage>,
    /// Dialogs that are open, by their ids.
    pub modals: Vec<(String, Node)>,
}

/// An icon in the bar.
#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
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
#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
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
#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WebPage {
    pub id: String,
    /// The part of Seanime's pages it's shown in.
    pub slot: String,
    /// What it's called in the bar, when it's a page of its own there.
    pub in_bar: Option<String>,
    pub height: f32,
    pub max_width: Option<f32>,
    pub is_hidden: bool,
    /// Browsers ask for it on its own.
    #[serde(skip)]
    pub html: Arc<str>,
}

impl Shown {
    /// Keeps to where the plugin may lead.
    fn clean(&mut self, gate: &Gate) {
        for tray in &mut self.trays {
            gate.clean_picture(&mut tray.icon);
        }
        let trees = self.trays.iter_mut().filter_map(|tray| tray.tree.as_mut());
        let modals = self.modals.iter_mut().map(|(_, tree)| tree);
        trees.chain(modals).for_each(|tree| gate.clean(tree));
        for page in &mut self.pages {
            page.html = gate.guarded(&page.html).into();
        }
    }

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
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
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
    /// The site it's to open, if it is.
    pub fn site(&self) -> Option<&str> {
        match self {
            Self::OpenUrl(url) => Some(url),
            Self::Go { path, .. } => path.starts_with("http").then_some(path),
            _ => None,
        }
    }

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
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Message {
    pub page: String,
    pub name: String,
    pub payload: Value,
}

/// The same for browsers, of which there may be several.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Said {
    Wish(Wish),
    Message(Message),
    #[serde(rename_all = "camelCase")]
    Toast {
        text: String,
        is_bad: bool,
    },
}

#[derive(Default)]
struct Inside {
    /// What `shown` was made from.
    state: String,
    shown: Arc<Shown>,
    wishes: Vec<Wish>,
    messages: Vec<Message>,
    /// The last of both, with the number of the change that each was.
    said: VecDeque<(u64, Said)>,
    /// When something was last done in a browser, and not in the window since.
    used_in_browser: Option<Instant>,
}

impl Inside {
    fn say(&mut self, said: Said) {
        if self.said.len() == Board::MOST {
            self.said.pop_front();
        }
        self.said.push_back((count_change(), said));
    }

    fn is_for_window(&self) -> bool {
        self.used_in_browser
            .is_none_or(|at| at.elapsed() > Board::ANSWERS_WITHIN)
    }
}

/// Where a plugin puts what it shows, and the window looks.
#[derive(Default)]
pub struct Board {
    /// Where that may lead.
    pub gate: Gate,
    inside: Mutex<Inside>,
}

impl Board {
    pub fn new(gate: Gate) -> Self {
        Self {
            gate,
            inside: Mutex::default(),
        }
    }

    /// So that a plugin can't fill the memory when nobody looks.
    const MOST: usize = 200;
    /// What a plugin wants this long after something was done with it is
    /// taken to come of that.
    const ANSWERS_WITHIN: Duration = Duration::from_secs(10);

    fn lock(&self) -> MutexGuard<'_, Inside> {
        self.inside.lock().unwrap_or_else(PoisonError::into_inner)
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
        let mut shown = Shown::read(&shown);
        shown.clean(&self.gate);
        let shown = Arc::new(shown);
        let mut inside = self.lock();
        inside.state = state;
        inside.shown = shown;
        count_change();
        Ok(true)
    }

    pub fn wish(&self, wish: Wish) {
        let mut inside = self.lock();
        inside.say(Said::Wish(wish.clone()));
        if inside.is_for_window() && inside.wishes.len() < Self::MOST {
            inside.wishes.push(wish);
        }
    }

    pub fn take_wishes(&self) -> Vec<Wish> {
        std::mem::take(&mut self.lock().wishes)
    }

    pub fn send(&self, message: Message) {
        let mut inside = self.lock();
        inside.say(Said::Message(message.clone()));
        if inside.messages.len() < Self::MOST {
            inside.messages.push(message);
        }
    }

    /// Says something for a moment, in a browser if the plugin was just used
    /// there. Tells whether it's for the window instead.
    pub fn toast(&self, text: &str, is_bad: bool) -> bool {
        let mut inside = self.lock();
        let is_for_window = inside.is_for_window();
        if !is_for_window {
            let text = text.to_owned();
            inside.say(Said::Toast { text, is_bad });
        }
        is_for_window
    }

    /// Notes where the plugin was used: what it then wants is for there.
    pub fn used(&self, in_browser: bool) {
        self.lock().used_in_browser = in_browser.then(Instant::now);
    }

    /// What was said after one change, until another.
    pub fn said(&self, after: u64, until: u64) -> Vec<Said> {
        let inside = self.lock();
        let said = inside.said.iter();
        let said = said.filter(|(at, _)| *at > after && *at <= until);
        said.map(|(_, said)| said.clone()).collect()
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
    fn answers_where_it_was_used() {
        let board = Board::default();
        let start = changes();
        board.wish(Wish::Reload);
        let first = changes();
        board.used(true);
        board.wish(Wish::Copy("a".to_owned()));
        assert_eq!(board.take_wishes(), [Wish::Reload]);
        assert_eq!(board.said(start, first), [Said::Wish(Wish::Reload)]);
        assert_eq!(board.said(start, changes()).len(), 2);
        assert!(!board.toast("Hi", false));
        assert_eq!(board.said(start, changes()).len(), 3);
        board.used(false);
        assert!(board.toast("Hi", false));
        board.wish(Wish::Reload);
        assert_eq!(board.take_wishes(), [Wish::Reload]);
    }

    #[test]
    fn only_opens_websites() {
        let open = |url: &str| Wish::read("open-url", url.into());
        assert!(open("https://a.example/").is_some());
        assert!(open("file:///etc/passwd").is_none() && open("steam://run/1").is_none());
    }
}
