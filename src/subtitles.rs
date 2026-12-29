//! Subtitles for an episode that came without: AnimeTosho keeps those of
//! every release, each on its own.

use std::cmp::Ordering;
use std::collections::HashSet;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::thread;

use lzma_rust2::XzReader;
use regex::Regex;
use serde::{Deserialize, Deserializer};
use url::Url;

use crate::anilist::MediaId;
use crate::backend::Backend;
use crate::episodes;
use crate::library::{is_subtitles, is_video, parse_release};
use crate::paths;
use crate::player::language_name;
use crate::providers::{TorrentProvider, TorrentQuery, TorrentResult};
use crate::torrents::animetosho::{AnimeTosho, FEED};
use crate::util::text::{file_name, regex};
use crate::util::{Error, Result, http};

/// How many releases are looked into: the others mostly have the same ones.
const RELEASES: usize = 8;

/// No subtitles are larger, however well they were packed.
const LARGEST: u64 = 48 << 20;

/// Releases as long as the video, but for the odd second, are cut like it.
const SAME_LENGTH: f64 = 1.5;

/// Subtitles there are for an episode.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    /// As the player calls it.
    pub language: String,
    code: String,
    /// What the release calls them, often nothing.
    pub name: String,
    pub release: String,
    pub group: String,
    /// Only the text on screen, which goes with a dub.
    pub is_signs: bool,
    /// The release's own, in seconds.
    length: Option<f64>,
    extension: String,
    url: String,
}

impl Found {
    /// Whether they were made for a video as long as this one.
    pub fn fits(&self, length: f64) -> bool {
        self.length
            .is_some_and(|own| (own - length).abs() <= SAME_LENGTH)
    }

    /// Those that fit the video best first, and whole ones before signs.
    pub fn better(&self, other: &Self, length: f64) -> Ordering {
        let key = |found: &Self| (found.is_signs, !found.fits(length));
        key(self).cmp(&key(other))
    }
}

