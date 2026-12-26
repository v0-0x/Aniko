//! Looking for a setting: each says what it's about, and shows only if that
//! has every word.

use egui::{Id, Ui};

use crate::ui::widgets::{heading, muted};

#[derive(Debug, Clone, Default)]
struct Looking {
    words: Vec<String>,
    /// The name of the section, until something of it shows.
    section: Option<&'static str>,
    found: usize,
}

fn id() -> Id {
    Id::unique("looking for a setting")
}

/// The words of what was typed.
pub fn words(text: &str) -> Vec<String> {
    text.split_whitespace().map(str::to_lowercase).collect()
}

fn has_all(text: &str, words: &[String]) -> bool {
    let text = text.to_lowercase();
    words.iter().all(|word| text.contains(word))
}

/// Shows what a section has of these words: all of it, if it's what they
/// name. Says how much there was.
pub fn section(
    ui: &mut Ui,
    name: &'static str,
    about: &str,
    words: &[String],
    show: impl FnOnce(&mut Ui),
) -> usize {
    let is_all = has_all(&format!("{name} {about}"), words);
    let looking = Looking {
        words: if is_all { Vec::new() } else { words.to_vec() },
        section: Some(name),
        found: 0,
    };
    ui.data_mut(|d| d.insert_temp(id(), looking));
    ui.push_id(name, show);
    let looking = ui.data_mut(|d| d.remove_temp::<Looking>(id()));
    let found = looking.map_or(0, |l| l.found);
    if found > 0 {
        ui.add_space(18.0);
    }
    found
}

/// Whether to show something that's about this.
pub fn shows(ui: &mut Ui, about: &str) -> bool {
    let Some(mut looking) = ui.data(|d| d.get_temp::<Looking>(id())) else {
        return true;
    };
    if !has_all(about, &looking.words) {
        return false;
    }
    let section = looking.section.take();
    looking.found += 1;
    ui.data_mut(|d| d.insert_temp(id(), looking));
    if let Some(section) = section {
        heading(ui, section, None);
    }
    true
}

fn is_on(ui: &Ui) -> bool {
    ui.data(|d| d.get_temp::<Looking>(id())).is_some()
}

/// A heading within a section, which has none while looking.
pub fn part(ui: &mut Ui, name: &str) {
    if !is_on(ui) {
        ui.add_space(16.0);
        heading(ui, name, None);
    }
}

/// Words between settings, which aren't one.
pub fn note(ui: &mut Ui, text: &str) {
    if !is_on(ui) {
        muted(ui, text);
        ui.add_space(12.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_by_every_word() {
        let words = words(" Skip  OPEN");
        assert!(has_all("Skip openings", &words));
        assert!(!has_all("Skip endings", &words));
        assert!(has_all("anything", &[]));
    }
}
