//! How a hub's computer does, as its page shows it.

use serde::Serialize;

use super::hub::{Disk, Status};
use crate::util::format::{count, duration, file_size};

/// One thing to know: its value, and what that means.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Tile {
    pub name: &'static str,
    pub value: String,
    pub facts: String,
    /// How much of what there is, for what has an end.
    pub share: Option<f32>,
    pub is_bad: bool,
}

impl Tile {
    fn new(name: &'static str, value: String, facts: impl Into<String>) -> Self {
        Self {
            name,
            value,
            facts: facts.into(),
            share: None,
            is_bad: false,
        }
    }
}

fn share(part: f64, of: f64) -> f32 {
    if of > 0.0 { (part / of) as f32 } else { 0.0 }
}

impl Disk {
    /// How much of it is used, of 1.
    pub fn used(&self) -> f32 {
        share((self.total - self.free) as f64, self.total as f64)
    }
}

impl Status {
    /// What it is, and how long it's on, in a line.
    pub fn about(&self) -> String {
        format!("Online · {} · {}", self.version, self.computer())
    }

    /// Which computer it runs on, and how long that's on.
    pub fn computer(&self) -> String {
        let system = &self.system;
        let model = if system.model.is_empty() {
            &system.hostname
        } else {
            &system.model
        };
        let on_for = duration(system.uptime as f64 / 60.0);
        format!("{model} · on for {on_for}")
    }

    /// What there is to know of it.
    pub fn tiles(&self) -> Vec<Tile> {
        let system = &self.system;
        let plays = match (self.streams, self.converting) {
            (0, _) => Tile::new("Doing now", "Idle".into(), "nothing is playing from it"),
            (n, 0) => Tile::new("Doing now", count(n, "stream"), "sent as they are"),
            (n, converted) => {
                let facts = format!("{converted} converted while it plays");
                Tile::new("Doing now", count(n, "stream"), facts)
            }
        };
        let downloads = match self.downloads {
            0 => "Nothing".to_owned(),
            n => count(n, "episode"),
        };
        let scanning = if self.scanning {
            "and scanning its library"
        } else {
            "onto the server"
        };
        let heat = match system.temp {
            _ if system.throttled => "Slowed down: too hot or underpowered",
            0.0 => "Not known on this computer",
            75.0.. => "Hot",
            _ => "Fine",
        };
        let temperature = if system.temp > 0.0 {
            format!("{:.0} °C", system.temp)
        } else {
            "—".to_owned()
        };
        let (encoder, use_of_it) = if self.encoder.is_empty() {
            ("Nothing", "ffmpeg isn't installed")
        } else {
            (self.encoder.as_str(), "for files a device can't play")
        };
        vec![
            plays,
            Tile::new("Downloading", downloads, scanning),
            Tile {
                share: Some(share(system.cpu, 100.0)),
                ..Tile::new(
                    "CPU",
                    format!("{:.0}%", system.cpu),
                    format!("{} · load {:.2}", count(system.cores, "core"), system.load),
                )
            },
            Tile {
                share: Some(share(system.mem_used as f64, system.mem_total as f64)),
                ..Tile::new(
                    "Memory",
                    file_size(system.mem_used),
                    format!("of {}", file_size(system.mem_total)),
                )
            },
            Tile {
                is_bad: system.throttled,
                ..Tile::new("Temperature", temperature, heat)
            },
            Tile::new(
                "Library",
                format!("{} anime", self.anime),
                format!(
                    "{} · {}",
                    count(self.files, "episode"),
                    file_size(self.size)
                ),
            ),
            Tile::new("Converts with", encoder.to_owned(), use_of_it),
        ]
    }
}
