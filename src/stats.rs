//! The user's anime in numbers: what's on the list, and what was watched
//! here, by month and by year.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use chrono::{DateTime, Datelike, Local, Months, NaiveDate};

use crate::anilist::{Collection, ListEntry, MediaId, Status};
use crate::history::Watched;

/// What was watched in some time.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Tally {
    /// Those watched to the end.
    pub episodes: i32,
    pub minutes: f64,
}

impl Tally {
    fn add(&mut self, watched: &Watched, finished: f64) {
        if watched.share() >= finished {
            self.episodes += 1;
            self.minutes += watched.duration / 60.0;
        } else {
            self.minutes += watched.position / 60.0;
        }
    }

    /// Orders by the time, then by the episodes.
    fn rank(&self) -> (i64, i32) {
        ((self.minutes * 60.0) as i64, self.episodes)
    }
}

/// A month's first day, and what was watched in it.
pub type Month = (NaiveDate, Tally);

fn day_of(watched: &Watched) -> Option<NaiveDate> {
    let time = DateTime::from_timestamp(watched.updated_at, 0)?;
    Some(time.with_timezone(&Local).date_naive())
}

/// The last `count` months, this one included, the oldest first. An episode
/// counts in the month it was last watched in.
pub fn months(history: &[Watched], count: u32, finished: f64) -> Vec<Month> {
    let this_month = Local::now().date_naive().with_day(1).unwrap_or_default();
    let mut months: Vec<Month> = (0..count)
        .rev()
        .map(|ago| (this_month - Months::new(ago), Tally::default()))
        .collect();
    for watched in history {
        let month = day_of(watched).and_then(|day| day.with_day(1));
        if let Some((_, tally)) = months.iter_mut().find(|(m, _)| Some(*m) == month) {
            tally.add(watched, finished);
        }
    }
    months
}

/// A list in numbers.
#[derive(Debug, Default)]
pub struct ListStats {
    /// Without those only planned.
    pub anime: usize,
    pub completed: usize,
    /// With those watched again.
    pub episodes: i64,
    pub minutes: i64,
    /// The most common first.
    pub genres: Vec<(String, usize)>,
    pub by_status: Vec<(Status, usize)>,
}

/// The order the lists are shown in, which their colours are made for.
const SHOWN: [Status; 6] = [
    Status::Current,
    Status::Completed,
    Status::Paused,
    Status::Dropped,
    Status::Planning,
    Status::Repeating,
];

pub fn of_list(list: &Collection) -> ListStats {
    const TOP_GENRES: usize = 8;
    let mut stats = ListStats::default();
    let mut genres: BTreeMap<&str, usize> = BTreeMap::new();
    let mut by_status: HashMap<Status, usize> = HashMap::new();
    for entry in list.entries() {
        *by_status.entry(entry.status).or_default() += 1;
        if entry.status == Status::Planning {
            continue;
        }
        stats.anime += 1;
        stats.completed += usize::from(entry.status == Status::Completed);
        let length = entry.media.episodes.unwrap_or(entry.progress);
        let episodes = i64::from(entry.progress) + i64::from(entry.repeat) * i64::from(length);
        stats.episodes += episodes;
        stats.minutes += episodes * i64::from(entry.media.duration.unwrap_or(24));
        for genre in &entry.media.genres {
            *genres.entry(genre).or_default() += 1;
        }
    }
    let mut genres: Vec<_> = genres.into_iter().map(|(g, n)| (g.to_owned(), n)).collect();
    genres.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    genres.truncate(TOP_GENRES);
    stats.genres = genres;
    let counted = SHOWN.into_iter().filter_map(|status| {
        let count = by_status.get(&status)?;
        Some((status, *count))
    });
    stats.by_status = counted.collect();
    stats
}

/// A calendar year of what was watched here.
#[derive(Debug, Default)]
pub struct Year {
    /// Those with anything in them, the oldest first.
    pub years: Vec<i32>,
    pub total: Tally,
    /// On how many days something was watched.
    pub days: usize,
    /// January to December.
    pub months: [Tally; 12],
    pub busiest: Option<BusyDay>,
    /// The first and the last episode finished, or started when none was.
    pub first: Option<Watched>,
    pub last: Option<Watched>,
    /// The most watched first.
    pub anime: Vec<(MediaId, Tally)>,
}

/// The day the most was watched on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BusyDay {
    pub date: NaiveDate,
    pub total: Tally,
    /// What was watched most.
    pub anime: MediaId,
}

pub fn year(history: &[Watched], year: i32, finished: f64) -> Year {
    let mut review = Year::default();
    let mut days: BTreeMap<NaiveDate, HashMap<MediaId, Tally>> = BTreeMap::new();
    let mut anime: HashMap<MediaId, Tally> = HashMap::new();
    let mut watched: Vec<(NaiveDate, &Watched)> = history
        .iter()
        .filter_map(|w| Some((day_of(w)?, w)))
        .collect();
    watched.sort_by_key(|(_, w)| (w.updated_at, w.media_id, w.episode));
    review.years = watched.iter().map(|(day, _)| day.year()).collect();
    review.years.dedup();
    watched.retain(|(day, _)| day.year() == year);

    for (day, episode) in &watched {
        review.total.add(episode, finished);
        review.months[day.month0() as usize].add(episode, finished);
        let id = episode.media_id;
        anime.entry(id).or_default().add(episode, finished);
        let that_day = days.entry(*day).or_default();
        that_day.entry(id).or_default().add(episode, finished);
    }
    review.days = days.len();

    let most = |tallies: &HashMap<MediaId, Tally>| {
        let best = tallies.iter().max_by_key(|(id, t)| (t.rank(), -**id));
        best.map_or(0, |(id, _)| *id)
    };
    let busy = days.iter().map(|(date, tallies)| {
        let mut total = Tally::default();
        for tally in tallies.values() {
            total.episodes += tally.episodes;
            total.minutes += tally.minutes;
        }
        BusyDay {
            date: *date,
            total,
            anime: most(tallies),
        }
    });
    // Of days as busy, the earliest.
    review.busiest = busy.rev().max_by_key(|day| day.total.rank());

    let is_done = |w: &&Watched| w.share() >= finished;
    let all: Vec<&Watched> = watched.into_iter().map(|(_, w)| w).collect();
    let done: Vec<&Watched> = all.iter().copied().filter(is_done).collect();
    let counted = if done.is_empty() { all } else { done };
    review.first = counted.first().map(|w| **w);
    review.last = counted.last().map(|w| **w);

    review.anime = anime.into_iter().collect();
    review
        .anime
        .sort_by_key(|(id, tally)| (std::cmp::Reverse(tally.rank()), *id));
    review
}

