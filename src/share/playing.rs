//! Playing a video that's on another computer: the player reads it from
//! there itself, with a ticket that proves it may.

use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use serde::Deserialize;
use ureq::BodyReader;
use url::form_urlencoded;

use super::call::{AGENT, Call, PATIENCE, Target};
use super::peers::Peer;
use super::{Sharing, lock};
use crate::backend::Backend;
use crate::library::{Host, is_subtitles};
use crate::online::Stream;
use crate::paths;
use crate::player::Source;
use crate::util::{Error, Result, unix_now};

/// The most subtitle files taken of a video, and larger than any of them is.
const MOST: usize = 20;
const MAX: u64 = 32 << 20;

/// How the path of a torrent that a computer plays for others starts.
pub(super) const TORRENT: &str = "torrent:";

/// How long a torrent may take there until its start has come.
const TORRENT_PATIENCE: Duration = Duration::from_secs(100);

/// Something on another computer, ready to play.
#[derive(Debug, Default)]
pub struct Playable {
    pub stream: Stream,
    /// Its subtitle files, copied here.
    pub subtitles: Vec<PathBuf>,
}

/// A request's address, with `values` as its query.
pub(super) fn with_query(path: &str, values: &[(&str, &str)]) -> String {
    let mut query = form_urlencoded::Serializer::new(String::new());
    query.extend_pairs(values);
    // Players show the end of an address as the video's name.
    format!("{path}?{}", query.finish().replace('+', "%20"))
}

impl Sharing {
    /// Finds out how to play a file of another computer's, by its path here.
    pub fn playable(&self, b: &Backend, path: &Path) -> Result<Playable> {
        let (id, there) = Host::parse(path)
            .ok_or_else(|| Error::new("That isn't a file on another computer."))?;
        let target = self.target_if(id, |peer: &Peer| peer.known.shares)?;
        let copies = self.fetch_subtitles(b, &target, there)?;
        Ok(Playable {
            stream: self.stream(b, &target, there)?,
            subtitles: keep_subtitles(&copies, path),
        })
    }

    /// Where a player gets a file, with a ticket that proves it may.
    pub(super) fn stream(&self, b: &Backend, target: &Target, there: &str) -> Result<Stream> {
        let path = with_query("/api/peer/local/file", &[("path", there)]);
        let request = ("GET", path.as_str(), &[][..]);
        let offset = lock(&self.peers)
            .get(&target.id)
            .map_or(0, |peer| peer.clock_offset);
        let to = (target.id.as_str(), target.key());
        let now = unix_now() + offset;
        let (headers, _) = self.identity.sign(to, &self.asker(b), request, now, true)?;
        let headers = headers.into_iter().map(|(k, v)| (k.to_owned(), v));
        Ok(Stream {
            url: target.url(&path),
            headers: headers.collect(),
            ..Stream::default()
        })
    }

    /// Gets a video's subtitle files. It plays without them too: only when
    /// the computer doesn't answer at all, that's an error.
    pub(super) fn fetch_subtitles(
        &self,
        b: &Backend,
        target: &Target,
        video: &str,
    ) -> Result<Vec<Copy>> {
        // It may be asleep: that's better said now than by the player.
        let probe = with_query("/api/peer/local/probe", &[("path", video), ("brief", "1")]);
        let patience = if video.starts_with(TORRENT) {
            TORRENT_PATIENCE
        } else {
            PATIENCE
        };
        let probe: Probe = Call::get(&probe).within(patience).json(b, target)?;
        let fetch = |subtitles: &Subtitles| -> Result<Copy> {
            let there = subtitles.path.to_string_lossy();
            let values = [("path", video), ("external", &there), ("raw", "1")];
            let path = with_query("/api/peer/local/subtitle", &values);
            let answer = Call::get(&path).ask(b, target)?;
            let bytes = answer.body;
            let name = Path::new(&subtitles.name);
            if bytes.len() as u64 > MAX || !is_subtitles(name) {
                return Err(Error::new("those aren't subtitles"));
            }
            let mut name = PathBuf::from(name.file_name().unwrap_or_default());
            // Aniko makes all of them WebVTT.
            if answer.is_vtt {
                name.set_extension("vtt");
            }
            let name = name.to_string_lossy().into_owned();
            Ok(Copy { name, bytes })
        };
        let all = probe.external_subs.iter().take(MOST);
        let copies = all.filter_map(|subtitles| {
            fetch(subtitles)
                .inspect_err(|e| crate::log!("sharing: {}: {e}", subtitles.name))
                .ok()
        });
        Ok(copies.collect())
    }
}

