//! The rows of Discover: what's popular now, soon and always.

use std::sync::Arc;

use crate::anilist::{Discover, Media, MediaKind, SearchParams};
use crate::util::format::{anime_season, sentence};

/// How many a row asks for.
const LENGTH: u32 = 20;

/// The rows of manga: a title, how they're sorted, and where they're from.
pub const MANGA: [MangaRow; 4] = [
    ("Trending now", "TRENDING_DESC", None),
    ("Popular manhwa", "POPULARITY_DESC", Some("KR")),
    ("All-time popular", "POPULARITY_DESC", None),
    ("Top rated", "SCORE_DESC", None),
];

pub type MangaRow = (&'static str, &'static str, Option<&'static str>);

/// A row of the page: its title, what's in it, and the search it's from.
pub struct Row {
    pub title: String,
    pub media: Vec<Arc<Media>>,
    pub address: String,
}

/// The same search, for as many as a row has.
pub fn for_row(params: SearchParams) -> SearchParams {
    SearchParams {
        is_adult: Some(false),
        page: 1,
        per_page: LENGTH,
        ..params
    }
}

pub fn manga_search((_, sort, country): MangaRow) -> SearchParams {
    for_row(SearchParams {
        kind: MediaKind::Manga,
        sort: vec![sort.to_owned()],
        country: country.map(str::to_owned),
        ..SearchParams::default()
    })
}

pub fn manga_row((title, sort, country): MangaRow, media: Vec<Arc<Media>>) -> Row {
    let country = country.map_or(String::new(), |c| format!("country={c}&"));
    Row {
        title: title.to_owned(),
        media,
        address: format!("{country}sort={sort}&type=MANGA"),
    }
}

pub fn anime_rows(found: &Discover) -> Vec<Row> {
    let row = |title: String, media: &[Arc<Media>], address: String| Row {
        title,
        media: media.to_vec(),
        address,
    };
    let sorted = |sort: &str| format!("sort={sort}");
    let ((now, year), (next, next_year)) = (anime_season(0), anime_season(3));
    let of = |season, year| format!("season={season}&sort=POPULARITY_DESC&year={year}");
    vec![
        row(
            "Trending now".to_owned(),
            &found.trending,
            sorted("TRENDING_DESC"),
        ),
        row(
            format!("Popular in {} {year}", sentence(now)),
            &found.this_season,
            of(now, year),
        ),
        row(
            format!("Coming in {} {next_year}", sentence(next)),
            &found.next_season,
            of(next, next_year),
        ),
        row(
            "All-time popular".to_owned(),
            &found.popular,
            sorted("POPULARITY_DESC"),
        ),
        row(
            "Top rated".to_owned(),
            &found.top_rated,
            sorted("SCORE_DESC"),
        ),
    ]
}

/// The address of all of a holiday's anime, which are of a genre or a tag.
pub fn picks_address(params: &SearchParams) -> String {
    let of = |key: &str, names: &[String]| {
        let name = names.first();
        name.map(|name| format!("{key}={name}&sort=POPULARITY_DESC"))
    };
    let address = of("genre", &params.genres);
    let address = address.or_else(|| of("tag", &params.tags));
    address.unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leads_to_the_search_a_row_is_from() {
        let addresses = MANGA.map(|row| manga_row(row, Vec::new()).address);
        assert_eq!(addresses[0], "sort=TRENDING_DESC&type=MANGA");
        assert_eq!(addresses[1], "country=KR&sort=POPULARITY_DESC&type=MANGA");
        let anime = anime_rows(&Discover::default());
        assert!(anime[1].address.starts_with("season=") && anime[1].address.contains("&year="));
    }

    #[test]
    fn finds_all_of_a_holidays_anime() {
        let mut params = SearchParams {
            tags: vec!["Ghost".to_owned()],
            ..SearchParams::default()
        };
        assert_eq!(picks_address(&params), "tag=Ghost&sort=POPULARITY_DESC");
        params.genres = vec!["Horror".to_owned()];
        assert_eq!(picks_address(&params), "genre=Horror&sort=POPULARITY_DESC");
        assert_eq!(picks_address(&SearchParams::default()), "");
    }
}