/// How many of a year's anime are shown.
pub const TOP_ANIME: usize = 10;
const TOP_SCORES: usize = 5;
const TOP_GENRES: usize = 6;

/// A year with what's on the list of it.
pub struct Review {
    pub review: Year,
    pub list: Arc<Collection>,
    /// Those with anything in them, and this one, the latest first.
    pub years: Vec<i32>,
    /// The latest other one with anything in it.
    pub other: Option<i32>,
    /// Whether any entry on the list says when it was completed.
    pub has_dates: bool,
    pub completed: usize,
    pub genres: Vec<(String, usize)>,
    pub scored: Vec<ListEntry>,
}

impl Review {
    pub fn new(review: Year, list: Arc<Collection>, year: i32) -> Self {
        let done = |entry: &ListEntry| entry.completed_at.year;
        let mut years: BTreeSet<i32> = list.entries().iter().filter_map(done).collect();
        let has_dates = !years.is_empty();
        years.extend(&review.years);
        let other = years.iter().rev().find(|y| **y != year).copied();
        years.extend([Local::now().year(), year]);

        let completed: Vec<&ListEntry> = list
            .entries()
            .iter()
            .filter(|e| done(e) == Some(year))
            .collect();
        let watched = review.anime.iter().filter_map(|(id, _)| list.find(*id));
        let of_the_year: BTreeMap<MediaId, &ListEntry> = watched
            .chain(completed.iter().copied())
            .map(|e| (e.media_id, e))
            .collect();
        let mut genres: BTreeMap<&str, usize> = BTreeMap::new();
        for genre in of_the_year.values().flat_map(|e| &e.media.genres) {
            *genres.entry(genre).or_default() += 1;
        }
        let mut genres: Vec<_> = genres.into_iter().map(|(g, n)| (g.to_owned(), n)).collect();
        genres.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
        genres.truncate(TOP_GENRES);
        let has_score = |e: &&&ListEntry| e.score > 0.0;
        let mut scored: Vec<ListEntry> = of_the_year
            .values()
            .filter(has_score)
            .map(|e| (*e).clone())
            .collect();
        scored.sort_by(|a, b| b.score.total_cmp(&a.score));
        scored.truncate(TOP_SCORES);
        Self {
            completed: completed.len(),
            years: years.into_iter().rev().collect(),
            other,
            has_dates,
            genres,
            scored,
            review,
            list,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.review.anime.is_empty() && self.completed == 0
    }
}

/// Like `Completed 14 Mar`, if that was in the year.
pub fn completed_on(entry: &ListEntry, year: i32) -> String {
    let date = entry.completed_at;
    let Some(day) = date.day().filter(|day| day.year() == year) else {
        return String::new();
    };
    let format = match (date.month, date.day) {
        (Some(_), Some(_)) => "Completed %-d %b",
        (Some(_), None) => "Completed %B",
        (None, _) => "Completed",
    };
    day.format(format).to_string()
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;

    use super::*;

    fn watched(id: MediaId, episode: i32, day: (i32, u32, u32), share: f64) -> Watched {
        let time = Local.with_ymd_and_hms(day.0, day.1, day.2, 20, 0, 0);
        Watched {
            media_id: id,
            episode,
            position: 1200.0 * share,
            duration: 1200.0,
            updated_at: time.unwrap().timestamp(),
        }
    }

    #[test]
    fn reviews_a_year() {
        let history = [
            watched(1, 1, (2024, 12, 31), 1.0),
            watched(1, 2, (2025, 1, 3), 0.5),
            watched(1, 3, (2025, 3, 14), 1.0),
            watched(2, 1, (2025, 3, 14), 1.0),
            watched(2, 2, (2025, 3, 14), 1.0),
            watched(2, 3, (2025, 8, 1), 1.0),
        ];
        let review = year(&history, 2025, 0.85);
        assert_eq!(review.years, [2024, 2025]);
        assert_eq!((review.total.episodes, review.total.minutes), (4, 90.0));
        assert_eq!(review.days, 3);
        assert_eq!(review.months[2].episodes, 3);
        let busiest = review.busiest.unwrap();
        assert_eq!((busiest.date.day(), busiest.anime), (14, 2));
        assert_eq!(review.first.unwrap().episode, 3);
        assert_eq!(review.last.unwrap().media_id, 2);
        assert_eq!(review.anime[0].0, 2);
        assert!(year(&history, 2020, 0.85).busiest.is_none());
    }

    #[test]
    fn counts_the_last_months() {
        let now = Local::now().timestamp();
        let mut today = watched(1, 1, (2025, 1, 1), 1.0);
        today.updated_at = now;
        let months = months(&[today], 12, 0.85);
        assert_eq!(months.len(), 12);
        assert_eq!(months[11].1.episodes, 1);
        assert_eq!(months[0].1.episodes, 0);
    }
}
