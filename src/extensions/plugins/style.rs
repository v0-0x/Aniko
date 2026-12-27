//! How a plugin wants something to look: of its CSS, what has a meaning here.
//! What would put it elsewhere on the screen is left out.

use serde::Serialize;
use serde_json::{Map, Value};

/// Lengths are in points.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Style {
    /// Red, green, blue and how much of it is seen.
    pub color: Option<[u8; 4]>,
    pub background: Option<[u8; 4]>,
    pub size: Option<f32>,
    pub is_bold: bool,
    pub is_muted: bool,
    /// Its lines are further apart than those of other text.
    pub is_airy: bool,
    pub width: Option<Length>,
    pub height: Option<f32>,
    /// Then it scrolls.
    pub max_height: Option<f32>,
    pub padding: f32,
    pub radius: Option<f32>,
    pub place: Place,
    pub is_hidden: bool,
    /// The address of a picture behind it.
    pub picture: Option<String>,
    /// Whether what's in it is in a row, or else below each other.
    pub is_row: Option<bool>,
    pub gap: Option<f32>,
    /// Takes the room that's left.
    pub is_growing: bool,
    pub has_border: bool,
    pub space_above: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Length {
    Points(f32),
    /// Of what there is, from 0 to 1.
    Share(f32),
}

/// Where things go when there's room.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Place {
    #[default]
    Start,
    Center,
    End,
    /// The last one at the end.
    Between,
}

impl Style {
    pub fn read(props: &Map<String, Value>) -> Self {
        let mut style = Self::default();
        let classes = props.get("className").and_then(Value::as_str);
        for class in classes.unwrap_or("").split_whitespace() {
            style.add_class(class);
        }
        let rules = props.get("style").and_then(Value::as_object);
        for (name, value) in rules.into_iter().flatten() {
            style.add_rule(name, &super::tree::plain(value));
        }
        style
    }

    /// The classes of Tailwind that plugins use most.
    fn add_class(&mut self, class: &str) {
        match class {
            "text-xs" => self.size = Some(12.0),
            "text-sm" => self.size = Some(14.0),
            "text-base" => self.size = Some(16.0),
            "text-lg" => self.size = Some(18.0),
            "text-xl" => self.size = Some(20.0),
            "text-2xl" => self.size = Some(24.0),
            "text-3xl" => self.size = Some(30.0),
            "font-medium" | "font-semibold" | "font-bold" => self.is_bold = true,
            "text-center" | "justify-center" => self.place = Place::Center,
            "text-right" | "justify-end" => self.place = Place::End,
            "justify-between" => self.place = Place::Between,
            "w-full" => self.width = Some(Length::Share(1.0)),
            "hidden" => self.is_hidden = true,
            "flex" => self.is_row = self.is_row.or(Some(true)),
            "flex-col" => self.is_row = Some(false),
            "flex-1" | "grow" | "flex-grow" => self.is_growing = true,
            "border" => self.has_border = true,
            "rounded-full" => self.radius = Some(100.0),
            "rounded" | "rounded-md" | "rounded-lg" | "rounded-xl" => self.radius = Some(8.0),
            _ => self.add_family(class),
        }
    }

    fn add_family(&mut self, class: &str) {
        // Steps of four points, which is what a number means there.
        let steps = |prefix| {
            let steps: f32 = class.strip_prefix(prefix)?.parse().ok()?;
            Some(steps * 4.0)
        };
        if let Some(padding) = steps("p-") {
            self.padding = padding.min(48.0);
        } else if let Some(gap) = steps("gap-").or_else(|| steps("space-y-")) {
            self.gap = Some(gap);
        } else if let Some(space) = steps("mt-") {
            self.space_above = space.min(48.0);
        } else if let Some(width) = steps("w-") {
            self.width = Some(Length::Points(width));
        } else if let Some(height) = steps("h-") {
            self.height = Some(height);
        } else if let Some(height) = steps("max-h-") {
            self.max_height = Some(height);
        } else if let Some(color) = class.strip_prefix("text-") {
            let name = color.split('-').next().unwrap_or("");
            match name {
                "gray" | "muted" | "[" | "[color:gray]" => self.is_muted = true,
                "red" => self.color = Some([0xf8, 0x71, 0x71, 255]),
                "green" | "emerald" => self.color = Some([0x34, 0xd3, 0x99, 255]),
                "yellow" | "amber" | "orange" => self.color = Some([0xfb, 0xbf, 0x24, 255]),
                "blue" | "sky" => self.color = Some([0x60, 0xa5, 0xfa, 255]),
                "purple" | "indigo" | "brand" => self.color = Some([0xa7, 0x8b, 0xfa, 255]),
                _ => self.is_muted |= color.contains("muted"),
            }
        } else if class.starts_with("opacity-") {
            self.is_muted = true;
        }
    }

