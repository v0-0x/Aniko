//! A stream in parts (HLS): each is downloaded into a file of its own, and
//! ffmpeg joins them once they're all here. Those that are here stay when the
//! download is cut off.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};
use std::thread;

use url::Url;

use super::fetch::Job;
use super::parts;
use super::web::{self, Fetched, Range, Trouble};
use crate::online::Stream;
use crate::util::{Error, Result, checksum};

/// How many parts are downloaded at once.
const AT_ONCE: usize = 8;
/// How often each is tried, with more and more time in between.
const TRIES: u32 = 6;

/// The playlist that has the others in it.
pub const INDEX: &str = "index.m3u8";

/// A stream taken apart: what to download, and playlists for ffmpeg that have
/// it all in this folder. Those say nothing of where it's from: another
/// address of the same video has the same ones.
#[derive(Debug, Default, PartialEq)]
pub struct Plan {
    pieces: Vec<Piece>,
    /// By their files' names.
    playlists: Vec<(String, String)>,
}

#[derive(Debug, Clone, PartialEq)]
struct Piece {
    url: Url,
    range: Option<Range>,
    file: String,
    /// A part of the video, rather than the key to some.
    is_part: bool,
}

/// Takes a stream apart. `None` when only a program can download it: it's
/// still running, or locked in a way only those know.
pub fn plan(stream: &Stream, quality: &str) -> Fetched<Option<Plan>> {
    let url = Url::parse(&stream.url).map_err(|e| Error(e.to_string()))?;
    let (text, url) = playlist(stream, &url)?;
    let mut plan = Plan::default();
    let Some(choice) = choose(&text, quality) else {
        let known = plan.add(INDEX, &text, &url);
        return Ok(known.map(|()| plan));
    };
    let mut index = String::from("#EXTM3U\n");
    for (number, sound) in choice.sounds.iter().enumerate() {
        let name = format!("sound{number}.m3u8");
        let address = attribute(sound, "URI").unwrap_or_default();
        let (text, url) = playlist(stream, &join(&url, address)?)?;
        if plan.add(&name, &text, &url).is_none() {
            return Ok(None);
        }
        let _ = writeln!(
            index,
            "{}",
            sound.replace(&format!("\"{address}\""), &format!("\"{name}\""))
        );
    }
    let (text, url) = playlist(stream, &join(&url, choice.address)?)?;
    let name = "video.m3u8";
    if plan.add(name, &text, &url).is_none() {
        return Ok(None);
    }
    let _ = write!(index, "{}\n{name}\n", choice.about);
    plan.playlists.push((INDEX.to_owned(), index));
    Ok(Some(plan))
}

fn playlist(stream: &Stream, url: &Url) -> Fetched<(String, Url)> {
    let answer = web::ask(stream, url, None)?;
    // Its parts are next to where it was in the end.
    let url = answer.url.clone();
    let text = web::read(answer, None)?;
    let text = String::from_utf8_lossy(&text);
    Ok((text.trim_start_matches('\u{feff}').to_owned(), url))
}

fn join(url: &Url, address: &str) -> Result<Url> {
    url.join(address)
        .map_err(|e| Error(format!("{address}: {e}")))
}

/// The value a tag gives something, without its quotes.
fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let (_, mut rest) = tag.split_once(':')?;
    loop {
        let (key, value) = rest.split_once('=')?;
        let (value, after) = match value.strip_prefix('"') {
            Some(value) => value.split_once('"')?,
            None => value.split_at(value.find(',').unwrap_or(value.len())),
        };
        if key.trim() == name {
            return Some(value);
        }
        rest = after.strip_prefix(',')?;
    }
}

/// One of the streams a playlist has to choose from.
struct Choice<'a> {
    /// The line about it.
    about: &'a str,
    address: &'a str,
    /// The lines about the sound that comes apart from it.
    sounds: Vec<&'a str>,
}

