//! The folder of downloaded manga, kept the way comic readers (Komga,
//! Kavita, Mihon…) expect, and shared with Aniko:
//!
//! ```text
//! <folder>/<Title> [anilist-<id>]/
//!     series.json                AniList's facts about the manga
//!     cover.jpg
//!     <Title> - Ch. 012.5.cbz    a chapter
//! ```

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::UNIX_EPOCH;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::archive::Archive;
use super::number;
use crate::anilist::{Media, MediaId};
use crate::library::Host;
use crate::providers::Chapter;
use crate::settings::TitleLanguage;
use crate::util::format::plain_text;
use crate::util::{Error, Result};

const SERIES: &str = "series.json";
const COVER: &str = "cover.jpg";

/// A manga's `series.json`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Series {
    pub anilist_id: MediaId,
    pub mal_id: i64,
    pub title: String,
    pub english: String,
    pub romaji: String,
    pub native: String,
    pub synonyms: Vec<String>,
    pub description: String,
    pub genres: Vec<String>,
    pub format: String,
    pub status: String,
    pub year: i32,
    /// As AniList knows them; 0 when it doesn't.
    pub chapters: i32,
    pub volumes: i32,
    pub country: String,
    pub adult: bool,
    pub site_url: String,
    pub cover_url: String,
    /// Where its chapters came from last.
    pub provider: String,
}

impl Series {
    pub fn new(media: &Media, provider: &str) -> Self {
        let titles = &media.title;
        Self {
            anilist_id: media.id,
            mal_id: media.id_mal.unwrap_or(0),
            title: media.title(TitleLanguage::English).to_owned(),
            english: titles.english.clone(),
            romaji: titles.romaji.clone(),
            native: titles.native.clone(),
            synonyms: media.synonyms.clone(),
            description: plain_text(&media.description),
            genres: media.genres.clone(),
            format: media.format.clone(),
            status: media.status.clone(),
            year: media.year().unwrap_or(0),
            chapters: media.chapters.unwrap_or(0),
            volumes: media.volumes.unwrap_or(0),
            country: media.country_of_origin.clone(),
            adult: media.is_adult,
            site_url: format!("https://anilist.co/manga/{}", media.id),
            cover_url: media.cover().to_owned(),
            provider: provider.to_owned(),
        }
    }
}

/// A downloaded manga.
#[derive(Debug, Clone, Default)]
pub struct Shelf {
    pub series: Series,
    /// Its cover's file, if there's one.
    pub cover: Option<PathBuf>,
    /// How many chapters there are.
    pub count: usize,
    /// The highest one's number.
    pub latest: String,
    /// When the newest came.
    pub updated: i64,
    /// The computer it's on, when that isn't this one.
    pub host: Option<Arc<Host>>,
}

/// A downloaded chapter.
#[derive(Debug, Clone, Default)]
pub struct Volume {
    pub path: PathBuf,
    /// Its number, title, and for one without a number, its provider's id.
    pub chapter: Chapter,
    pub provider: String,
    pub pages: usize,
    pub size: u64,
    /// The computer it's on, when that isn't this one.
    pub host: Option<Arc<Host>>,
}

impl Volume {
    /// Whether it's this chapter of a provider's. A numbered one can come
    /// from any; one without belongs to its source.
    pub fn is(&self, chapter: &Chapter, provider: &str) -> bool {
        if chapter.chapter.is_empty() {
            let is_special = self.chapter.chapter.is_empty();
            return is_special && self.provider == provider && self.chapter.id == chapter.id;
        }
        self.chapter.chapter == chapter.chapter
    }
}

pub struct Library {
    pub dir: PathBuf,
}

impl Library {
    /// All the manga there are, the ones that changed last first.
    pub fn shelves(&self) -> Result<Vec<Shelf>> {
        let mut shelves: Vec<_> = self.folders()?.iter().filter_map(|f| shelf(f)).collect();
        shelves.sort_by_key(|s| -s.updated);
        Ok(shelves)
    }

    /// A manga's chapters, in order.
    pub fn chapters(&self, id: MediaId) -> Vec<Volume> {
        let folder = self.find(id);
        let files = folder.map(|f| chapter_files(&f)).unwrap_or_default();
        let mut chapters: Vec<_> = files.iter().map(|path| volume(path)).collect();
        chapters.sort_by(|a, b| {
            let number = |v: &Volume| number(&v.chapter.chapter).unwrap_or(0.0);
            number(a).total_cmp(&number(b))
        });
        chapters
    }

    /// Where a chapter of a manga is, if it's here.
    pub fn chapter(&self, id: MediaId, provider: &str, chapter: &Chapter) -> Option<PathBuf> {
        let folder = self.find(id)?;
        let path = folder.join(chapter_name(&folder, provider, chapter));
        path.is_file().then_some(path)
    }

