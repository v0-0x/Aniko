//! What's kept on the disk that can be got again: answers and pictures.

use std::fs;

use crate::db::Db;
use crate::paths;
use crate::util::Result;

#[derive(Debug, Clone, Copy, Default)]
pub struct Kept {
    pub answers: usize,
    pub pictures: usize,
    /// How much room the pictures take.
    pub bytes: u64,
}

impl Kept {
    pub fn count(db: &Db) -> Self {
        let files = fs::read_dir(paths::image_cache_dir()).into_iter().flatten();
        let sizes = files.filter_map(|file| Some(file.ok()?.metadata().ok()?.len()));
        let (pictures, bytes) = sizes.fold((0, 0), |(n, sum), size| (n + 1, sum + size));
        Self {
            answers: db.count_cached(),
            pictures,
            bytes,
        }
    }
}

pub fn delete_pictures() -> Result<()> {
    for file in fs::read_dir(paths::image_cache_dir())? {
        fs::remove_file(file?.path())?;
    }
    Ok(())
}
