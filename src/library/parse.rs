//! What a video's file name and folders say about it.

use std::path::{Component, Path, PathBuf};
use std::sync::LazyLock;

use regex::{Captures, Regex};
use serde::{Deserialize, Serialize};

use super::Kind;
use crate::util::text::{first_non_empty, regex};

/// The containers the scanner picks up; mpv plays all of them.
const VIDEO_EXTENSIONS: &[&str] = &[
    "mkv", "mk3d", "mp4", "m4v", "avi", "webm", "mov", "qt", "wmv", "asf", "flv", "f4v", "ts",
    "m2ts", "mts", "m2t", "tp", "trp", "ogv", "ogm", "mpg", "mpeg", "mpe", "mpv", "m1v", "m2v",
    "vob", "evo", "3gp", "3g2", "rm", "rmvb", "divx", "xvid", "dv", "mxf", "nut", "wtv", "amv",
    "hevc", "h264", "h265", "264", "265", "av1", "ivf", "nsv",
];

/// The subtitles that can be next to a video.
pub const SUBTITLE_EXTENSIONS: &[&str] = &["ass", "srt", "ssa", "sub", "sup", "vtt"];

pub fn is_video(path: &Path) -> bool {
    has_extension(path, VIDEO_EXTENSIONS)
}

pub fn is_subtitles(path: &Path) -> bool {
    has_extension(path, SUBTITLE_EXTENSIONS)
}

fn has_extension(path: &Path, any_of: &[&str]) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| any_of.contains(&e.to_ascii_lowercase().as_str()))
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Parsed {
    pub title: String,
    /// The title the closest folder that has one is named after.
    pub folder_title: String,
    /// 0 when the name doesn't say; the same goes for `part` and `year`.
    pub season: i32,
    pub part: i32,
    /// -1 when the name doesn't say.
    pub episode: i32,
    pub episode_title: String,
    pub release_group: String,
    pub resolution: String,
    pub year: i32,
    pub kind: Kind,
}

/// Reads a file's name, and its folders below the library folder it's in.
pub fn parse(path: &Path, roots: &[PathBuf]) -> Parsed {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let name = parse_name(&stem, Source::File);
    let mut parsed = Parsed {
        title: clean_title(&name.title),
        folder_title: String::new(),
        season: name.season.unwrap_or(0),
        part: name.part.unwrap_or(0),
        episode: name.episode.unwrap_or(-1),
        episode_title: name.episode_title,
        release_group: name.release_group,
        resolution: name.resolution,
        year: name.year.unwrap_or(0),
        kind: Kind::Main,
    };
    let mut in_special_folder = false;
    let mut in_extras_folder = false;
    for folder in folders_below_root(path, roots) {
        let folder = folder.trim();
        if parsed.season == 0
            && let Some(m) = SEASON_FOLDER.captures(folder)
        {
            parsed.season = first_number(&m).unwrap_or(0);
        }
        in_special_folder |= SPECIAL_FOLDER.is_match(folder);
        in_extras_folder |= EXTRAS_FOLDER.is_match(folder);
        if parsed.folder_title.is_empty() && !GENERIC_FOLDER.is_match(folder) {
            let named = parse_name(folder, Source::Folder);
            parsed.folder_title = clean_title(&named.title);
            if !parsed.folder_title.is_empty() {
                fill_in(&mut parsed.season, named.season);
                fill_in(&mut parsed.part, named.part);
                fill_in(&mut parsed.year, named.year);
            }
        }
    }
    let named = kind_named(&with_spaces(&stem), parsed.episode, name.numbers_season);
    parsed.kind = if in_extras_folder || named == Kind::Extra {
        Kind::Extra
    } else if in_special_folder || name.half_episode {
        Kind::Special
    } else {
        named
    };
    if parsed.title.is_empty() {
        parsed.title.clone_from(&parsed.folder_title);
    }
    parsed
}

