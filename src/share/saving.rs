//! Fetching a file of another computer's to keep it: a part at a time, so
//! that it can go on where it was.

use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use ureq::BodyReader;
use ureq::http::StatusCode;

use super::Sharing;
use super::call::AGENT;
use super::lock;
use super::peers::Peer;
use crate::backend::Backend;
use crate::library::Host;
use crate::util::{Error, Result};

/// How much is asked for at once, and how long that may take: one that's
/// switched off meanwhile doesn't say so.
const PART: u64 = 16 << 20;
const PATIENCE: Duration = Duration::from_secs(2 * 60);

/// Why a file doesn't come.
#[derive(Debug)]
pub enum Trouble {
    /// The other computer is away, or was for a moment: it goes on later.
    Away(Error),
    /// Trying again by itself won't help.
    Lasting(Error),
}

impl From<Error> for Trouble {
    fn from(e: Error) -> Self {
        Self::Lasting(e)
    }
}

/// Some of a file.
pub struct Part {
    pub body: BodyReader<'static>,
    /// How large all of the file is.
    pub size: u64,
    /// Another once the file was changed.
    pub version: String,
}

impl Sharing {
    /// Whether a computer can be asked for its files now. An error when it
    /// doesn't share them with this one any more.
    pub fn is_there(&self, id: &str) -> Result<bool> {
        let peers = lock(&self.peers);
        let peer = peers.known(id)?;
        if !peer.known.shares {
            return Err(Error(format!(
                "{} doesn't share its library with this device any more.",
                peer.name()
            )));
        }
        Ok(peer.is_online(Instant::now()))
    }

    /// A file of another computer's from its byte `from` on. `None` when it
    /// isn't the same any more as when its `version` came.
    pub fn part(
        &self,
        b: &Backend,
        path: &Path,
        from: u64,
        version: &str,
    ) -> Result<Option<Part>, Trouble> {
        let (id, there) = Host::parse(path)
            .ok_or_else(|| Error::new("That isn't a file on another computer."))?;
        let target = self.target_if(id, |peer: &Peer| peer.known.shares)?;
        let stream = self.stream(b, &target, there)?;
        let mut request = AGENT
            .get(&stream.url)
            .header("range", format!("bytes={from}-{}", from + PART - 1));
        for (name, value) in &stream.headers {
            request = request.header(name, value);
        }
        if from > 0 && !version.is_empty() {
            request = request.header("if-range", version);
        }
        let request = request.config().timeout_global(Some(PATIENCE)).build();
        let away = |why: String| Trouble::Away(Error(format!("{}: {why}", target.name)));
        let answer = request.call().map_err(|e| away(e.to_string()))?;
        let header = |name| answer.headers().get(name).and_then(|v| v.to_str().ok());
        let version = header("last-modified").unwrap_or_default().to_owned();
        let size = header("content-range").and_then(|range| range.rsplit_once('/')?.1.parse().ok());
        match (answer.status(), size) {
            (StatusCode::PARTIAL_CONTENT, Some(size)) => Ok(Some(Part {
                body: answer.into_body().into_reader(),
                size,
                version,
            })),
            // All of it, or nothing from there on.
            (StatusCode::OK | StatusCode::RANGE_NOT_SATISFIABLE, _) if from > 0 => Ok(None),
            (StatusCode::NOT_FOUND | StatusCode::FORBIDDEN, _) => {
                let text = format!("{} doesn't have that file for you any more.", target.name);
                Err(Trouble::Lasting(Error(text)))
            }
            (status, _) => Err(away(format!("it answered {status}"))),
        }
    }

    /// Copies the subtitle files next to a video there to next to its copy
    /// here, `to`. It's worth having without them too.
    pub fn save_subtitles(&self, b: &Backend, path: &Path, to: &Path) -> Result<()> {
        let (id, there) = Host::parse(path)
            .ok_or_else(|| Error::new("That isn't a file on another computer."))?;
        let target = self.target_if(id, |peer: &Peer| peer.known.shares)?;
        let (Some(folder), Some(stem)) = (to.parent(), to.file_stem()) else {
            return Ok(());
        };
        let video = there.rsplit(['/', '\\']).next().unwrap_or(there);
        let video = video.rsplit_once('.').map_or(video, |(stem, _)| stem);
        for file in self.fetch_subtitles(b, &target, there)? {
            // They go by the video's name, which may be another one here.
            let rest = file.name.strip_prefix(video);
            let rest = rest.map_or_else(|| format!(".{}", file.name), str::to_owned);
            let rest = rest.replace(['/', '\\', ':', '*', '?', '"', '<', '>', '|'], "_");
            let name = format!("{}{rest}", stem.to_string_lossy());
            fs::write(folder.join(name), file.bytes)?;
        }
        Ok(())
    }
}
