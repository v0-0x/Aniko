//! Files others put into this library: they come a piece at a time, each
//! after the last, next to their place as `<name>.part` until they're whole.
//! One that's cut short goes on where it stopped. Nothing is ever written
//! over, nor outside the folder.

use std::collections::HashSet;
use std::fs::{self, OpenOptions};
use std::io::{Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;

use axum::http::StatusCode;
use serde::{Deserialize, Serialize};

use super::lock;
use crate::util::files::space;
use crate::util::text::is_device;

/// How much a piece may hold.
pub const PIECE: usize = 8 << 20;

const UNFINISHED: &str = "part";

/// What stays free on the drive besides the file.
const SPARE: u64 = 512 << 20;

const MAX_PATH: usize = 1024;
const MAX_NAME: usize = 255;
const MAX_FOLDERS: usize = 16;

/// The folders files can go to.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Folders {
    pub folders: Vec<String>,
    pub chunk: usize,
    /// It also takes downloaded manga.
    pub manga: bool,
}

/// How far a file is.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Stand {
    pub path: String,
    /// How much of it is there: the next piece starts there.
    pub have: u64,
    pub done: bool,
}

/// Why a piece isn't taken, and how far the file is.
#[derive(Debug)]
pub struct NotTaken {
    pub status: StatusCode,
    pub why: String,
    pub have: u64,
}

impl NotTaken {
    fn new(status: StatusCode, why: impl Into<String>) -> Self {
        Self {
            status,
            why: why.into(),
            have: 0,
        }
    }

    fn bad(why: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, why)
    }
}

impl From<std::io::Error> for NotTaken {
    fn from(e: std::io::Error) -> Self {
        let why = format!("it couldn't be written: {e}");
        Self::new(StatusCode::INTERNAL_SERVER_ERROR, why)
    }
}

type Taken = Result<Stand, NotTaken>;

/// The files a piece is being written of.
#[derive(Default)]
pub struct Reception(Mutex<HashSet<PathBuf>>);

struct Busy<'a>(&'a Reception, PathBuf);

impl Drop for Busy<'_> {
    fn drop(&mut self) {
        lock(&self.0.0).remove(&self.1);
    }
}

/// Where a file with this path goes in a folder: no way out of it, no hidden
/// names, none that some system can't have.
fn clean(path: &str) -> Result<PathBuf, NotTaken> {
    let path = path.replace('\\', "/");
    if path.is_empty() || path.len() > MAX_PATH {
        return Err(NotTaken::bad("that isn't a file's path"));
    }
    let names: Vec<&str> = path.split('/').collect();
    if names.len() > MAX_FOLDERS {
        return Err(NotTaken::bad("it's in too many folders"));
    }
    let is_odd = |c: char| c.is_control() || r#":*?"<>|"#.contains(c);
    for name in &names {
        if name.is_empty() || name.starts_with('.') || name.contains(is_odd) {
            return Err(NotTaken::bad(format!("{name:?} can't be a file's name")));
        }
        if name.ends_with([' ', '.']) || name.len() > MAX_NAME || is_device(name) {
            return Err(NotTaken::bad(format!("{name:?} can't be a file's name")));
        }
    }
    let clean: PathBuf = names.iter().collect();
    let is_plain = clean
        .components()
        .all(|c| matches!(c, Component::Normal(_)));
    let is_unfinished = clean
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(UNFINISHED));
    if !is_plain || is_unfinished {
        return Err(NotTaken::bad("that isn't a file's path"));
    }
    Ok(clean)
}

fn unfinished(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".");
    name.push(UNFINISHED);
    name.into()
}

/// Refuses a path that a link leads out of the folder.
fn stays_in(folder: &Path, path: &Path) -> Result<(), NotTaken> {
    let folder = folder.canonicalize()?;
    let there = path.ancestors().skip(1).find(|p| p.exists());
    let real = there.map(Path::canonicalize).transpose()?;
    let is_link = |p: &Path| p.symlink_metadata().is_ok_and(|m| m.is_symlink());
    if real.is_some_and(|real| real.starts_with(&folder))
        && !is_link(path)
        && !is_link(&unfinished(path))
    {
        Ok(())
    } else {
        Err(NotTaken::bad("that isn't in the folder"))
    }
}

/// How far a file is that has this many bytes when it's whole.
pub fn stand(folder: &Path, path: &str, total: u64) -> Taken {
    let file = folder.join(clean(path)?);
    stays_in(folder, &file)?;
    let whole = Stand {
        path: path.to_owned(),
        have: total,
        done: true,
    };
    match file.metadata() {
        Ok(there) if there.is_file() && there.len() == total => return Ok(whole),
        Ok(_) => {
            let why = format!("{path} is there already, and isn't the same file");
            return Err(NotTaken::new(StatusCode::CONFLICT, why));
        }
        Err(_) => {}
    }
    let begun = unfinished(&file).metadata().ok();
    let begun = begun.filter(|there| there.is_file() && there.len() <= total);
    Ok(Stand {
        have: begun.map_or(0, |there| there.len()),
        done: false,
        ..whole
    })
}

