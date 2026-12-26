//! Playing a video that's on another computer: the player reads it from
//! there itself, with a ticket that proves it may.

use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};

use serde::Deserialize;
use url::form_urlencoded;

use super::call::Call;
use super::peers::Peer;
use super::{Sharing, lock};
use crate::backend::Backend;
use crate::library::{Host, is_subtitles};
use crate::online::Stream;
use crate::paths;
use crate::util::{Error, Result, unix_now};

/// The most subtitle files taken of a video, and larger than any of them is.
const MOST: usize = 20;
const MAX: u64 = 32 << 20;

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
        let probe: Probe = Call::get(&probe).json(b, &target)?;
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
