//! Ctrl+K: finds an anime or manga by its name, from anywhere.

use std::sync::Arc;

use egui::{
    Align, Align2, Context, CornerRadius, Frame, Id, Key, Layout, Modal, Modifiers, Rect, RichText,
    Sense, TextEdit, pos2, vec2,
};
use lucide_icons::Icon;

use super::cards::format_name;
use super::cx::{Cx, Route};
use super::theme::{self, Theme};
use super::widgets::{
    behind, chip, failed, inside, paint_icon, paint_line, paint_picture, scrolled_at, spinner,
    with_text_menu,
};
use crate::anilist::{Media, MediaKind, MediaPage, SearchParams};
use crate::jobs::Fetch;
use crate::searches::Query;

/// How long typing has to stop for the search to start, in seconds.
const PAUSE: f64 = 0.3;

const RESULTS: u32 = 8;

const WIDTH: f32 = 638.0;
/// Between what's in it and its sides, and in its list.
const SIDE: f32 = 20.0;
const LIST_SIDE: f32 = 8.0;
const RADIUS: u8 = 10;
/// How high the row with the field is, and the one below what was found.
const HEAD: f32 = 64.0;
const ADVANCED: f32 = 45.0;
/// Between it and the window's sides, at least.
const AROUND: f32 = 16.0;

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
        let is_shown = is_typed && self.found.error().is_none();
        let found: Vec<Arc<Media>> = match self.found.get().filter(|_| is_shown) {
            Some(page) => page.media.clone(),
            None => Vec::new(),
        };
        let pressed = |key| ui.input_mut(|i| i.consume_key(Modifiers::NONE, key));
        let before = self.chosen;
        if pressed(Key::ArrowDown) {
            self.chosen += 1;
        }
        if pressed(Key::ArrowUp) {
            self.chosen = self.chosen.saturating_sub(1);
        }
        self.chosen = self.chosen.min(found.len().saturating_sub(1));
        let is_moved = self.chosen != before;
        let is_entered = pressed(Key::Enter);
        let is_current = self.is_current();
        let chosen = found.get(self.chosen).filter(|_| is_current);
        let mut opened = chosen.filter(|_| is_entered).cloned();
        // Without anything to open, the search page looks further.
        let text = self.text.trim().to_owned();
        let mut looks_further = is_entered && opened.is_none() && !text.is_empty();

        let window = ui.content_rect().size();
        let (width, height) = (WIDTH.min(window.x - 2.0 * AROUND), window.y);
        let list_height = (height * 0.6).min(height * 0.88 - HEAD - ADVANCED - 3.0 * LIST_SIDE);
        let area = Modal::default_area(Id::unique("quick search"))
            .anchor(Align2::CENTER_TOP, vec2(0.0, height * 0.12));
        let frame = Frame::popup(&ui.global_style())
            .fill(Theme::of(ui).background)
            .corner_radius(RADIUS)
            .inner_margin(0);
        let shown = Modal::new(Id::unique("quick search"))
            .area(area)
            .frame(frame)
            .backdrop_color(behind(Theme::of(ui)))
            .show(ui, |ui| {
                ui.set_width(width);
                ui.spacing_mut().item_spacing.y = 0.0;
                self.head(ui, cx);
                let list = Frame::new().inner_margin(LIST_SIDE);
                let list = |ui: &mut egui::Ui| {
                    list.show(ui, |ui| {
                        ui.set_width(width - 2.0 * LIST_SIDE);
                        for (index, media) in found.iter().enumerate() {
                            let is_chosen = is_current && index == self.chosen;
                            let response = row(ui, cx, media, is_chosen);
                            if is_chosen && is_moved {
                                response.scroll_to_me(None);
                            }
                            let is_moving = ui.input(|i| i.pointer.delta() != egui::Vec2::ZERO);
                            if response.hovered() && is_moving {
                                self.chosen = index;
                            }
                            if response.clicked() {
                                opened = Some(Arc::clone(media));
                            }
                        }
                        if !is_typed {
                            say_how(ui);
                        } else if found.is_empty() {
                            self.say_nothing_found(ui, cx);
                        }
                    });
                };
                scrolled_at(list_height).show(ui, list);
                if !text.is_empty() {
                    looks_further |= advanced(ui, &text);
                }
            });
        if looks_further {
            let query = Query {
                kind: self.kind,
                text,
                ..Query::default()
            };
            cx.open(Route::Find(query.address()));
            return false;
        }
        if let Some(media) = &opened {
            cx.open_media(media);
        }
        opened.is_none() && !shown.should_close()
    }

    /// What was found is what's typed now, not what was before.
    fn is_current(&self) -> bool {
        self.wait_until == 0.0 && !self.found.is_loading() && self.found.error().is_none()
    }

    fn head(&mut self, ui: &mut egui::Ui, cx: &Cx<'_>) {
        let theme = Theme::of(ui.ctx());
        let (rect, _) =
            ui.allocate_exact_size(vec2(ui.available_width(), HEAD + 1.0), Sense::hover());
        let painter = ui.painter();
        painter.hline(rect.x_range(), rect.bottom() - 0.5, theme.line());
        let space = rect.with_max_y(rect.top() + HEAD).shrink2(vec2(SIDE, 0.0));
        let at = pos2(space.left() + 10.0, space.center().y + 0.5);
        paint_icon(painter, at, Icon::Search, 20.0, theme.faint);

        let layout = Layout::right_to_left(Align::Center);
        let builder = egui::UiBuilder::new().max_rect(space).layout(layout);
        let mut ui = ui.new_child(builder);
        ui.spacing_mut().item_spacing.x = 0.0;
        if cx.settings.manga.enabled {
            for (kind, name) in [(MediaKind::Manga, "Manga"), (MediaKind::Anime, "Anime")] {
                if chip(&mut ui, self.kind == kind, name, None).clicked() {
                    self.kind = kind;
                }
            }
            ui.add_space(12.0);
        }
        if self.found.is_loading() {
            spinner(&mut ui, 16.0);
            ui.add_space(12.0);
        }
        let hint = match self.kind {
            MediaKind::Anime => "Search anime…",
            MediaKind::Manga => "Search manga…",
        };
        let left = space.left() + 32.0;
        let width = ui.min_rect().left().min(ui.cursor().right()) - left;
        let field = TextEdit::singleline(&mut self.text)
            .font(theme::sans(18.0))
            .hint_text(RichText::new(hint).font(theme::sans(18.0)))
            .frame(Frame::NONE)
            .margin(0)
            .desired_width(width);
        let place = Rect::from_min_size(pos2(left, space.center().y - 11.0), vec2(width, 22.0));
        inside(&mut ui, "field", place, |ui| with_text_menu(ui, field)).request_focus();
    }

    fn say_nothing_found(&mut self, ui: &mut egui::Ui, cx: &Cx<'_>) {
        let muted = Theme::of(ui.ctx()).muted;
        let is_waiting = self.found.is_loading() || self.wait_until > 0.0;
        match self.found.error().map(ToString::to_string) {
            // It turns next to what's typed.
            _ if is_waiting => {}
            Some(why) => {
                if failed(ui, "Couldn't search AniList", &why, false) {
                    self.start(cx);
                }
            }
            None => say(ui, RichText::new("No results").color(muted)),
        }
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
        self.start(cx);
    }

    fn start(&mut self, cx: &Cx<'_>) {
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

fn say(ui: &mut egui::Ui, text: impl Into<egui::WidgetText>) {
    ui.add_space(24.0);
    ui.vertical_centered(|ui| ui.label(text));
    ui.add_space(24.0);
}

fn say_how(ui: &mut egui::Ui) {
    let theme = Theme::of(ui.ctx());
    let keys = if cfg!(target_os = "macos") {
        "⌘ K"
    } else {
        "Ctrl K"
    };
    let mut text = egui::text::LayoutJob::default();
    let usual = egui::TextFormat::simple(theme::sans(14.0), theme.faint);
    let strong = egui::TextFormat::simple(theme::medium(12.0), theme.ink(0.8));
    text.append("Type to search AniList · ", 0.0, usual.clone());
    text.append(keys, 0.0, strong);
    text.append(" to toggle", 0.0, usual);
    say(ui, text);
}

/// What leads to the search page, with the same words. Says whether to go.
fn advanced(ui: &mut egui::Ui, text: &str) -> bool {
    let theme = Theme::of(ui.ctx());
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), ADVANCED), Sense::click());
    let label = format!("Advanced search for “{text}”");
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, true, &label));
    let hover = ui.ctx().animate_bool(response.id, response.hovered());
    let painter = ui.painter();
    let below = CornerRadius {
        sw: RADIUS,
        se: RADIUS,
        ..CornerRadius::ZERO
    };
    painter.rect_filled(rect, below, theme.over_art(0.04 * hover));
    painter.hline(rect.x_range(), rect.top() + 0.5, theme.line());
    let color = theme.muted.lerp_to_gamma(theme.text, hover);
    let at = pos2(rect.left() + SIDE, rect.center().y - 8.0);
    let width = rect.width() - 2.0 * SIDE - 24.0;
    paint_line(painter, at, &label, theme::sans(14.0), color, width);
    let at = rect.right_center() - vec2(SIDE + 8.0, 0.0);
    paint_icon(painter, at, Icon::ArrowRight, 16.0, color);
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

