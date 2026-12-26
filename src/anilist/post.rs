//! The markup of what's written on AniList, as plain words.

use crate::util::format::unescape;

/// How much of a post is read: more than anyone writes.
const LONGEST: usize = 20_000;

/// A post without AniList's markup: its pictures and videos named, spoilers
/// hidden, links and emphasis as plain words.
pub fn plain_post(post: &str) -> String {
    let mut text = String::new();
    let mut rest = &post[..post.floor_char_boundary(LONGEST)];
    while let Some(next) = rest.chars().next() {
        let length = match markup(rest, text.chars().next_back()) {
            Some((shown, length)) => {
                text.push_str(&shown.unwrap_or_default());
                length
            }
            None => {
                text.push(next);
                next.len_utf8()
            }
        };
        rest = &rest[length..];
    }
    let text = unescape(&text);
    // Not more than one empty line at once.
    let mut lines = Vec::new();
    for line in text.lines().map(str::trim) {
        if !(line.is_empty() && lines.last().is_none_or(|last: &&str| last.is_empty())) {
            lines.push(line);
        }
    }
    lines.join("\n").trim().to_owned()
}

/// If the text starts with markup: what's shown of it, and how long it is.
fn markup(text: &str, before: Option<char>) -> Option<(Option<String>, usize)> {
    let named = |name: &str| Some(name.to_owned());
    // Between two marks, and how long that is with them.
    let between = |open: &str, close: &str| {
        let inner = text.strip_prefix(open)?;
        let end = inner.find(close)?;
        Some((&inner[..end], open.len() + end + close.len()))
    };
    let is_line_start = before.is_none_or(|c| c == '\n');
    let is_word_start = before.is_none_or(|c| !c.is_alphanumeric());
    if let Some((_, length)) = between("~!", "!~") {
        return Some((named("(spoiler)"), length));
    }
    if text.starts_with("~~~") {
        return Some((None, 3));
    }
    if is_word_start && let Some(length) = call(text, "img") {
        return Some((named("(picture)"), length));
    }
    if is_word_start && let Some(length) = call(text, "youtube").or_else(|| call(text, "webm")) {
        return Some((named("(video)"), length));
    }
    let (is_picture, bracket) = match text.strip_prefix('!') {
        Some(rest) => (true, rest),
        None => (false, text),
    };
    if let Some(inner) = bracket.strip_prefix('[')
        && let Some(end) = inner.find("](")
        && let Some(close) = inner[end..].find(')')
        && !inner[..end].contains('\n')
    {
        let length = text.len() - bracket.len() + 1 + end + close + 1;
        let shown = if is_picture {
            "(picture)".to_owned()
        } else {
            plain_post(&inner[..end])
        };
        return Some((Some(shown), length));
    }
    if let Some((tag, length)) = between("<", ">")
        && tag.starts_with(|c: char| c.is_ascii_alphabetic() || c == '/')
    {
        let is_break = tag.to_lowercase().starts_with("br");
        return Some((is_break.then(|| "\n".to_owned()), length));
    }
    if is_line_start && text.starts_with('#') {
        let rest = text.trim_start_matches('#').trim_start_matches(' ');
        return Some((None, text.len() - rest.len()));
    }
    for mark in ["**", "__", "*", "_"] {
        let is_word = mark.len() == 2 || is_word_start;
        if is_word
            && let Some((inner, length)) = between(mark, mark)
            && !inner.is_empty()
            && !inner.contains('\n')
            && !inner.starts_with(char::is_whitespace)
        {
            return Some((Some(plain_post(inner)), length));
        }
    }
    None
}

/// The length of something like `img220(…)`, if the text starts with it.
fn call(text: &str, name: &str) -> Option<usize> {
    let start = text.get(..name.len())?;
    if !start.eq_ignore_ascii_case(name) {
        return None;
    }
    let rest = text[name.len()..].trim_start_matches(|c: char| c.is_ascii_digit() || c == '%');
    let inner = rest.trim_start_matches(' ').strip_prefix('(')?;
    Some(text.len() - inner.len() + inner.find(')')? + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn posts_are_plain() {
        let plain = |post, text: &str| assert_eq!(plain_post(post), text);
        plain("Just words, 3 < 4 * 2.", "Just words, 3 < 4 * 2.");
        plain(
            "**Bold** and _not_ snake_case_name",
            "Bold and not snake_case_name",
        );
        plain("see [this *one*](https://a.b/c) now", "see this one now");
        plain("img220(https://a.b/c.png)\nafter", "(picture)\nafter");
        plain("~!He dies!~ sad", "(spoiler) sad");
        plain("# Title\n\n\n\n~~~youtube(abc)~~~", "Title\n\n(video)");
        plain("a<br>b &amp; <i>c</i>", "a\nb & c");
        plain("![alt](x) **open", "(picture) **open");
    }
}
