//! Subtitles in the forms browsers and other players take: WebVTT, and
//! styled ones as they are with their fonts.

use std::path::{Path, PathBuf};
use std::time::Duration;

use super::{Input, ffmpeg, output};
use crate::library::is_subtitles;
use crate::settings::TranscodeSettings;
use crate::util::process::Running;
use crate::util::text::composed;
use crate::util::{Error, Result};

/// All of a file is read for them.
const TIMEOUT: Duration = Duration::from_secs(120);

/// A subtitle file next to a video, named like it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct External {
    /// Without its folder.
    pub name: String,
    /// What its name has more than the video's, like `en`.
    pub lang: String,
    pub path: PathBuf,
}

/// The subtitle files that go with a video.
pub fn external_subtitles(video: &Path) -> Vec<External> {
    let (Some(dir), Some(stem)) = (video.parent(), video.file_stem()) else {
        return Vec::new();
    };
    let stem = stem.to_string_lossy();
    let stem = composed(&stem);
    let Ok(files) = dir.read_dir() else {
        return Vec::new();
    };
    let mut found: Vec<External> = files
        .flatten()
        // Not what a link leads to.
        .filter(|file| file.file_type().is_ok_and(|kind| kind.is_file()))
        .filter_map(|file| {
            let (path, name) = (file.path(), file.file_name().into_string().ok()?);
            let own = composed(path.file_stem()?.to_str()?);
            let rest = own.strip_prefix(&*stem)?.trim_matches([' ', '.', '-', '_']);
            let lang = rest.to_owned();
            is_subtitles(&path).then_some(External { lang, path, name })
        })
        .collect();
    found.sort_by(|a, b| a.name.cmp(&b.name));
    found
}

/// One of them by its name, as text.
pub fn external_file(video: &Path, name: &str) -> Result<String> {
    let all = external_subtitles(video);
    let file = all.into_iter().find(|file| file.name == name);
    let file = file.ok_or_else(|| Error::new("The subtitles aren't there any more."))?;
    read(&file.path)
}

/// A subtitle file as text, also from before UTF-8 was usual.
pub fn read(path: &Path) -> Result<String> {
    Ok(decode(&std::fs::read(path)?))
}

fn decode(bytes: &[u8]) -> String {
    let wide = |of: fn([u8; 2]) -> u16| {
        let (units, _) = bytes[2..].as_chunks();
        let units = units.iter().map(|unit| of(*unit));
        char::decode_utf16(units)
            .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
            .collect()
    };
    match bytes {
        [0xff, 0xfe, ..] => wide(u16::from_le_bytes),
        [0xfe, 0xff, ..] => wide(u16::from_be_bytes),
        _ => match std::str::from_utf8(bytes) {
            Ok(text) => text.trim_start_matches('\u{feff}').to_owned(),
            Err(_) => bytes.iter().map(|b| char::from(*b)).collect(),
        },
    }
}

fn embedded(
    settings: &TranscodeSettings,
    input: &Input,
    track: usize,
    format: &str,
) -> Result<String> {
    let mut command = ffmpeg(settings)?;
    command.args(input.arguments());
    command.args(["-map", &format!("0:s:{track}"), "-f", format, "pipe:1"]);
    Ok(String::from_utf8_lossy(&output(&mut command, TIMEOUT)?).into_owned())
}

/// A file's own text subtitles.
pub fn embedded_as_vtt(
    settings: &TranscodeSettings,
    input: &Input,
    track: usize,
) -> Result<String> {
    embedded(settings, input, track, "webvtt")
}

/// The same with their styles.
pub fn embedded_as_ass(
    settings: &TranscodeSettings,
    input: &Input,
    track: usize,
) -> Result<String> {
    embedded(settings, input, track, "ass")
}

/// Saves the fonts in a file to a folder, and returns their names there.
pub fn fonts(settings: &TranscodeSettings, input: &Input, dir: &Path) -> Result<Vec<String>> {
    std::fs::create_dir_all(dir)?;
    let mut command = ffmpeg(settings)?;
    // Written to where it runs, and it can't be told which: names in the
    // file mustn't lead anywhere else.
    command.current_dir(dir).arg("-y");
    for index in 0..MAX_FONTS {
        command.args([
            &format!("-dump_attachment:t:{index}"),
            &format!("{index}.font"),
        ]);
    }
    command.args(input.arguments());
    // Without anything to make of it, ffmpeg says that went wrong.
    let mut running = Running::start(&mut command)?;
    let started = std::time::Instant::now();
    running.wait(|| started.elapsed() > TIMEOUT)?;
    let mut names: Vec<String> = dir
        .read_dir()?
        .flatten()
        .filter_map(|file| file.file_name().into_string().ok())
        .filter(|name| name.ends_with(".font"))
        .collect();
    names.sort_by_key(|name| name.trim_end_matches(".font").parse::<u32>().unwrap_or(0));
    Ok(names)
}

const MAX_FONTS: usize = 60;

