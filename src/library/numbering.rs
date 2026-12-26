//! Which episode each file is when files are matched to an anime by hand.

use std::cmp::Ordering;

use serde::{Deserialize, Serialize};

use super::{Kind, LocalFile};
use crate::anilist::Media;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Numbering {
    /// As their names say.
    Names,
    /// The same, so many higher or lower.
    Shifted(i32),
    /// 1, 2, 3 and so on, by their names' order.
    InOrder,
}

impl Numbering {
    /// What fits these files: their order when names have no number, and
    /// shifted down when they count on from an earlier season.
    pub fn suggest(files: &[LocalFile], media: &Media) -> Self {
        let main = files.iter().filter(|f| f.kind == Kind::Main);
        let numbers: Vec<i32> = main.map(|f| f.parsed.episode).collect();
        if numbers.iter().any(|n| *n <= 0) {
            return Self::InOrder;
        }
        let total = media.episodes.unwrap_or(0);
        match numbers.iter().min() {
            Some(first) if total > 0 && *first > total => Self::Shifted(1 - first),
            _ => Self::Names,
        }
    }

    /// The episode each of `files` is of `media`; 0 when it's none.
    pub fn episodes(self, files: &[LocalFile], media: &Media) -> Vec<i32> {
        let mut main: Vec<&LocalFile> = files.iter().filter(|f| f.kind == Kind::Main).collect();
        main.sort_by(|a, b| natural_order(&a.name(), &b.name()));
        let place = |file: &LocalFile| main.iter().position(|f| f.path == file.path);
        let episode = |file: &LocalFile| match (self, place(file)) {
            _ if file.kind == Kind::Extra => 0,
            (Self::InOrder, Some(place)) => place as i32 + 1,
            _ if file.parsed.episode < 0 => i32::from(is_single(media)),
            (Self::Shifted(by), _) => file.parsed.episode + by,
            _ => file.parsed.episode,
        };
        files.iter().map(|file| episode(file).max(0)).collect()
    }
}

fn is_single(media: &Media) -> bool {
    media.is_movie() || media.episodes == Some(1)
}

/// Orders names by the numbers in them: "Ep 2" before "Ep 10".
pub fn natural_order(a: &str, b: &str) -> Ordering {
    let (a, b) = (a.to_lowercase(), b.to_lowercase());
    let (mut a, mut b) = (a.as_str(), b.as_str());
    loop {
        let (number_a, number_b) = (leading_number(a), leading_number(b));
        let order = match (number_a, number_b) {
            (Some((x, rest_a)), Some((y, rest_b))) => {
                (a, b) = (rest_a, rest_b);
                x.cmp(&y)
            }
            _ => {
                let (mut chars_a, mut chars_b) = (a.chars(), b.chars());
                let order = match (chars_a.next(), chars_b.next()) {
                    (None, None) => return Ordering::Equal,
                    (x, y) => x.cmp(&y),
                };
                (a, b) = (chars_a.as_str(), chars_b.as_str());
                order
            }
        };
        if order.is_ne() {
            return order;
        }
    }
}

/// The number a text starts with, and what's after it.
fn leading_number(text: &str) -> Option<(u64, &str)> {
    let end = text.find(|c: char| !c.is_ascii_digit());
    // More digits than a number holds are no episode's: they go piece by piece.
    let (digits, _) = text.split_at(end.unwrap_or(text.len()).min(18));
    Some((digits.parse().ok()?, &text[digits.len()..]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::Parsed;

    fn file(name: &str, episode: i32, kind: Kind) -> LocalFile {
        LocalFile {
            path: format!("/a/{name}").into(),
            kind,
            parsed: Parsed {
                episode,
                ..Parsed::default()
            },
            ..LocalFile::default()
        }
    }

    fn media(format: &str, episodes: i32) -> Media {
        Media {
            format: format.into(),
            episodes: Some(episodes),
            ..Media::default()
        }
    }

    #[test]
    fn numbers_files_that_have_none() {
        let files = [
            file("Part 10.mkv", -1, Kind::Main),
            file("Part 2.mkv", -1, Kind::Main),
            file("NCOP 1.mkv", 1, Kind::Extra),
        ];
        let tv = media("TV", 12);
        let numbering = Numbering::suggest(&files, &tv);
        assert_eq!(numbering, Numbering::InOrder);
        assert_eq!(numbering.episodes(&files, &tv), [2, 1, 0]);

        let movie = media("MOVIE", 1);
        assert_eq!(Numbering::Names.episodes(&files[..1], &movie), [1]);
    }

    #[test]
    fn shifts_numbers_that_count_on() {
        let files = [26, 27].map(|n| file(&format!("{n}.mkv"), n, Kind::Main));
        let season = media("TV", 25);
        let numbering = Numbering::suggest(&files, &season);
        assert_eq!(numbering, Numbering::Shifted(-25));
        assert_eq!(numbering.episodes(&files, &season), [1, 2]);
        assert_eq!(Numbering::Shifted(-30).episodes(&files, &season), [0, 0]);
    }

    #[test]
    fn orders_by_the_numbers_in_names() {
        let mut names = [
            "ep 10",
            "Ep 2",
            "ep 2b",
            "a",
            "é 1",
            "99999999999999999999999",
        ];
        names.sort_by(|a, b| natural_order(a, b));
        assert_eq!(names[1..5], ["a", "Ep 2", "ep 2b", "ep 10"]);
    }
}
