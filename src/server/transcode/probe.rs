//! What's in a video file.

use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::{Input, ffprobe, output};
use crate::db::Db;
use crate::settings::TranscodeSettings;
use crate::util::{Error, Result};

/// How long a file gets: its disk may have to wake up.
const FILE_TIMEOUT: Duration = Duration::from_secs(30);

const KEEP: Duration = Duration::from_secs(30 * 24 * 3600);

/// A track. Which one it is, is its place among those of its kind.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Stream {
    pub codec: String,
    pub profile: String,
    /// How its colors are stored, like `yuv420p10le`.
    pub pixels: String,
    pub width: u32,
    pub height: u32,
    pub channels: u32,
    pub lang: String,
    pub title: String,
    pub is_default: bool,
    pub is_forced: bool,
}

impl Stream {
    /// What the video needs to be decoded: its codec, with `-10` for more
    /// than 8 bits a color, which much can't do.
    pub fn format(&self) -> String {
        let is_deep =
            ["p10", "p12"].iter().any(|p| self.pixels.contains(p)) || self.profile.contains("10");
        format!("{}{}", self.codec, if is_deep { "-10" } else { "" })
    }

    /// Whether these subtitles are pictures rather than text.
    pub fn is_picture(&self) -> bool {
        let pictures = ["hdmv_pgs_subtitle", "dvd_subtitle", "dvb_subtitle"];
        pictures.contains(&self.codec.as_str())
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Probe {
    /// ffprobe's names for what the tracks are packed in, like
    /// `matroska,webm`.
    pub container: String,
    pub extension: String,
    /// Seconds.
    pub duration: f64,
    /// What its clock says at the start: some don't begin at 0.
    pub clock: f64,
    pub size: u64,
    pub video: Vec<Stream>,
    pub audio: Vec<Stream>,
    pub subtitles: Vec<Stream>,
    /// Whether fonts for its subtitles are in it.
    pub has_fonts: bool,
}

/// Reads what's in a file of `size` bytes, or on the web.
pub fn probe(settings: &TranscodeSettings, input: &Input, within: Duration) -> Result<Probe> {
    let mut command = ffprobe(settings)?;
    command.args(["-print_format", "json", "-show_format", "-show_streams"]);
    let json = output(command.args(input.arguments()), within)?;
    let raw: Raw = serde_json::from_slice(&json)
        .map_err(|e| Error(format!("ffprobe's answer can't be read: {e}")))?;
    let path = input.address.split(['?', '#']).next().unwrap_or("");
    let extension = Path::new(path).extension().unwrap_or_default();
    Ok(Probe {
        extension: extension.to_string_lossy().to_lowercase(),
        ..Probe::from(raw)
    })
}

/// The same for a file on this computer, remembered until it changes.
pub fn probe_file(db: &Db, settings: &TranscodeSettings, path: &str) -> Result<Probe> {
    let meta = std::fs::metadata(path)?;
    let changed = meta.modified().ok();
    let changed = changed.and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok());
    let changed = changed.map_or(0, |at| at.as_secs());
    let key = format!("video:{path}:{}:{changed}", meta.len());
    if let Some(known) = db.cached(&key) {
        return Ok(known);
    }
    let found = Probe {
        size: meta.len(),
        ..probe(settings, &Input::file(path), FILE_TIMEOUT)?
    };
    db.cache(&key, &found, KEEP);
    Ok(found)
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Raw {
    format: RawFormat,
    streams: Vec<RawStream>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawFormat {
    format_name: String,
    duration: String,
    start_time: String,
    size: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawStream {
    codec_type: String,
    codec_name: String,
    profile: String,
    pix_fmt: String,
    width: u32,
    height: u32,
    channels: u32,
    tags: HashMap<String, String>,
    disposition: HashMap<String, i32>,
}

impl From<Raw> for Probe {
    fn from(raw: Raw) -> Self {
        let mut probe = Self {
            container: raw.format.format_name,
            duration: raw.format.duration.parse().unwrap_or(0.0),
            clock: raw.format.start_time.parse().unwrap_or(0.0),
            size: raw.format.size.parse().unwrap_or(0),
            ..Self::default()
        };
        for stream in raw.streams {
            let is = |name: &str| stream.disposition.get(name) == Some(&1);
            let tracks = match stream.codec_type.as_str() {
                // A cover isn't what's played.
                "video" if !is("attached_pic") => &mut probe.video,
                "audio" => &mut probe.audio,
                "subtitle" => &mut probe.subtitles,
                "attachment" => {
                    probe.has_fonts |= matches!(stream.codec_name.as_str(), "ttf" | "otf");
                    continue;
                }
                _ => continue,
            };
            let tag = |name: &str| {
                let mut tags = stream.tags.iter();
                let tag = tags.find(|(key, _)| key.eq_ignore_ascii_case(name));
                tag.map(|(_, value)| value.clone()).unwrap_or_default()
            };
            tracks.push(Stream {
                lang: tag("language"),
                title: tag("title"),
                is_default: is("default"),
                is_forced: is("forced"),
                codec: stream.codec_name,
                profile: stream.profile,
                pixels: stream.pix_fmt,
                width: stream.width,
                height: stream.height,
                channels: stream.channels,
            });
        }
        probe
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_ffprobe() {
        let raw: Raw = serde_json::from_value(serde_json::json!({
            "format": {"format_name": "matroska,webm", "duration": "1420.5", "start_time": "1.4", "size": "9"},
            "streams": [
                {"codec_type": "video", "codec_name": "mjpeg", "disposition": {"attached_pic": 1}},
                {"codec_type": "video", "codec_name": "hevc", "pix_fmt": "yuv420p10le", "width": 1920},
                {"codec_type": "audio", "codec_name": "flac", "channels": 2, "tags": {"LANGUAGE": "jpn"}},
                {"codec_type": "subtitle", "codec_name": "ass", "disposition": {"default": 1}},
                {"codec_type": "subtitle", "codec_name": "hdmv_pgs_subtitle"},
                {"codec_type": "attachment", "codec_name": "ttf"},
                {"codec_type": "data"}
            ]
        }))
        .unwrap();
        let probe = Probe::from(raw);
        assert_eq!((probe.duration, probe.clock, probe.size), (1420.5, 1.4, 9));
        assert_eq!(probe.video.len(), 1);
        assert_eq!(probe.video[0].format(), "hevc-10");
        assert_eq!(probe.audio[0].lang, "jpn");
        assert!(probe.subtitles[0].is_default);
        assert!(probe.subtitles[1].is_picture() && probe.has_fonts);
    }
}
