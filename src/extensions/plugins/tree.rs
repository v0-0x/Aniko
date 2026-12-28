//! What a plugin draws, as the tree of components it makes. All of it comes
//! from the plugin: what doesn't make sense is left out.

use serde::Serialize;
use serde_json::{Map, Value};

use super::style::Style;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Node {
    pub part: Part,
    pub style: Style,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Part {
    /// Others in a row, or below each other.
    Group {
        is_row: bool,
        gap: f32,
        items: Vec<Node>,
    },
    Text(String),
    Button {
        label: String,
        intent: Intent,
        look: ButtonLook,
        size: ButtonSize,
        is_disabled: bool,
        is_loading: bool,
        click: String,
    },
    Link {
        items: Vec<Node>,
        url: String,
        click: String,
        /// It's only words, and a line below them.
        is_underlined: bool,
    },
    Picture {
        url: String,
        text: String,
        width: Option<f32>,
        height: Option<f32>,
    },
    Badge(String, Intent),
    Alert {
        title: String,
        text: String,
        intent: Intent,
    },
    /// Something with a hint when the pointer is on it.
    Tooltip(Box<Node>, String),
    Field(Field),
    Modal {
        trigger: Vec<Node>,
        title: String,
        text: String,
        items: Vec<Node>,
        footer: Vec<Node>,
        is_open: bool,
        /// Told when it opens and closes.
        change: String,
    },
    Popover {
        trigger: Vec<Node>,
        items: Vec<Node>,
        is_menu: bool,
    },
    MenuItem {
        item: Vec<Node>,
        is_disabled: bool,
        click: String,
    },
    MenuLabel(String),
    Separator,
    Tabs {
        first: String,
        items: Vec<Node>,
    },
    Tab {
        value: String,
        item: Vec<Node>,
    },
    TabContent {
        value: String,
        items: Vec<Node>,
    },
    /// A web page, of which scripts don't run.
    Html(String),
}

/// What something means, which its colour says.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Intent {
    #[default]
    Plain,
    Primary,
    Good,
    Warning,
    Bad,
    Info,
}

/// How much a button stands out, whatever it means.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ButtonLook {
    Filled,
    /// White on what's dark.
    White,
    Word,
    /// A paler word.
    Quiet,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ButtonSize {
    Small,
    Usual,
    Large,
}

/// Something to type in or choose from.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Field {
    pub kind: FieldKind,
    pub label: String,
    pub placeholder: String,
    /// The plugin's own value of it.
    pub value: Value,
    pub is_disabled: bool,
    /// A switch before its label, rather than at the other end.
    pub is_before: bool,
    /// Its `fieldRef`; may be empty, as may the others.
    pub id: String,
    pub change: String,
    /// Told when Enter is pressed.
    pub enter: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum FieldKind {
    Line,
    Lines,
    Select(Vec<Choice>),
    Radio(Vec<Choice>),
    Checkbox,
    Switch,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Choice {
    pub value: Value,
    pub label: String,
}

/// The properties a plugin gave a component.
struct Props<'a>(&'a Map<String, Value>);

impl Props<'_> {
    fn text(&self, name: &str) -> String {
        self.0.get(name).map(plain).unwrap_or_default()
    }

    fn is(&self, name: &str) -> bool {
        self.0.get(name).is_some_and(is_true)
    }

    fn number(&self, name: &str) -> Option<f32> {
        match self.0.get(name)? {
            Value::String(text) => text.trim_end_matches("px").parse().ok(),
            value => value.as_f64().map(|n| n as f32),
        }
    }

    /// One component, a text, or a list of them.
    fn nodes(&self, name: &str) -> Vec<Node> {
        match self.0.get(name) {
            Some(Value::Array(items)) => items.iter().filter_map(Node::read).collect(),
            Some(item) => Node::read(item).into_iter().collect(),
            None => Vec::new(),
        }
    }

    fn choices(&self) -> Vec<Choice> {
        let options = self.0.get("options").and_then(Value::as_array);
        let choice = |option: &Value| Choice {
            value: option["value"].clone(),
            label: plain(option.get("label").unwrap_or(&option["value"])),
        };
        options.into_iter().flatten().map(choice).collect()
    }

    fn intent(&self) -> Intent {
        let intent = self.text("intent");
        let first = intent.split('-').next().unwrap_or("");
        match first {
            "primary" | "white" => Intent::Primary,
            "success" => Intent::Good,
            "warning" => Intent::Warning,
            "alert" | "danger" => Intent::Bad,
            "info" | "blue" => Intent::Info,
            _ => Intent::Plain,
        }
    }

    fn look(&self) -> ButtonLook {
        let intent = self.text("intent");
        let has = |part| intent.contains(part);
        if intent.starts_with("primary") && !has("subtle") && !has("outline") {
            ButtonLook::Filled
        } else if intent.starts_with("white") {
            ButtonLook::White
        } else if has("link") || has("basic") {
            ButtonLook::Quiet
        } else {
            ButtonLook::Word
        }
    }

    fn size(&self) -> ButtonSize {
        match &*self.text("size") {
            "xs" => ButtonSize::Small,
            "lg" => ButtonSize::Large,
            _ => ButtonSize::Usual,
        }
    }
}

