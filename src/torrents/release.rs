//! What a torrent's name says is in it.

use std::sync::LazyLock;

use regex::Regex;

use crate::library;
use crate::providers::TorrentResult;
use crate::util::text::regex;

/// Fills in what the provider didn't say but the name does.
pub fn describe(result: &mut TorrentResult) {
    let release = library::parse_release(&result.name);
    let resolution = if result.resolution.is_empty() {
        &release.resolution
    } else {
        &result.resolution
    };
    result.resolution = plain_resolution(resolution);
    if result.release_group.is_empty() {
        result.release_group.clone_from(&release.release_group);
    }
    result.episode_number = result
        .episode_number
        .filter(|n| *n > 0)
        .or(release.episode.filter(|_| !release.is_half_episode));
    result.is_batch |= is_batch(&result.name, &release);
    result.dub |= DUB.is_match(&result.name);
}

static DUB: LazyLock<Regex> = LazyLock::new(|| {
    regex(r"(?i)\bdual[\s._-]*audio\b|\bmulti[\s._-]*audio\b|\bdub|(?-i)\bDUAL\b")
});

/// `1080p`, whichever way it's written.
pub fn plain_resolution(text: &str) -> String {
    let text = text.to_lowercase();
    let known = [
        ("2160", "2160p"),
        ("4k", "2160p"),
        ("1080", "1080p"),
        ("720", "720p"),
        ("480", "480p"),
    ];
    let found = known.iter().find(|(part, _)| text.contains(part));
    found.map_or(text, |(_, name)| (*name).to_owned())
}

/// Whether a name says there are several episodes in it.
fn is_batch(name: &str, release: &library::Release) -> bool {
    let lower = name.to_lowercase();
    if lower.contains("batch") || lower.contains("complete") {
        return true;
    }
    match release.episode {
        // A whole season.
        None if release.season.is_some() => true,
        None => has_range(name, &EPISODE_RANGES) || has_range(name, &[&LOOSE_RANGE]),
        // "No. 8 - 05" is a title that ends in a number, and its episode:
        // only what's written like a range is one.
        Some(_) => has_range(name, &EPISODE_RANGES),
    }
}

macro_rules! range {
    ($name:ident, $pattern:literal) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| regex($pattern));
    };
}

range!(
    BRACKETED,
    r"[\[(【]\s*(\d{1,4})\s*[-~]\s*(\d{1,4})\s*[\])】]"
);
range!(DASHED, r"\s-\s*(\d{1,4})\s*[-~]\s*(\d{1,4})\b");
range!(
    NAMED,
    r"(?i)(?:\b|\d)e(?:p|pisodes?)?\.?\s*(\d{1,4})\s*[-~]\s*(?:e(?:p|pisodes?)?\.?\s*)?(\d{1,4})\b"
);
range!(TILDE, r"\b(\d{1,4})\s*~\s*(\d{1,4})\b");
range!(
    VOLUMES,
    r"(?i)\bvol(?:ume)?s?\.?\s*(\d{1,4})\s*[-~]\s*(\d{1,4})\b"
);
// Any "1-12" ("Part 1-3").
range!(LOOSE_RANGE, r"\b(\d{1,4})\s?[-~]\s?(\d{1,4})\b");

/// The ways batches are named: "(01-12)", "Show - 01-12", "S01E01-E12",
/// "Ep 1-12", "01 ~ 12", "Vol.1-6".
static EPISODE_RANGES: [&LazyLock<Regex>; 5] = [&BRACKETED, &DASHED, &NAMED, &TILDE, &VOLUMES];

fn has_range(name: &str, patterns: &[&LazyLock<Regex>]) -> bool {
    let number = |text: &str| text.parse::<u32>().unwrap_or(u32::MAX);
    patterns.iter().any(|pattern| {
        let mut ranges = pattern.captures_iter(name);
        ranges.any(|m| number(&m[1]) < number(&m[2]))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(name: &str) -> TorrentResult {
        let mut result = TorrentResult {
            name: name.to_owned(),
            ..TorrentResult::default()
        };
        describe(&mut result);
        result
    }

    #[test]
    fn reads_an_episode() {
        let r = read("[SubsPlease] Kaiju No. 8 - 05 (1080p) [2C7C8A3D].mkv");
        assert_eq!(r.episode_number, Some(5));
        assert_eq!(r.release_group, "SubsPlease");
        assert_eq!(r.resolution, "1080p");
        assert!(!r.is_batch && !r.dub);
        let r = read("[Erai-raws] Spy x Family Season 3 - 05 [720p CR WEB-DL AVC AAC][MultiSub]");
        assert_eq!((r.episode_number, r.is_batch), (Some(5), false));
    }

    #[test]
    fn a_recap_has_no_number() {
        let r = read("[Group] Show - 10.5 [1080p].mkv");
        assert_eq!((r.episode_number, r.is_batch), (None, false));
    }

    #[test]
    fn knows_batches() {
        for name in [
            "[SubsPlease] Frieren (01-28) (1080p) [Batch]",
            "[Judas] Frieren - 01-28 [1080p]",
            "Frieren S01E01-E28 1080p WEB",
            "[Group] Frieren Season 1 [BD 1080p][Dual Audio]",
            "[Group] Frieren 01 ~ 28 [1080p]",
            "[Group] Frieren Vol.1-6 [BD]",
            "Frieren S01 1080p BluRay x265-GROUP",
        ] {
            assert!(read(name).is_batch, "{name}");
        }
    }

    #[test]
    fn knows_dubs() {
        for (name, is_dub) in [
            ("[Group] Show - 01 [1080p][Dual-Audio]", true),
            ("Show S01E01 1080p WEB-DL DUAL H.264-GRP", true),
            ("[Group] Show - 01 (English Dub)", true),
            ("[Group] Dual! Parallel Trouble - 01", false),
        ] {
            assert_eq!(read(name).dub, is_dub, "{name}");
        }
    }
}
