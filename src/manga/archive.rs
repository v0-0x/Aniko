//! A chapter as a comic archive: a .cbz, which is a zip of its pages and
//! ComicInfo.xml, the metadata comic readers share.

use std::borrow::Cow;
use std::fmt::Write as _;
use std::fs::File;
use std::io::{Read, Write};
use std::path::Path;

use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use super::library::Series;
use crate::providers::Chapter;
use crate::util::{Error, Result};

const INFO: &str = "ComicInfo.xml";
const MAX_INFO: u64 = 1 << 20;
const MAX_PAGE: u64 = 64 << 20;

impl From<zip::result::ZipError> for Error {
    fn from(e: zip::result::ZipError) -> Self {
        Self(format!("the comic archive can't be used: {e}"))
    }
}

/// What a chapter's file says about it.
#[derive(Debug, Default, PartialEq)]
pub struct Info {
    pub number: String,
    pub title: String,
    /// Where a chapter without a number came from: it's told apart by that.
    pub provider: String,
    pub chapter_id: String,
}

/// A chapter's file, opened.
pub struct Archive {
    zip: ZipArchive<File>,
    /// Its pictures, in order.
    pages: Vec<String>,
}

impl Archive {
    pub fn open(path: &Path) -> Result<Self> {
        let file = File::open(path).map_err(|_| Error::new("The chapter's file isn't there."))?;
        let zip = ZipArchive::new(file)?;
        let mut pages: Vec<_> = zip
            .file_names()
            .flatten()
            .map(Cow::into_owned)
            .filter(|name| is_picture(name))
            .collect();
        pages.sort();
        Ok(Self { zip, pages })
    }

    pub fn page_count(&self) -> usize {
        self.pages.len()
    }

    pub fn page(&mut self, index: usize) -> Result<Vec<u8>> {
        let missing = || Error::new("The chapter doesn't have that page.");
        let name = self.pages.get(index).ok_or_else(missing)?;
        read(&mut self.zip, name, MAX_PAGE)
    }

    /// What it says about itself, if it does.
    pub fn info(&mut self) -> Option<Info> {
        let raw = read(&mut self.zip, INFO, MAX_INFO).ok()?;
        let raw = String::from_utf8(raw).ok()?;
        let document = roxmltree::Document::parse(&raw).ok()?;
        let text = |tag: &str| {
            let mut children = document.root_element().children();
            let found = children.find(|node| node.has_tag_name(tag));
            found.and_then(|n| n.text()).unwrap_or("").trim().to_owned()
        };
        Some(Info {
            number: text("Number"),
            title: text("Title"),
            provider: text("AnikoProvider"),
            chapter_id: text("AnikoChapterID"),
        })
    }
}

fn read(zip: &mut ZipArchive<File>, name: &str, most: u64) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    zip.by_name(name)?.take(most).read_to_end(&mut bytes)?;
    Ok(bytes)
}

fn is_picture(name: &str) -> bool {
    const ENDS: [&str; 6] = ["jpg", "jpeg", "png", "webp", "gif", "avif"];
    let end = name.rsplit_once('.').map(|(_, end)| end.to_lowercase());
    end.is_some_and(|end| ENDS.contains(&end.as_str()))
}

/// What a file of this picture ends in, by what's in it.
pub fn picture_type(bytes: &[u8]) -> Option<&'static str> {
    let is_avif = || {
        let brand = bytes.get(4..12)?;
        [&b"ftypavif"[..], b"ftypavis"]
            .contains(&brand)
            .then_some("avif")
    };
    match bytes {
        [0xff, 0xd8, 0xff, ..] => Some("jpg"),
        [0x89, b'P', b'N', b'G', ..] => Some("png"),
        [b'G', b'I', b'F', b'8', ..] => Some("gif"),
        [
            b'R',
            b'I',
            b'F',
            b'F',
            _,
            _,
            _,
            _,
            b'W',
            b'E',
            b'B',
            b'P',
            ..,
        ] => Some("webp"),
        _ => is_avif(),
    }
}

/// A chapter being written.
pub struct Writer {
    zip: ZipWriter<File>,
    count: usize,
    /// How many digits the pages' names have, for them to sort.
    digits: usize,
}

impl Writer {
    pub fn create(path: &Path, pages: usize) -> Result<Self> {
        Ok(Self {
            zip: ZipWriter::new(File::create(path)?),
            count: 0,
            digits: pages.to_string().len().max(3),
        })
    }