/// A value as it's written.
pub fn plain(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// As JavaScript has it.
pub fn is_true(value: &Value) -> bool {
    match value {
        Value::Bool(is) => *is,
        Value::Null => false,
        Value::Number(n) => n.as_f64() != Some(0.0),
        Value::String(text) => !text.is_empty(),
        _ => true,
    }
}

impl Node {
    pub fn read(value: &Value) -> Option<Self> {
        let text = |text: String| Self {
            part: Part::Text(text),
            style: Style::default(),
        };
        let node = match value {
            Value::String(_) | Value::Number(_) => return Some(text(plain(value))),
            Value::Object(node) => node,
            _ => return None,
        };
        let none = Map::new();
        let props = node.get("props").and_then(Value::as_object);
        let props = props.unwrap_or(&none);
        let kind = node.get("type")?.as_str()?;
        let part = Part::read(kind, &Props(props))?;
        let mut style = Style::read(props);
        style.is_airy = kind == "text";
        Some(Self { part, style })
    }
}

impl Node {
    /// Changes it and everything in it.
    pub fn each(&mut self, change: &mut dyn FnMut(&mut Self)) {
        change(self);
        for node in self.part.inside() {
            node.each(change);
        }
    }
}

impl Part {
    /// What's in it.
    fn inside(&mut self) -> Vec<&mut Node> {
        match self {
            Self::Group { items, .. }
            | Self::Link { items, .. }
            | Self::MenuItem { item: items, .. }
            | Self::Tabs { items, .. }
            | Self::Tab { item: items, .. }
            | Self::TabContent { items, .. } => items.iter_mut().collect(),
            Self::Modal {
                trigger,
                items,
                footer,
                ..
            } => trigger.iter_mut().chain(items).chain(footer).collect(),
            Self::Popover { trigger, items, .. } => trigger.iter_mut().chain(items).collect(),
            Self::Tooltip(node, _) => vec![node],
            Self::Text(_)
            | Self::Button { .. }
            | Self::Picture { .. }
            | Self::Badge(..)
            | Self::Alert { .. }
            | Self::Field(_)
            | Self::MenuLabel(_)
            | Self::Separator
            | Self::Html(_) => Vec::new(),
        }
    }

    fn read(kind: &str, props: &Props<'_>) -> Option<Self> {
        let group = |is_row, gap: f32| Self::Group {
            is_row,
            gap: 4.0 * props.number("gap").unwrap_or(gap),
            items: props.nodes("items"),
        };
        let field = |kind| {
            Self::Field(Field {
                kind,
                label: props.text("label"),
                placeholder: props.text("placeholder"),
                value: props.0.get("value").cloned().unwrap_or_default(),
                is_disabled: props.is("disabled"),
                is_before: props.text("side") == "left",
                id: props.text("fieldRef"),
                change: props.text("onChange"),
                enter: props.text("onSelect"),
            })
        };
        Some(match kind {
            "flex" => group(props.text("direction") != "column", 2.0),
            "stack" => group(false, 2.0),
            "div" | "p" => group(false, 0.0),
            "tabsList" => group(true, 1.0),
            "text" => Self::Text(props.text("text")),
            "span" => match props.text("text") {
                text if text.is_empty() => group(true, 0.0),
                text => Self::Text(text),
            },
            "button" => Self::Button {
                label: props.text("label"),
                intent: props.intent(),
                look: props.look(),
                size: props.size(),
                is_disabled: props.is("disabled"),
                is_loading: props.is("loading"),
                click: props.text("onClick"),
            },
            "a" | "anchor" => Self::Link {
                items: props.nodes(if kind == "a" { "items" } else { "text" }),
                url: props.text("href"),
                click: props.text("onClick"),
                is_underlined: kind == "anchor",
            },
            "img" => Self::Picture {
                url: props.text("src"),
                text: props.text("alt"),
                width: props.number("width"),
                height: props.number("height"),
            },
            "badge" => Self::Badge(props.text("text"), props.intent()),
            "alert" => Self::Alert {
                title: props.text("title"),
                text: props.text("description"),
                intent: props.intent(),
            },
            "tooltip" => Self::Tooltip(
                Box::new(props.nodes("item").into_iter().next()?),
                props.text("text"),
            ),
            "input" if props.is("textarea") => field(FieldKind::Lines),
            "input" => field(FieldKind::Line),
            "select" => field(FieldKind::Select(props.choices())),
            "radioGroup" => field(FieldKind::Radio(props.choices())),
            "checkbox" => field(FieldKind::Checkbox),
            "switch" => field(FieldKind::Switch),
            "modal" => Self::Modal {
                trigger: props.nodes("trigger"),
                title: props.text("title"),
                text: props.text("description"),
                items: props.nodes("items"),
                footer: props.nodes("footer"),
                is_open: props.is("open"),
                change: props.text("onOpenChange"),
            },
            "popover" | "dropdownMenu" => Self::Popover {
                trigger: props.nodes("trigger"),
                items: props.nodes("items"),
                is_menu: kind == "dropdownMenu",
            },
            "dropdownMenuItem" => Self::MenuItem {
                item: props.nodes("item"),
                is_disabled: props.is("disabled"),
                click: props.text("onClick"),
            },
            "dropdownMenuLabel" => Self::MenuLabel(props.text("label")),
            "dropdownMenuSeparator" => Self::Separator,
            "tabs" => Self::Tabs {
                first: props.text("defaultValue"),
                items: props.nodes("items"),
            },
            "tabsTrigger" => Self::Tab {
                value: props.text("value"),
                item: props.nodes("item"),
            },
            "tabsContent" => Self::TabContent {
                value: props.text("value"),
                items: props.nodes("items"),
            },
            "html" => Self::Html(props.text("html")),
            // Its rules are for Seanime's pages.
            "css" => return None,
            _ => group(false, 0.0),
        })
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn part(node: Value) -> Part {
        Node::read(&node).unwrap().part
    }

    #[test]
    fn reads_what_makes_sense() {
        let tree = part(json!({ "type": "flex", "props": { "gap": 3, "items": [
            { "type": "text", "props": { "text": 5 } },
            null,
            false,
            "plain",
            { "type": "css", "props": { "css": "*{}" } },
            { "nothing": "of it" },
        ] } }));
        let Part::Group { is_row, gap, items } = tree else {
            panic!("{tree:?}");
        };
        assert!(is_row && gap == 12.0);
        let texts: Vec<_> = items.into_iter().map(|node| node.part).collect();
        assert_eq!(texts, [Part::Text("5".into()), Part::Text("plain".into())]);
    }

    #[test]
    fn reads_fields() {
        let select = part(json!({ "type": "select", "props": {
            "label": "Which", "value": "b", "fieldRef": "field1",
            "options": [{ "label": "A", "value": "a" }, { "value": 2 }],
        } }));
        let Part::Field(field) = select else {
            panic!("{select:?}");
        };
        assert_eq!((field.value, &*field.id), (json!("b"), "field1"));
        let FieldKind::Select(choices) = field.kind else {
            panic!("{:?}", field.kind);
        };
        let labels: Vec<_> = choices.iter().map(|c| &*c.label).collect();
        assert_eq!(labels, ["A", "2"]);
    }
}
