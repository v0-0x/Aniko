//! What files are in a torrent, and which of them are an anime's episodes.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use super::stream::Wanted;
use crate::library::{self, Kind, Parsed};

/// One of a torrent's files. Its path begins with the torrent's folder, if it
/// has one.
#[derive(Debug, Clone, PartialEq)]
pub struct File {
    pub path: PathBuf,
    pub size: u64,
}

pub fn is_video(path: &Path) -> bool {
    const VIDEOS: [&str; 13] = [
        "mkv", "mp4", "m4v", "avi", "webm", "mov", "ts", "m2ts", "wmv", "flv", "mpg", "mpeg", "ogv",
    ];
    let extension = path.extension().unwrap_or_default().to_string_lossy();
    VIDEOS.contains(&extension.to_lowercase().as_str())
}

/// What a file's name and folders say.
pub fn parsed(file: &File) -> Parsed {
    library::parse(&file.path, &[PathBuf::new()])
}

/// The episodes there are of the wanted season, with the first file of each.
pub fn episodes_of(files: &[File], wanted: &Wanted) -> Vec<(i32, usize)> {
    let videos = files.iter().enumerate().filter(|(_, f)| is_video(&f.path));
    let videos: Vec<_> = videos
        .map(|(index, file)| (index, parsed(file)))
        .filter(|(_, p)| p.episode >= 0)
        .collect();
    let of_kind = |kind| -> Vec<(i32, i32, usize)> {
        let found = videos.iter().filter(|(_, p)| p.kind == kind);
        found
            .map(|(index, p)| (p.season, p.episode, *index))
            .collect()
    };
    let mut found = of_kind(Kind::Main);
    if found.is_empty() {
        found = of_kind(Kind::Special);
    }
    let seasons = found.iter().map(|(season, ..)| *season);
    let named: BTreeSet<i32> = seasons.filter(|season| *season > 0).collect();
    let last = found.iter().map(|(_, episode, _)| *episode).max();
    let is_across = named.iter().all(|season| *season == 1)
        && wanted.before > 0
        && wanted.length > 0
        && last == Some(wanted.before + wanted.length);
    if is_across {
        // "Show - 13" is the first of the second season.
        found.retain(|(_, episode, _)| *episode > wanted.before);
        for (_, episode, _) in &mut found {
            *episode -= wanted.before;
        }
    } else if let Some(season) = wanted.season.filter(|_| !named.is_empty()) {
        let has_unnamed = found.iter().any(|(of, ..)| *of == 0);
        // Not everyone gives later seasons the same number.
        let is_only_other = named.len() == 1 && !named.contains(&1) && season > 1 && !has_unnamed;
        found.retain(|(of, ..)| {
            if named.contains(&season) {
                *of == season || (*of == 0 && season == 1)
            } else {
                *of == 0 || is_only_other
            }
        });
    }
    let mut episodes: Vec<_> = found.into_iter().map(|(_, n, index)| (n, index)).collect();
    episodes.sort_unstable();
    episodes.dedup_by_key(|(episode, _)| *episode);
    episodes
}

/// The files a .torrent lists, in its order. `None` when it isn't one, or of a
/// kind only the newest clients know.
pub fn listed(torrent: &[u8]) -> Option<Vec<File>> {
    let mut rest = torrent;
    let torrent = read(&mut rest, 0)?;
    let info = torrent.get("info")?;
    let name = PathBuf::from(info.get("name")?.text()?);
    let size = |file: &Value<'_>| u64::try_from(file.get("length")?.number()?).ok();
    let Some(files) = info.get("files") else {
        let size = size(info)?;
        return Some(vec![File { path: name, size }]);
    };
    let Value::List(files) = files else {
        return None;
    };
    let read_one = |file: &Value<'_>| {
        let Value::List(parts) = file.get("path")? else {
            return None;
        };
        let mut path = name.clone();
        for part in parts {
            path.push(part.text()?);
        }
        let size = size(file)?;
        Some(File { path, size })
    };
    files.iter().map(read_one).collect()
}

