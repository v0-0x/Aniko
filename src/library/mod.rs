//! The anime on this computer.

pub mod folders;
mod look;
mod matcher;
mod missing;
mod moves;
mod numbering;
mod parse;
mod scanner;
mod store;
pub mod trash;
mod watcher;

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::anilist::MediaId;
use crate::util::format::file_size;
use crate::util::text::first_non_empty;

pub use look::{Identity, Scope, folders_on, identity};
pub use matcher::Catalogue;
pub use missing::Missing;
pub use moves::Moves;
pub use numbering::{Numbering, natural_order};
pub use parse::{
    Parsed, Release, SUBTITLE_EXTENSIONS, is_subtitles, is_video, parse, parse_release,
};
pub use scanner::{Back, ScanProgress, ScanResult, scan};
pub use store::Store;
pub use watcher::Watcher;

/// What a video is, next to an anime's own episodes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    #[default]
    Main,
    Special,
    /// Creditless openings, trailers and the like.
    #[serde(rename = "nc")]
    Extra,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Main => "main",
            Self::Special => "special",
            Self::Extra => "nc",
        }
    }

    fn parse(name: &str) -> Self {
        match name {
            "main" => Self::Main,
            "nc" | "extra" => Self::Extra,
            _ => Self::Special,
        }
    }
}

/// Another computer at home, whose library is shown with this one's.
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Host {
    pub name: String,
    pub id: String,
}

impl Host {
    /// Named after what Aniko was called first.
    const SCHEME: &str = "kumo://";

    /// How a file of another computer is called here.
    pub fn path(id: &str, there: &str) -> PathBuf {
        format!("{}{id}/{there}", Self::SCHEME).into()
    }

    /// The computer a file is on, and what it's called there; `None` for one
    /// that's here.
    pub fn parse(path: &Path) -> Option<(&str, &str)> {
        let rest = path.to_str()?.strip_prefix(Self::SCHEME)?;
        let (id, there) = rest.split_once('/')?;
        (!id.is_empty() && !there.is_empty()).then_some((id, there))
    }
}

/// A video in one of the library folders.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct LocalFile {
    pub path: PathBuf,
    pub size: i64,
    pub mod_time: i64,
    pub parsed: Parsed,
    /// 0 when it isn't matched to an anime.
    pub media_id: MediaId,
    /// The episode of the matched anime; 0 when it isn't one.
    pub episode: i32,
    pub kind: Kind,
    /// Matched by hand: scans leave it alone.
    pub locked: bool,
    pub ignored: bool,
    pub match_score: f64,
    /// Set for one that's on another computer.
    #[serde(skip)]
    pub host: Option<Arc<Host>>,
    /// The copy of such a file that's kept here, to play it from.
    #[serde(skip)]
    pub saved: Option<PathBuf>,
}

impl LocalFile {
    /// A file as it's found, not matched to anything yet.
    pub fn found(path: PathBuf, (size, mod_time): Identity, folders: &[PathBuf]) -> Self {
        let parsed = parse(&path, folders);
        Self {
            path,
            size,
            mod_time,
            episode: parsed.episode.max(0),
            kind: parsed.kind,
            parsed,
            ..Self::default()
        }
    }

    /// The same file once it's matched by hand.
    pub fn matched(self, id: MediaId, episode: i32) -> Self {
        Self {
            media_id: id,
            episode,
            locked: true,
            ignored: false,
            match_score: 1.0,
            ..self
        }
    }

    /// The title it goes by, for looking its anime up.
    pub fn title(&self) -> &str {
        first_non_empty([&*self.parsed.folder_title, &self.parsed.title])
    }

    pub fn name(&self) -> String {
        if let Some((_, there)) = Host::parse(&self.path) {
            // Its system may separate folders otherwise than this one's.
            let name = there.rsplit(['/', '\\']).next();
            return name.unwrap_or(there).to_owned();
        }
        self.path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    }

    /// What it is of its anime as this episode, in a word or two.
    pub fn number_name(&self, episode: i32) -> String {
        match (self.kind, episode) {
            (Kind::Extra, _) => "Extra".to_owned(),
            (Kind::Special, 0) => "Special".to_owned(),
            (Kind::Special, n) => format!("Special {n}"),
            (Kind::Main, 0) => "No number".to_owned(),
            (Kind::Main, n) => format!("Episode {n}"),
        }
    }

    /// What there is to say of it, next to its name.
    pub fn facts(&self) -> String {
        // Without an anime, there's only what its name says.
        let number = match (self.media_id, self.parsed.episode) {
            (0, n) if n >= 0 && self.parsed.season > 0 => {
                format!("Season {}, episode {n}", self.parsed.season)
            }
            (0, n) if n >= 0 => format!("Episode {n}"),
            (0, _) => String::new(),
            _ => self.number_name(self.episode),
        };
        let by_hand = if self.locked && self.media_id != 0 {
            "matched by hand"
        } else {
            ""
        };
        let facts = [
            number,
            by_hand.to_owned(),
            self.parsed.release_group.clone(),
            file_size(self.size),
        ];
        let facts = facts.into_iter().filter(|fact| !fact.is_empty());
        facts.collect::<Vec<_>>().join(" · ")
    }

    pub fn dir(&self) -> PathBuf {
        self.path.parent().map(PathBuf::from).unwrap_or_default()
    }

