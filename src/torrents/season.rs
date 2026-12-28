//! Which season of an anime a release is of. AniList has an entry for each
//! season; releases have one title and a number.

use std::collections::BTreeSet;
use std::sync::LazyLock;

use regex::Regex;

use crate::anilist::Media;
use crate::library::Release;
use crate::util::text::{normalize_title, regex};

/// In a title that went through [`normalize_title`], which writes "2nd
/// Season" and "S2" like this, too.
static NAMED: LazyLock<Regex> = LazyLock::new(|| regex(r"\bseason (\d{1,2})\b"));

const NUMERALS: [&str; 9] = ["ii", "iii", "iv", "v", "vi", "vii", "viii", "ix", "x"];

/// The season an anime is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Season {
    pub number: i32,
    /// The anime's titles, without what tells the season.
    titles: Vec<String>,
}

impl Season {
    /// `None` when neither the anime's titles nor `called`, what releases call
    /// it, tell. Many sequels only have a title of their own.
    pub fn of(media: &Media, called: &str) -> Option<Self> {
        let titles = media.all_titles().into_iter().chain([called]);
        let titles: Vec<String> = titles.map(normalize_title).collect();
        let named: BTreeSet<i32> = titles.iter().filter_map(|t| named(t)).collect();
        let has_prequel = prequel(media).is_some();
        let number = match named.len() {
            0 if has_prequel => {
                let numerals = titles.iter().filter_map(|t| Some(numeral(t)?.1));
                let numerals: BTreeSet<i32> = numerals.collect();
                only(&numerals)?
            }
            // Its relations aren't known.
            0 if media.relations.edges.is_empty() => return None,
            0 => 1,
            _ => only(&named)?,
        };
        let title = |title: &String| {
            let named = NAMED.find(title).map(|m| &title[..m.start()]);
            let numbered = || {
                Some(
                    numeral(title)
                        .filter(|(_, n)| has_prequel && *n == number)?
                        .0,
                )
            };
            named.or_else(numbered).unwrap_or(title).trim().to_owned()
        };
        Some(Self {
            number,
            titles: titles.iter().map(title).collect(),
        })
    }

    /// Whether a release says it's of another season. Most of a first season
    /// don't say, nor do those numbered across seasons.
    pub fn is_other(&self, release: &Release) -> bool {
        let numbered = || {
            // "Show 2" is a second season, "Kaiju No. 8" isn't an eighth.
            let title = normalize_title(&release.title);
            let (title, number) = numeral(&title)?;
            self.titles.iter().any(|t| t == title).then_some(number)
        };
        let season = release.season.or_else(numbered);
        season.is_some_and(|season| season != self.number)
    }
}

/// The season before this one.
pub fn prequel(media: &Media) -> Option<&Media> {
    let mut edges = media.relations.edges.iter();
    edges.find_map(|edge| {
        let media = edge.node.as_deref()?;
        let is_season = matches!(media.format.as_str(), "TV" | "TV_SHORT" | "ONA");
        (edge.relation_type == "PREQUEL" && is_season).then_some(media)
    })
}

fn only(numbers: &BTreeSet<i32>) -> Option<i32> {
    numbers.first().filter(|_| numbers.len() == 1).copied()
}

fn named(title: &str) -> Option<i32> {
    NAMED.captures(title)?[1].parse().ok()
}

/// The number a title ends in, unless it's a part's, and what's before it.
fn numeral(title: &str) -> Option<(&str, i32)> {
    let (before, last) = title.rsplit_once(' ')?;
    let roman = NUMERALS.iter().position(|n| *n == last);
    let number = roman.map_or_else(|| last.parse().ok(), |at| i32::try_from(at + 2).ok())?;
    let is_part = ["part", "cour", "season"]
        .iter()
        .any(|w| before.ends_with(w));
    // Steins;Gate 0 isn't Steins;Gate; Mob Psycho 100 has a name like that.
    ((0..=20).contains(&number) && number != 1 && !is_part).then_some((before, number))
}

