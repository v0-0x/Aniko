//! MangaBats.

use std::collections::HashSet;
use std::sync::LazyLock;

use dom_query::Document;
use regex::Regex;
use serde_json::Value;

use super::address;
use crate::extensions::web;
use crate::providers::{Chapter, ChapterPage, FoundManga, Headers, MangaProvider};
use crate::util::text::regex;
use crate::util::{Error, Result};

const SITE: &str = "https://www.mangabats.com";

pub struct MangaBats;

fn headers() -> Headers {
    [("Referer".to_owned(), format!("{SITE}/"))].into()
}

fn page(parts: &[&str]) -> Result<String> {
    let page = web::get(&address(SITE, parts)?, &headers())?;
    Ok(String::from_utf8_lossy(&page).into_owned())
}

impl MangaProvider for MangaBats {
    fn id(&self) -> &str {
        "mangabats"
    }

    fn name(&self) -> &str {
        "MangaBats"
    }

    fn search(&self, text: &str, _: i32) -> Result<Vec<FoundManga>> {
        // As the site's own search field writes it.
        let words = text.split(|c: char| !c.is_alphanumeric());
        let words: Vec<_> = words.filter(|word| !word.is_empty()).collect();
        let found = page(&["search", "story", &words.join("_").to_lowercase()])?;
        Ok(read_search(&found))
    }

    fn chapters(&self, manga: &str) -> Result<Vec<Chapter>> {
        const AT_ONCE: usize = 50;
        const MOST: usize = 200;
        let list = address(SITE, &["api", "manga", manga, "chapters"])?;
        let mut chapters = Vec::new();
        let mut known = HashSet::new();
        for part in 0..MOST {
            let list = format!("{list}?limit={AT_ONCE}&offset={}", part * AT_ONCE);
            let answer = match web::get(&list, &headers()) {
                Ok(answer) => answer,
                // Its page lists them too.
                Err(_) if chapters.is_empty() => break,
                Err(e) => return Err(e),
            };
            let new = read_chapters(manga, &answer);
            let count = new.len();
            let before = chapters.len();
            chapters.extend(new.into_iter().filter(|c| known.insert(c.id.clone())));
            if count < AT_ONCE || chapters.len() == before {
                break;
            }
        }
        if chapters.is_empty() {
            chapters = read_chapters_of_page(manga, &page(&["manga", manga])?);
        }
        Ok(chapters)
    }

    fn pages(&self, chapter: &str) -> Result<Vec<ChapterPage>> {
        let parts: Vec<_> = chapter.split('/').collect();
        let pages = read_pages(&page(&parts)?);
        if pages.is_empty() {
            return Err(Error::new("MangaBats shows no pages of this chapter."));
        }
        Ok(pages)
    }
}

/// What's after `/manga/` in an address.
fn slug(address: &str) -> Option<&str> {
    let (_, slug) = address.split_once("/manga/")?;
    Some(slug.trim_end_matches('/')).filter(|slug| !slug.is_empty())
}

fn read_search(page: &str) -> Vec<FoundManga> {
    let page = Document::from(page);
    let found = page.select(".story_item");
    let found = found.iter().filter_map(|item| {
        let link = item.select(".story_name a").first();
        Some(FoundManga {
            id: slug(&link.attr("href")?)?.to_owned(),
            title: link.text().trim().to_owned(),
            image: item.select("img").first().attr_or("src", "").to_string(),
            image_headers: headers(),
            ..FoundManga::default()
        })
    });
    found.collect()
}

fn chapter(manga: &str, slug: &str, number: &str, title: &str) -> Chapter {
    let id = format!("manga/{manga}/{slug}");
    Chapter {
        url: format!("{SITE}/{id}"),
        id,
        title: match title.trim() {
            "" => format!("Chapter {number}"),
            title => title.to_owned(),
        },
        chapter: number.to_owned(),
        ..Chapter::default()
    }
}

/// Some of the chapters, as the site's page asks for them.
fn read_chapters(manga: &str, answer: &[u8]) -> Vec<Chapter> {
    let answer: Value = serde_json::from_slice(answer).unwrap_or_default();
    let chapters = answer["data"]["chapters"].as_array();
    let chapters = chapters.into_iter().flatten().filter_map(|found| {
        let slug = found["chapter_slug"].as_str()?;
        let number = match &found["chapter_num"] {
            Value::String(number) => number.clone(),
            Value::Number(number) => number.to_string(),
            _ => String::new(),
        };
        let title = found["chapter_name"].as_str().unwrap_or_default();
        Some(chapter(manga, slug, &number, title))
    });
    chapters.collect()
}

