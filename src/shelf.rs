//! The anime there are files of, with what's on the disk, and choosing which
//! of them to show.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::Arc;

use chrono::{Local, NaiveDate, TimeZone};
use serde::{Deserialize, Serialize};

use crate::anilist::{ListEntry, Media, Status};
use crate::library::{Index, Kind, LocalFile, Missing};
use crate::settings::TitleLanguage;

/// How many cards of what's new there are.
const MOST_NEW: usize = 16;

/// An anime there are files of.
#[derive(Clone)]
pub struct Shelved {
    pub media: Arc<Media>,
    pub entry: Option<ListEntry>,
    /// Its episodes in order, then specials, then the rest.
    pub files: Vec<LocalFile>,
    pub episodes: Vec<i32>,
    pub size: i64,
    /// When its newest file came.
    pub added: i64,
    pub resolutions: BTreeSet<String>,
    pub groups: BTreeSet<String>,
    /// Where most of its files on this computer are; empty without any.
    pub dir: PathBuf,
    pub unwatched: usize,
    /// The first episode that wasn't watched.
    pub next: Option<LocalFile>,
}

/// Episodes of an anime that came on the same day.
#[derive(Clone)]
pub struct Batch {
    pub media: Arc<Media>,
    pub episodes: Vec<i32>,
    pub added: i64,
    /// The first that wasn't watched, or else the first.
    pub play: LocalFile,
    pub is_watched: bool,
}

#[derive(Default)]
pub struct Shelf {
    pub anime: Vec<Shelved>,
    pub new: Vec<Batch>,
}

/// Whether an episode was watched, by where the anime is on the list.
pub fn is_watched(entry: Option<&ListEntry>, episode: i32) -> bool {
    entry.is_some_and(|e| e.status == Status::Completed || e.progress >= episode)
}

/// The folder most files are in.
pub fn main_folder<'a>(files: impl IntoIterator<Item = &'a LocalFile>) -> PathBuf {
    let mut counts: BTreeMap<PathBuf, usize> = BTreeMap::new();
    for file in files {
        *counts.entry(file.dir()).or_default() += 1;
    }
    let most = counts.into_iter().max_by_key(|(_, count)| *count);
    most.map(|(dir, _)| dir).unwrap_or_default()
}

impl Shelved {
    fn new(media: Arc<Media>, entry: Option<ListEntry>, files: &[LocalFile]) -> Self {
        let main = || files.iter().filter(|f| f.kind == Kind::Main);
        let unwatched = || main().filter(|f| !is_watched(entry.as_ref(), f.episode));
        let words = |of: fn(&LocalFile) -> &String| {
            let words = files.iter().map(of).filter(|w| !w.is_empty());
            words.cloned().collect()
        };
        let unique = |files: &mut dyn Iterator<Item = &LocalFile>| -> BTreeSet<i32> {
            files.map(|f| f.episode).collect()
        };
        Self {
            episodes: unique(&mut main()).into_iter().collect(),
            size: files.iter().map(|f| f.size).sum(),
            added: files.iter().map(|f| f.mod_time).max().unwrap_or(0),
            resolutions: words(|f| &f.parsed.resolution),
            groups: words(|f| &f.parsed.release_group),
            dir: main_folder(files.iter().filter(|f| f.host.is_none())),
            unwatched: unique(&mut unwatched()).len(),
            next: unwatched().next().cloned(),
            files: files.to_vec(),
            media,
            entry,
        }
    }

    pub fn is_watched(&self, file: &LocalFile) -> bool {
        file.kind == Kind::Main && is_watched(self.entry.as_ref(), file.episode)
    }

    fn list(&self) -> List {
        match self.entry.as_ref().map(|e| e.status) {
            Some(Status::Repeating) => List::On(Status::Current),
            Some(status) => List::On(status),
            None => List::None,
        }
    }

    fn format(&self) -> Format {
        match self.media.format.as_str() {
            "MOVIE" => Format::Movie,
            "OVA" | "ONA" | "SPECIAL" | "MUSIC" => Format::Extra,
            _ => Format::Series,
        }
    }

    fn matches(&self, text: &str) -> bool {
        let titles = self.media.all_titles();
        text.is_empty() || titles.iter().any(|t| t.to_lowercase().contains(text))
    }
}

impl Shelf {
    pub fn new(
        anime: impl IntoIterator<Item = (Arc<Media>, Option<ListEntry>)>,
        files: &Index,
    ) -> Self {
        let shelved = |(media, entry): (Arc<Media>, _)| {
            let files = files.files(media.id);
            (!files.is_empty()).then(|| Shelved::new(media, entry, files))
        };
        let anime: Vec<_> = anime.into_iter().filter_map(shelved).collect();
        Self {
            new: newest(&anime),
            anime,
        }
    }

