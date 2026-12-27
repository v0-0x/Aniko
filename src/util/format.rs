//! Numbers and dates as the UI shows them.

use chrono::{Datelike, Local, TimeZone};

/// `12:05`, or `1:02:03` from an hour up.
pub fn clock(seconds: f64) -> String {
    let total = seconds.max(0.0) as u64;
    let (h, m, s) = (total / 3600, total / 60 % 60, total % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// `2d 7h`, `7h 12m`, `12m`: how long until something airs.
pub fn countdown(seconds: i64) -> String {
    let (d, h, m) = (seconds / 86_400, seconds / 3600 % 24, seconds / 60 % 60);
    match (d, h) {
        (1.., _) => format!("{d}d {h}h"),
        (_, 1..) => format!("{h}h {m}m"),
        _ => format!("{}m", m.max(1)),
    }
}

pub fn file_size(bytes: i64) -> String {
    const UNITS: [&str; 4] = ["KB", "MB", "GB", "TB"];
    if bytes < 1024 {
        return format!("{} B", bytes.max(0));
    }
    let mut size = bytes as f64 / 1024.0;
    let mut unit = 0;
    while size >= 1024.0 && unit + 1 < UNITS.len() {
        size /= 1024.0;
        unit += 1;
    }
    format!("{size:.1} {}", UNITS[unit])
}

/// `1.4 MB/s`, or a dash when nothing moves.
pub fn speed(bytes: i64) -> String {
    match bytes {
        ..=0 => "—".to_owned(),
        _ => format!("{}/s", file_size(bytes)),
    }
}

/// `3h ago`: when something was. After a month, its date.
pub fn ago(unix: i64) -> String {
    let seconds = crate::util::unix_now() - unix;
    match seconds {
        ..60 => "just now".to_owned(),
        60..3600 => format!("{}m ago", seconds / 60),
        3600..86_400 => format!("{}h ago", seconds / 3600),
        86_400..2_592_000 => format!("{}d ago", seconds / 86_400),
        _ => Local
            .timestamp_opt(unix, 0)
            .single()
            .map_or_else(String::new, |t| t.format("%-m/%-d/%Y").to_string()),
    }
}

/// The same in a letter: `5m`, `2h`, `3d`, `4w`.
pub fn short_ago(unix: i64) -> String {
    let seconds = crate::util::unix_now() - unix;
    match seconds {
        ..60 => "now".to_owned(),
        60..3600 => format!("{}m", seconds / 60),
        3600..86_400 => format!("{}h", seconds / 3600),
        86_400..1_209_600 => format!("{}d", seconds / 86_400),
        _ => format!("{}w", seconds / (7 * 86_400)),
    }
}

/// Like "1 h 20 min".
pub fn duration(minutes: f64) -> String {
    let minutes = minutes.round() as i64;
    match (minutes / 60, minutes % 60) {
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{} h", thousands(h)),
        (h, m) => format!("{} h {m} min", thousands(h)),
    }
}

/// A number with its thousands apart, like "12,345".
pub fn thousands(n: i64) -> String {
    let digits = n.unsigned_abs().to_string();
    let mut text = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            text.push(',');
        }
        text.push(digit);
    }
    if n < 0 { format!("-{text}") } else { text }
}

/// Numbers in order, those in a row together: "1–4, 7".
pub fn ranges(numbers: &[i32]) -> String {
    const MOST: usize = 8;
    let mut parts: Vec<(i32, i32)> = Vec::new();
    for number in numbers {
        match parts.last_mut() {
            Some((_, last)) if *number == *last || *number == *last + 1 => *last = *number,
            _ => parts.push((*number, *number)),
        }
    }
    let parts = parts.into_iter().map(|(first, last)| {
        if first == last {
            first.to_string()
        } else {
            format!("{first}–{last}")
        }
    });
    let mut parts: Vec<_> = parts.collect();
    let more = parts.len().saturating_sub(MOST);
    parts.truncate(MOST);
    let mut text = parts.join(", ");
    if more > 0 {
        text += &format!(" and {more} more");
    }
    text
}