#[cfg(test)]
pub mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::anilist::RelationEdge;
    use crate::library::parse_release;

    /// An anime with these titles, after one with so many episodes.
    pub fn anime(titles: &[&str], episodes: i32, prequel: Option<i32>) -> Media {
        let related = |relation: &str, format: &str, episodes| RelationEdge {
            relation_type: relation.into(),
            node: Some(Arc::new(Media {
                format: format.into(),
                episodes,
                ..Media::default()
            })),
        };
        let mut media = Media {
            episodes: Some(episodes),
            ..Media::default()
        };
        media.title.romaji = titles[0].into();
        media.synonyms = titles[1..].iter().map(|t| (*t).to_owned()).collect();
        media.relations.edges = vec![
            related("ADAPTATION", "MANGA", None),
            related("PREQUEL", "MOVIE", Some(1)),
        ];
        let before = prequel.map(|episodes| related("PREQUEL", "TV", Some(episodes)));
        media.relations.edges.extend(before);
        media
    }

    fn number(titles: &[&str], prequel: Option<i32>) -> Option<i32> {
        Season::of(&anime(titles, 12, prequel), "").map(|s| s.number)
    }

    #[test]
    fn knows_the_season() {
        // A film before it isn't a season.
        assert_eq!(number(&["Jujutsu Kaisen"], None), Some(1));
        assert_eq!(number(&["Kaijuu 8-gou", "Kaiju No. 8"], None), Some(1));
        assert_eq!(number(&["Mob Psycho 100"], None), Some(1));
        let later = |titles: &[&str]| number(titles, Some(12));
        assert_eq!(later(&["Jujutsu Kaisen 2nd Season"]), Some(2));
        assert_eq!(later(&["Mob Psycho 100 III"]), Some(3));
        assert_eq!(
            later(&["Kono Subarashii Sekai ni Shukufuku wo! 3"]),
            Some(3)
        );
        assert_eq!(
            later(&["Shingeki no Kyojin Season 3 Part 2", "AoT S3 Part 2"]),
            Some(3)
        );
        assert_eq!(
            later(&["Ore dake Level Up na Ken: Season 2 -Arise from the Shadow-"]),
            Some(2)
        );
        // Releases may call these anything.
        assert_eq!(later(&["Dr. STONE: SCIENCE FUTURE"]), None);
        assert_eq!(later(&["86: Eighty Six Part 2"]), None);
        assert_eq!(
            later(&["Bleach: Sennen Kessen-hen", "Bleach S17", "Bleach S1"]),
            None
        );
        assert_eq!(Season::of(&Media::default(), "Show"), None);
        assert_eq!(Season::of(&Media::default(), "Show S2").unwrap().number, 2);
    }

    #[test]
    fn tells_other_seasons_apart() {
        let first = anime(&["Jujutsu Kaisen"], 24, None);
        let second = anime(&["Jujutsu Kaisen 2nd Season", "JJK 2"], 23, Some(24));
        let kaiju = anime(&["Kaijuu 8-gou", "Kaiju No. 8"], 12, None);
        let mob = anime(&["Mob Psycho 100"], 12, None);
        let steins = anime(&["Steins;Gate"], 24, None);
        #[rustfmt::skip]
        let cases = [
            (&first, "[SubsPlease] Jujutsu Kaisen - 05 (1080p) [ABCD1234].mkv", false),
            (&first, "Jujutsu.Kaisen.S01E05.1080p.WEB.H264-GRP", false),
            (&first, "[Judas] Jujutsu Kaisen - S02E05", true),
            (&first, "[Erai-raws] Jujutsu Kaisen 2nd Season - 05 [1080p][Multiple Subtitle]", true),
            (&first, "[Group] Jujutsu Kaisen (Season 2) - 05 [1080p]", true),
            (&first, "[Group] Jujutsu Kaisen II - 05 [1080p]", true),
            (&first, "[Group] Jujutsu Kaisen S00E05 [1080p]", true),
            // The second half of a season has the numbers after the first's.
            (&first, "[Group] Jujutsu Kaisen Part 2 - 14 [1080p]", false),
            (&second, "[SubsPlease] Jujutsu Kaisen - 29 (1080p) [ABCD1234].mkv", false),
            (&second, "[SubsPlease] Jujutsu Kaisen S2 - 05 (1080p)", false),
            (&second, "[Erai-raws] Jujutsu Kaisen 2nd Season - 05 [1080p]", false),
            (&second, "[Group] JJK 2 - 05 [1080p]", false),
            (&second, "Jujutsu Kaisen S01E05 1080p", true),
            (&second, "[Group] Jujutsu Kaisen S3 - 05 [1080p]", true),
            (&second, "[Group] JJK 3 - 05 [1080p]", true),
            (&kaiju, "[SubsPlease] Kaiju No. 8 - 05 (1080p) [2C7C8A3D].mkv", false),
            (&kaiju, "Kaiju No 8 S01E05 1080p WEB H264-GRP", false),
            (&kaiju, "[SubsPlease] Kaiju No. 8 S2 - 05 (1080p)", true),
            (&mob, "[Group] Mob Psycho 100 - 05 [1080p]", false),
            (&mob, "[Group] Mob Psycho 100 II - 05 [1080p]", true),
            (&steins, "[Group] Steins;Gate - 05 [1080p]", false),
            (&steins, "[Group] Steins;Gate 0 - 05 [1080p]", true),
        ];
        for (media, name, expected) in cases {
            let season = Season::of(media, "").unwrap();
            assert_eq!(season.is_other(&parse_release(name)), expected, "{name}");
        }
    }
}
