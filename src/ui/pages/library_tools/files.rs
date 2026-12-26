//! Every file of the library, to put its episode or kind right.

use std::collections::HashMap;
use std::path::PathBuf;

use egui::DragValue;
use lucide_icons::Icon;

use crate::anilist::MediaId;
use crate::backend::Backend;
use crate::jobs::Fetch;
use crate::library::{Index, Kind, LocalFile, Source, natural_order};
use crate::ui::cx::{Cx, Route};
use crate::ui::theme::Theme;
use crate::ui::widgets::{
    dropdown, empty, icon_button, line, list_row, loading, muted, name_and_facts, seen_rows,
    text_field,
};
use crate::util::format::count;

const HEIGHT: f32 = 56.0;

const KINDS: [(Kind, &str); 3] = [
    (Kind::Main, "Episode"),
    (Kind::Special, "Special"),
    (Kind::Extra, "Extra"),
];

#[derive(Default)]
pub struct Files {
    files: Fetch<Vec<Row>>,
    /// The state of things they're of.
    revision: Option<u64>,
    filter: String,
    /// All without one.
    kind: Option<Kind>,
    /// An episode's number while it's being changed.
    editing: Option<(PathBuf, i32)>,
}

struct Row {
    file: LocalFile,
    /// The anime's title; empty without one.
    anime: String,
    /// What the filter looks at.
    text: String,
}

/// All of them with their anime's titles, by name.
fn all(backend: &Backend, index: &Index) -> Vec<Row> {
    let language = backend.settings().ui.title_language;
    let title = |id: MediaId| match backend.anilist.known_media(id) {
        Some(media) => media.title(language).to_owned(),
        None => format!("AniList {id}"),
    };
    let titles: HashMap<_, _> = index.media_ids().map(|id| (id, title(id))).collect();
    let row = |file: &LocalFile| {
        let anime = titles.get(&file.media_id).cloned().unwrap_or_default();
        Row {
            text: format!("{} {anime}", file.name()).to_lowercase(),
            file: file.clone(),
            anime,
        }
    };
    let mut rows: Vec<Row> = index.all().map(row).collect();
    rows.sort_by(|a, b| natural_order(&a.text, &b.text));
    rows
}

impl Files {
    pub fn show(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>) {
        self.files.poll();
        let revision = cx.backend.revision();
        if self.revision != Some(revision) && !self.files.is_loading() {
            self.revision = Some(revision);
            let task = cx.backend.run(|b| Ok(all(b, &b.files().of(&Source::Here))));
            self.files.start(task);
        }
        let files = std::mem::take(&mut self.files);
        match files.get() {
            Some(rows) if rows.is_empty() => {
                let text = "Scan your library, and its files are here.";
                empty(ui, Icon::FileVideo, "No files yet", text);
            }
            Some(rows) => self.list(ui, cx, rows),
            None => loading(ui),
        }
        self.files = files;
    }

    fn list(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>, all: &[Row]) {
        line(ui, |ui| {
            text_field(ui, &mut self.filter, "Filter by file or anime", 320.0);
            ui.add_space(8.0);
            let kinds = [
                (None, "All kinds"),
                (Some(Kind::Main), "Episodes"),
                (Some(Kind::Special), "Specials"),
                (Some(Kind::Extra), "Extras"),
            ];
            dropdown(ui, "kind", &mut self.kind, &kinds);
        });
        let filter = self.filter.trim().to_lowercase();
        let is_shown = |row: &&Row| {
            self.kind.is_none_or(|kind| row.file.kind == kind) && row.text.contains(&filter)
        };
        let shown: Vec<_> = all.iter().filter(is_shown).collect();
        muted(ui, count(shown.len(), "file"));
        ui.add_space(4.0);
        seen_rows(ui, HEIGHT, shown.len(), |ui, index| {
            self.row(ui, cx, shown[index]);
        });
    }

    fn row(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>, row: &Row) {
        let file = &row.file;
        let theme = Theme::of(ui.ctx());
        let mut changed = None;
        ui.push_id(&file.path, |ui| {
            let (response, rect) = list_row(ui, HEIGHT, 270.0, |ui| {
                if file.media_id == 0 {
                    ui.add_space(38.0);
                } else if icon_button(ui, Icon::Link2Off, "Unmatch").clicked() {
                    cx.backend.unmatch_files(vec![file.clone()]);
                }
                ui.add_space(8.0);
                if let Some(episode) = self.episode(ui, file) {
                    changed = Some(LocalFile {
                        episode,
                        ..file.clone()
                    });
                }
                let mut kind = file.kind;
                if dropdown(ui, "kind", &mut kind, &KINDS) {
                    changed = Some(LocalFile {
                        kind,
                        ..file.clone()
                    });
                }
            });
            let (facts, color) = match row.anime.as_str() {
                "" => ("Not matched".to_owned(), theme.accent),
                anime if file.locked => (format!("{anime} · scans leave it"), theme.muted),
                anime => (anime.to_owned(), theme.muted),
            };
            name_and_facts(ui, rect, &file.name(), &facts, color);
            let response = response.on_hover_text(file.path.to_string_lossy());
            if response.clicked() && file.media_id != 0 {
                cx.open(Route::Anime(file.media_id));
            }
        });
        if let Some(file) = changed {
            cx.backend.edit_file(file);
        }
    }

    /// The episode's number, and what it's changed to once that's done.
    fn episode(&mut self, ui: &mut egui::Ui, file: &LocalFile) -> Option<i32> {
        let editing = self.editing.as_ref().filter(|(path, _)| *path == file.path);
        let mut number = editing.map_or(file.episode, |(_, number)| *number);
        let field = ui.add(DragValue::new(&mut number).range(0..=99_999).prefix("Ep "));
        if field.changed() {
            self.editing = Some((file.path.clone(), number));
        }
        let is_done = field.lost_focus() || field.drag_stopped();
        if !is_done || self.editing.is_none() {
            return None;
        }
        self.editing = None;
        (number != file.episode).then_some(number)
    }
}