/// `1 file`, `2 files`.
pub fn count(n: usize, noun: &str) -> String {
    format!("{n} {noun}{}", if n == 1 { "" } else { "s" })
}

/// `21:30` in the local time zone, as it's written there.
pub fn time_of_day(unix: i64) -> String {
    Local
        .timestamp_opt(unix, 0)
        .single()
        .map_or_else(String::new, super::region::time)
}

/// AniList's `NOT_YET_RELEASED` as `Not yet released`.
pub fn sentence(constant: &str) -> String {
    let lower = constant.replace('_', " ").to_lowercase();
    let mut chars = lower.chars();
    chars
        .next()
        .map_or_else(String::new, |c| c.to_uppercase().chain(chars).collect())
}

/// AniList's season name and year for a date some months from now.
pub fn anime_season(months_ahead: u32) -> (&'static str, i32) {
    let now = Local::now();
    season_in(now.year(), now.month() + months_ahead)
}

/// The same for a month, 1 to 12 and on into the next years. December is in
/// the winter of the year after it.
fn season_in(year: i32, month: u32) -> (&'static str, i32) {
    let season = ["WINTER", "SPRING", "SUMMER", "FALL"][(month % 12 / 3) as usize];
    (season, year + (month / 12) as i32)
}

/// HTML's names for characters, as the characters.
pub fn unescape(html: &str) -> String {
    html.replace("&quot;", "\"")
        .replace("&#039;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
}

/// AniList descriptions carry a little HTML even when asked not to.
pub fn plain_text(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(start) = rest.find('<') {
        out.push_str(&rest[..start]);
        let Some(end) = rest[start..].find('>') else {
            out.push_str(&rest[start..]);
            rest = "";
            break;
        };
        if rest[start..].to_ascii_lowercase().starts_with("<br") {
            out.push('\n');
        }
        rest = &rest[start + end + 1..];
    }
    out.push_str(rest);
    let decoded = without_source(&unescape(&out));
    let lines: Vec<&str> = decoded
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    lines.join("\n\n")
}

/// A description without where it was taken from, "(Source: …)".
fn without_source(text: &str) -> String {
    let start = text.to_ascii_lowercase().find("(source:");
    let Some(start) = start else {
        return text.to_owned();
    };
    match text[start..].find(')') {
        Some(end) => format!("{}{}", &text[..start], &text[start + end + 1..]),
        None => text.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn december_is_in_the_next_winter() {
        assert_eq!(season_in(2026, 1), ("WINTER", 2026));
        assert_eq!(season_in(2026, 3), ("SPRING", 2026));
        assert_eq!(season_in(2026, 11), ("FALL", 2026));
        assert_eq!(season_in(2026, 12), ("WINTER", 2027));
        assert_eq!(season_in(2026, 12 + 3), ("SPRING", 2027));
    }

    #[test]
    fn formats_times() {
        assert_eq!(clock(725.9), "12:05");
        assert_eq!(clock(3723.0), "1:02:03");
        assert_eq!(countdown(2 * 86_400 + 7 * 3600), "2d 7h");
        assert_eq!(countdown(20), "1m");
        assert_eq!(duration(80.4), "1 h 20 min");
        assert_eq!(duration(123_480.0), "2,058 h");
    }

    #[test]
    fn strips_html() {
        assert_eq!(
            plain_text("A <i>quiet</i> town.<br><br>\nThen &quot;it&quot; came."),
            "A quiet town.\n\nThen \"it\" came."
        );
        assert_eq!(plain_text("1 < 2"), "1 < 2");
        assert_eq!(plain_text("The end.<br><br>(Source: MU)"), "The end.");
    }

    #[test]
    fn names_constants() {
        assert_eq!(sentence("NOT_YET_RELEASED"), "Not yet released");
        assert_eq!(sentence(""), "");
    }
}
