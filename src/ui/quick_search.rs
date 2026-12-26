//! Ctrl+K: finds an anime or manga by its name, from anywhere.

use std::sync::Arc;

use egui::{Align2, Color32, Context, Frame, Id, Key, Margin, Modal, Modifiers, Rect, Sense, vec2};

use super::cards::format_name;
use super::cx::Cx;
use super::theme::{self, Theme};
use super::widgets::{choices, line, muted, paint_line, paint_picture, text_field};
use crate::anilist::{Media, MediaKind, MediaPage, SearchParams};
use crate::jobs::Fetch;

/// How long typing has to stop for the search to start, in seconds.
const PAUSE: f64 = 0.3;

const RESULTS: u32 = 8;

const WIDTH: f32 = 620.0;

#[derive(Default)]
pub struct QuickSearch {
    text: String,
    kind: MediaKind,
    /// What was searched for last, and until when to wait with the next.
    searched: (String, MediaKind),
    wait_until: f64,
    found: Fetch<MediaPage>,
    chosen: usize,
}

impl QuickSearch {
    /// Says whether it stays open.
    pub fn show(&mut self, ui: &Context, cx: &mut Cx<'_>) -> bool {
        self.search(ui, cx);
        let is_typed = self.text.trim().chars().count() > 1;
        let found: Vec<Arc<Media>> = match self.found.get().filter(|_| is_typed) {
            Some(page) => page.media.clone(),
            None => Vec::new(),
        };
        let pressed = |key| ui.input_mut(|i| i.consume_key(Modifiers::NONE, key));
        if pressed(Key::ArrowDown) {
            self.chosen += 1;
        }
        if pressed(Key::ArrowUp) {
            self.chosen = self.chosen.saturating_sub(1);
        }
        self.chosen = self.chosen.min(found.len().saturating_sub(1));
        let mut opened = pressed(Key::Enter)
            .then(|| found.get(self.chosen).cloned())
            .flatten();

        let height = ui.content_rect().height();
        let area = Modal::default_area(Id::unique("quick search"))
            .anchor(Align2::CENTER_TOP, vec2(0.0, height * 0.12));
        let frame = Frame::popup(&ui.global_style()).inner_margin(Margin::same(14));
        let shown = Modal::new(Id::unique("quick search"))
            .area(area)
            .frame(frame)
            .backdrop_color(Color32::from_black_alpha(170))
            .show(ui, |ui| {
                ui.set_width(WIDTH);
                ui.spacing_mut().item_spacing.y = 0.0;
                self.head(ui);
                ui.add_space(8.0);
                for (index, media) in found.iter().enumerate() {
                    let (is_clicked, is_pointed) = row(ui, cx, media, index == self.chosen);
                    if is_pointed && ui.input(|i| i.pointer.delta() != egui::Vec2::ZERO) {
                        self.chosen = index;
                    }
                    if is_clicked {
                        opened = Some(Arc::clone(media));
                    }
                }
                self.say_nothing_found(ui, is_typed && found.is_empty());
            });
        if let Some(media) = &opened {
            cx.open_media(media);
        }
        opened.is_none() && !shown.should_close()
    }

    fn head(&mut self, ui: &mut egui::Ui) {
        line(ui, |ui| {
            let hint = match self.kind {
                MediaKind::Anime => "Search anime…",
                MediaKind::Manga => "Search manga…",
            };
            let field = text_field(ui, &mut self.text, hint, WIDTH - 170.0);
            field.request_focus();
            let kinds = [(MediaKind::Anime, "Anime"), (MediaKind::Manga, "Manga")];
            choices(ui, &mut self.kind, &kinds);
        });
    }

    fn say_nothing_found(&self, ui: &mut egui::Ui, is_empty: bool) {
        if !is_empty {
            return;
        }
        ui.add_space(6.0);
        match self.found.error() {
            _ if self.found.is_loading() || self.wait_until > 0.0 => muted(ui, "Searching…"),
            Some(e) => muted(ui, e.to_string()),
            None => muted(ui, "Nothing found."),
        };
    }

    fn search(&mut self, ui: &Context, cx: &Cx<'_>) {
        if self.found.poll() {
            self.chosen = 0;
        }
        let now = ui.input(|i| i.time);
        let wanted = (self.text.trim().to_owned(), self.kind);
        if wanted != self.searched {
            self.searched = wanted;
            self.wait_until = now + PAUSE;
        }
        if self.wait_until == 0.0 {
            return;
        }
        if now < self.wait_until {
            let left = std::time::Duration::from_secs_f64(self.wait_until - now);
            return ui.request_repaint_after(left);
        }
        self.wait_until = 0.0;
        let (text, kind) = self.searched.clone();
        if text.chars().count() > 1 {
            let params = SearchParams {
                kind,
                search: Some(text),
                sort: vec!["SEARCH_MATCH".into()],
                is_adult: cx.settings.ui.hide_adult.then_some(false),
                page: 1,
                per_page: RESULTS,
                ..SearchParams::default()
            };
            let search = move |b: &Arc<crate::backend::Backend>| b.anilist.search(&params);
            self.found.start(cx.backend.run(search));
        }
    }
}

/// Says whether it was clicked, and whether it's pointed at.
fn row(ui: &mut egui::Ui, cx: &mut Cx<'_>, media: &Media, is_chosen: bool) -> (bool, bool) {
    let theme = Theme::of(ui.ctx());
    let size = vec2(ui.available_width(), 64.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    if is_chosen {
        ui.painter()
            .rect_filled(rect, theme::RADIUS, theme.ink(0.08));
    }
    let cover = Rect::from_min_size(rect.min + vec2(8.0, 6.0), vec2(36.0, 52.0));
    ui.painter().rect_filled(cover, 4.0, theme.surface);
    paint_picture(ui, cx.images, media.cover(), cover, 4.0, 1.0);
    let at = cover.right_top() + vec2(14.0, 6.0);
    let width = rect.right() - at.x - 10.0;
    let painter = ui.painter();
    let title = cx.title(media);
    paint_line(painter, at, title, theme::medium(14.0), theme.text, width);
    let mut facts = vec![format_name(&media.format)];
    facts.extend(media.year().map(|year| year.to_string()));
    facts.extend(media.average_score.map(|score| format!("{score}%")));
    let list = cx.backend.anilist.list_of(media.kind());
    let status = list.find(media.id).map(|e| e.status.label(media.kind()));
    facts.extend(status.map(str::to_owned));
    let facts = facts.join(" · ");
    let at = at + vec2(0.0, 21.0);
    paint_line(painter, at, &facts, theme::sans(12.5), theme.muted, width);
    (response.clicked(), response.hovered())
}