    fn add_rule(&mut self, name: &str, value: &str) {
        let name = name.replace('-', "").to_lowercase();
        let value = value.trim();
        match &*name {
            "color" => self.color = color(value),
            "background" | "backgroundcolor" => self.background = color(value),
            "backgroundimage" => self.picture = address(value),
            "fontsize" => self.size = points(value).map(|size| size.clamp(8.0, 40.0)),
            "fontweight" => {
                self.is_bold = value
                    .parse()
                    .map_or(value == "bold", |weight: u32| weight >= 500);
            }
            "opacity" => self.is_muted = value.parse().is_ok_and(|opacity: f32| opacity < 0.9),
            "width" => {
                let share = value.strip_suffix('%').and_then(|n| n.parse().ok());
                let share = share.map(|n: f32| Length::Share((n / 100.0).clamp(0.0, 1.0)));
                self.width = share.or_else(|| points(value).map(Length::Points));
            }
            "height" => self.height = points(value),
            "maxheight" => self.max_height = points(value),
            "padding" => {
                let first = value.split_whitespace().next().unwrap_or("");
                self.padding = points(first).unwrap_or(0.0).clamp(0.0, 48.0);
            }
            "borderradius" => self.radius = points(value).map(|radius| radius.min(100.0)),
            "textalign" | "justifycontent" => {
                self.place = match value {
                    "center" => Place::Center,
                    "right" | "end" | "flex-end" => Place::End,
                    "space-between" => Place::Between,
                    _ => Place::Start,
                };
            }
            "display" => {
                self.is_hidden = value == "none";
                if value == "flex" {
                    self.is_row = self.is_row.or(Some(true));
                }
            }
            "flexdirection" => self.is_row = Some(!value.starts_with("column")),
            "flex" | "flexgrow" => self.is_growing = !value.starts_with(['0', 'n']),
            "gap" => self.gap = points(value),
            "border" => self.has_border = !matches!(value, "none" | "0"),
            "margintop" => self.space_above = points(value).unwrap_or(0.0).min(48.0),
            _ => {}
        }
    }
}

/// A length that doesn't depend on what's around it.
pub fn points(text: &str) -> Option<f32> {
    let (number, unit) = match text.find(|c: char| c.is_ascii_alphabetic() || c == '%') {
        Some(at) => (&text[..at], &text[at..]),
        None => (text, ""),
    };
    let number: f32 = number.trim().parse().ok()?;
    let points = match unit {
        "" | "px" => number,
        "rem" | "em" => number * 16.0,
        _ => return None,
    };
    points.is_finite().then(|| points.clamp(0.0, 4000.0))
}

/// The address in a `url(…)`.
fn address(text: &str) -> Option<String> {
    let inner = text.strip_prefix("url(")?.split(')').next()?;
    let address = inner.trim_matches(['"', '\'', ' ']);
    (!address.is_empty()).then(|| address.to_owned())
}

fn color(text: &str) -> Option<[u8; 4]> {
    if let Some(hex) = text.strip_prefix('#') {
        let digits: Option<Vec<u8>> = hex
            .chars()
            .map(|c| c.to_digit(16).map(|digit| digit as u8))
            .collect();
        return match digits?[..] {
            [r, g, b] => Some([r * 17, g * 17, b * 17, 255]),
            [r, g, b, a] => Some([r * 17, g * 17, b * 17, a * 17]),
            [r, s, g, h, b, c] => Some([r * 16 + s, g * 16 + h, b * 16 + c, 255]),
            [r, s, g, h, b, c, a, d] => Some([r * 16 + s, g * 16 + h, b * 16 + c, a * 16 + d]),
            _ => None,
        };
    }
    if let Some(numbers) = text.strip_prefix("rgb") {
        let numbers = numbers.trim_start_matches('a').trim_matches(['(', ')']);
        let numbers = numbers.split([',', ' ', '/']).filter(|n| !n.is_empty());
        let numbers: Vec<f32> = numbers.map(|n| n.parse().ok()).collect::<Option<_>>()?;
        let alpha = numbers.get(3).copied().unwrap_or(1.0);
        return match numbers[..] {
            [r, g, b, ..] => Some([r as u8, g as u8, b as u8, (alpha * 255.0) as u8]),
            _ => None,
        };
    }
    Some(match text {
        "white" => [255, 255, 255, 255],
        "black" => [0, 0, 0, 255],
        "red" => [0xef, 0x44, 0x44, 255],
        "green" => [0x22, 0xc5, 0x5e, 255],
        "blue" => [0x3b, 0x82, 0xf6, 255],
        "orange" => [0xf9, 0x73, 0x16, 255],
        "yellow" => [0xea, 0xb3, 0x08, 255],
        "gray" | "grey" => [0x80, 0x80, 0x80, 255],
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn style(props: &Value) -> Style {
        Style::read(props.as_object().unwrap())
    }

    #[test]
    fn reads_css() {
        let read = style(
            &json!({ "className": "text-lg p-4 text-gray-400 fixed", "style": {
            "backgroundColor": "rgba(255, 0, 10, 0.5)", "color": "#fa0", "font-size": "2rem",
            "width": "50%", "maxHeight": 200, "position": "fixed", "justifyContent": "space-between",
        } }),
        );
        assert_eq!(read.background, Some([255, 0, 10, 127]));
        assert_eq!(read.color, Some([255, 170, 0, 255]));
        assert_eq!((read.size, read.padding), (Some(32.0), 16.0));
        assert_eq!(read.width, Some(Length::Share(0.5)));
        assert_eq!(read.max_height, Some(200.0));
        assert_eq!(read.place, Place::Between);
        assert!(read.is_muted);
        let button = style(&json!({ "className": "h-10 w-10 flex-col flex", "style": {
            "backgroundImage": "url('https://a.example/i.png')", "flex": "1 1 0",
        } }));
        assert_eq!(button.picture.as_deref(), Some("https://a.example/i.png"));
        assert_eq!((button.height, button.is_row), (Some(40.0), Some(false)));
        assert!(button.is_growing);
    }

    #[test]
    fn leaves_out_what_makes_no_sense() {
        assert_eq!(points("calc(100vh - 1px)"), None);
        assert_eq!(points("-5px"), Some(0.0));
        assert_eq!(points("26rem"), Some(416.0));
        assert_eq!(color("var(--x)"), None);
        assert_eq!(color("#ggg"), None);
    }
}
