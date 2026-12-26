//! This library's files, as the others are told of them.

use std::io::Write;
use std::sync::Arc;

use axum::body::Bytes;
use data_encoding::HEXLOWER;
use flate2::Compression;
use flate2::write::GzEncoder;
use serde::Serialize;
use sha2::{Digest, Sha256};

use super::caller::is_shared;
use super::rules::Rules;
use super::{Sharing, lock};
use crate::anilist::MediaId;
use crate::backend::Backend;
use crate::db::to_json;
use crate::library::{Index, LocalFile};

/// A file with what others don't find out by themselves.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Told<'a> {
    #[serde(flatten)]
    file: &'a LocalFile,
    dir: String,
    name: String,
    /// The number in its name.
    aired_episode: i32,
}

/// The files as they're sent, made once for everyone.
pub struct Shared {
    pub version: String,
    pub json: Bytes,
    pub gzipped: Bytes,
}

impl Shared {
    fn new(files: &[&LocalFile]) -> Self {
        let told: Vec<Told<'_>> = files
            .iter()
            .map(|file| Told {
                dir: file.dir().to_string_lossy().into_owned(),
                name: file.name(),
                aired_episode: file.parsed.episode,
                file,
            })
            .collect();
        let json = Bytes::from(to_json(&told));
        let mut encoder = GzEncoder::new(Vec::new(), Compression::fast());
        let gzipped = encoder.write_all(&json).and_then(|()| encoder.finish());
        Self {
            version: version(files),
            // Can't fail: it's written to memory.
            gzipped: gzipped.unwrap_or_default().into(),
            json,
        }
    }
}

/// Changes with anything about the files that matters to others.
fn version(files: &[&LocalFile]) -> String {
    let mut hash = Sha256::new();
    for f in files {
        let line = format!(
            "{}|{}|{}|{}|{}|{}\n",
            f.path.to_string_lossy(),
            f.media_id,
            f.episode,
            f.size,
            f.kind.as_str(),
            f.mod_time
        );
        hash.update(line);
    }
    HEXLOWER.encode(&hash.finalize()[..12])
}

fn shared_files(index: &Index) -> Vec<&LocalFile> {
    let mut files: Vec<&LocalFile> = index.all().filter(|file| is_shared(file)).collect();
    files.sort_by(|a, b| a.path.cmp(&b.path));
    files
}

/// What was made of a library, for as long as that's how it is.
pub type Made = Option<(Arc<Index>, Arc<Shared>)>;

impl Sharing {
    /// The library as one with these rules gets it.
    pub(super) fn shared_files(&self, b: &Backend, rules: Option<&Rules>) -> Arc<Shared> {
        let index = b.files();
        if let Some(rules) = rules {
            let files = shared_files(&index);
            let ids: Vec<MediaId> = index.media_ids().collect();
            let blocked = b.anilist.blocked(rules, &ids);
            let is_allowed = |file: &&LocalFile| !blocked.contains_key(&file.media_id);
            let files: Vec<&LocalFile> = files.into_iter().filter(is_allowed).collect();
            return Arc::new(Shared::new(&files));
        }
        let mut made = lock(&self.shared);
        if let Some((of, shared)) = &*made
            && Arc::ptr_eq(of, &index)
        {
            return Arc::clone(shared);
        }
        let shared = Arc::new(Shared::new(&shared_files(&index)));
        *made = Some((index, Arc::clone(&shared)));
        shared
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::Kind;

    #[test]
    fn tells_of_files_like_aniko() {
        let file = LocalFile {
            path: "/a/é 1.mkv".into(),
            media_id: 5,
            episode: 2,
            size: 10,
            kind: Kind::Main,
            mod_time: 99,
            ..LocalFile::default()
        };
        assert_eq!(version(&[&file]), "9f0294d91c3a032a95526ec5");
        let ignored = LocalFile {
            ignored: true,
            ..file.clone()
        };
        let unmatched = LocalFile {
            media_id: 0,
            ..file.clone()
        };
        let index = Index::new([ignored, unmatched, file.clone()]);
        assert_eq!(shared_files(&index), [&file]);
        let shared = Shared::new(&[&file]);
        let told: serde_json::Value = serde_json::from_slice(&shared.json).unwrap();
        assert_eq!(told[0]["dir"], "/a");
        assert_eq!(told[0]["name"], "é 1.mkv");
        assert_eq!(told[0]["mediaId"], 5);
        assert_eq!(told[0]["airedEpisode"], 0);
        let back: Vec<LocalFile> = serde_json::from_slice(&shared.json).unwrap();
        assert_eq!(back, [file]);
        let mut read = String::new();
        let mut decoder = flate2::read::GzDecoder::new(&shared.gzipped[..]);
        std::io::Read::read_to_string(&mut decoder, &mut read).unwrap();
        assert_eq!(read.as_bytes(), &shared.json[..]);
    }
}
