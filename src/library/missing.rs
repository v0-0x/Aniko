//! Episodes that should be in the library, and aren't.

use crate::anilist::{ListEntry, Media, Status};

/// The episodes missing of an anime that some are here of.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Missing {
    /// Between the first and the last that are here.
    pub gaps: Vec<i32>,
    /// Those that came out after the last.
    pub newer: Vec<i32>,
}

impl Missing {
    /// `here` is in order. Where the first is makes no difference: a library
    /// can start halfway through a long anime.
    pub fn of(media: &Media, here: &[i32]) -> Self {
        let (Some(first), Some(last)) = (here.first(), here.last()) else {
            return Self::default();
        };
        let is_gone = |n: &i32| here.binary_search(n).is_err();
        Self {
            gaps: (*first..*last).filter(is_gone).collect(),
            newer: (last + 1..=media.aired_episodes()).collect(),
        }
    }

    /// Only those worth getting, by where the anime is on the user's list.
    pub fn wanted(mut self, entry: Option<&ListEntry>) -> Self {
        let status = entry.map(|e| e.status);
        if matches!(status, Some(Status::Completed | Status::Dropped)) {
            self.newer.clear();
        }
        if status == Some(Status::Dropped) {
            self.gaps.clear();
        }
        self
    }

    pub fn is_empty(&self) -> bool {
        self.gaps.is_empty() && self.newer.is_empty()
    }

    /// The first there is to get.
    pub fn first(&self) -> Option<i32> {
        self.gaps.first().or(self.newer.first()).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_gaps_and_what_came_after() {
        let media = Media {
            status: "FINISHED".into(),
            episodes: Some(12),
            ..Media::default()
        };
        let missing = Missing::of(&media, &[4, 5, 8, 10]);
        assert_eq!(
            (&*missing.gaps, &*missing.newer),
            (&[6, 7, 9][..], &[11, 12][..])
        );
        assert_eq!(missing.first(), Some(6));
        assert!(Missing::of(&media, &[]).is_empty());

        let entry = |status| ListEntry {
            status,
            ..ListEntry::default()
        };
        let completed = missing.clone().wanted(Some(&entry(Status::Completed)));
        assert_eq!((completed.gaps.len(), completed.newer.len()), (3, 0));
        assert!(missing.wanted(Some(&entry(Status::Dropped))).is_empty());
    }
}
