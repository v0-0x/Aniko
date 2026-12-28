//! Every file of the library, to put its episode or kind right.

use std::collections::HashMap;

use egui::{Id, RichText, Sense, UiBuilder, vec2};
use lucide_icons::Icon;

use crate::anilist::MediaId;
use crate::backend::Backend;
use crate::jobs::Fetch;
use crate::library::{Index, Kind, LocalFile, Source, natural_order};
use crate::ui::cx::{Cx, Route};
use crate::ui::theme::{self, Theme};
use crate::ui::widgets::{
    Button, Hint, NumberField, Size, at_end, dropdown_of, empty, framed_rows, icon, icon_field,
    loading, paint_middle, small_dropdown, underlined_link,
};
use crate::util::format::count;

const HEIGHT: f32 = 61.0;

const KINDS: [(Kind, &str); 3] = [
    (Kind::Main, "Episode"),
    (Kind::Special, "Special"),
    (Kind::Extra, "OP/ED"),
];

#[derive(Default)]
pub struct Files {
    files: Fetch<Vec<Row>>,
    /// The state of things they're of.
    revision: Option<u64>,
    filter: String,
    /// All without one.
    kind: Option<Kind>,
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
                let text = "Set your library folder in Settings and run a scan.";
                empty(ui, Icon::FileVideo, "No files in your library yet", text);
            }
            Some(rows) => self.list(ui, cx, rows),
            None => loading(ui),
        }
        self.files = files;
    }

    fn list(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>, all: &[Row]) {
        const KIND: f32 = 154.0;
        let hint = "Filter by file or anime…";
        let kinds = [
            (None, "All kinds"),
            (Some(Kind::Main), "Episodes"),
            (Some(Kind::Special), "Specials"),
            (Some(Kind::Extra), "OP / ED"),
        ];
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            let width = ui.available_width() - KIND - 12.0;
            icon_field(ui, Icon::Search, &mut self.filter, hint, width);
            dropdown_of(ui, "kind", KIND, &mut self.kind, &kinds);
        });
        ui.add_space(8.0);
        let filter = self.filter.trim().to_lowercase();
        let is_shown = |row: &&Row| {
            self.kind.is_none_or(|kind| row.file.kind == kind) && row.text.contains(&filter)
        };
        let shown: Vec<_> = all.iter().filter(is_shown).collect();
        let theme = Theme::of(ui.ctx());
        ui.label(RichText::new(count(shown.len(), "file")).color(theme.faint));
        ui.add_space(8.0);
        if !shown.is_empty() {
            framed_rows(ui, HEIGHT, shown.len(), |ui, index| {
                // By the file and not its place: that changes when others
                // come, and what's being typed stays with its file.
                let row = shown[index];
                let id = Id::unique(("file", &row.file.path));
                let builder = UiBuilder::new().scope_id(id).max_rect(ui.max_rect());
                show_row(&mut ui.new_child(builder), cx, row);
            });
        }
    }
}

/// A file with its anime, and its kind and number to change.
fn show_row(ui: &mut egui::Ui, cx: &mut Cx<'_>, row: &Row) {
    let file = &row.file;
    let theme = Theme::of(ui.ctx());
    let rect = ui.max_rect();
    let mut changed = None;
    let end = at_end(ui, rect.shrink2(vec2(16.0, 0.0)), |ui| {
        ui.spacing_mut().item_spacing.x = 16.0;
        if file.media_id != 0 {
            let unmatch = Button::icon(Icon::Link2Off, "Unmatch").size(Size::Small);
            if unmatch.show(ui).clicked() {
                cx.backend.unmatch_files(vec![file.clone()]);
            }
        }
        let mut episode = file.episode;
        let field = NumberField::new("episode", 64.0, 0..=99_999).small();
        if field.show(ui, &mut episode) {
            changed = Some(LocalFile {
                episode,
                ..file.clone()
            });
        }
        ui.add_space(-10.0);
        ui.label(RichText::new("Ep").size(12.0).color(theme.faint));
        let mut kind = file.kind;
        if small_dropdown(ui, "kind", 84.0, &mut kind, &KINDS) {
            changed = Some(LocalFile {
                kind,
                ..file.clone()
            });
        }
        if file.locked {
            let lock = icon(Icon::Lock, 14.0).color(theme.faint);
            let lock = ui.add(egui::Label::new(lock).sense(Sense::hover()));
            lock.hint("Locked. Scans won't change it");
        }
    });
    let at = rect.left_top() + vec2(16.0, 20.0);
    let width = end - 16.0 - at.x;
    let (name, font) = (file.name(), theme::medium(14.0));
    let name = paint_middle(ui.painter(), at, &name, font, theme.text, width);
    let named = ui.interact(name, ui.scope_id().with("name"), Sense::hover());
    named.hint(file.path.to_string_lossy());
    let at = at + vec2(0.0, 20.5);
    let small = theme::sans(12.0);
    if file.media_id == 0 {
        paint_middle(ui.painter(), at, "Unmatched", small, theme.warning(), width);
    } else {
        let color = theme.accent_word();
        let anime = paint_middle(ui.painter(), at, &row.anime, small, color, width);
        if underlined_link(ui, "anime", anime, color) {
            cx.open(Route::Anime(file.media_id));
        }
    }
    if let Some(file) = changed {
        cx.backend.edit_file(file);
    }
}