fn read_chapters_of_page(manga: &str, page: &str) -> Vec<Chapter> {
    let page = Document::from(page);
    let mut known = HashSet::new();
    let chapters = page.select("a[href*='/chapter-']");
    let chapters = chapters.iter().filter_map(|link| {
        let address = link.attr("href")?;
        let (of, chapter_slug) = slug(&address)?.split_once('/')?;
        let number = chapter_slug.strip_prefix("chapter-")?.replace('-', ".");
        let is_new = of == manga && known.insert(chapter_slug.to_owned());
        is_new.then(|| chapter(manga, chapter_slug, &number, &link.text()))
    });
    chapters.collect()
}

/// A chapter's page has where its pictures are in its script.
fn read_pages(page: &str) -> Vec<ChapterPage> {
    static SERVERS: LazyLock<Regex> = LazyLock::new(|| regex(r"(?s)var\s+cdns\s*=\s*(\[.*?\])"));
    static PICTURES: LazyLock<Regex> =
        LazyLock::new(|| regex(r"(?s)var\s+chapterImages\s*=\s*(\[.*?\])"));
    let list = |of: &Regex| -> Vec<String> {
        let found = of.captures(page);
        let list = found.map(|found| serde_json::from_str(&found[1]));
        list.and_then(Result::ok).unwrap_or_default()
    };
    let server = list(&SERVERS).into_iter().next().unwrap_or_default();
    let server = server.trim_end_matches('/');
    let pictures = list(&PICTURES).into_iter().map(|picture| {
        if picture.starts_with("http") {
            picture
        } else {
            format!("{server}/{}", picture.trim_start_matches('/'))
        }
    });
    let pictures = pictures.filter(|picture| picture.starts_with("http"));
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
        let page = r#"<div class="panel_story_list">
            <div class="story_item"><a href="https://www.mangabats.com/manga/one-piece"><img src="https://i.example/1.webp"></a>
            <div class="story_item_right"><h3 class="story_name"><a href="https://www.mangabats.com/manga/one-piece"> One Piece </a></h3></div></div>
            <div class="story_item"><h3 class="story_name"><a href="/login">No</a></h3></div></div>"#;
        let found = read_search(page);
        assert_eq!(found.len(), 1);
        assert_eq!(
            (&*found[0].id, &*found[0].title),
            ("one-piece", "One Piece")
        );
        assert_eq!(found[0].image, "https://i.example/1.webp");
    }

    #[test]
    fn reads_chapters() {
        let answer = br#"{"success": true, "data": {"chapters": [
            {"chapter_num": 10.5, "chapter_slug": "chapter-10-5", "chapter_name": "Chapter 10.5: Rest"},
            {"chapter_num": "1", "chapter_slug": "chapter-1", "chapter_name": ""}]}}"#;
        let chapters = read_chapters("a-b", answer);
        assert_eq!(chapters[0].id, "manga/a-b/chapter-10-5");
        assert_eq!(
            (&*chapters[0].chapter, &*chapters[1].chapter),
            ("10.5", "1")
        );
        assert_eq!(chapters[1].title, "Chapter 1");
        assert!(read_chapters("a-b", b"<html>").is_empty());

        let page = r#"<a href="/manga/a-b/chapter-2">Chapter 2</a>
            <a href="https://www.mangabats.com/manga/a-b/chapter-10-5">Chapter 10.5</a>
            <a href="/manga/a-b/chapter-2">Read last</a><a href="/manga/other/chapter-9">Other</a>"#;
        let chapters = read_chapters_of_page("a-b", page);
        let numbers: Vec<_> = chapters.iter().map(|c| c.chapter.as_str()).collect();
        assert_eq!(numbers, ["2", "10.5"]);
    }

    #[test]
    fn reads_pages() {
        let page = r#"<script>var cdns = ["https:\/\/c.example\/", "https:\/\/d.example"];
            var chapterImages = ["a\/1\/0.webp","\/a\/1\/1.webp","https:\/\/e.example\/2.webp"];</script>"#;
        let pages: Vec<_> = read_pages(page).into_iter().map(|p| p.url).collect();
        let wanted = [
            "https://c.example/a/1/0.webp",
            "https://c.example/a/1/1.webp",
            "https://e.example/2.webp",
        ];
        assert_eq!(pages, wanted);
        assert!(read_pages("<html>").is_empty());
    }
}