    /// Deletes a chapter, and the manga's folder with its last one.
    pub fn delete(&self, id: MediaId, chapter: &Path) -> Result<()> {
        let missing = || Error::new("That chapter isn't in the manga folder.");
        let folder = self.find(id).ok_or_else(missing)?;
        if chapter.parent() != Some(&folder) {
            return Err(missing());
        }
        fs::remove_file(chapter)?;
        if chapter_files(&folder).is_empty() {
            for file in [SERIES, COVER] {
                let _ = fs::remove_file(folder.join(file));
            }
            // Not when something else is in it.
            let _ = fs::remove_dir(&folder);
        }
        Ok(())
    }

    /// Makes the folder of a manga, or brings the one there is up to date.
    pub fn prepare(&self, series: &Series) -> Result<PathBuf> {
        let folder = self.find(series.anilist_id).unwrap_or_else(|| {
            let name = folder_name(&series.title, series.anilist_id);
            self.dir.join(name)
        });
        fs::create_dir_all(&folder)?;
        let json = serde_json::to_vec_pretty(series).unwrap_or_default();
        let temporary = folder.join("series.json.tmp");
        fs::write(&temporary, json)?;
        fs::rename(temporary, folder.join(SERIES))?;
        Ok(folder)
    }

    fn folders(&self) -> Result<Vec<PathBuf>> {
        let entries = match fs::read_dir(&self.dir) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            entries => entries?,
        };
        let folders = entries.flatten().map(|e| e.path());
        Ok(folders.filter(|path| path.is_dir()).collect())
    }

    fn find(&self, id: MediaId) -> Option<PathBuf> {
        let mut folders = self.folders().ok()?;
        let end = format!("[anilist-{id}]");
        let is_named = |f: &PathBuf| f.to_str().is_some_and(|name| name.ends_with(&end));
        let named = folders.iter().position(is_named);
        // One renamed by hand still says what it is.
        let is_it = |f: &PathBuf| series(f).is_some_and(|s| s.anilist_id == id);
        let found = named.or_else(|| folders.iter().position(is_it))?;
        Some(folders.swap_remove(found))
    }
}

pub fn cover_file(folder: &Path) -> PathBuf {
    folder.join(COVER)
}

fn series(folder: &Path) -> Option<Series> {
    let raw = fs::read(folder.join(SERIES)).ok()?;
    let series: Series = serde_json::from_slice(&raw).ok()?;
    (series.anilist_id > 0).then_some(series)
}

/// Which manga a folder is of.
pub fn series_of(folder: &Path) -> Option<MediaId> {
    series(folder).map(|series| series.anilist_id)
}

fn chapter_files(folder: &Path) -> Vec<PathBuf> {
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    let is_chapter = |path: &PathBuf| {
        let end = path.extension().and_then(|e| e.to_str());
        end.is_some_and(|e| e.eq_ignore_ascii_case("cbz")) && path.is_file()
    };
    entries.map(|e| e.path()).filter(is_chapter).collect()
}

fn shelf(folder: &Path) -> Option<Shelf> {
    let series = series(folder)?;
    let files = chapter_files(folder);
    let numbers = files.iter().filter_map(|path| number_in(path));
    let latest = numbers.max_by(|a, b| {
        let number = |n: &String| number(n).unwrap_or(0.0);
        number(a).total_cmp(&number(b))
    });
    let changed = |path: &PathBuf| {
        let at = path.metadata().and_then(|m| m.modified()).ok()?;
        Some(at.duration_since(UNIX_EPOCH).ok()?.as_secs() as i64)
    };
    Some(Shelf {
        series,
        cover: Some(cover_file(folder)).filter(|c| c.is_file()),
        count: files.len(),
        latest: latest.unwrap_or_default(),
        updated: files.iter().filter_map(changed).max().unwrap_or(0),
        host: None,
    })
}

fn volume(path: &Path) -> Volume {
    let mut volume = Volume {
        path: path.to_owned(),
        size: path.metadata().map_or(0, |m| m.len()),
        ..Volume::default()
    };
    volume.chapter.chapter = number_in(path).unwrap_or_default();
    if let Ok(mut archive) = Archive::open(path) {
        volume.pages = archive.page_count();
        if let Some(info) = archive.info() {
            if !info.number.is_empty() {
                volume.chapter.chapter = info.number;
            }
            volume.chapter.title = info.title;
            volume.chapter.id = info.chapter_id;
            volume.provider = info.provider;
        }
    }
    volume
}

fn folder_name(title: &str, id: MediaId) -> String {
    format!("{} [anilist-{id}]", safe_name(title))
}

/// A chapter's file name: the manga's title and its number, padded for the
/// files to sort. One without a number is named by where it's from.
pub fn chapter_name(folder: &Path, provider: &str, chapter: &Chapter) -> String {
    if chapter.chapter.is_empty() {
        let key = Sha256::digest(format!("{provider}\0{}", chapter.id));
        let key: String = key[..16].iter().map(|byte| format!("{byte:02x}")).collect();
        return format!("Special-{key}.cbz");
    }
    let name = folder.file_name().and_then(|n| n.to_str()).unwrap_or("");
    let title = name
        .rsplit_once(" [anilist-")
        .map_or(name, |(title, _)| title);
    format!("{title} - Ch. {}.cbz", padded(&chapter.chapter))
}