/// What's known of a torrent.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Torrent {
    files: Vec<File>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct File {
    #[serde(deserialize_with = "or_default")]
    filename: String,
    #[serde(deserialize_with = "or_default")]
    info: FileInfo,
    #[serde(deserialize_with = "or_default")]
    attachments: Vec<Attachment>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct FileInfo {
    #[serde(deserialize_with = "or_default")]
    mediainfo: String,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Attachment {
    #[serde(rename = "type", deserialize_with = "or_default")]
    kind: String,
    #[serde(deserialize_with = "or_default")]
    url: String,
    #[serde(deserialize_with = "or_default")]
    info: TrackInfo,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct TrackInfo {
    #[serde(deserialize_with = "or_default")]
    language_code: String,
    #[serde(deserialize_with = "or_default")]
    name: String,
    #[serde(deserialize_with = "or_default")]
    forced: bool,
}

/// What it doesn't know, or says otherwise, costs only that.
fn or_default<'de, D, T>(json: D) -> std::result::Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: serde::de::DeserializeOwned + Default,
{
    let value = serde_json::Value::deserialize(json)?;
    Ok(serde_json::from_value(value).unwrap_or_default())
}

/// Looks for an episode's subtitles in every language.
pub fn find(backend: &Backend, id: MediaId, episode: i32) -> Result<Vec<Found>> {
    let known = episodes::fetch(&backend.db, id).unwrap_or_default();
    let query = TorrentQuery {
        media: Some(backend.media(id)?),
        episode,
        anidb_anime: known.anidb_id,
        anidb_episode: known.get(episode).map_or(0, |e| e.anidb_id),
        ..TorrentQuery::default()
    };
    let releases = worth_a_look(AnimeTosho.smart_search(&query)?);
    let looks: Vec<_> = thread::scope(|scope| {
        let looks = releases.iter().map(|release| {
            let look = move || -> Result<Vec<Found>> {
                let torrent: Torrent = http::get_json(&details(release)?)?;
                Ok(subtitles_of(&torrent, release, episode))
            };
            scope.spawn(look)
        });
        let looks: Vec<_> = looks.collect();
        let failed = |_| Err(Error::new("AnimeTosho's answer can't be read."));
        let done = looks
            .into_iter()
            .map(|look| look.join().unwrap_or_else(failed));
        done.collect()
    });
    let mut found = Vec::new();
    let mut trouble = None;
    for look in looks {
        match look {
            Ok(subtitles) => found.extend(subtitles),
            Err(e) => trouble = Some(e),
        }
    }
    match trouble {
        Some(e) if found.is_empty() => Err(e),
        _ => Ok(found),
    }
}

/// Where AnimeTosho tells what's in a release: its page has the number.
fn details(release: &TorrentResult) -> Result<String> {
    let number = release.link.rsplit('/').next().unwrap_or_default();
    let number: u64 = number
        .parse()
        .map_err(|_| Error::new("AnimeTosho's answer can't be read."))?;
    Ok(format!("{FEED}show=torrent&id={number}"))
}

/// One release of each group: another size of the video has the same ones.
fn worth_a_look(releases: Vec<TorrentResult>) -> Vec<TorrentResult> {
    let mut groups = HashSet::new();
    let (batches, mut chosen): (Vec<_>, Vec<_>) = releases.into_iter().partition(|r| r.is_batch);
    // Those take long to look into, and are the same again.
    if chosen.len() < 3 {
        chosen.extend(batches);
    }
    chosen.retain(|r| r.release_group.is_empty() || groups.insert(r.release_group.to_lowercase()));
    chosen.truncate(RELEASES);
    chosen
}

fn subtitles_of(torrent: &Torrent, release: &TorrentResult, episode: i32) -> Vec<Found> {
    let mut videos = torrent
        .files
        .iter()
        .filter(|file| is_video(Path::new(&file.filename)));
    let is_only = videos.clone().count() == 1;
    let is_it = |file: &&File| is_only || parse_release(&file.filename).episode == Some(episode);
    let Some(file) = videos.find(is_it) else {
        return Vec::new();
    };
    let length = length(&file.info.mediainfo);
    let subtitles = file.attachments.iter().filter(|a| a.kind == "subtitle");
    let found = subtitles.filter_map(|track| {
        let info = &track.info;
        let name = info.name.replace('_', " ").trim().to_owned();
        let says = |word| name.to_lowercase().contains(word);
        let language = language_name(&info.language_code);
        Some(Found {
            language: if language.is_empty() {
                "Unknown language".to_owned()
            } else {
                language.to_owned()
            },
            code: info.language_code.clone(),
            is_signs: info.forced || says("sign") || says("song") || says("forced"),
            name,
            release: release.name.clone(),
            group: release.release_group.clone(),
            length,
            extension: extension(&track.url)?,
            url: track.url.clone(),
        })
    });
    found.collect()
}

/// What kind of file is in there, if it's one the player takes.
fn extension(address: &str) -> Option<String> {
    let address = Url::parse(address).ok().filter(|a| a.scheme() == "https")?;
    let (_, name) = address.query_pairs().find(|(key, _)| key == "filename")?;
    let name = Path::new(name.strip_suffix(".xz")?);
    let extension = name.extension()?.to_str()?.to_lowercase();
    is_subtitles(name).then_some(extension)
}

/// How long a video is, in seconds, as MediaInfo says: `1 h 2 min`,
/// `23 min 40 s`.
fn length(info: &str) -> Option<f64> {
    static LINE: LazyLock<Regex> = LazyLock::new(|| regex(r"(?m)^Duration\s*:\s*(.+?)\s*$"));
    static PART: LazyLock<Regex> = LazyLock::new(|| regex(r"(\d+)\s*(h|min|ms|s)\b"));
    let line = LINE.captures(info)?.get(1)?.as_str();
    let parts = PART.captures_iter(line).filter_map(|part| {
        let count: f64 = part[1].parse().ok()?;
        let seconds = match &part[2] {
            "h" => 3600.0,
            "min" => 60.0,
            "s" => 1.0,
            _ => 0.001,
        };
        Some(count * seconds)
    });
    Some(parts.sum()).filter(|length| *length > 0.0)
}

/// Downloads them to where they're found again: next to `video`, or for one
/// that isn't on this computer, in Sabiko's own folder.
pub fn get(found: &Found, video: Option<&Path>, id: MediaId, episode: i32) -> Result<PathBuf> {
    let packed = http::get_bytes(&found.url)?;
    let mut text = Vec::new();
    XzReader::new(packed.as_slice(), true)
        .take(LARGEST)
        .read_to_end(&mut text)
        .map_err(|e| Error(format!("The subtitles can't be unpacked: {e}")))?;
    if text.is_empty() {
        return Err(Error::new("There's nothing in those subtitles."));
    }
    if let Some(video) = video
        && let (Some(dir), Some(stem)) = (video.parent(), video.file_stem())
    {
        let stem = stem.to_string_lossy();
        match save(dir, &stem, found, &text) {
            Ok(path) => return Ok(path),
            // A folder others own, or a full drive.
            Err(e) => crate::log!("subtitles: {}: {e}", dir.display()),
        }
    }
    let dir = own_dir(id, episode);
    fs::create_dir_all(&dir)?;
    save(&dir, &format!("Episode {episode}"), found, &text)
}

/// Saves them under the video's name, as players look for them, and never
/// over other ones.
fn save(dir: &Path, stem: &str, found: &Found, text: &[u8]) -> Result<PathBuf> {
    let about = format!("{} {}", found.group, found.name);
    let about: String = file_name(&about).chars().take(60).collect();
    // The language is last: players look for it there.
    let ending = [found.code.as_str(), &found.extension];
    let ending: Vec<_> = ending.into_iter().filter(|part| !part.is_empty()).collect();
    let ending = ending.join(".");
    for number in 1..100 {
        let again = if number == 1 {
            String::new()
        } else {
            format!(" {number}")
        };
        let path = dir.join(format!("{stem}.{about}{again}.{ending}"));
        if !path.exists() {
            fs::write(&path, text)?;
            return Ok(path);
        }
        if fs::read(&path).is_ok_and(|there| there == text) {
            return Ok(path);
        }
    }
    Err(Error::new("There are too many subtitles for it already."))
}

fn own_dir(id: MediaId, episode: i32) -> PathBuf {
    let dir = paths::data_dir().join("subtitles");
    dir.join(format!("{id}-{episode}"))
}

/// Those downloaded for an episode that aren't next to its video.
pub fn kept(id: MediaId, episode: i32) -> Vec<PathBuf> {
    let files = own_dir(id, episode).read_dir().into_iter().flatten();
    let mut files: Vec<_> = files.flatten().map(|file| file.path()).collect();
    files.retain(|file| is_subtitles(file));
    files.sort();
    files
}

#[cfg(test)]
mod tests {
    use super::*;

    const ADDRESS: &str = "https://storage.example/1f0e.xz?filename=Show+-+01_track4.eng.ass.xz";

    fn release(group: &str, is_batch: bool) -> TorrentResult {
        TorrentResult {
            name: format!("[{group}] Show"),
            release_group: group.to_owned(),
            is_batch,
            ..TorrentResult::default()
        }
    }

    #[test]
    fn reads_what_animetosho_knows() {
        let torrent = serde_json::json!({"id": 1, "files": [
            {"filename": "Show - 01.mkv", "info": {"mediainfo":
                "General\nDuration     : 23 min 40 s\nVideo\nDuration : 1 h 2 min"},
             "attachments": [
                {"type": "subtitle", "url": ADDRESS, "info":
                    {"language_code": "eng", "name": "Full_Subs", "forced": false}},
                {"type": "subtitle", "url": ADDRESS, "info":
                    {"language_code": "ger", "name": null, "forced": true}},
                {"type": "subtitle", "url": "only-a-name.ass.xz", "info": {}},
                {"type": "font", "url": ADDRESS, "info": null},
             ]},
            {"filename": "Show - 02.mkv", "info": null, "attachments": null},
        ]});
        let torrent: Torrent = serde_json::from_value(torrent).unwrap();
        let found = subtitles_of(&torrent, &release("Group", true), 1);
        let [full, signs] = found.as_slice() else {
            panic!("{found:?}");
        };
        assert_eq!((&*full.language, &*full.name), ("English", "Full Subs"));
        assert_eq!((&*signs.language, signs.is_signs), ("German", true));
        assert_eq!(full.extension, "ass");
        assert!(full.fits(1420.8) && !full.fits(1430.0));
        assert_eq!(full.better(signs, 0.0), Ordering::Less);
        assert!(subtitles_of(&torrent, &release("Group", true), 3).is_empty());
    }

    #[test]
    fn looks_into_one_release_of_each_group() {
        let all = ["A", "a", "B", "C", ""].map(|group| release(group, false));
        let all = [&all[..], &[release("D", true)]].concat();
        let chosen = worth_a_look(all);
        let groups: Vec<_> = chosen.iter().map(|r| r.release_group.as_str()).collect();
        assert_eq!(groups, ["A", "B", "C", ""]);
        assert_eq!(worth_a_look(vec![release("D", true)]).len(), 1);
    }

    #[test]
    fn asks_for_a_release_by_its_number() {
        let link = "https://animetosho.net/view/687355".to_owned();
        let release = TorrentResult {
            link,
            ..release("A", false)
        };
        let address = details(&release).unwrap();
        assert!(address.ends_with("/json?show=torrent&id=687355"));
        assert!(details(&self::release("A", false)).is_err());
    }

    #[test]
    fn never_saves_over_other_subtitles() {
        let dir = tempfile::tempdir().unwrap();
        let found = Found {
            language: "English".into(),
            code: "eng".into(),
            name: "Full: Subs".into(),
            release: String::new(),
            group: "Group".into(),
            is_signs: false,
            length: None,
            extension: "ass".into(),
            url: String::new(),
        };
        let save = |text: &[u8]| {
            let path = save(dir.path(), "Show - 01", &found, text).unwrap();
            path.file_name().unwrap().to_str().unwrap().to_owned()
        };
        assert_eq!(save(b"one"), "Show - 01.Group Full： Subs.eng.ass");
        assert_eq!(save(b"two"), "Show - 01.Group Full： Subs 2.eng.ass");
        assert_eq!(save(b"one"), "Show - 01.Group Full： Subs.eng.ass");
    }
}
