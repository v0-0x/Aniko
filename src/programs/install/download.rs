//! Getting programs from their releases on GitHub.

use std::borrow::Cow;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use serde::Deserialize;
use ureq::Body;
use ureq::http::Response;
use ureq::http::header::{CONTENT_RANGE, ETAG, IF_RANGE, RANGE};
use zip::ZipArchive;

use super::Progress;
use crate::backend::Backend;
use crate::paths;
use crate::util::format::file_size;
use crate::util::{Error, Result, checksum, http};

/// Files are fetched in pieces of this size, each of which can be tried again.
const PIECE: u64 = 4 << 20;
/// How long one may take.
const PATIENCE: Duration = Duration::from_secs(120);
const TRIES: u32 = 4;
const LARGEST: u64 = 1 << 30;

/// The newest version of a program.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Release {
    pub tag_name: String,
    assets: Vec<Asset>,
}

/// A file of it.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Asset {
    pub name: String,
    browser_download_url: String,
    size: u64,
    digest: Option<String>,
}

impl Release {
    pub fn newest(repository: &str) -> Result<Self> {
        let url = format!("https://api.github.com/repos/{repository}/releases/latest");
        http::get_json(&url)
            .map_err(|e| Error(format!("GitHub doesn't say what's the newest version. {e}")))
    }

    /// The file whose name gives the most, among those it's asked of.
    pub fn best<T: Ord>(&self, rank: impl Fn(&str) -> Option<T>) -> Result<&Asset> {
        let ranked = self.assets.iter().filter_map(|a| Some((rank(&a.name)?, a)));
        let best = ranked.max_by(|(a, _), (b, _)| a.cmp(b));
        best.map(|(_, asset)| asset)
            .ok_or_else(|| Error::new("Its newest version has no file for this computer."))
    }

    pub fn file(&self, name: &str) -> Result<&Asset> {
        self.best(|other| (other == name).then_some(()))
    }
}

/// What installing a program takes.
pub struct Work<'a> {
    backend: &'a Backend,
    program: &'static str,
    /// Where all programs go.
    pub dir: PathBuf,
}

impl<'a> Work<'a> {
    pub fn new(backend: &'a Backend, program: &'static str) -> Result<Self> {
        let dir = paths::programs_dir();
        fs::create_dir_all(&dir)
            .map_err(|e| Error(format!("Sabiko can't write to {}: {e}", dir.display())))?;
        Ok(Self {
            backend,
            program,
            dir,
        })
    }

    pub fn say(&self, message: impl Into<String>, done: Option<f32>) {
        let progress = Progress {
            message: message.into(),
            done,
            has_failed: false,
        };
        self.backend.installer.set(self.program, progress);
        self.backend.redraw();
    }

    /// Downloads a file under a name of its own into the programs' folder,
    /// and makes sure that it's whole.
    pub fn download(&self, asset: &Asset) -> Result<PathBuf> {
        let to = self.dir.join(format!("part-{}", asset.name));
        self.fetch(&asset.browser_download_url, &to)?;
        checksum::check(&to, asset.size, asset.digest.as_deref())?;
        Ok(to)
    }

    pub fn fetch(&self, url: &str, to: &Path) -> Result<()> {
        self.say("Downloading…", None);
        let say = |done: u64, size: u64| {
            let shown = |bytes: u64| file_size(bytes.cast_signed());
            let message = format!("Downloading… {} of {}", shown(done), shown(size));
            self.say(message, Some(done as f32 / size.max(1) as f32));
        };
        fetch(url, to, say).map_err(|e| Error(format!("The download didn't work. {e}")))
    }

    /// Puts a file where the program is looked for.
    pub fn put(&self, file: &Path, name: &str) -> Result<()> {
        move_patiently(file, &self.dir.join(name))
            .map_err(|e| Error(format!("{name} couldn't be put in its place: {e}")))
    }

