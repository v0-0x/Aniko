//! The anime on this computer.

pub mod folders;
mod matcher;
mod missing;
mod numbering;
mod parse;
mod scanner;
mod store;
pub mod trash;
mod watcher;

use std::collections::{BTreeMap, HashMap};
use std::fs::Metadata;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::anilist::MediaId;
use crate::util::format::file_size;
use crate::util::text::first_non_empty;

pub use matcher::Catalogue;
pub use missing::Missing;
pub use numbering::{Numbering, natural_order};
pub use parse::{
    Parsed, Release, SUBTITLE_EXTENSIONS, is_subtitles, is_video, parse, parse_release,
};
pub use scanner::{ScanProgress, ScanResult, scan};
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
}

impl LocalFile {
    /// A file as it's found, not matched to anything yet.
    pub fn found(path: PathBuf, meta: &Metadata, folders: &[PathBuf]) -> Self {
        let parsed = parse(&path, folders);
        Self {
            path,
            size: meta.len() as i64,
            mod_time: scanner::modified(meta),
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
    /// episode: one matched by hand, then the surer match, then the bigger.
    fn is_better_than(&self, other: &Self) -> bool {
        let rank = |f: &Self| (f.locked, f.match_score, f.size);
        rank(self) > rank(other)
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
    }
}
