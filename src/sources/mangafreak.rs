//! MangaFreak.

use std::collections::HashSet;
use std::sync::LazyLock;

use dom_query::Document;
use regex::Regex;

use super::address;
use crate::extensions::web;
use crate::providers::{Chapter, ChapterPage, FoundManga, Headers, MangaProvider};
use crate::util::text::regex;
use crate::util::{Error, Result};

const SITE: &str = "https://ww2.mangafreak.me";

pub struct MangaFreak;

fn headers() -> Headers {
    [("Referer".to_owned(), format!("{SITE}/"))].into()
}

fn page(parts: &[&str]) -> Result<String> {
    let page = web::get(&address(SITE, parts)?, &headers())?;
    Ok(String::from_utf8_lossy(&page).into_owned())
}

impl MangaProvider for MangaFreak {
    fn id(&self) -> &str {
        "mangafreak"
    }

    fn name(&self) -> &str {
        "MangaFreak"
    }

    fn search(&self, text: &str, _: i32) -> Result<Vec<FoundManga>> {
        Ok(read_search(&page(&["Find", text])?))
    }

    fn chapters(&self, manga: &str) -> Result<Vec<Chapter>> {
        Ok(read_chapters(&page(&["Manga", manga])?))
    }

    fn pages(&self, chapter: &str) -> Result<Vec<ChapterPage>> {
        let pages = read_pages(&page(&[chapter])?);
        if pages.is_empty() {
            return Err(Error::new("MangaFreak shows no pages of this chapter."));
        }
        Ok(pages)
    }
}

fn read_search(page: &str) -> Vec<FoundManga> {
    let page = Document::from(page);
    let found = page.select(".manga_search_item");
    let found = found.iter().filter_map(|item| {
        let link = item.select("h3 a").first();
        let address = link.attr("href")?;
        let (_, id) = address.split_once("/Manga/")?;
        Some(FoundManga {
            id: id.to_owned(),
            title: link.text().trim().to_owned(),
            image: item.select("img").first().attr_or("src", "").to_string(),
            image_headers: headers(),
            ..FoundManga::default()
        })
    });
    found.collect()
}

/// The whole list, and the newest ones, which it may not have yet.
fn read_chapters(page: &str) -> Vec<Chapter> {
    static NUMBER: LazyLock<Regex> = LazyLock::new(|| regex(r"\d+(\.\d+)?"));
    let page = Document::from(page);
    let mut known = HashSet::new();
    let links = page.select(".manga_series_list td:first-child a, .series_sub_chapter_list a");
    let chapters = links.iter().filter_map(|link| {
        let address = link.attr("href")?;
        let id = address.rsplit('/').next().filter(|id| !id.is_empty())?;
        let title = link.text().trim().to_owned();
        // Like “Chapter 12 - The Name”.
        let number = NUMBER.find(title.split(" - ").next()?);
        let number = number.map_or("", |number| number.as_str()).to_owned();
        known.insert(id.to_owned()).then(|| Chapter {
            id: id.to_owned(),
            url: format!("{SITE}/{id}"),
            title,
            chapter: number,
            ..Chapter::default()
        })
    });
    chapters.collect()
}

fn read_pages(page: &str) -> Vec<ChapterPage> {
    let page = Document::from(page);
    let pictures = page.select(".mySlides img");
    let pictures = pictures
        .iter()
        .filter_map(|picture| Some(picture.attr("src")?.to_string()));
    let page = |(index, url)| ChapterPage {
        url,
        index: f64::from(index),
        headers: headers(),
    };
    (0..).zip(pictures).map(page).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_it_finds() {
        let page = r#"<div class="search_result"><div class="manga_search_item"><span><a href="/Manga/One_Piece"><img src="https://i.example/one.jpg"></a></span>
            <span><h3><a href="/Manga/One_Piece">One Piece</a></h3></span></div></div>"#;
        let found = read_search(page);
        assert_eq!(
            (&*found[0].id, &*found[0].title),
            ("One_Piece", "One Piece")
        );
        assert_eq!(found[0].image, "https://i.example/one.jpg");
    }

    #[test]
    fn reads_chapters() {
        let page = r#"<div class="series_sub_chapter_list"><div><a href="/Read1_A_3">Chapter 3 - New</a></div></div>
            <div class="manga_series_list"><table><tr><th>Name</th></tr>
            <tr><td><a href="/Read1_A_1">Chapter 1 - 100 Years</a></td><td><a href="/Download">x</a></td></tr>
            <tr><td><a href="/Read1_A_2.5">Chapter 2.5</a></td></tr>
            <tr><td><a href="/Read1_A_3">Chapter 3 - New</a></td></tr></table></div>"#;
        let mut chapters = read_chapters(page);
        chapters.sort_by(|a, b| a.id.cmp(&b.id));
        let read: Vec<_> = chapters.iter().map(|c| (&*c.id, &*c.chapter)).collect();
        let wanted = [
            ("Read1_A_1", "1"),
            ("Read1_A_2.5", "2.5"),
            ("Read1_A_3", "3"),
        ];
        assert_eq!(read, wanted);
    }

    #[test]
    fn reads_pages() {
        let page = r#"<div class="mySlides fade"><img src="https://i.example/1.jpg"></div>
            <div class="mySlides fade"><img src="https://i.example/2.jpg"></div><img src="ad.png">"#;
        let pages = read_pages(page);
        assert_eq!(pages.len(), 2);
        assert_eq!(
            (pages[1].index, &*pages[1].url),
            (1.0, "https://i.example/2.jpg")
        );
    }
}