/// What a file's name says it is. Words like "ending" are also in the titles
/// of anime and episodes: with a number, they only count by themselves.
fn kind_named(stem: &str, episode: i32, numbers_season: bool) -> Kind {
    let (is_extra, is_special) = match (episode, numbers_season) {
        (_, true) => (false, false),
        (..0, _) => (EXTRAS_WORD.is_match(stem), SPECIAL_WORD.is_match(stem)),
        _ => (EXTRAS_ALONE.is_match(stem), SPECIAL_ALONE.is_match(stem)),
    };
    if is_extra || EXTRAS_FILE.is_match(stem) {
        Kind::Extra
    } else if is_special || SPECIAL_FILE.is_match(stem) || SPECIAL_NUMBER.is_match(stem) {
        Kind::Special
    } else {
        Kind::Main
    }
}

/// What the name of a torrent says about what's in it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Release {
    pub title: String,
    pub season: Option<i32>,
    pub episode: Option<i32>,
    /// A recap numbered 12.5.
    pub is_half_episode: bool,
    pub release_group: String,
    pub resolution: String,
}

pub fn parse_release(name: &str) -> Release {
    let videos = [".mkv", ".mp4", ".avi"];
    let stem = videos.iter().find_map(|end| name.strip_suffix(end));
    let name = parse_name(stem.unwrap_or(name), Source::File);
    Release {
        title: clean_title(&name.title),
        season: name.season,
        episode: name.episode,
        is_half_episode: name.half_episode,
        release_group: name.release_group,
        resolution: name.resolution,
    }
}

fn fill_in(value: &mut i32, found: Option<i32>) {
    if *value == 0 {
        *value = found.unwrap_or(0);
    }
}