    /// Takes the programs with these names out of an archive.
    pub fn unpack(&self, archive: &Path, names: &[&str]) -> Result<()> {
        self.say("Unpacking…", None);
        let couldnt = |e: String| Error(format!("The download couldn't be unpacked. {e}"));
        let mut zip = ZipArchive::new(File::open(archive)?).map_err(|e| couldnt(e.to_string()))?;
        for name in names {
            let is_it = |path: &String| path.rsplit('/').next() == Some(*name);
            let paths = zip.file_names().flatten().map(Cow::into_owned);
            let path = { paths }.find(is_it);
            let path = path.ok_or_else(|| couldnt(format!("There's no {name} in it.")))?;
            let mut entry = zip.by_name(&path).map_err(|e| couldnt(e.to_string()))?;
            let part = self.dir.join(format!("part-{name}"));
            let mut limited = entry.by_ref().take(LARGEST);
            io::copy(&mut limited, &mut File::create(&part)?)?;
            self.put(&part, name)?;
        }
        fs::remove_file(archive)?;
        Ok(())
    }
}

/// Moves a file or folder, over an older one if there is one. Windows refuses
/// while a virus scanner looks at it.
pub fn move_patiently(from: &Path, to: &Path) -> io::Result<()> {
    for _ in 0..40 {
        match fs::rename(from, to) {
            Err(e) if e.kind() == io::ErrorKind::PermissionDenied => {
                thread::sleep(Duration::from_millis(500));
            }
            done => return done,
        }
    }
    fs::rename(from, to)
}

/// Downloads a file piece by piece, and says how much of it is there.
fn fetch(url: &str, to: &Path, say: impl Fn(u64, u64)) -> Result<()> {
    let mut file = File::create(to)?;
    let mut done = 0;
    let mut version = String::new();
    loop {
        let mut piece = patiently(|| get_piece(url, done, &version))?;
        if done > 0 && piece.start == 0 {
            // It was replaced meanwhile, or can't be had in pieces.
            file = OpenOptions::new().write(true).truncate(true).open(to)?;
        }
        done = piece.start + piece.bytes.len() as u64;
        if piece.size > LARGEST || piece.start > done {
            return Err(Error::new("It's too large."));
        }
        file.write_all(&piece.bytes)?;
        say(done, piece.size);
        if done >= piece.size {
            return Ok(());
        }
        if piece.bytes.is_empty() {
            return Err(Error::new("It ended early."));
        }
        version = std::mem::take(&mut piece.version);
    }
}

struct Piece {
    start: u64,
    bytes: Vec<u8>,
    /// How large the whole file is.
    size: u64,
    /// What tells this version of the file from others.
    version: String,
}

fn get_piece(url: &str, start: u64, version: &str) -> Result<Piece> {
    let end = start + PIECE - 1;
    let mut request = http::AGENT
        .get(url)
        .config()
        .timeout_global(Some(PATIENCE))
        .build()
        .header(RANGE, format!("bytes={start}-{end}"));
    if !version.is_empty() {
        request = request.header(IF_RANGE, version);
    }
    let mut response = request.call()?;
    let status = response.status().as_u16();
    let version = header(&response, ETAG.as_str());
    let range = header(&response, CONTENT_RANGE.as_str());
    let (start, size) = match status {
        200 => (0, None),
        206 => {
            let size = range.rsplit('/').next().and_then(|size| size.parse().ok());
            (start, size)
        }
        _ => return Err(Error(format!("The server says {}.", response.status()))),
    };
    let mut bytes = Vec::new();
    let body = response.body_mut().as_reader();
    body.take(LARGEST).read_to_end(&mut bytes)?;
    Ok(Piece {
        start,
        size: size.unwrap_or(start + bytes.len() as u64),
        bytes,
        version,
    })
}

fn header(response: &Response<Body>, name: &str) -> String {
    let value = response.headers().get(name).and_then(|v| v.to_str().ok());
    value.unwrap_or_default().to_owned()
}

/// Tries something again after a pause.
fn patiently<T>(work: impl Fn() -> Result<T>) -> Result<T> {
    for pause in 1..TRIES {
        if let Ok(done) = work() {
            return Ok(done);
        }
        thread::sleep(Duration::from_secs(2 * u64::from(pause)));
    }
    work()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_right_file() {
        let release: Release = serde_json::from_str(
            r#"{"tag_name": "v1", "assets": [{"name": "a-9.zip"}, {"name": "a-10.zip"}, {"name": "b"}]}"#,
        )
        .unwrap();
        let number = |name: &str| -> Option<u32> {
            let number = name.strip_prefix("a-")?.strip_suffix(".zip")?;
            number.parse().ok()
        };
        assert_eq!(release.best(number).unwrap().name, "a-10.zip");
        assert_eq!(release.file("b").unwrap().name, "b");
        assert!(release.file("c").is_err());
    }
}