fn row(ui: &mut egui::Ui, cx: &mut Cx<'_>, media: &Media, is_chosen: bool) -> egui::Response {
    const HEIGHT: f32 = 80.0;
    let theme = Theme::of(ui.ctx());
    let size = vec2(ui.available_width(), HEIGHT);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let mut end = rect.right() - 8.0;
    if is_chosen {
        let painter = ui.painter();
        painter.rect_filled(rect, RADIUS, theme.ink(0.07));
        let at = pos2(end - 8.0, rect.center().y);
        paint_icon(painter, at, Icon::ArrowRight, 16.0, theme.muted);
        end -= 32.0;
    }
    let cover = Rect::from_min_size(rect.min + vec2(8.0, 8.0), vec2(44.0, 64.0));
    ui.painter().rect_filled(cover, 8.0, theme.surface);
    paint_picture(ui, cx.images, media.cover(), cover, 8.0, 1.0);
    let at = pos2(cover.right() + 16.0, rect.center().y - 20.0);
    let width = end - at.x;
    let painter = ui.painter();
    let title = cx.title(media);
    let font = theme::semibold(16.0);
    paint_line(painter, at, title, font, theme.text, width);
    let mut facts = vec![format_name(&media.format)];
    facts.extend(media.year().map(|year| year.to_string()));
    let unit = match media.kind() {
        MediaKind::Anime => "eps",
        MediaKind::Manga => "ch",
    };
    let length = media.length().filter(|n| *n > 0);
    facts.extend(length.map(|n| format!("{n} {unit}")));
    let list = cx.backend.anilist.list_of(media.kind());
    let status = list.find(media.id).map(|e| e.status.label(media.kind()));
    facts.extend(status.map(str::to_owned));
    let facts = facts.join(" · ");
    let at = at + vec2(0.0, 23.0);
    paint_line(painter, at, &facts, theme::sans(14.0), theme.muted, width);
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}