impl Reception {
    fn hold(&self, file: PathBuf) -> Option<Busy<'_>> {
        lock(&self.0).insert(file.clone()).then(|| Busy(self, file))
    }

    /// Takes a piece of a file.
    pub fn take(&self, folder: &Path, path: &str, at: u64, total: u64, piece: &[u8]) -> Taken {
        let file = folder.join(clean(path)?);
        let end = at.checked_add(piece.len() as u64);
        if piece.len() > PIECE || end.is_none_or(|end| end > total) {
            return Err(NotTaken::bad("the piece is larger than the file"));
        }
        let busy = || NotTaken::new(StatusCode::CONFLICT, format!("{path} is coming already"));
        let _busy = self.hold(file.clone()).ok_or_else(busy)?;
        let mut stand = stand(folder, path, total)?;
        if stand.done {
            return Ok(stand);
        }
        if at != stand.have {
            return Err(NotTaken {
                have: stand.have,
                ..NotTaken::new(StatusCode::CONFLICT, "the piece doesn't go on where it is")
            });
        }
        if at == 0
            && let Some((_, free)) = space(folder)
            && free < total.saturating_add(SPARE)
        {
            let why = format!("there isn't room for {path} on that drive");
            return Err(NotTaken::new(StatusCode::INSUFFICIENT_STORAGE, why));
        }
        if let Some(parent) = file.parent() {
            fs::create_dir_all(parent)?;
        }
        let begun = unfinished(&file);
        let mut options = OpenOptions::new();
        let mut to = options
            .write(true)
            .create(true)
            .truncate(false)
            .open(&begun)?;
        let written = to
            .seek(SeekFrom::Start(at))
            .and_then(|_| to.write_all(piece));
        if let Err(e) = written {
            // What came before stays: this piece comes again.
            let _ = to.set_len(at);
            return Err(NotTaken {
                have: at,
                ..e.into()
            });
        }
        stand.have = at + piece.len() as u64;
        if stand.have < total {
            return Ok(stand);
        }
        to.sync_all()?;
        drop(to);
        if file.symlink_metadata().is_ok() {
            let why = format!("{path} is there already, and isn't the same file");
            return Err(NotTaken::new(StatusCode::CONFLICT, why));
        }
        fs::rename(&begun, &file)?;
        stand.done = true;
        Ok(stand)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_no_path_out_of_the_folder() {
        for path in [
            "",
            "/etc/passwd",
            "../a.mkv",
            "a/../../b.mkv",
            "..\\a.mkv",
            ".hidden",
            "a/.b",
            "a.mkv.part",
            "a//b",
            "C:\\a",
            "a ",
            "a./b",
            "a\nb",
            "a?b",
            "a/nul.mkv",
        ] {
            assert!(clean(path).is_err(), "{path:?}");
        }
        assert!(clean(&"a/".repeat(20)).is_err());
        assert_eq!(
            clean("Show\\S 1/é 1.mkv").unwrap(),
            Path::new("Show/S 1/é 1.mkv")
        );
    }

    #[test]
    fn puts_pieces_together() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path();
        let reception = Reception::default();
        let take = |at, piece: &[u8]| reception.take(folder, "Show/1.mkv", at, 6, piece);
        assert_eq!(stand(folder, "Show/1.mkv", 6).unwrap().have, 0);
        assert_eq!(take(0, b"abc").unwrap().have, 3);
        assert_eq!(stand(folder, "Show/1.mkv", 6).unwrap().have, 3);
        // One that was sent again, and one with something missing before it.
        let again = take(0, b"abc").unwrap_err();
        assert_eq!((again.status, again.have), (StatusCode::CONFLICT, 3));
        assert_eq!(take(5, b"f").unwrap_err().have, 3);
        assert!(take(3, b"defg").is_err());
        assert!(take(3, b"def").unwrap().done);
        assert_eq!(fs::read(folder.join("Show/1.mkv")).unwrap(), b"abcdef");
        assert!(!folder.join("Show/1.mkv.part").exists());
        // The same is there already; another one of that name isn't taken.
        assert!(take(0, b"abc").unwrap().done);
        assert!(reception.take(folder, "Show/1.mkv", 0, 9, b"x").is_err());
        assert_eq!(fs::read(folder.join("Show/1.mkv")).unwrap(), b"abcdef");
    }

    #[cfg(unix)]
    #[test]
    fn follows_no_link_out_of_the_folder() {
        let dir = tempfile::tempdir().unwrap();
        let elsewhere = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(elsewhere.path(), dir.path().join("out")).unwrap();
        let reception = Reception::default();
        assert!(reception.take(dir.path(), "out/a.mkv", 0, 1, b"a").is_err());
        assert!(!elsewhere.path().join("a.mkv").exists());
        let file = elsewhere.path().join("b");
        std::os::unix::fs::symlink(&file, dir.path().join("b.mkv.part")).unwrap();
        assert!(reception.take(dir.path(), "b.mkv", 0, 1, b"a").is_err());
        assert!(!file.exists());
    }
}
