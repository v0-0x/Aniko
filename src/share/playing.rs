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

use super::call::{AGENT, Call, PATIENCE};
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
        // It may be asleep: that's better said now than by the player.
        let probe = with_query("/api/peer/local/probe", &[("path", there), ("brief", "1")]);
        let patience = if there.starts_with(TORRENT) {
            TORRENT_PATIENCE
        } else {
            PATIENCE
        };
        let probe: Probe = Call::get(&probe).within(patience).json(b, &target)?;
        let subtitles = self.fetch_subtitles(b, &target, there, &probe.external_subs);

        let path = with_query("/api/peer/local/file", &[("path", there)]);
        let request = ("GET", path.as_str(), &[][..]);
        let offset = lock(&self.peers)
            .get(id)
            .map_or(0, |peer| peer.clock_offset);
        let to = (target.id.as_str(), target.key());
        let now = unix_now() + offset;
        let (headers, _) = self.identity.sign(to, &self.asker(b), request, now, true)?;
        let headers = headers.into_iter().map(|(k, v)| (k.to_owned(), v));
        Ok(Playable {
            stream: Stream {
                url: target.url(&path),
                headers: headers.collect(),
                ..Stream::default()
            },
            subtitles,
        })
    }

    /// Copies a video's subtitle files here. It plays without them too.
    fn fetch_subtitles(
        &self,
        b: &Backend,
        target: &super::call::Target,
        video: &str,
        all: &[Subtitles],
    ) -> Vec<PathBuf> {
        let mut hasher = DefaultHasher::new();
        (&target.id, video).hash(&mut hasher);
        let folder = paths::data_dir().join("shared-subtitles");
        // Those of what was played before aren't needed any more.
        let _ = fs::remove_dir_all(&folder);
        let folder = folder.join(format!("{:x}", hasher.finish()));
        let fetch = |subtitles: &Subtitles| -> Result<PathBuf> {
            let there = subtitles.path.to_string_lossy();
            let values = [("path", video), ("external", &there), ("raw", "1")];
            let path = with_query("/api/peer/local/subtitle", &values);
            let mut answer = Call::get(&path).ask(b, target)?;
            // Aniko makes all of them WebVTT.
            let is_vtt = answer.is_vtt();
            let bytes = answer.bytes()?;
            let name = Path::new(&subtitles.name);
            if bytes.len() as u64 > MAX || !is_subtitles(name) {
                return Err(Error::new("those aren't subtitles"));
            }
            let mut to = folder.join(name.file_name().unwrap_or_default());
            if is_vtt {
                to.set_extension("vtt");
            }
            fs::create_dir_all(&folder)?;
            fs::write(&to, bytes)?;
            Ok(to)
        };
        all.iter()
            .take(MOST)
            .filter_map(|subtitles| {
                fetch(subtitles)
                    .inspect_err(|e| crate::log!("sharing: {}: {e}", subtitles.name))
                    .ok()
            })
            .collect()
    }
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

/// A subtitle file next to a video.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Subtitles {
    name: String,
    path: PathBuf,
}