/// The folders between a library folder and the file, the closest first.
fn folders_below_root(path: &Path, roots: &[PathBuf]) -> Vec<String> {
    let Some(dir) = path.parent() else {
        return Vec::new();
    };
    let below = roots.iter().find_map(|root| dir.strip_prefix(root).ok());
    let mut folders: Vec<String> = below
        .into_iter()
        .flat_map(Path::components)
        .filter_map(|c| match c {
            Component::Normal(name) => Some(name.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect();
    folders.reverse();
    folders
}

macro_rules! patterns {
    ($($(#[$doc:meta])* $name:ident = $pattern:expr;)+) => {
        $($(#[$doc])* static $name: LazyLock<Regex> = LazyLock::new(|| regex($pattern));)+
    };
}

patterns! {
    // --- folders
    SEASON_FOLDER = r"(?i)^(?:season|s|series)[\s._-]*0*(\d{1,2})$|^(\d{1,2})(?:st|nd|rd|th)[\s._-]*season$";
    /// Folders that say nothing about which anime is in them.
    GENERIC_FOLDER = r"(?i)^(?:season[\s._-]*\d+|s\d{1,2}|\d{1,2}(?:st|nd|rd|th)[\s._-]*season|specials?|extras?|bonus|ovas?|movies?|featurettes?|nc|ncop|nced|creditless|batch|\d{3,4}p|subs?|subtitles?|fonts?|attachments?|disc\s*\d+|cd\s*\d+|vol(?:ume)?\.?\s*\d+|bd|bdmv|stream|video_ts)$";
    SPECIAL_FOLDER = r"(?i)^(?:specials?|sp|ovas?|oad|bonus|extras?|featurettes?|omake)$";
    EXTRAS_FOLDER = r"(?i)^(?:nc|ncop|nced|creditless|op(?:ening)?s?|ed(?:ing)?s?|menus?|pv|cm|trailers?)$";

    // --- what kind of video it is
    EXTRAS_FILE = r"(?i)\b(?:NC[\s_-]?(?:OP|ED)\d*|creditless|clean\s+(?:op|ed))\b";
    EXTRAS_WORD = r"(?i)\b(?:opening|ending|menu|preview|trailer|teaser|PV\d*|CM\d*)\b";
    /// Between dashes or brackets, or right before a number.
    EXTRAS_ALONE = r"(?i)(?:(?:^|[-–\[\](){}])\s*(?:opening|ending|menu|preview|trailer|teaser|PV|CM)|\b(?:opening|ending|menu|preview|trailer|teaser|PV|CM)\s*\d{1,3}(?:v\d)?)\s*(?:$|[-–\[\](){}])";
    SPECIAL_FILE = r"(?i)\b(?:OVA|OAD|SP\d+|S00E\d+)\b";
    SPECIAL_WORD = r"(?i)\bspecial\b";
    SPECIAL_ALONE = r"(?i)(?:^|[-–\[\](){}])\s*special\s*(?:$|[-–\[\](){}])";
    /// "Show Special - 01", but not "Special A - 01".
    SPECIAL_NUMBER = r"(?i)\bspecial[\s\-–\[\](){}]*(?:S\d{1,2}E)?\d{1,3}(?:v\d)?\b";

    // --- names, with their brackets cut out (each leaves a `|`)
    BRACKETS = r"\[([^\[\]]*)\]|\(([^()]*)\)|\{([^{}]*)\}|【([^】]*)】";
    SEASON_EPISODE = r"(?i)\bS(\d{1,2})[\s._-]*E(?:P)?(\d{1,4})(\.\d)?(?:v\d)?(?:-?E\d{1,4}|-\d{1,4})?\b";
    CROSS_EPISODE = r"(?i)\b(\d{1,2})x(\d{2,3})(?:v\d)?\b";
    NAMED_EPISODE = r"(?i)\b(?:episode|ep|e)[\s.]*(\d{1,4})(\.\d)?(?:v\d)?\b";
    DASH_EPISODE = r"(?i)(?:^|\s)[-–]\s*(\d{1,4})(\.\d)?(?:v\d)?(?:\s*[-~]\s*\d{1,4})?(?:\s*END)?(?:\s|\||$)";
    /// One after what describes the file: "Show BD - 01".
    LATE_EPISODE = r"(?i)\s[-–]\s*(\d{1,4})(\.\d)?(?:v\d)?(?:\s*END)?\s*(?:\||$|[-–]\s)";
    HASH_EPISODE = r"#(\d{1,4})(\.\d)?\b";
    /// "Show - NCOP 01", "Show OVA 2".
    TYPED_EPISODE = r"(?i)\b(?:NCOP|NCED|OP|ED|OVA|OAD|ONA|SP|specials?)[\s-]*(\d{1,3})(\.\d)?\b";
    LEADING_EPISODE = r"^\s*(\d{1,3})(\.\d)?(?:v\d)?(?:\s*[-–.]\s+|\s*$|\s*\|)";
    TRAILING_EPISODE = r"[\s-](\d{1,4})(\.\d)?(?:v\d)?\s*(?:END\s*)?(?:\||$)";
    BRACKETED_EPISODE = r"(?i)^(?:ep?\s*)?(\d{1,4})(\.\d)?(?:v\d)?(?:\s*END)?$";

    SEASON = r"(?i)\b(?:season|S)[\s._-]*0*(\d{1,2})\b|\b(\d{1,2})(?:st|nd|rd|th)\s+season\b";
    PART = r"(?i)\b(?:part|cour)[\s._-]*0*(\d{1,2})\b";
    YEAR = r"^(?:19[5-9]\d|20\d\d)$";
    DOTTED_YEAR = r"\s((?:19[5-9]\d|20\d\d))(?:\s|\||$)";
    RESOLUTION = r"(?i)\b(\d{3,4}[pi]|\d{3,4}x\d{3,4}|4K)\b";
    /// The first of the words that describe the file rather than the anime.
    RELEASE_INFO = r"(?i)\b(?:\d{3,4}[pi]|\d{3,4}x\d{3,4}|4K|[xh][\s.]?26[45]|hevc|avc|av1|xvid|10[\s-]?bits?|8[\s-]?bits?|hi10p?|flac|aac(?:\d(?:[\s.]\d)?)?|e?ac3|opus|dts|ddp?(?:\d[\s.]\d)?|blu[\s-]?ray|bd(?:rip|mux)?|dvd(?:rip)?|web(?:[\s-]?(?:dl|rip))?|hdtv|remux|dual[\s-]?audio|multi[\s-]?(?:subs?|audio)|uncensored|batch|complete|(?:amzn|cr|nf|dsnp|hulu)\s+web)\b";
    SCENE_GROUP = r"-([A-Za-z0-9]+)$";
    CHECKSUM = r"^[0-9A-Fa-f]{8}$";
    TRAILING_TYPE = r"(?i)[\s._-]*[-–]?\s*\b(?:OVA|OAD|ONA|specials?|movie|the movie|NCOP|NCED|creditless)\s*$";
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Source {
    File,
    /// Numbers in a folder's name are part of the title: "Mob Psycho 100".
    Folder,
}

#[derive(Debug, Default)]
struct Name {
    title: String,
    season: Option<i32>,
    part: Option<i32>,
    episode: Option<i32>,
    /// Recaps are numbered 12.5: not one of the anime's own episodes.
    half_episode: bool,
    /// The number is written with its season's: S01E02.
    numbers_season: bool,
    episode_title: String,
    release_group: String,
    resolution: String,
    year: Option<i32>,
}

struct Episode {
    /// Where it's written, in bytes.
    start: usize,
    end: usize,
    number: i32,
    half: bool,
    season: Option<i32>,
}

fn parse_name(raw: &str, source: Source) -> Name {
    let spaced = with_spaces(raw);
    let mut name = Name::default();
    let mut bracketed_episode = None;
    let body = BRACKETS
        .replace_all(&spaced, |m: &Captures| {
            let inner = m.iter().skip(1).flatten().next().map_or("", |g| g.as_str());
            let at_start = spaced[..m.get_match().start()].trim().is_empty();
            read_bracket(inner.trim(), at_start, &mut name, &mut bracketed_episode);
            "|"
        })
        .into_owned();

    let info = RELEASE_INFO.find(&body);
    if let Some(m) = RESOLUTION
        .find(&body)
        .filter(|_| name.resolution.is_empty())
    {
        name.resolution = m.as_str().to_owned();
    }
    if let Some(m) = SCENE_GROUP
        .captures(body.trim_end())
        .filter(|_| info.is_some() && name.release_group.is_empty())
    {
        name.release_group = m[1].to_owned();
    }
    let described = &body[..info.map_or(body.len(), |m| m.start())];

    let episode = (source == Source::File)
        .then(|| find_episode(described))
        .flatten();
    let mut title_end = described.len();
    if let Some(episode) = &episode {
        title_end = episode.start;
        name.episode = Some(episode.number);
        name.half_episode = episode.half;
        name.numbers_season = episode.season.is_some();
        name.season = name.season.or(episode.season);
        name.episode_title = episode_title(&described[episode.end..]);
    } else if source == Source::File {
        name.episode = bracketed_episode;
        if name.episode.is_none()
            && let Some(late) = find_late_episode(&body)
        {
            name.episode = Some(late.number);
            name.half_episode = late.half;
            name.numbers_season = late.season.is_some();
            name.season = name.season.or(late.season);
            name.episode_title = episode_title(&body[late.end..]);
        }
    }

    if let Some(m) = SEASON.captures(&described[..title_end]) {
        name.season = name.season.or(first_number(&m));
        title_end = m.get_match().start();
    }
    if let Some(m) = PART.captures(described) {
        name.part = name.part.or(first_number(&m));
        title_end = title_end.min(m.get_match().start());
    }
    // "Your Name 2016 1080p": the year ends the title when nothing else does.
    if let Some(m) = DOTTED_YEAR.captures(&described[..title_end])
        && m.get_match().start() > 0
        && described[m.get_match().end()..title_end].trim().is_empty()
    {
        name.year = name.year.or(first_number(&m));
        title_end = m.get_match().start();
    }
    name.title = title_in(&described[..title_end]);
    name
}

/// Underscores, and the dots of names without spaces, are spaces.
fn with_spaces(raw: &str) -> String {
    let spaced = raw.replace('_', " ");
    if !spaced.trim().contains(' ') && spaced.matches('.').count() >= 2 {
        spaced.replace('.', " ")
    } else {
        spaced
    }
}

fn read_bracket(inner: &str, at_start: bool, name: &mut Name, episode: &mut Option<i32>) {
    if name.resolution.is_empty()
        && let Some(m) = RESOLUTION.find(inner)
    {
        name.resolution = m.as_str().to_owned();
    }
    if YEAR.is_match(inner) {
        name.year = name.year.or(inner.parse().ok());
    } else if let Some(m) = SEASON.captures(inner) {
        name.season = name.season.or(first_number(&m));
    } else if let Some(m) = PART.captures(inner) {
        name.part = name.part.or(first_number(&m));
    } else if let Some(m) = BRACKETED_EPISODE.captures(inner) {
        *episode = episode.or(first_number(&m));
    } else if at_start && !RELEASE_INFO.is_match(inner) && !CHECKSUM.is_match(inner) {
        name.release_group = inner.to_owned();
    }
}

fn find_with_season(text: &str) -> Option<Episode> {
    let patterns = [&*SEASON_EPISODE, &CROSS_EPISODE];
    let m = patterns.into_iter().find_map(|p| p.captures(text))?;
    Some(Episode {
        start: m.get_match().start(),
        end: m.get_match().end(),
        number: m[2].parse().ok()?,
        half: m.len() > 3 && m.get(3).is_some(),
        season: m[1].parse().ok(),
    })
}

/// The episode number where there are others too, like a video's size.
fn find_late_episode(text: &str) -> Option<Episode> {
    find_with_season(text).or_else(|| numbered(&LATE_EPISODE.captures(text)?))
}

/// The episode number: the clearest way of writing one that's there.
fn find_episode(text: &str) -> Option<Episode> {
    let with_season = find_with_season(text);
    if with_season.is_some() {
        return with_season;
    }
    let clear: [&Regex; 4] = [&NAMED_EPISODE, &DASH_EPISODE, &HASH_EPISODE, &TYPED_EPISODE];
    if let Some(m) = clear.into_iter().find_map(|p| p.captures(text)) {
        return numbered(&m);
    }
    // A bare number at either end; a year is part of the title, or the date,
    // and a "Season 2" isn't an episode.
    let season = SEASON.captures_iter(text).last();
    let season_end = season.map_or(0, |m| m.get_match().end());
    [&*LEADING_EPISODE, &TRAILING_EPISODE]
        .into_iter()
        .filter_map(|p| p.captures(text))
        .find(|m| {
            let end = m.get(1).map_or(0, |number| number.end());
            !YEAR.is_match(&m[1]) && end != season_end
        })
        .and_then(|m| numbered(&m))
}

fn numbered(m: &Captures) -> Option<Episode> {
    Some(Episode {
        start: m.get_match().start(),
        end: m.get_match().end(),
        number: m[1].parse().ok()?,
        half: m.get(2).is_some(),
        season: None,
    })
}

fn first_number(m: &Captures) -> Option<i32> {
    m.iter().skip(1).flatten().next()?.as_str().parse().ok()
}

/// The text up to the first bracket that isn't at the start.
fn title_in(text: &str) -> String {
    let title = text
        .split('|')
        .find(|part| !part.trim_matches([' ', '-', '.', '–']).is_empty())
        .unwrap_or("");
    title.trim_matches([' ', '-', '.', '–']).to_owned()
}

fn episode_title(rest: &str) -> String {
    let title = rest.split('|').next().unwrap_or("");
    title.trim_matches([' ', '-', '.', '–']).to_owned()
}

fn clean_title(title: &str) -> String {
    let without_type = TRAILING_TYPE.replace(title.trim(), "");
    // "Movie" can be all there is to a name.
    let title = first_non_empty([&*without_type, title]);
    title
        .trim_end_matches([' ', '.', '_', '-', '–'])
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(path: &str) -> Parsed {
        parse(Path::new(path), &[PathBuf::from("/lib")])
    }

    /// Aniko's own cases, then the ways names are written that it left to a
    /// library.
    #[test]
    fn reads_names() {
        use Kind::{Extra, Main, Special};
        #[rustfmt::skip]
        let cases = [
            ("Code Geass/[SubsPlease] Code Geass - Hangyaku no Lelouch - 07 (1080p) [ABCD1234].mkv", "Code Geass - Hangyaku no Lelouch", 0, 7, Main),
            ("Attack on Titan/Season 2/Attack on Titan S02E05 1080p.mkv", "Attack on Titan", 2, 5, Main),
            ("Frieren/[Erai-raws] Sousou no Frieren - 12 [1080p][Multiple Subtitle].mkv", "Sousou no Frieren", 0, 12, Main),
            ("[Judas] Jujutsu Kaisen (Season 2) [1080p][HEVC x265 10bit][Eng-Subs]/[Judas] Jujutsu Kaisen - S02E03.mkv", "Jujutsu Kaisen", 2, 3, Main),
            ("Your Name (2016)/Your Name (2016) [BD 1080p].mp4", "Your Name", 0, -1, Main),
            ("Show/NC/[Group] Show - NCOP 01 [1080p].mkv", "Show", 0, 1, Extra),
            ("One Piece/One Piece - 1050 [720p].avi", "One Piece", 0, 1050, Main),
            ("Bocchi/Extras/Bocchi the Rock! - OVA.mkv", "Bocchi the Rock!", 0, -1, Special),
            ("[WSE] Welcome to the NHK [DVD x264 576p FLAC][Dual Audio]/[WSE] Welcome to the NHK - 01 [DVD x264 576p FLAC][Dual Audio].mkv", "Welcome to the NHK", 0, 1, Main),
            ("NHK ni Youkoso!/NHK ni Youkoso! - 02.mkv", "NHK ni Youkoso!", 0, 2, Main),
            ("Welcome.to.the.NHK.S01.1080p/Welcome.to.the.NHK.S01E03.1080p.BluRay.mkv", "Welcome to the NHK", 1, 3, Main),

            ("[TaigaSubs]_Toradora!_(2008)_-_01v2_-_Tiger_and_Dragon_[1280x720_H.264_FLAC][1234ABCD].mkv", "Toradora!", 0, 1, Main),
            ("Mob Psycho 100/[Group] Mob Psycho 100 II - 05 [1080p].mkv", "Mob Psycho 100 II", 0, 5, Main),
            ("[Group] 86 - 03 [1080p].mkv", "86", 0, 3, Main),
            ("Steins;Gate 0 - 11.mkv", "Steins;Gate 0", 0, 11, Main),
            ("[Group][Kimi no Uta][04][1080p].mkv", "", 0, 4, Main),
            ("Mushishi/03 - Tender Horns.mkv", "Mushishi", 0, 3, Main),
            ("Mushishi/03.mkv", "Mushishi", 0, 3, Main),
            ("Naruto Episode 12.mp4", "Naruto", 0, 12, Main),
            ("Naruto 12.mp4", "Naruto", 0, 12, Main),
            ("[Group] Shingeki no Kyojin 2nd Season - 04.mkv", "Shingeki no Kyojin", 2, 4, Main),
            ("[Group] Show S2 - 07 [Multi-Subs].mkv", "Show", 2, 7, Main),
            ("Show 2x07.mkv", "Show", 2, 7, Main),
            ("[Group] Show - 12.5 [1080p].mkv", "Show", 0, 12, Special),
            ("[Group] Show - 24 END [1080p].mkv", "Show", 0, 24, Main),
            ("Your.Name.2016.1080p.BluRay.x264-GRP.mkv", "Your Name", 0, -1, Main),
            ("Perfect Blue 1997.mkv", "Perfect Blue", 0, -1, Main),
            ("[Group] Bakemonogatari Part 2 - 01.mkv", "Bakemonogatari", 0, 1, Main),
        ];
        for (path, title, season, episode, kind) in cases {
            let p = read(&format!("/lib/{path}"));
            assert_eq!(
                (p.title.as_str(), p.season, p.episode, p.kind),
                (title, season, episode, kind),
                "{path}\n{p:?}"
            );
        }
    }

    #[test]
    fn words_in_titles_say_nothing_about_the_file() {
        use Kind::{Extra, Main, Special};
        #[rustfmt::skip]
        let cases = [
            ("Bocchi the Rock!/Season 1/Bocchi the Rock! - S01E07 - A Special Day.mkv", 7, Main),
            ("Bleach/Season 1/Bleach - S01E20 - The Ending.mkv", 20, Main),
            ("Haikyu/Season 1/Haikyu!! - S01E03 - The Opening Match.mkv", 3, Main),
            ("Shokugeki no Souma - S01E05 - The Secret Menu.mkv", 5, Main),
            ("Show.S01E05.The.Special.One.1080p.WEB-DL.mkv", 5, Main),
            ("Show/Show - Episode 01 - Preview of Things.mkv", 1, Main),
            ("[Group] Show - 07 - A Special Day [1080p].mkv", 7, Main),
            ("Special A/[Group] Special A - 05 [720p].mkv", 5, Main),
            ("Special A/Special A 05.mkv", 5, Main),
            ("[Group] Happy Ending - 05.mkv", 5, Main),
            ("[Group] Show - Opening 1 [1080p].mkv", 1, Extra),
            ("Show Ending 02.mkv", 2, Extra),
            ("[Group] Show - PV1 [1080p].mkv", -1, Extra),
            ("[Group] Show - 05 [Preview].mkv", 5, Extra),
            ("Show - Trailer.mkv", -1, Extra),
            ("[Group] Show - NCED 2 [1080p].mkv", 2, Extra),
            ("Show - S01E05 - NCOP.mkv", 5, Extra),
            ("[Group] Show Special - 01 [1080p].mkv", 1, Special),
            ("[Group][Show Special][04][1080p].mkv", 4, Special),
            ("Show Special 3.mkv", 3, Special),
            ("Show - Special.mkv", -1, Special),
            ("[Group] Show OVA - 02.mkv", 2, Special),
            ("Show - S00E03 - The Ending.mkv", 3, Special),
        ];
        for (path, episode, kind) in cases {
            let p = read(&format!("/lib/{path}"));
            assert_eq!((p.episode, p.kind), (episode, kind), "{path}\n{p:?}");
        }
    }

    #[test]
    fn finds_the_number_after_what_describes_the_file() {
        #[rustfmt::skip]
        let cases = [
            ("High School DxD Uncensored - 05.mkv", "High School DxD", 0, 5),
            ("[Group] High School DxD BD - 05 [1080p].mkv", "High School DxD", 0, 5),
            ("Naruto Dual Audio - 012.mkv", "Naruto", 0, 12),
            ("Show/Show 1080p - 05.mkv", "Show", 0, 5),
            ("Show 1080p - 05v2 - The Title.mkv", "Show", 0, 5),
            ("Fullmetal Alchemist Brotherhood Complete - 12.mkv", "Fullmetal Alchemist Brotherhood", 0, 12),
            ("Show 1080p BluRay S02E03.mkv", "Show", 2, 3),
            // These have none.
            ("Your.Name.2016.1080p.WEB.H.264.mkv", "Your Name", 0, -1),
            ("Your.Name.2016.1080p.BluRay.DDP5.1.x264-GRP.mkv", "Your Name", 0, -1),
            ("Akira 1080p x264 - 10bit.mkv", "Akira", 0, -1),
            ("Show Batch 1080p - 12 Episodes.mkv", "Show", 0, -1),
            ("Show BD 1080p 01-12.mkv", "Show", 0, -1),
        ];
        for (path, title, season, episode) in cases {
            let p = read(&format!("/lib/{path}"));
            let read = (p.title.as_str(), p.season, p.episode);
            assert_eq!(read, (title, season, episode), "{path}\n{p:?}");
        }
        let p = read("/lib/Show 1080p - 05v2 - The Title.mkv");
        assert_eq!(p.episode_title, "The Title");
    }

    #[test]
    fn reads_the_rest() {
        let p = read("/lib/Show (2008)/[Taiga] Show - 01 - Tiger and Dragon [720p].mkv");
        assert_eq!(p.episode_title, "Tiger and Dragon");
        assert_eq!(p.release_group, "Taiga");
        assert_eq!((p.resolution.as_str(), p.year), ("720p", 2008));
        assert_eq!(p.folder_title, "Show");
        let scene = read("/lib/Your.Name.2016.1080p.BluRay.x264-GRP.mkv");
        assert_eq!((scene.release_group.as_str(), scene.year), ("GRP", 2016));
        assert_eq!(read("/lib/[G] Show Part 2 - 01.mkv").part, 2);
    }

    #[test]
    fn folders_name_the_anime_but_not_the_library() {
        let p = read("/lib/Mob Psycho 100/Season 1/e05.mkv");
        assert_eq!(
            (p.title.as_str(), p.season, p.episode),
            ("Mob Psycho 100", 1, 5)
        );
        assert_eq!(read("/lib/01.mkv").title, "");
    }

    #[test]
    fn knows_videos() {
        for name in ["a.mkv", "b.MP4", "e.m2ts", "f.rmvb"] {
            assert!(is_video(Path::new(name)), "{name}");
        }
        for name in ["a.srt", "e.!qB", "f.part", "mkv"] {
            assert!(!is_video(Path::new(name)), "{name}");
        }
    }
}