/// 7 as `007`, 12.5 as `012.5`; and 0 as it is.
fn padded(number: &str) -> String {
    let (whole, fraction) = number.split_once('.').unwrap_or((number, ""));
    match (whole.trim_start_matches('0'), fraction) {
        ("", "") => "0".to_owned(),
        (_, "") => format!("{whole:0>3}"),
        _ => format!("{whole:0>3}.{fraction}"),
    }
}

/// The number in a chapter's file name.
fn number_in(path: &Path) -> Option<String> {
    let (_, number) = path.file_stem()?.to_str()?.rsplit_once(" - Ch. ")?;
    let (whole, fraction) = number.split_once('.').unwrap_or((number, ""));
    let whole = Some(whole.trim_start_matches('0')).filter(|w| !w.is_empty());
    let whole = whole.unwrap_or("0");
    Some(match fraction {
        "" => whole.to_owned(),
        fraction => format!("{whole}.{fraction}"),
    })
}

/// A title fit for a file name on every system.
fn safe_name(title: &str) -> String {
    const MAX: usize = 120;
    let is_bad = |c: char| r#"<>:"/\|?*"#.contains(c) || c.is_control();
    let words = title.replace(is_bad, " ");
    let mut name = words.split_whitespace().collect::<Vec<_>>().join(" ");
    let end = (0..=MAX.min(name.len())).rev();
    name.truncate(
        end.into_iter()
            .find(|i| name.is_char_boundary(*i))
            .unwrap_or(0),
    );
    match name.trim_end_matches(['.', ' ']) {
        "" => "Manga".to_owned(),
        name => name.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::super::archive::Writer;
    use super::*;

    fn numbered(number: &str) -> Chapter {
        Chapter {
            id: format!("id-{number}"),
            chapter: number.into(),
            ..Chapter::default()
        }
    }

    #[test]
    fn names_files_to_sort() {
        let folder = PathBuf::from("/manga/Yotsuba&! [anilist-5]");
        let name = |chapter: &Chapter| chapter_name(&folder, "site", chapter);
        assert_eq!(name(&numbered("7")), "Yotsuba&! - Ch. 007.cbz");
        assert_eq!(name(&numbered("12.5")), "Yotsuba&! - Ch. 012.5.cbz");
        assert_eq!(name(&numbered("1200")), "Yotsuba&! - Ch. 1200.cbz");
        assert_eq!(name(&numbered("0")), "Yotsuba&! - Ch. 0.cbz");
        let special = name(&Chapter::default());
        assert!(special.starts_with("Special-") && special.len() == 44);
        for number in ["7", "12.5", "1200", "0", "0.5"] {
            let path = folder.join(name(&numbered(number)));
            assert_eq!(number_in(&path).as_deref(), Some(number));
        }
    }

    #[test]
    fn makes_titles_safe() {
        assert_eq!(safe_name("Re:Zero / Part 2..."), "Re Zero Part 2");
        assert_eq!(safe_name("???"), "Manga");
        assert!(safe_name(&"魔".repeat(100)).len() <= 120);
    }

    #[test]
    fn keeps_a_manga_in_its_folder() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library {
            dir: dir.path().join("Manga"),
        };
        assert!(library.shelves().unwrap().is_empty());
        let mut series = Series {
            anilist_id: 5,
            title: "Yotsuba&!".into(),
            ..Series::default()
        };
        let folder = library.prepare(&series).unwrap();
        let add = |chapter: &Chapter| {
            let path = folder.join(chapter_name(&folder, "site", chapter));
            let mut writer = Writer::create(&path, 1).unwrap();
            writer.add_page(b"\xff\xd8\xff").unwrap();
            writer.finish(&series, chapter, "site").unwrap();
            path
        };
        let special = Chapter {
            id: "extra".into(),
            ..Chapter::default()
        };
        let (ten, two) = (add(&numbered("10")), add(&numbered("2")));
        let extra = add(&special);

        let chapters = library.chapters(5);
        let numbers: Vec<_> = chapters
            .iter()
            .map(|v| v.chapter.chapter.as_str())
            .collect();
        assert_eq!(numbers, ["", "2", "10"]);
        assert!(chapters[0].is(&special, "site") && !chapters[0].is(&special, "other"));
        assert!(chapters[1].is(&numbered("2"), "other"));
        assert_eq!(library.chapter(5, "x", &numbered("2")), Some(two.clone()));
        assert_eq!(library.chapter(5, "x", &numbered("3")), None);
        let shelf = &library.shelves().unwrap()[0];
        assert_eq!((shelf.count, shelf.latest.as_str()), (3, "10"));

        // A title that changed keeps its folder.
        series.title = "Yotsuba to".into();
        assert_eq!(library.prepare(&series).unwrap(), folder);
        assert!(library.delete(5, Path::new("/etc/hosts")).is_err());
        for path in [ten, two, extra] {
            library.delete(5, &path).unwrap();
        }
        assert!(!folder.exists());
    }
}