    /// The anime with episodes missing, those with the most gaps first.
    pub fn missing(&self) -> Vec<(Arc<Media>, Missing)> {
        // What only others have isn't for this computer to complete.
        let own = self.anime.iter();
        let own = own.filter(|a| a.files.iter().any(|f| f.host.is_none()));
        let missing = own.map(|anime| {
            let missing = Missing::of(&anime.media, &anime.episodes);
            let missing = missing.wanted(anime.entry.as_ref());
            (Arc::clone(&anime.media), missing)
        });
        let mut missing: Vec<_> = missing.filter(|(_, m)| !m.is_empty()).collect();
        missing.sort_by_key(|(_, missing)| Reverse(missing.gaps.len()));
        missing
    }

    pub fn episodes(&self) -> usize {
        self.anime.iter().map(|a| a.episodes.len()).sum()
    }

    pub fn size(&self) -> i64 {
        self.anime.iter().map(|a| a.size).sum()
    }

    /// The lists there are anime of, with how many. Those of the other
    /// filter's kind only.
    pub fn lists(&self, look: &ShelfLook) -> Vec<(List, usize)> {
        let format = self.format(look);
        let is_shown = |a: &&Shelved| format.is_none_or(|f| a.format() == f);
        let count = |list: List| {
            let anime = self.anime.iter().filter(is_shown);
            anime.filter(|a| a.list() == list).count()
        };
        let lists = [
            List::On(Status::Current),
            List::On(Status::Planning),
            List::On(Status::Completed),
            List::On(Status::Paused),
            List::On(Status::Dropped),
            List::None,
        ];
        let lists = lists.map(|list| (list, count(list))).into_iter();
        lists.filter(|(_, count)| *count > 0).collect()
    }

    /// The same for the kinds of anime.
    pub fn formats(&self, look: &ShelfLook) -> Vec<(Format, usize)> {
        let list = self.list(look);
        let is_shown = |a: &&Shelved| list.is_none_or(|l| a.list() == l);
        let count = |format: Format| {
            let anime = self.anime.iter().filter(is_shown);
            anime.filter(|a| a.format() == format).count()
        };
        let formats = [Format::Series, Format::Movie, Format::Extra];
        let formats = formats.map(|format| (format, count(format))).into_iter();
        formats.filter(|(_, count)| *count > 0).collect()
    }

    /// The list that's shown, unless there's nothing on it any more.
    pub fn list(&self, look: &ShelfLook) -> Option<List> {
        let is_there = |list: &List| self.anime.iter().any(|a| a.list() == *list);
        look.list.filter(is_there)
    }

    pub fn format(&self, look: &ShelfLook) -> Option<Format> {
        let is_there = |format: &Format| self.anime.iter().any(|a| a.format() == *format);
        look.format.filter(is_there)
    }

    /// The places in `anime` of those to show, in order.
    pub fn shown(&self, look: &ShelfLook, text: &str, language: TitleLanguage) -> Vec<usize> {
        let (list, format) = (self.list(look), self.format(look));
        let text = text.trim().to_lowercase();
        let is_shown = |index: &usize| {
            let anime = &self.anime[*index];
            list.is_none_or(|l| anime.list() == l)
                && format.is_none_or(|f| anime.format() == f)
                && anime.matches(&text)
        };
        let mut shown: Vec<usize> = (0..self.anime.len()).filter(is_shown).collect();
        let anime = |index: &usize| &self.anime[*index];
        match look.sort {
            Sort::Title => {
                shown.sort_by_cached_key(|i| anime(i).media.title(language).to_lowercase());
            }
            Sort::Added => shown.sort_by_key(|i| Reverse(anime(i).added)),
            Sort::Unwatched => {
                shown.sort_by_key(|i| Reverse((anime(i).unwatched, anime(i).added)));
            }
            Sort::Episodes => shown.sort_by_key(|i| Reverse(anime(i).episodes.len())),
            Sort::Size => shown.sort_by_key(|i| Reverse(anime(i).size)),
        }
        shown
    }
}