    pub fn add_page(&mut self, bytes: &[u8]) -> Result<()> {
        let kind = picture_type(bytes).ok_or_else(|| Error::new("the site sent no picture"))?;
        self.count += 1;
        let name = format!("{:0digits$}.{kind}", self.count, digits = self.digits);
        // Pictures are compressed already.
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        self.zip.start_file(name, options)?;
        self.zip.write_all(bytes)?;
        Ok(())
    }

    /// Writes what the chapter is, and finishes the file.
    pub fn finish(mut self, series: &Series, chapter: &Chapter, provider: &str) -> Result<()> {
        let info = comic_info(series, chapter, provider, self.count);
        self.zip.start_file(INFO, SimpleFileOptions::default())?;
        self.zip.write_all(info.as_bytes())?;
        self.zip.finish()?.sync_all()?;
        Ok(())
    }
}

fn comic_info(series: &Series, chapter: &Chapter, provider: &str, pages: usize) -> String {
    // Manhwa and manhua read left to right.
    let direction = match series.country.as_str() {
        "KR" | "CN" => "Yes",
        _ => "YesAndRightToLeft",
    };
    let number = |n: i32| if n > 0 { n.to_string() } else { String::new() };
    let notes = format!(
        "AniList {}; downloaded by Sabiko from {provider}",
        series.anilist_id
    );
    let is_special = chapter.chapter.is_empty();
    let if_special = |text: &str| {
        if is_special {
            text.to_owned()
        } else {
            String::new()
        }
    };
    let fields = [
        ("AnikoProvider", if_special(provider)),
        ("AnikoChapterID", if_special(&chapter.id)),
        ("Title", chapter.title.clone()),
        ("Series", series.title.clone()),
        ("Number", chapter.chapter.clone()),
        ("Count", number(series.chapters)),
        ("Summary", series.description.clone()),
        ("Year", number(series.year)),
        ("Genre", series.genres.join(", ")),
        ("Web", series.site_url.clone()),
        ("PageCount", pages.to_string()),
        ("LanguageISO", "en".to_owned()),
        ("Manga", direction.to_owned()),
        (
            "AgeRating",
            if series.adult { "Adults Only 18+" } else { "" }.to_owned(),
        ),
        ("Notes", notes),
    ];
    let mut xml = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<ComicInfo>\n");
    for (tag, text) in fields.iter().filter(|(_, text)| !text.is_empty()) {
        let _ = writeln!(xml, "  <{tag}>{}</{tag}>", escaped(text));
    }
    xml + "</ComicInfo>\n"
}

fn escaped(text: &str) -> String {
    // XML has no way to write other control characters.
    let is_allowed = |c: &char| !c.is_control() || matches!(c, '\n' | '\t');
    let mut out = String::with_capacity(text.len());
    for c in text.chars().filter(is_allowed) {
        match c {
            '&' => out += "&amp;",
            '<' => out += "&lt;",
            '>' => out += "&gt;",
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_it_wrote() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.cbz");
        let png = [&b"\x89PNG"[..], &[7; 20]].concat();
        let mut writer = Writer::create(&path, 11).unwrap();
        for _ in 0..11 {
            writer.add_page(&png).unwrap();
        }
        writer.add_page(b"\xff\xd8\xff last").unwrap();
        assert!(writer.add_page(b"<html>").is_err());
        let series = Series {
            title: "Cats & <Dogs>".into(),
            ..Series::default()
        };
        let chapter = Chapter {
            id: "x/1".into(),
            title: "A \u{1}& B".into(),
            ..Chapter::default()
        };
        writer.finish(&series, &chapter, "site").unwrap();

        let mut archive = Archive::open(&path).unwrap();
        assert_eq!(archive.page_count(), 12);
        assert_eq!(archive.page(0).unwrap(), png);
        assert_eq!(archive.page(11).unwrap(), b"\xff\xd8\xff last");
        assert!(archive.page(12).is_err());
        let expected = Info {
            number: String::new(),
            title: "A & B".into(),
            provider: "site".into(),
            chapter_id: "x/1".into(),
        };
        assert_eq!(archive.info(), Some(expected));
    }

    #[test]
    fn tells_pictures_apart() {
        assert_eq!(picture_type(b"RIFF\0\0\0\0WEBPVP8 "), Some("webp"));
        assert_eq!(picture_type(b"\0\0\0\x20ftypavif\0"), Some("avif"));
        assert_eq!(picture_type(b"RIFF\0\0\0\0WAVE"), None);
        assert_eq!(picture_type(b""), None);
        assert!(is_picture("a/001.JPG") && !is_picture("ComicInfo.xml"));
    }
}