/// The stream of the quality asked for, or the best one not above it. `None`
/// when there's nothing to choose.
fn choose<'a>(text: &'a str, quality: &str) -> Option<Choice<'a>> {
    let lines: Vec<&str> = text.lines().map(str::trim).collect();
    let mut choices = Vec::new();
    for (index, about) in lines.iter().enumerate() {
        if about.starts_with("#EXT-X-STREAM-INF:") {
            let mut after = lines[index + 1..].iter();
            let address = after.find(|l| !l.is_empty() && !l.starts_with('#'))?;
            let number = |name| attribute(about, name)?.parse::<u64>().ok();
            let height = attribute(about, "RESOLUTION")
                .and_then(|size| size.split_once(['x', 'X'])?.1.parse::<u64>().ok());
            let rank = (height.unwrap_or(0), number("BANDWIDTH").unwrap_or(0));
            choices.push((rank, *about, *address));
        }
    }
    choices.sort_by_key(|(rank, ..)| *rank);
    let wanted = match quality.parse::<u64>() {
        Ok(wanted) => choices.iter().rfind(|((height, _), ..)| *height <= wanted),
        Err(_) if quality == "worst" => choices.first(),
        Err(_) => choices.last(),
    };
    let (_, about, address) = *wanted.or(choices.first())?;
    let group = attribute(about, "AUDIO");
    let is_its_sound = |line: &&&str| {
        line.starts_with("#EXT-X-MEDIA:")
            && attribute(line, "TYPE") == Some("AUDIO")
            && group.is_some()
            && attribute(line, "GROUP-ID") == group
            && attribute(line, "URI").is_some()
    };
    Some(Choice {
        about,
        address,
        sounds: lines.iter().filter(is_its_sound).copied().collect(),
    })
}

impl Plan {
    /// Adds what a playlist lists. `None` when it's one for programs only.
    fn add(&mut self, name: &str, text: &str, url: &Url) -> Option<()> {
        /// What else a playlist says is about the site, or for players.
        const KEPT: [&str; 7] = [
            "#EXTM3U",
            "#EXT-X-VERSION",
            "#EXT-X-TARGETDURATION",
            "#EXT-X-MEDIA-SEQUENCE",
            "#EXT-X-DISCONTINUITY",
            "#EXT-X-PLAYLIST-TYPE",
            "#EXT-X-ENDLIST",
        ];
        let stem = name.trim_end_matches(".m3u8");
        let mut local = String::new();
        // Keys and beginnings are said again and again.
        let mut others: HashMap<(Url, Option<Range>), String> = HashMap::new();
        let mut range: Option<Range> = None;
        let mut last_end = None;
        let mut has_end = false;
        let mut kind = "ts";
        let mut count = 0;
        for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
            let tag = line.split(':').next().unwrap_or(line);
            match tag {
                "#EXTINF" => {
                    let seconds = line.split(',').next().unwrap_or(line);
                    let _ = writeln!(local, "{seconds},");
                }
                "#EXT-X-BYTERANGE" => {
                    let bytes = line.split_once(':')?.1;
                    range = Some(read_range(bytes, last_end)?);
                }
                "#EXT-X-KEY" | "#EXT-X-MAP" => {
                    let is_key = tag == "#EXT-X-KEY";
                    let method = attribute(line, "METHOD").unwrap_or("NONE");
                    if is_key && method == "NONE" {
                        let _ = writeln!(local, "{line}");
                        continue;
                    }
                    let is_known =
                        attribute(line, "KEYFORMAT").is_none_or(|format| format == "identity");
                    if is_key && (method != "AES-128" || !is_known) {
                        return None;
                    }
                    let address = attribute(line, "URI")?;
                    let range = match attribute(line, "BYTERANGE") {
                        Some(bytes) => Some(read_range(bytes, Some(0))?),
                        None => None,
                    };
                    let url = url.join(address).ok()?;
                    let next = others.len();
                    let file = others.entry((url.clone(), range)).or_insert_with(|| {
                        let what = if is_key { "key" } else { "mp4" };
                        let file = format!("{stem}-{next}.{what}");
                        self.pieces.push(Piece {
                            url,
                            range,
                            file: file.clone(),
                            is_part: false,
                        });
                        file
                    });
                    if !is_key {
                        kind = "m4s";
                    }
                    let _ = match attribute(line, "IV").filter(|_| is_key) {
                        Some(iv) => writeln!(local, "{tag}:METHOD={method},URI=\"{file}\",IV={iv}"),
                        None if is_key => {
                            writeln!(local, "{tag}:METHOD={method},URI=\"{file}\"")
                        }
                        None => writeln!(local, "{tag}:URI=\"{file}\""),
                    };
                }
                _ if KEPT.contains(&tag) => {
                    has_end |= tag == "#EXT-X-ENDLIST" || line == "#EXT-X-PLAYLIST-TYPE:VOD";
                    if tag != "#EXT-X-ENDLIST" {
                        let _ = writeln!(local, "{line}");
                    }
                }
                _ if tag.starts_with('#') => {}
                _ => {
                    count += 1;
                    let file = format!("{stem}-{count:05}.{kind}");
                    if let Some((first, last)) = range {
                        // For what's here to be told from another video's.
                        let _ = writeln!(local, "# {first} to {}", last.unwrap_or(0));
                    }
                    let _ = writeln!(local, "{file}");
                    last_end = range.and_then(|(_, last)| Some(last? + 1));
                    self.pieces.push(Piece {
                        url: url.join(line).ok()?,
                        range: range.take(),
                        file,
                        is_part: true,
                    });
                }
            }
        }
        local += "#EXT-X-ENDLIST\n";
        self.playlists.push((name.to_owned(), local));
        (has_end && count > 0).then_some(())
    }

    /// What tells this video from others: how its parts are cut, and one of
    /// them.
    pub fn fingerprint(&self, stream: &Stream) -> Fetched<String> {
        let parts: Vec<_> = self.pieces.iter().filter(|p| p.is_part).collect();
        let mut text: String = self.playlists.iter().map(|(_, text)| &**text).collect();
        if let Some(part) = parts.get(parts.len() / 2) {
            let bytes = web::get(stream, &part.url, part.range);
            text += &checksum::of(&bytes.map_err(|e| tell(self, part, e))?);
        }
        Ok(checksum::of(text.as_bytes()))
    }
}

