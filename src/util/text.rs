//! Comparing anime titles.

use std::borrow::Cow;
use std::collections::{BTreeSet, HashMap};
use std::sync::LazyLock;

use icu_normalizer::ComposingNormalizerBorrowed;
use regex::Regex;

/// A regular expression compiled once; the pattern is a literal of ours.
pub fn regex(pattern: &str) -> Regex {
    Regex::new(pattern).expect("valid pattern")
}

static BRACKETS: LazyLock<Regex> = LazyLock::new(|| regex(r"[\[({【].*?[\])}】]"));
static NOT_ALPHANUMERIC: LazyLock<Regex> = LazyLock::new(|| regex(r"[^\p{L}\p{N}]+"));
static SEASON_WORD: LazyLock<Regex> = LazyLock::new(|| regex(r"\b(?:season|s)\s*0*(\d+)\b"));
static ORDINAL_SEASON: LazyLock<Regex> =
    LazyLock::new(|| regex(r"\b(\d+)(?:st|nd|rd|th)\s+season\b"));

/// A text with its accents in the letters: they're apart in the names of files
/// from some Macs.
pub fn composed(text: &str) -> Cow<'_, str> {
    ComposingNormalizerBorrowed::new_nfc().normalize(text)
}

/// The same for all spellings of a file's name that some systems, like macOS,
/// take for one.
pub fn folded(name: &str) -> String {
    composed(name).to_lowercase()
}

/// Lowercases, strips brackets and punctuation and collapses whitespace, so
/// titles can be compared.
pub fn normalize_title(title: &str) -> String {
    let s = folded(title);
    let s = BRACKETS.replace_all(&s, " ");
    let s = s
        .replace('&', " and ")
        .replace('×', "x")
        .replace('½', "1/2")
        .replace(['\'', '’', '`'], "");
    let s = ORDINAL_SEASON.replace_all(&s, "season $1");
    let s = SEASON_WORD.replace_all(&s, "season $1");
    let s = NOT_ALPHANUMERIC.replace_all(&s, " ");
    let s: String = s.chars().map(without_diacritic).collect();
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn without_diacritic(c: char) -> char {
    match c {
        'ā' | 'á' | 'à' | 'â' | 'ä' => 'a',
        'ē' | 'é' | 'è' | 'ê' | 'ë' => 'e',
        'ī' | 'í' | 'ì' | 'î' | 'ï' => 'i',
        'ō' | 'ó' | 'ò' | 'ô' | 'ö' => 'o',
        'ū' | 'ú' | 'ù' | 'û' | 'ü' => 'u',
        other => other,
    }
}

/// How alike two titles are, 0 to 1. Several measures are combined so that
/// both short and long titles compare sensibly.
pub fn similarity(a: &str, b: &str) -> f64 {
    similarity_normalized(&normalize_title(a), &normalize_title(b))
}

/// [`similarity`] of titles already through [`normalize_title`].
pub fn similarity_normalized(a: &str, b: &str) -> f64 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    if a == b {
        return 1.0;
    }
    let score = bigram_dice(a, b) * 0.5
        + strsim::jaro_winkler(a, b) * 0.25
        + strsim::normalized_levenshtein(a, b) * 0.25;
    // "one piece" and "one piece film red".
    if is_word_prefix(a, b) || is_word_prefix(b, a) {
        score.max(0.75)
    } else {
        score
    }
}

fn is_word_prefix(prefix: &str, s: &str) -> bool {
    s.strip_prefix(prefix)
        .is_some_and(|rest| rest.starts_with(' '))
}

/// Sørensen–Dice over character pairs, spaces included.
fn bigram_dice(a: &str, b: &str) -> f64 {
    let bigrams = |s: &str| {
        let chars: Vec<char> = s.chars().collect();
        chars.windows(2).map(|w| (w[0], w[1])).collect::<Vec<_>>()
    };
    let (a, b) = (bigrams(a), bigrams(b));
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    let mut counts: HashMap<(char, char), usize> = HashMap::new();
    for pair in &a {
        *counts.entry(*pair).or_default() += 1;
    }
    let mut common = 0;
    for pair in &b {
        if let Some(n) = counts.get_mut(pair).filter(|n| **n > 0) {
            *n -= 1;
            common += 1;
        }
    }
    2.0 * common as f64 / (a.len() + b.len()) as f64
}