/// What .torrent files are written in.
enum Value<'a> {
    Number(i64),
    Text(&'a [u8]),
    List(Vec<Self>),
    Named(Vec<(&'a [u8], Self)>),
}

impl Value<'_> {
    fn get(&self, name: &str) -> Option<&Self> {
        let Self::Named(all) = self else {
            return None;
        };
        let found = all.iter().find(|(key, _)| *key == name.as_bytes());
        found.map(|(_, value)| value)
    }

    fn text(&self) -> Option<String> {
        match self {
            Self::Text(bytes) => Some(String::from_utf8_lossy(bytes).into_owned()),
            _ => None,
        }
    }

    fn number(&self) -> Option<i64> {
        match self {
            Self::Number(number) => Some(*number),
            _ => None,
        }
    }
}

/// Reads one value off the start of `rest`.
fn read<'a>(rest: &mut &'a [u8], depth: usize) -> Option<Value<'a>> {
    /// Deeper than any real one, so that a broken one can't use up the stack.
    const DEEPEST: usize = 32;
    if depth > DEEPEST {
        return None;
    }
    let until = |rest: &mut &'a [u8], end: u8| {
        let at = rest.iter().position(|byte| *byte == end)?;
        let number = std::str::from_utf8(&rest[..at]).ok()?.parse::<i64>().ok()?;
        *rest = &rest[at + 1..];
        Some(number)
    };
    let is_end = |rest: &mut &'a [u8]| {
        let is_end = rest.first() == Some(&b'e');
        if is_end {
            *rest = &rest[1..];
        }
        is_end
    };
    let (first, after) = rest.split_first()?;
    match first {
        b'i' => {
            *rest = after;
            Some(Value::Number(until(rest, b'e')?))
        }
        b'l' => {
            *rest = after;
            let mut all = Vec::new();
            while !is_end(rest) {
                all.push(read(rest, depth + 1)?);
            }
            Some(Value::List(all))
        }
        b'd' => {
            *rest = after;
            let mut all = Vec::new();
            while !is_end(rest) {
                let Value::Text(name) = read(rest, depth + 1)? else {
                    return None;
                };
                all.push((name, read(rest, depth + 1)?));
            }
            Some(Value::Named(all))
        }
        _ => {
            let length = usize::try_from(until(rest, b':')?).ok()?;
            let (text, after) = rest.split_at_checked(length)?;
            *rest = after;
            Some(Value::Text(text))
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A .torrent file of a folder with these files.
    pub fn torrent(folder: &str, files: &[(String, u64)]) -> Vec<u8> {
        let text = |text: &str| format!("{}:{text}", text.len());
        let files = files.iter().map(|(path, size)| {
            let parts: String = path.split('/').map(text).collect();
            format!("d6:lengthi{size}e4:pathl{parts}ee")
        });
        let files: String = files.collect();
        let name = text(folder);
        format!(
            "d8:announce3:x:y4:infod5:filesl{files}e4:name{name}12:piece lengthi16384e6:pieces0:ee"
        )
        .into_bytes()
    }

    #[test]
    fn reads_what_is_in_a_torrent() {
        let files = [("a.mkv".to_owned(), 5), ("Extras/b.mkv".to_owned(), 7)];
        let read = listed(&torrent("Show", &files)).unwrap();
        let expected = [("Show/a.mkv", 5), ("Show/Extras/b.mkv", 7)];
        let expected = expected.map(|(path, size)| File {
            path: path.into(),
            size,
        });
        assert_eq!(read, expected);
        let single = listed(b"d4:infod6:lengthi9e4:name5:a.mkvee").unwrap();
        assert_eq!((single.len(), single[0].size), (1, 9));
        let deep = [b"l".repeat(1000), b"e".repeat(1000)].concat();
        for odd in [
            &b"<html>"[..],
            b"",
            b"d4:info",
            b"d4:infodee",
            b"99:a",
            &deep,
        ] {
            assert!(listed(odd).is_none());
        }
    }
}
