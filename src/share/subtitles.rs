//! The subtitle files next to a video, for who plays it from here.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::library::is_subtitles;

/// Larger than any of these are.
pub const MAX: u64 = 32 << 20;

/// A subtitle file of a video.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Subtitles {
    pub name: String,
    pub path: PathBuf,
    /// What its name says besides the video's, which is mostly that.
    pub language: String,
}

/// Those named like the video. Links aren't followed: they may lead anywhere.
pub fn next_to(video: &Path) -> Vec<Subtitles> {
    let (Some(folder), Some(stem)) = (video.parent(), video.file_stem()) else {
        return Vec::new();
    };
    let stem = stem.to_string_lossy();
    let entries = folder.read_dir().into_iter().flatten().flatten();
    let mut all: Vec<Subtitles> = entries
        .filter(|entry| entry.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            let (rest, _) = name.strip_prefix(&*stem)?.rsplit_once('.')?;
            let language = rest.trim_matches(['.', '-', '_', ' ']).to_owned();
            is_subtitles(&entry.path()).then(|| Subtitles {
                language,
                path: entry.path(),
                name,
            })
        })
        .collect();
    all.sort_by(|a, b| a.name.cmp(&b.name));
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_only_the_videos_own() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["1.mkv", "1.en.ass", "1.srt", "2.srt", "1.txt", "secret.srt"] {
            std::fs::write(dir.path().join(name), "x").unwrap();
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink("/etc/passwd", dir.path().join("1.de.srt")).unwrap();
        let found = next_to(&dir.path().join("1.mkv"));
        let found: Vec<_> = found.iter().map(|s| (&*s.name, &*s.language)).collect();
        assert_eq!(found, [("1.en.ass", "en"), ("1.srt", "")]);
    }
}