/// `length@start`, or only the length for what comes after the last.
fn read_range(bytes: &str, last_end: Option<u64>) -> Option<Range> {
    let (length, start) = match bytes.split_once('@') {
        Some((length, start)) => (length, start.trim().parse().ok()?),
        None => (bytes, last_end?),
    };
    let length: u64 = length.trim().parse().ok()?;
    Some((start, Some(start + length.checked_sub(1)?)))
}

/// Downloads what isn't here yet. Gives the playlist for ffmpeg.
pub fn fetch(job: &Job<'_>, plan: &Plan) -> Fetched<PathBuf> {
    const NOTE: &str = "parts";
    if job.has(NOTE)? && !is_same(job, plan)? {
        job.start_over(NOTE)?;
    }
    for (name, text) in &plan.playlists {
        parts::write(&job.dir.join(name), text.as_bytes())?;
    }
    let is_here = |piece: &&Piece| job.dir.join(&piece.file).is_file();
    let missing: Vec<&Piece> = plan.pieces.iter().filter(|p| !is_here(p)).collect();
    let all = plan.pieces.len();
    let done = AtomicUsize::new(all - missing.len());
    let bytes = AtomicU64::new(0);
    let next = AtomicUsize::new(0);
    let is_over = AtomicBool::new(false);
    let trouble = Mutex::new(None);
    let meter = Mutex::new(job.meter(0));
    let show = || {
        let share = done.load(Ordering::Relaxed) as f32 / all as f32;
        let bytes = bytes.load(Ordering::Relaxed);
        let mut meter = meter.lock().unwrap_or_else(PoisonError::into_inner);
        meter.show_share(bytes, share.min(0.99));
    };
    show();
    let work = || {
        while !is_over.load(Ordering::Acquire) {
            let Some(piece) = missing.get(next.fetch_add(1, Ordering::Relaxed)) else {
                return;
            };
            match fetch_piece(job, piece, &is_over) {
                Ok(size) => {
                    done.fetch_add(1, Ordering::Relaxed);
                    bytes.fetch_add(size, Ordering::Relaxed);
                    show();
                }
                Err(e) => {
                    let mut trouble = trouble.lock().unwrap_or_else(PoisonError::into_inner);
                    if !is_over.swap(true, Ordering::AcqRel) {
                        *trouble = Some(tell(plan, piece, e));
                    }
                }
            }
        }
    };
    thread::scope(|scope| {
        for _ in 0..AT_ONCE.min(missing.len()) {
            scope.spawn(work);
        }
    });
    let trouble = trouble.into_inner().unwrap_or_else(PoisonError::into_inner);
    trouble.map_or_else(|| Ok(job.dir.join(INDEX)), Err)
}

/// Whether what's here is of the same video: it's cut the same, and the last
/// part that's here is the same there.
fn is_same(job: &Job<'_>, plan: &Plan) -> Fetched<bool> {
    let here = |name: &str| fs::read(job.dir.join(name)).ok();
    let is_like_here = |(name, text): &(String, String)| {
        here(name).is_some_and(|before| before == text.as_bytes())
    };
    if !plan.playlists.iter().all(is_like_here) {
        return Ok(false);
    }
    let keys = plan.pieces.iter().filter(|p| !p.is_part);
    let parts = plan.pieces.iter().filter(|p| p.is_part);
    let last = parts.rev().find(|p| job.dir.join(&p.file).is_file());
    for piece in keys.chain(last) {
        job.check()?;
        if let Some(before) = here(&piece.file)
            && before != web::get(job.stream, &piece.url, piece.range)?
        {
            return Ok(false);
        }
    }
    Ok(true)
}