/// The episodes that came last, by anime and day.
fn newest(anime: &[Shelved]) -> Vec<Batch> {
    let day = |unix: i64| -> Option<NaiveDate> {
        let time = Local.timestamp_opt(unix, 0).single()?;
        Some(time.date_naive())
    };
    let mut batches: HashMap<_, (&Shelved, Vec<&LocalFile>)> = HashMap::new();
    for shelved in anime {
        for file in shelved.files.iter().filter(|f| f.kind == Kind::Main) {
            let batch = batches.entry((shelved.media.id, day(file.mod_time)));
            batch.or_insert((shelved, Vec::new())).1.push(file);
        }
    }
    let batch = |(shelved, files): (&Shelved, Vec<&LocalFile>)| {
        let next = files.iter().find(|f| !shelved.is_watched(f));
        let mut episodes: Vec<i32> = files.iter().map(|f| f.episode).collect();
        episodes.dedup();
        Some(Batch {
            media: Arc::clone(&shelved.media),
            episodes,
            added: files.iter().map(|f| f.mod_time).max()?,
            is_watched: next.is_none(),
            play: (*next.or(files.first())?).clone(),
        })
    };
    let mut batches: Vec<Batch> = batches.into_values().filter_map(batch).collect();
    batches.sort_by_key(|b| Reverse((b.added, b.media.id)));
    batches.truncate(MOST_NEW);
    batches
}

/// Which of the user's lists an anime is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum List {
    On(Status),
    None,
}

/// What an anime came out as.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Format {
    Series,
    Movie,
    /// OVAs, ONAs, specials.
    Extra,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Sort {
    #[default]
    Added,
    Title,
    Unwatched,
    Episodes,
    Size,
}

/// How the library is shown. It's remembered.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ShelfLook {
    /// All of them without one.
    pub list: Option<List>,
    pub format: Option<Format>,
    pub sort: Sort,
    /// Rows with what's on the disk, instead of covers.
    pub is_list: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::anilist::MediaId;

    const DAY: i64 = 86_400;

    fn anime(id: MediaId, format: &str, status: Option<Status>) -> (Arc<Media>, Option<ListEntry>) {
        let mut media = Media {
            id,
            format: format.into(),
            ..Media::default()
        };
        media.title.romaji = format!("Anime {id}");
        let entry = status.map(|status| ListEntry {
            media_id: id,
            status,
            progress: 1,
            ..ListEntry::default()
        });
        (Arc::new(media), entry)
    }

    fn file(id: MediaId, episode: i32, day: i64) -> LocalFile {
        LocalFile {
            path: format!("/lib/{id}/{episode}.mkv").into(),
            media_id: id,
            episode,
            size: id,
            // Noon, wherever this runs.
            mod_time: day * DAY + DAY / 2,
            ..LocalFile::default()
        }
    }

    fn shelf() -> Shelf {
        let files = [
            file(1, 1, 1),
            file(1, 2, 1),
            file(1, 3, 5),
            file(2, 1, 3),
            file(3, 1, 2),
        ];
        let anime = [
            anime(1, "TV", Some(Status::Repeating)),
            anime(2, "MOVIE", Some(Status::Completed)),
            anime(3, "OVA", None),
            anime(4, "TV", None),
        ];
        Shelf::new(anime, &Index::new(files))
    }

    #[test]
    fn says_what_is_on_the_disk() {
        let shelf = shelf();
        assert_eq!(
            (shelf.anime.len(), shelf.episodes(), shelf.size()),
            (3, 5, 8)
        );
        let first = &shelf.anime[0];
        assert_eq!((first.unwatched, &*first.episodes), (2, &[1, 2, 3][..]));
        assert_eq!(first.next.as_ref().map(|f| f.episode), Some(2));
        assert!(shelf.anime[1].next.is_none());

        let new: Vec<_> = shelf
            .new
            .iter()
            .map(|b| (b.media.id, &*b.episodes))
            .collect();
        let expected: [(MediaId, &[i32]); 4] = [(1, &[3]), (2, &[1]), (3, &[1]), (1, &[1, 2])];
        assert_eq!(new, expected);
        assert_eq!(shelf.new[3].play.episode, 2);
        assert!(shelf.new[1].is_watched);
    }

    #[test]
    fn shows_what_is_asked_for() {
        let shelf = shelf();
        let shown = |look: &ShelfLook, text| -> Vec<MediaId> {
            let shown = shelf.shown(look, text, TitleLanguage::Romaji).into_iter();
            shown.map(|i| shelf.anime[i].media.id).collect()
        };
        let mut look = ShelfLook::default();
        assert_eq!(shown(&look, ""), [1, 2, 3]);
        assert_eq!(shown(&look, " anime 2"), [2]);
        look.sort = Sort::Size;
        assert_eq!(shown(&look, ""), [1, 3, 2]);
        look.list = Some(List::On(Status::Current));
        assert_eq!(shown(&look, ""), [1]);
        assert_eq!(shelf.formats(&look), [(Format::Series, 1)]);
        // Nothing is on it: everything shows.
        look.list = Some(List::On(Status::Dropped));
        assert_eq!(shown(&look, "").len(), 3);
    }
}