/// Puts the subtitles of what's played now, `video`, where the player finds
/// them.
fn keep_subtitles(copies: &[Copy], video: &Path) -> Vec<PathBuf> {
    let mut hasher = DefaultHasher::new();
    video.hash(&mut hasher);
    let folder = paths::data_dir().join("shared-subtitles");
    // Those of what was played before aren't needed any more.
    let _ = fs::remove_dir_all(&folder);
    let folder = folder.join(format!("{:x}", hasher.finish()));
    let keep = |copy: &Copy| -> Result<PathBuf> {
        let to = folder.join(&copy.name);
        fs::create_dir_all(&folder)?;
        fs::write(&to, &copy.bytes)?;
        Ok(to)
    };
    let kept = copies.iter().filter_map(|copy| {
        keep(copy)
            .inspect_err(|e| crate::log!("sharing: {}: {e}", copy.name))
            .ok()
    });
    kept.collect()
}

/// A file on another computer, for who can't ask that one: browsers, and
/// ffmpeg for them.
pub struct RemoteFile {
    stream: Stream,
    size: u64,
    /// What's read next.
    rest: Mutex<BodyReader<'static>>,
}

impl RemoteFile {
    /// Opens what [`Sharing::playable`] gave.
    pub fn open(stream: &Stream) -> Result<Self> {
        let (rest, size) = ask_from(stream, 0)?;
        Ok(Self {
            stream: stream.clone(),
            size,
            rest: Mutex::new(rest),
        })
    }
}

/// The rest of a file from its byte `from` on, and the size of all of it.
fn ask_from(stream: &Stream, from: u64) -> Result<(BodyReader<'static>, u64)> {
    let mut request = AGENT
        .get(&stream.url)
        .header("range", format!("bytes={from}-"));
    for (name, value) in &stream.headers {
        request = request.header(name, value);
    }
    let answer = request.call()?;
    let status = answer.status();
    if !status.is_success() {
        let why = match status.as_u16() {
            404 => "The other computer doesn't have that file any more.".to_owned(),
            _ => format!("The other computer answered {status}."),
        };
        return Err(Error(why));
    }
    let range = answer.headers().get("content-range");
    let size = range.and_then(|range| range.to_str().ok()?.rsplit_once('/')?.1.parse().ok());
    let size = size.ok_or_else(|| Error::new("The other computer's answer can't be read."))?;
    Ok((answer.into_body().into_reader(), size))
}

impl Source for RemoteFile {
    fn read(&self, buffer: &mut [u8]) -> io::Result<usize> {
        lock(&self.rest).read(buffer)
    }

    fn seek(&self, to: u64) -> io::Result<u64> {
        let (rest, _) = ask_from(&self.stream, to).map_err(|e| io::Error::other(e.0))?;
        *lock(&self.rest) = rest;
        Ok(to)
    }

    fn size(&self) -> u64 {
        self.size
    }

    fn cancel(&self) {}
}

/// What a computer says of one of its videos.
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Probe {
    external_subs: Vec<Subtitles>,
}

/// One of those files, as it came.
pub(super) struct Copy {
    pub name: String,
    pub bytes: Vec<u8>,
}

/// A subtitle file next to a video.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Subtitles {
    name: String,
    path: PathBuf,
}