    /// Whether to play this one rather than `other` when both are the same
    /// episode: one that's here, one that's saved here, one matched by hand,
    /// then the surer match, then the bigger.
    fn is_better_than(&self, other: &Self) -> bool {
        let is_here = |f: &Self| (f.host.is_none(), f.saved.is_some());
        let rank = |f: &Self| (is_here(f), f.locked, f.match_score, f.size);
        rank(self) > rank(other)
    }
}

/// Whose files are looked at.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub enum Source {
    #[default]
    All,
    Here,
    /// The id of a computer that shares its library.
    Host(String),
}

impl Source {
    pub fn has(&self, file: &LocalFile) -> bool {
        match (self, &file.host) {
            (Self::All, _) | (Self::Here, None) => true,
            (Self::Host(id), Some(host)) => *id == host.id,
            _ => false,
        }
    }
}

/// Every file of the library, by anime.
#[derive(Debug, Default)]
pub struct Index {
    by_media: HashMap<MediaId, Vec<LocalFile>>,
    pub unmatched: Vec<LocalFile>,
    /// Those the user left out of the library.
    pub ignored: Vec<LocalFile>,
}

impl Index {
    pub fn new(files: impl IntoIterator<Item = LocalFile>) -> Self {
        let mut index = Self::default();
        for file in files {
            if file.ignored {
                index.ignored.push(file);
            } else if file.media_id == 0 {
                index.unmatched.push(file);
            } else {
                index.by_media.entry(file.media_id).or_default().push(file);
            }
        }
        for files in index.by_media.values_mut() {
            files.sort_by_cached_key(|f| (f.kind, f.episode, f.name().to_lowercase()));
        }
        index
    }

    pub fn files(&self, id: MediaId) -> &[LocalFile] {
        self.by_media.get(&id).map_or(&[], Vec::as_slice)
    }

    /// The files nothing was found for, by folder.
    pub fn unmatched_by_folder(&self) -> BTreeMap<PathBuf, Vec<LocalFile>> {
        let mut folders: BTreeMap<_, Vec<LocalFile>> = BTreeMap::new();
        for file in &self.unmatched {
            folders.entry(file.dir()).or_default().push(file.clone());
        }
        for files in folders.values_mut() {
            files.sort_by(|a, b| natural_order(&a.name(), &b.name()));
        }
        folders
    }

    /// Every file but the ignored.
    pub fn all(&self) -> impl Iterator<Item = &LocalFile> {
        self.by_media.values().flatten().chain(&self.unmatched)
    }

    pub fn media_ids(&self) -> impl Iterator<Item = MediaId> {
        self.by_media.keys().copied()
    }

    /// The file to play for an episode.
    pub fn episode(&self, id: MediaId, episode: i32) -> Option<&LocalFile> {
        self.files(id)
            .iter()
            .filter(|f| f.kind == Kind::Main && f.episode == episode)
            .reduce(|best, f| if f.is_better_than(best) { f } else { best })
    }

    /// Those of an anime that are on this computer.
    pub fn own(&self, id: MediaId) -> impl Iterator<Item = &LocalFile> {
        self.files(id).iter().filter(|f| f.host.is_none())
    }

    /// What comes from one of the libraries only.
    pub fn of(&self, source: &Source) -> Self {
        Self::new(self.all().filter(|f| source.has(f)).cloned())
    }

    pub fn find(&self, path: &Path) -> Option<&LocalFile> {
        self.all().find(|f| f.path == path)
    }

    /// The numbers of an anime's episodes that are here, in order.
    pub fn episodes(&self, id: MediaId) -> Vec<i32> {
        let mut numbers: Vec<i32> = self
            .files(id)
            .iter()
            .filter(|f| f.kind == Kind::Main && f.episode > 0)
            .map(|f| f.episode)
            .collect();
        numbers.dedup();
        numbers
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plays_the_surest_match() {
        let file = |path: &str, match_score, size, locked| LocalFile {
            path: path.into(),
            media_id: 1,
            episode: 11,
            match_score,
            size,
            locked,
            ..LocalFile::default()
        };
        let sure = file("/a/sure.mkv", 1.0, 1, false);
        let big = file("/a/big.mkv", 0.96, 2, false);
        let index = Index::new([big.clone(), sure.clone()]);
        assert_eq!(index.episode(1, 11), Some(&sure));
        assert_eq!(index.episode(1, 12), None);
        assert_eq!(index.episodes(1), [11]);

        let by_hand = LocalFile {
            locked: true,
            ..big
        };
        let index = Index::new([sure, by_hand.clone()]);
        assert_eq!(index.episode(1, 11), Some(&by_hand));

        let elsewhere = LocalFile {
            host: Some(Arc::default()),
            size: 9,
            ..by_hand.clone()
        };
        let index = Index::new([elsewhere, by_hand.clone()]);
        assert_eq!(index.episode(1, 11), Some(&by_hand));
    }

    #[test]
    fn tells_whose_a_file_is() {
        let path = Host::path("abc", "/anime/A 1.mkv");
        assert_eq!(Host::parse(&path), Some(("abc", "/anime/A 1.mkv")));
        assert_eq!(Host::parse(Path::new("/anime/A 1.mkv")), None);
        assert_eq!(Host::parse(Path::new("kumo://abc")), None);
        let windows = LocalFile {
            path: Host::path("abc", r"D:\Anime\A 2.mkv"),
            ..LocalFile::default()
        };
        assert_eq!(windows.name(), "A 2.mkv");
    }
}