fn fetch_piece(job: &Job<'_>, piece: &Piece, is_over: &AtomicBool) -> Fetched<u64> {
    let mut tries = 0;
    loop {
        job.check()?;
        match web::get(job.stream, &piece.url, piece.range) {
            Ok(bytes) => {
                parts::write(&job.dir.join(&piece.file), &bytes)?;
                return Ok(bytes.len() as u64);
            }
            Err(Trouble::Broke(e)) => {
                tries += 1;
                if tries >= TRIES || is_over.load(Ordering::Acquire) {
                    return Err(Trouble::Broke(e));
                }
                job.pause(tries)?;
            }
            Err(e) => return Err(e),
        }
    }
}

/// What a part that couldn't be downloaded means.
fn tell(plan: &Plan, piece: &Piece, e: Trouble) -> Trouble {
    let parts = || plan.pieces.iter().filter(|p| p.is_part);
    match (e, parts().position(|p| p == piece)) {
        (Trouble::Broke(_), Some(at)) => {
            let what = format!("Part {} of {} of the video", at + 1, parts().count());
            Trouble::Broke(super::fetch::is_missing(&what))
        }
        (e, _) => e,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHOICES: &str = "#EXTM3U
#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"a\",NAME=\"Japanese\",LANGUAGE=\"ja\",URI=\"a/ja.m3u8\"
#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"b\",NAME=\"Other\",URI=\"b/ja.m3u8\"
#EXT-X-STREAM-INF:BANDWIDTH=5000000,CODECS=\"avc1,mp4a\",RESOLUTION=1920x1080,AUDIO=\"a\"
1080/index.m3u8
#EXT-X-STREAM-INF:BANDWIDTH=2000000,RESOLUTION=1280x720
720/index.m3u8
";

    #[test]
    fn chooses_by_quality() {
        let chosen = |quality| choose(CHOICES, quality).unwrap().address.to_owned();
        assert_eq!(chosen("best"), "1080/index.m3u8");
        assert_eq!(chosen("worst"), "720/index.m3u8");
        assert_eq!(chosen("900"), "720/index.m3u8");
        assert_eq!(chosen("480"), "720/index.m3u8");
        let sounds = choose(CHOICES, "1080").unwrap().sounds;
        assert_eq!(sounds.len(), 1);
        assert_eq!(attribute(sounds[0], "URI"), Some("a/ja.m3u8"));
        assert!(choose("#EXTM3U\n#EXTINF:1,\na.ts\n", "best").is_none());
    }

    #[test]
    fn takes_a_playlist_apart() {
        let url = Url::parse("https://a.example/show/1.m3u8?key=1").unwrap();
        let text = "#EXTM3U
#EXT-X-TARGETDURATION:9
#EXT-X-KEY:METHOD=AES-128,URI=\"/key\",IV=0x1
#EXT-X-MAP:URI=\"init.mp4\",BYTERANGE=\"100@0\"
#EXT-X-PROGRAM-DATE-TIME:2026-01-01T00:00:00Z
#EXTINF:9.5,one
#EXT-X-BYTERANGE:50@100
all.mp4
#EXTINF:0.5,two
#EXT-X-BYTERANGE:20
all.mp4
#EXT-X-KEY:METHOD=NONE
#EXTINF:3,
https://b.example/x.png?y
#EXT-X-ENDLIST
";
        let mut plan = Plan::default();
        plan.add("video.m3u8", text, &url).unwrap();
        let asked: Vec<_> = plan
            .pieces
            .iter()
            .map(|p| (p.url.as_str(), p.range))
            .collect();
        assert_eq!(
            asked,
            [
                ("https://a.example/key", None),
                ("https://a.example/show/init.mp4", Some((0, Some(99)))),
                ("https://a.example/show/all.mp4", Some((100, Some(149)))),
                ("https://a.example/show/all.mp4", Some((150, Some(169)))),
                ("https://b.example/x.png?y", None),
            ]
        );
        let (_, local) = &plan.playlists[0];
        assert!(local.contains("#EXT-X-KEY:METHOD=AES-128,URI=\"video-0.key\",IV=0x1\n"));
        assert!(local.contains("#EXTINF:0.5,\n# 150 to 169\nvideo-00002.m4s\n"));
        assert!(!local.contains("example") && !local.contains("2026"));

        // One that's still running, and one with a lock of its own.
        let add = |text: &str| Plan::default().add("a.m3u8", text, &url);
        assert_eq!(add("#EXTM3U\n#EXTINF:1,\na.ts\n"), None);
        assert_eq!(add(&text.replace("AES-128", "SAMPLE-AES")), None);
    }
}
