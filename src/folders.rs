//! The library's folders with the anime their files are matched to.

use crate::anilist::{Media, MediaId};
use crate::backend::Backend;
use crate::library::folders::Folder;
use crate::util::Result;
use crate::util::format::{count, file_size};

/// A folder with the names of the anime its files are matched to.
pub struct Listed {
    pub folder: Folder,
    /// With how many of its files, the most first.
    pub matches: Vec<(MediaId, String, usize)>,
    /// That of the only anime it's matched to.
    pub cover: String,
}

impl Listed {
    /// Looks the names up: not for the window's thread.
    fn new(backend: &Backend, folder: Folder) -> Self {
        let language = backend.settings().ui.title_language;
        let title = |id| match backend.anilist.known_media(id) {
            Some(media) => media.title(language).to_owned(),
            None => format!("AniList {id}"),
        };
        let matches = folder.matches();
        let cover = match matches.as_slice() {
            [(id, _)] => {
                let media = backend.anilist.known_media(*id);
                media.map_or(String::new(), |media| media.cover().to_owned())
            }
            _ => String::new(),
        };
        let matches = matches.into_iter();
        Self {
            cover,
            matches: matches.map(|(id, n)| (id, title(id), n)).collect(),
            folder,
        }
    }

    /// What it's matched to, in words.
    pub fn matched_to(&self) -> String {
        match self.matches.as_slice() {
            [] => "Not matched".to_owned(),
            [(_, title, _)] => title.clone(),
            many => {
                let titles = many.iter().map(|(_, title, n)| format!("{title} ({n})"));
                titles.collect::<Vec<_>>().join(", ")
            }
        }
    }

    /// What there is to say of one with something to match.
    pub fn facts(&self) -> String {
        let folder = &self.folder;
        if folder.files.is_empty() {
            return format!("{}, not scanned yet", count(folder.new, "video"));
        }
        let files = count(folder.files.len(), "file");
        let mut facts = vec![self.matched_to(), files, file_size(folder.size())];
        let unmatched = folder.unmatched();
        if unmatched > 0 && !self.matches.is_empty() {
            facts.push(format!("{unmatched} unmatched"));
        }
        if folder.new > 0 {
            facts.push(format!("{} new since the last scan", folder.new));
        }
        facts.join(" · ")
    }
}

/// All of them, those to put right first.
pub fn all(backend: &Backend) -> Result<Vec<Listed>> {
    let folders = backend.folders()?.into_iter();
    let mut folders: Vec<_> = folders.map(|f| Listed::new(backend, f)).collect();
    // Stable: within these, they stay in the order of their names.
    folders.sort_by_key(|listed| match listed.matches.len() {
        0 => 0,
        1 if listed.folder.unmatched() + listed.folder.new == 0 => 2,
        _ => 1,
    });
    Ok(folders)
}

/// The folders whose files aren't all of the anime yet, those it's likely in
/// first and those with nothing to match last.
pub fn likely(backend: &Backend, media: &Media) -> Result<Vec<Listed>> {
    let is_done = |f: &Folder| {
        let is_its = f.files.iter().all(|f| f.media_id == media.id);
        f.is_usable() && f.new == 0 && is_its
    };
    let mut folders = backend.folders()?;
    folders.retain(|f| !is_done(f));
    folders.sort_by_cached_key(|f| {
        let likeness = (f.likeness(media) * 1000.0) as i32;
        (!f.is_usable(), -likeness)
    });
    let listed = folders.into_iter().map(|f| Listed::new(backend, f));
    Ok(listed.collect())
}