/// Subtitles of any kind of text as WebVTT.
pub fn to_vtt(text: &str) -> String {
    let text = text.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    if text.trim_start().starts_with("WEBVTT") {
        return text;
    }
    if text.contains("[Script Info]") || text.contains("[Events]") {
        return ass_to_vtt(&text);
    }
    // SRT only writes its times another way.
    let line = |line: &str| {
        if line.contains("-->") {
            line.replace(',', ".")
        } else {
            line.to_owned()
        }
    };
    let lines: Vec<String> = text.lines().map(line).collect();
    format!("WEBVTT\n\n{}\n", lines.join("\n"))
}

fn ass_to_vtt(text: &str) -> String {
    let mut vtt = "WEBVTT\n\n".to_owned();
    let mut fields: Vec<String> = Vec::new();
    let mut is_events = false;
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            is_events = line.eq_ignore_ascii_case("[events]");
        } else if !is_events {
        } else if let Some(names) = line.strip_prefix("Format:") {
            let names = names.split(',').map(|name| name.trim().to_lowercase());
            fields = names.collect();
        } else if let Some(values) = line.strip_prefix("Dialogue:") {
            let values: Vec<&str> = values.splitn(fields.len().max(1), ',').collect();
            let get = |name: &str| {
                let place = fields.iter().position(|field| field == name)?;
                values.get(place).map(|value| value.trim())
            };
            let cue = (|| {
                Some((
                    ass_time(get("start")?)?,
                    ass_time(get("end")?)?,
                    get("text")?,
                ))
            })();
            let Some((start, end, text)) = cue else {
                continue;
            };
            let text = plain(text);
            if !text.is_empty() {
                vtt.push_str(&format!("{start} --> {end}\n{text}\n\n"));
            }
        }
    }
    vtt
}

/// `0:01:02.34` as `00:01:02.340`.
fn ass_time(time: &str) -> Option<String> {
    let mut parts = time.split(':');
    let hours: u32 = parts.next()?.trim().parse().ok()?;
    let minutes: u32 = parts.next()?.parse().ok()?;
    let seconds: f64 = parts.next()?.parse().ok()?;
    Some(format!("{hours:02}:{minutes:02}:{seconds:06.3}"))
}

/// A line without what it's styled with. Drawings are left out.
fn plain(text: &str) -> String {
    let mut plain = String::new();
    let mut is_drawing = false;
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('{') {
        if !is_drawing {
            plain.push_str(before);
        }
        let Some((tags, after)) = after.split_once('}') else {
            rest = "";
            break;
        };
        for tag in tags.split('\\') {
            if let Some(level) = tag.strip_prefix('p').and_then(|p| p.parse::<u32>().ok()) {
                is_drawing = level > 0;
            }
        }
        rest = after;
    }
    if !is_drawing {
        plain.push_str(rest);
    }
    let plain = plain.replace("\\N", "\n").replace("\\n", "\n");
    let plain = plain
        .replace("\\h", " ")
        .replace('&', "&amp;")
        .replace('<', "&lt;");
    // An empty line would end it.
    let lines = plain.lines().map(str::trim).filter(|line| !line.is_empty());
    lines.collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_srt() {
        let srt = "1\r\n00:00:01,500 --> 00:00:02,000\r\nWell, hello\r\n";
        let vtt = "WEBVTT\n\n1\n00:00:01.500 --> 00:00:02.000\nWell, hello\n";
        assert_eq!(to_vtt(srt), vtt);
        assert_eq!(to_vtt("\u{feff}WEBVTT\n\na"), "WEBVTT\n\na");
    }

    #[test]
    fn converts_ass() {
        let ass = "[Script Info]\nTitle: x\n[V4+ Styles]\nFormat: Name\nStyle: Default\n[Events]\n\
            Format: Layer, Start, End, Style, Text\n\
            Dialogue: 0,0:00:01.50,0:01:02.00,Default,{\\i1}One, <two>{\\i0}\\N\\Nthree\n\
            Dialogue: 0,0:00:02.00,0:00:03.00,Default,{\\p1}m 0 0 l 9 9{\\p0}\n\
            Comment: 0,0:00:02.00,0:00:03.00,Default,no\n";
        let vtt = "WEBVTT\n\n00:00:01.500 --> 00:01:02.000\nOne, &lt;two>\nthree\n\n";
        assert_eq!(to_vtt(ass), vtt);
    }

    #[test]
    fn finds_a_videos_own_files() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["a.mkv", "a.en.srt", "a.ass", "b.srt", "a.txt"] {
            std::fs::write(dir.path().join(name), name).unwrap();
        }
        let video = dir.path().join("a.mkv");
        let found = external_subtitles(&video);
        let names: Vec<_> = found.iter().map(|f| (&*f.name, &*f.lang)).collect();
        assert_eq!(names, [("a.ass", ""), ("a.en.srt", "en")]);
        assert_eq!(external_file(&video, "a.ass").unwrap(), "a.ass");
        assert!(external_file(&video, "b.srt").is_err());
        assert!(external_file(&video, "../a.ass").is_err());
    }

    #[test]
    fn reads_old_files() {
        assert_eq!(decode(b"\xff\xfeh\0i\0"), "hi");
        assert_eq!(decode(b"caf\xe9"), "café");
        assert_eq!(decode("\u{feff}é".as_bytes()), "é");
    }
}