/// What tells an entry of a franchise apart from the others in its title:
/// numbers ("2", "II", "R2", the "0" of Steins;Gate 0) and words like "final"
/// and "movie". Titles that differ only in these look almost the same to
/// [`similarity`] but aren't the same anime. A "1" doesn't count (first
/// seasons leave it out), nor do years.
pub fn sequel_markers(title: &str) -> BTreeSet<String> {
    normalize_title(title)
        .split(' ')
        .filter_map(sequel_marker)
        .filter(|m| m != "1")
        .collect()
}

fn sequel_marker(word: &str) -> Option<String> {
    let named = match word {
        "ii" => "2",
        "iii" => "3",
        "iv" => "4",
        "vi" => "6",
        "vii" => "7",
        "viii" => "8",
        "ix" => "9",
        "final" => "final",
        "movie" | "film" | "gekijouban" | "gekijoban" => "movie",
        "ova" | "oad" => "ova",
        "recap" => "recap",
        _ => {
            let digits = word
                .strip_prefix(['r', 's'])
                .filter(|d| d.len() <= 2)
                .unwrap_or(word);
            let n: u32 = digits.parse().ok()?;
            return (!(1950..=2099).contains(&n)).then(|| n.to_string());
        }
    };
    Some(named.to_owned())
}

/// A name for a file or folder that every system takes. Colons become a
/// look-alike, so that titles like "Re:Zero" stay readable.
pub fn file_name(text: &str) -> String {
    const LONGEST: usize = 180;
    let name: String = text
        .chars()
        .map(|c| match c {
            ':' => '：',
            '/' | '\\' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    let mut name = name.trim_matches(['.', ' ']);
    if name.len() > LONGEST {
        let end = (0..=LONGEST)
            .rev()
            .find(|i| name.is_char_boundary(*i))
            .unwrap_or(0);
        name = name[..end].trim_end_matches(['.', ' ']);
    }
    if name.is_empty() {
        "untitled".to_owned()
    } else if is_device(name) {
        format!("_{name}")
    } else {
        name.to_owned()
    }
}

/// Whether Windows takes a name for one of its devices, whatever it ends in.
pub fn is_device(name: &str) -> bool {
    let name = name.split('.').next().unwrap_or(name).trim_end();
    let name = name.to_ascii_uppercase();
    let is_port = |start| {
        let number = name.strip_prefix(start).and_then(|n| n.parse().ok());
        number.is_some_and(|n: u8| (1..=9).contains(&n))
    };
    ["CON", "PRN", "AUX", "NUL"].contains(&name.as_str()) || is_port("COM") || is_port("LPT")
}

/// The first of the values that isn't blank, or "".
pub fn first_non_empty<'a>(values: impl IntoIterator<Item = &'a str>) -> &'a str {
    values
        .into_iter()
        .find(|v| !v.trim().is_empty())
        .unwrap_or("")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes() {
        assert_eq!(
            normalize_title("Shingeki no Kyojin 2nd Season"),
            "shingeki no kyojin season 2"
        );
        assert_eq!(
            normalize_title("[Group] Bocchi the Rock! S02"),
            "bocchi the rock season 2"
        );
        assert_eq!(normalize_title("Kōkyō Shihen"), "kokyo shihen");
        assert_eq!(
            normalize_title("Ko\u{304}kyo\u{304} Shihen"),
            "kokyo shihen"
        );
        assert_eq!(normalize_title("か\u{3099}"), "が");
    }

    #[test]
    fn makes_file_names() {
        assert_eq!(file_name("Re:Zero / 2nd?"), "Re：Zero _ 2nd_");
        assert_eq!(file_name("..."), "untitled");
        assert_eq!(file_name("End . "), "End");
        assert_eq!(file_name("Con.mp4"), "_Con.mp4");
        assert_eq!(file_name("Con Artist"), "Con Artist");
        let long = file_name(&"あ".repeat(100));
        assert_eq!(long.chars().count(), 60);
    }

    #[test]
    fn markers_tell_sequels_apart() {
        let markers = |t| sequel_markers(t).into_iter().collect::<Vec<_>>();
        assert_eq!(markers("Code Geass: Hangyaku no Lelouch R2"), ["2"]);
        assert_eq!(markers("Mob Psycho 100 II"), ["100", "2"]);
        assert_eq!(markers("Steins;Gate 0"), ["0"]);
        assert!(markers("Fruits Basket 1st Season (2019)").is_empty());
        assert!(markers("Trigun Stampede 2023").is_empty());
    }

    #[test]
    fn scores_titles() {
        assert_eq!(similarity("Frieren", "frieren!"), 1.0);
        assert!(similarity("One Piece", "One Piece Film: Red") >= 0.75);
        assert!(similarity("Naruto", "Bleach") < 0.4);
        assert_eq!(similarity("", "Bleach"), 0.0);
    }
}
