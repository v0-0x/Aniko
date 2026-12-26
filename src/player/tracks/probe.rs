//! What tracks a file has, without playing it.

use std::path::Path;
use std::process::{Command, Stdio};

use serde::Deserialize;
use serde_json::json;

use super::Track;
use crate::util::process::find_program;

/// What `ffprobe` tells.
#[derive(Deserialize)]
struct Probed {
    #[serde(default)]
    streams: Vec<Stream>,
}

#[derive(Deserialize)]
struct Stream {
    #[serde(default)]
    tags: Tags,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Tags {
    language: String,
    title: String,
}

/// The names of the original audio and of the dub, in a file with both.
/// Without ffprobe, which comes with ffmpeg, that's never known.
pub fn dual_audio(file: &Path) -> Option<[String; 2]> {
    let output = Command::new(find_program("ffprobe")?)
        .args(["-v", "error", "-select_streams", "a"])
        .args(["-show_entries", "stream_tags=language,title"])
        .args(["-of", "json", "-i"])
        .arg(file)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    names(&output.stdout)
}

fn names(probed: &[u8]) -> Option<[String; 2]> {
    let probed: Probed = serde_json::from_slice(probed).ok()?;
    let as_track = |(stream, id): (Stream, i64)| {
        let Tags { language, title } = stream.tags;
        serde_json::from_value(json!({
            "id": id,
            "type": "audio",
            "lang": language,
            "title": title,
        }))
        .ok()
    };
    let tracks = probed.streams.into_iter().zip(1..).filter_map(as_track);
    let tracks: Vec<Track> = tracks.collect();
    let name = |is_dub| {
        let track = tracks.iter().find(|t| t.is_english() == is_dub);
        track.map(Track::label)
    };
    Some([name(false)?, name(true)?])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_both_languages() {
        let both = br#"{"streams":[{"tags":{"language":"jpn"}},{"tags":{"title":"English 5.1"}}]}"#;
        let [original, dub] = names(both).unwrap();
        assert!(original.contains("Japanese") && dub.contains("English 5.1"));
        assert!(names(br#"{"streams":[{"tags":{"language":"jpn"}},{}]}"#).is_none());
        assert!(names(b"").is_none());
    }
}
