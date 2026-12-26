//! The reader: a manga's chapter over the whole window, as one page, two side
//! by side like the open book, or one long strip.

mod sheets;
mod strip;

use std::collections::HashSet;
use std::sync::Arc;

use egui::{
    Align, Color32, CursorIcon, Direction, Key, Layout, Modifiers, Popup, Rect, Sense, Shape,
    UiBuilder, Vec2, ViewportCommand, pos2, vec2,
};
use lucide_icons::Icon;

use self::sheets::Sheets;
use self::strip::Strip;
use crate::anilist::MediaId;
use crate::jobs::Fetch;
use crate::manga::{self, Page as ChapterPage, PageLook, Place, Position, Reading, Start};
use crate::providers::Chapter;
use crate::settings::{MangaSettings, ReadingDirection, ReadingMode};
use crate::ui::cx::{Action, Cx, Page, Route};
use crate::ui::theme;
use crate::ui::widgets::{
    Look, button, menu_choice, menu_label, paint_icon, paint_line, video_button,
};

/// How long the buttons stay after the mouse was moved.
const REST: f64 = 2.5;
const FADE: f32 = 0.25;
const BAR: f32 = 56.0;
/// A chapter's first pages tell whether it comes in strips.
const SAMPLE: usize = 8;
/// Turning back from a chapter's first page opens the one before at its last.
const LAST: usize = usize::MAX;

const ZOOM: &str = "manga-zoom";
const ZOOM_STEP: f32 = 0.05;

const MODES: [(ReadingMode, &str, Icon); 3] = [
    (ReadingMode::Double, "Two pages", Icon::BookOpen),
    (ReadingMode::Paged, "Single page", Icon::RectangleVertical),
    (ReadingMode::LongStrip, "Long strip", Icon::Rows3),
];

pub struct MangaReaderPage {
    id: MediaId,
    start: Start,
    is_started: bool,
    reading: Fetch<Reading>,
    pages: Fetch<Vec<ChapterPage>>,
    /// The chapter that's open, once its pages are known.
    open: Option<Open>,
    /// Where in the chapters that is.
    at: Place,
    /// How large pages are: 1 fills the window.
    zoom: f32,
    /// The chapters found to come in strips.
    in_strips: HashSet<String>,
    /// The chapters whose pairs were moved on by a page.
    shifted: HashSet<String>,
    /// When the mouse was moved last, and whether it's on the bar.
    moved_at: f64,
    is_on_bar: bool,
    has_menu: bool,
}

/// A chapter's pages.
struct Open {
    sheets: Sheets,
    strip: Option<Strip>,
    is_read: bool,
    saved: Option<usize>,
}

impl MangaReaderPage {
    pub fn new(id: MediaId, start: Start) -> Self {
        Self {
            id,
            start,
            is_started: false,
            reading: Fetch::default(),
            pages: Fetch::default(),
            open: None,
            at: Place::default(),
            zoom: 1.0,
            in_strips: HashSet::new(),
            shifted: HashSet::new(),
            moved_at: f64::NEG_INFINITY,
            is_on_bar: false,
            has_menu: false,
        }
    }

    fn chapter(&self) -> Option<&Chapter> {
        self.reading.get()?.chapters.get(self.at.chapter)
    }

    fn chapter_count(&self) -> usize {
        self.reading.get().map_or(0, |r| r.chapters.len())
    }

    fn has_next(&self) -> bool {
        self.at.chapter + 1 < self.chapter_count()
    }

    fn update(&mut self, ui: &egui::Ui, cx: &mut Cx<'_>) {
        let id = self.id;
        if !self.is_started {
            self.is_started = true;
            self.zoom = cx.backend.db.get_kv(ZOOM).unwrap_or(1.0);
            self.moved_at = ui.input(|i| i.time);
            let start = self.start.clone();
            let read = move |b: &Arc<_>| manga::start_reading(b, id, &start);
            self.reading.start(cx.backend.run(read));
        }
        if self.reading.poll() {
            if let Some(at) = self.reading.get().map(|r| r.at) {
                self.go(cx, at);
            } else if self.start == Start::GoOn {
                // Its page says what's missing.
                cx.actions.push(Action::Replace(Route::MangaEntry(id)));
            }
        }
        if self.pages.poll()
            && self.pages.error().is_none()
            && let Some(pages) = self.pages.get()
        {
            self.open = Some(Open {
                sheets: Sheets::new(ui.ctx(), cx.backend.window().clone(), pages.clone()),
                strip: None,
                is_read: false,
                saved: None,
            });
            self.at.page = self.at.page.min(pages.len().saturating_sub(1));
            cx.backend.started_reading(id);
        }
        if let Some(open) = &mut self.open {
            open.sheets.update(ui.ctx());
        }
    }

    /// Why there are no pages, with a way to ask again.
    fn show_failure(&mut self, ui: &mut egui::Ui, cx: &Cx<'_>, window: Rect, text: String) {
        let color = Color32::from_white_alpha(200);
        let width = window.width().min(560.0);
        let font = theme::sans(15.0);
        let text = ui.painter().layout(text, font, color, width);
        let place = Rect::from_center_size(window.center(), text.size());
        ui.painter().galley(place.min, text, color);
        let below = place.center_bottom() + vec2(0.0, 36.0);
        let rect = Rect::from_center_size(below, vec2(130.0, 36.0));
        ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
            if button(ui, Look::OnArt, Some(Icon::RotateCw), "Try again").clicked() {
                if self.reading.error().is_some() {
                    self.is_started = false;
                } else {
                    self.go(cx, self.at);
                }
            }
        });
    }

    /// Opens a chapter at a page.
    fn go(&mut self, cx: &Cx<'_>, at: Place) {
        let Some(reading) = self.reading.get() else {
            return;
        };
        let Some(chapter) = reading.chapters.get(at.chapter).cloned() else {
            return;
        };
        let (id, provider) = (self.id, reading.provider.clone());
        self.at = at;
        self.open = None;
        let find = move |b: &Arc<_>| manga::pages(b, &provider, id, &chapter);
        self.pages.start(cx.backend.run(find));
    }

    fn go_on(&mut self, cx: &Cx<'_>) {
        if self.has_next() {
            let chapter = self.at.chapter + 1;
            self.go(cx, Place { chapter, page: 0 });
        }
    }

    fn go_back(&mut self, cx: &Cx<'_>, page: usize) {
        if let Some(chapter) = self.at.chapter.checked_sub(1) {
            self.go(cx, Place { chapter, page });
        }
    }

    /// Saves where reading is, and that the chapter was read once it's over.
    fn keep_place(&mut self, cx: &Cx<'_>, page: usize, is_at_end: bool) {
        let (Some(reading), Some(chapter)) = (self.reading.get(), self.chapter()) else {
            return;
        };
        let (provider, chapter) = (reading.provider.clone(), chapter.clone());
        let Some(open) = &mut self.open else {
            return;
        };
        if open.saved != Some(page) {
            open.saved = Some(page);
            let position = Position {
                provider,
                chapter_id: chapter.id.clone(),
                chapter: chapter.chapter.clone(),
                page,
                pages: open.sheets.len(),
                updated_at: 0,
            };
            if let Err(e) = manga::save_position(&cx.backend.db, self.id, position) {
                crate::log!("manga: {e}");
            }
        }
        if is_at_end && !open.is_read {
            open.is_read = true;
            let number = manga::number(&chapter.chapter).map_or(0, |n| n.floor() as i32);
            if number > 0 {
                cx.backend.mark_read(self.id, number);
            }
        }
    }

    fn zoom_to(&mut self, cx: &Cx<'_>, zoom: f32) {
        self.zoom = ((zoom.clamp(0.5, 1.0) * 100.0).round()) / 100.0;
        if let Err(e) = cx.backend.db.set_kv(ZOOM, &self.zoom) {
            crate::log!("manga: {e}");
        }
    }

    /// One that comes in strips reads as one long strip, where they join up
    /// again, whatever the mode. That's told once all of the first pages are
    /// there: small banners load before whole pages, and alone they'd make a
    /// chapter of pages look like one of strips.
    fn is_in_strips(&mut self) -> bool {
        let Some(chapter) = self.chapter().map(|c| c.id.clone()) else {
            return false;
        };
        let Some(open) = &mut self.open else {
            return false;
        };
        let sample = open.sheets.len().min(SAMPLE);
        let looks: Option<Vec<_>> = (0..sample).map(|i| open.sheets.look(i)).collect();
        let strips = looks.map(|looks| looks.iter().filter(|look| look.is_strip()).count());
        if strips.is_some_and(|strips| strips * 2 > sample) {
            self.in_strips.insert(chapter.clone());
        }
        self.in_strips.contains(&chapter)
    }
}

impl Page for MangaReaderPage {
    fn is_full(&self) -> bool {
        true
    }

    fn show(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>) {
        self.update(ui, cx);
        let window = ui.max_rect();
        ui.painter().rect_filled(window, 0.0, strip::GROUND);
        let is_shown = self.are_buttons_shown(ui);
        let mode = cx.settings.manga.reading_mode;
        let is_strip = self.is_in_strips() || mode == ReadingMode::LongStrip;
        self.keys(ui, cx);

        let mut pages = None;
        if self.open.as_ref().is_some_and(|open| open.sheets.len() > 0) {
            if is_strip {
                self.show_strip(ui, cx);
            } else {
                pages = self.show_spread(ui, cx, window, is_shown);
            }
        } else if let Some(e) = self.reading.error().or(self.pages.error()) {
            let text = e.to_string();
            self.show_failure(ui, cx, window, text);
        } else {
            let middle = Rect::from_center_size(window.center(), Vec2::splat(32.0));
            ui.place(middle, egui::Spinner::new().color(Color32::WHITE));
        }
        let shown = ui
            .ctx()
            .animate_bool_with_time(ui.scope_id().with("buttons"), is_shown, FADE);
        self.bar(ui, cx, window, shown, is_strip, pages);
        if !is_shown && !is_strip {
            ui.ctx().set_cursor_icon(CursorIcon::None);
        }
    }
}

// --- the pages ----------------------------------------------------------------------

impl MangaReaderPage {
    fn show_strip(&mut self, ui: &mut egui::Ui, cx: &Cx<'_>) {
        let (page, zoom, has_next) = (self.at.page, self.zoom, self.has_next());
        let Some(open) = &mut self.open else {
            return;
        };
        // These tell how it's to be shown, wherever it was opened.
        open.sheets.want(0..SAMPLE);
        let strip = open.strip.get_or_insert_with(|| Strip::at(page));
        let id = self.reading.get().map(|r| &r.chapters[self.at.chapter].id);
        let seen = ui
            .push_id(id, |ui| strip.show(ui, &mut open.sheets, zoom, has_next))
            .inner;
        self.at.page = seen.page;
        self.keep_place(cx, seen.page, seen.is_at_end);
        if seen.wants_next {
            self.go_on(cx);
        }
    }

    /// The pages on the screen together. Gives them, and how many there are.
    fn show_spread(
        &mut self,
        ui: &mut egui::Ui,
        cx: &Cx<'_>,
        window: Rect,
        is_shown: bool,
    ) -> Option<(Vec<usize>, usize)> {
        let settings = &cx.settings.manga;
        let is_rtl = settings.direction == ReadingDirection::Rtl;
        let spreads = self.spreads(settings, window);
        let open = self.open.as_mut()?;
        open.strip = None;
        let page = self.at.page;
        // The next one when the page itself was left out.
        let found = spreads
            .iter()
            .position(|s| s.last().is_some_and(|last| *last >= page));
        let at = found.unwrap_or(spreads.len().saturating_sub(1));
        let spread = spreads.get(at)?.clone();
        let (first, last) = (*spread.first()?, *spread.last()?);

        // The next ones load before they're turned to, which also tells how
        // they pair; turning back is instant.
        let below_bar = window.with_min_y(window.top() + BAR);
        // First, for what's on the pages to be above it.
        let sides = ui.interact(below_bar, ui.scope_id().with("sides"), Sense::click());
        let sheets = &mut open.sheets;
        sheets.want(spread.iter().copied());
        sheets.want(last + 1..last + 5);
        sheets.want(0..SAMPLE);
        sheets.want(first.saturating_sub(2)..first);
        sheets.keep(first.saturating_sub(4)..last + 7);

        // Room for the buttons above, and a little below.
        let space = Rect::from_min_max(window.min + vec2(16.0, BAR), window.max - vec2(16.0, 24.0));
        for (page, rect) in places(&spread, |i| sheets.ratio(i), space, self.zoom, is_rtl) {
            sheets.show(ui, page, rect);
        }
        let count = sheets.len();
        self.keep_place(cx, first, at + 1 == spreads.len());

        let can_go_on = at + 1 < spreads.len() || self.has_next();
        let can_go_back = at > 0 || self.at.chapter > 0;
        let turned = self.turns(ui, &sides, is_rtl, is_shown, (can_go_back, can_go_on));
        progress(
            ui,
            window,
            (last + 1) as f32 / count as f32,
            is_rtl,
            is_shown,
        );
        match turned {
            Some(true) if at + 1 < spreads.len() => self.at.page = spreads[at + 1][0],
            Some(true) => self.go_on(cx),
            Some(false) if at > 0 => self.at.page = spreads[at - 1][0],
            Some(false) => self.go_back(cx, LAST),
            None => {}
        }
        Some((spread, count))
    }

    /// All pages, as they're shown together. Banners are left out.
    fn spreads(&self, settings: &MangaSettings, window: Rect) -> Vec<Vec<usize>> {
        let (Some(open), Some(chapter)) = (&self.open, self.chapter()) else {
            return Vec::new();
        };
        let look = |i: usize| open.sheets.look(i);
        let is_page = |i: &usize| !look(*i).is_some_and(|look: PageLook| look.is_banner);
        let pages: Vec<usize> = (0..open.sheets.len()).filter(is_page).collect();
        if settings.reading_mode == ReadingMode::Double && !is_tall(window) {
            let is_rtl = settings.direction == ReadingDirection::Rtl;
            let is_shifted = self.shifted.contains(&chapter.id);
            return manga::pair_up(&pages, look, is_rtl, is_shifted);
        }
        pages.into_iter().map(|page| vec![page]).collect()
    }

    /// Whether the page is turned, and forward: by a click at its side, an
    /// arrow there, or a key.
    fn turns(
        &mut self,
        ui: &mut egui::Ui,
        sides: &egui::Response,
        is_rtl: bool,
        is_shown: bool,
        (can_go_back, can_go_on): (bool, bool),
    ) -> Option<bool> {
        let window = ui.max_rect();
        let mut turned = None;
        if sides.clicked()
            && let Some(at) = sides.interact_pointer_pos()
        {
            let x = (at.x - window.left()) / window.width();
            if x > 0.4 && x < 0.6 {
                let now = ui.input(|i| i.time);
                self.moved_at = if is_shown { f64::NEG_INFINITY } else { now };
            } else {
                turned = Some(if is_rtl { x < 0.5 } else { x >= 0.5 });
            }
        }
        let shown = ui
            .ctx()
            .animate_bool_with_time(ui.scope_id().with("arrows"), is_shown, FADE);
        for (is_left, symbol) in [(true, Icon::ChevronLeft), (false, Icon::ChevronRight)] {
            let is_forward = is_left == is_rtl;
            let can_turn = if is_forward { can_go_on } else { can_go_back };
            let x = if is_left {
                window.left() + 36.0
            } else {
                window.right() - 36.0
            };
            let label = if is_forward {
                "Next page"
            } else {
                "Previous page"
            };
            let center = pos2(x, window.center().y);
            if can_turn && shown > 0.0 && page_arrow(ui, center, symbol, label, shown) {
                turned = Some(is_forward);
            }
        }
        let (forward, back) = if is_rtl {
            (Key::ArrowLeft, Key::ArrowRight)
        } else {
            (Key::ArrowRight, Key::ArrowLeft)
        };
        let keys = [
            (Modifiers::NONE, forward, true),
            (Modifiers::NONE, Key::PageDown, true),
            (Modifiers::NONE, back, false),
            (Modifiers::NONE, Key::PageUp, false),
            (Modifiers::SHIFT, Key::Space, false),
            (Modifiers::NONE, Key::Space, true),
        ];
        for (modifiers, key, is_forward) in keys {
            if ui.input_mut(|i| i.consume_key(modifiers, key)) {
                turned = Some(is_forward);
            }
        }
        turned
    }
}

/// Two pages side by side get too small in a window like that.
fn is_tall(window: Rect) -> bool {
    window.height() > window.width()
}

/// Where the pages that are shown together go: whole and as large as fits,
/// against each other, and all as tall whatever their shapes.
fn places(
    spread: &[usize],
    ratio: impl Fn(usize) -> f32,
    space: Rect,
    zoom: f32,
    is_rtl: bool,
) -> Vec<(usize, Rect)> {
    let size = space.size() * zoom;
    let wide: f32 = spread.iter().map(|page| ratio(*page)).sum();
    let height = size.y.min(size.x / wide);
    let mut left = space.center().x - wide * height / 2.0;
    let top = space.center().y - height / 2.0;
    // Right to left, the first page of a pair is on the right.
    let mut order = spread.to_vec();
    if is_rtl {
        order.reverse();
    }
    let place = |page: usize| {
        let rect = Rect::from_min_size(pos2(left, top), vec2(ratio(page) * height, height));
        left = rect.right();
        (page, rect)
    };
    order.into_iter().map(place).collect()
}

fn page_arrow(
    ui: &mut egui::Ui,
    center: egui::Pos2,
    symbol: Icon,
    label: &str,
    shown: f32,
) -> bool {
    let rect = Rect::from_center_size(center, Vec2::splat(48.0));
    let response = ui.interact(rect, ui.scope_id().with(label), Sense::click());
    let ground = if response.hovered() { 205 } else { 140 };
    let painter = ui.painter();
    let ground = Color32::from_black_alpha(ground).gamma_multiply(shown);
    painter.circle_filled(center, 24.0, ground);
    paint_icon(
        painter,
        center,
        symbol,
        24.0,
        Color32::WHITE.gamma_multiply(shown),
    );
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    response.on_hover_text(label).clicked()
}

/// How far the chapter is, along the window's bottom. Right to left, it
/// fills from the right.
fn progress(ui: &egui::Ui, window: Rect, share: f32, is_rtl: bool, is_shown: bool) {
    if !is_shown {
        return;
    }
    let line = window.with_min_y(window.bottom() - 2.0);
    let done = window.width() * share.min(1.0);
    let done = if is_rtl {
        line.with_min_x(window.right() - done)
    } else {
        line.with_max_x(window.left() + done)
    };
    ui.painter()
        .rect_filled(line, 0.0, Color32::from_white_alpha(25));
    ui.painter()
        .rect_filled(done, 0.0, Color32::from_white_alpha(150));
}

// --- the buttons -----------------------------------------------------------------------

impl MangaReaderPage {
    /// They're there while the mouse moves, and go while reading.
    fn are_buttons_shown(&mut self, ui: &egui::Ui) -> bool {
        let (now, has_moved) = ui.input(|i| (i.time, i.pointer.delta() != Vec2::ZERO));
        if has_moved {
            self.moved_at = now;
        }
        let left = self.moved_at + REST - now;
        if left > 0.0 {
            let left = std::time::Duration::from_secs_f64(left.min(REST));
            ui.ctx().request_repaint_after(left);
        }
        left > 0.0 || self.is_on_bar || self.has_menu || self.open.is_none()
    }

    fn keys(&mut self, ui: &egui::Ui, cx: &mut Cx<'_>) {
        let pressed = |key| ui.input_mut(|i| i.consume_key(Modifiers::NONE, key));
        if pressed(Key::F) {
            toggle_fullscreen(ui.ctx());
        }
        if pressed(Key::Escape) {
            if is_fullscreen(ui.ctx()) {
                toggle_fullscreen(ui.ctx());
            } else {
                cx.actions.push(Action::Back);
            }
        }
        if pressed(Key::Num0) {
            self.zoom_to(cx, 1.0);
        }
        if pressed(Key::Minus) {
            self.zoom_to(cx, self.zoom - ZOOM_STEP);
        }
        // + is = with Shift on many keyboards.
        let larger = |i: &mut egui::InputState| {
            [Modifiers::NONE, Modifiers::SHIFT]
                .into_iter()
                .any(|m| i.consume_key(m, Key::Plus) || i.consume_key(m, Key::Equals))
        };
        if ui.input_mut(larger) {
            self.zoom_to(cx, self.zoom + ZOOM_STEP);
        }
    }

    fn bar(
        &mut self,
        ui: &mut egui::Ui,
        cx: &mut Cx<'_>,
        window: Rect,
        shown: f32,
        is_strip: bool,
        pages: Option<(Vec<usize>, usize)>,
    ) {
        self.has_menu = false;
        let place = window.with_max_y(window.top() + BAR);
        let pointer = ui.input(|i| i.pointer.hover_pos());
        self.is_on_bar = pointer.is_some_and(|at| place.contains(at));
        if shown == 0.0 {
            return;
        }
        let shade = place.with_max_y(place.bottom() + 8.0);
        let colors = [Color32::from_black_alpha(217), Color32::TRANSPARENT];
        let colors = colors.map(|color| color.gamma_multiply(shown));
        ui.painter()
            .add(Shape::gradient_rect(shade, Direction::TopDown, colors));

        let inner = place.shrink2(vec2(12.0, 8.0));
        let mut title = inner;
        let builder = UiBuilder::new()
            .max_rect(inner)
            .layout(Layout::left_to_right(Align::Center));
        ui.scope_builder(builder, |ui| {
            ui.set_opacity(shown);
            if video_button(ui, Icon::ArrowLeft, 18.0, "Back").clicked() {
                cx.actions.push(Action::Back);
            }
            title.min.x = ui.cursor().left() + 8.0;
        });
        let builder = UiBuilder::new()
            .max_rect(inner)
            .layout(Layout::right_to_left(Align::Center));
        ui.scope_builder(builder, |ui| {
            ui.set_opacity(shown);
            ui.spacing_mut().item_spacing.x = 2.0;
            self.bar_buttons(ui, cx, window);
            if let Some((spread, count)) = pages {
                let numbers: Vec<_> = spread.iter().map(|i| (i + 1).to_string()).collect();
                let text = format!("{} / {count}", numbers.join("–"));
                ui.add_space(10.0);
                let color = Color32::from_white_alpha(160);
                ui.label(egui::RichText::new(text).size(13.0).color(color));
            }
            title.max.x = ui.cursor().right() - 12.0;
        });

        let name = self.chapter().map_or("Loading…".to_owned(), chapter_name);
        let is_note = is_strip && cx.settings.manga.reading_mode != ReadingMode::LongStrip;
        let lift = if is_note { 17.0 } else { 9.0 };
        let at = pos2(title.left(), title.center().y - lift);
        let mut painter = ui.painter().clone();
        painter.set_opacity(shown);
        let white = Color32::WHITE;
        paint_line(
            &painter,
            at,
            &name,
            theme::medium(14.0),
            white,
            title.width(),
        );
        if is_note {
            let text = "Shown as one long strip";
            let faint = Color32::from_white_alpha(130);
            let at = at + vec2(0.0, 18.0);
            paint_line(&painter, at, text, theme::sans(12.0), faint, title.width());
        }
    }

    /// From the right.
    fn bar_buttons(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>, window: Rect) {
        let button = |ui: &mut egui::Ui, is_on, symbol, label| {
            let show = |ui: &mut egui::Ui| video_button(ui, symbol, 18.0, label);
            ui.add_enabled_ui(is_on, show).inner
        };
        if button(ui, self.has_next(), Icon::ChevronsRight, "Next chapter").clicked() {
            self.go_on(cx);
        }
        let has_previous = self.at.chapter > 0;
        if button(ui, has_previous, Icon::ChevronsLeft, "Previous chapter").clicked() {
            self.go_back(cx, 0);
        }
        let (symbol, label) = match is_fullscreen(ui.ctx()) {
            true => (Icon::Minimize, "Exit full screen (F)"),
            false => (Icon::Maximize, "Full screen (F)"),
        };
        if button(ui, true, symbol, label).clicked() {
            toggle_fullscreen(ui.ctx());
        }
        let mode = cx.settings.manga.reading_mode;
        let symbol = MODES.iter().find(|(m, ..)| *m == mode);
        let symbol = symbol.map_or(Icon::BookOpen, |(.., symbol)| *symbol);
        let menu = button(ui, true, symbol, "Reading mode");
        let menu = Popup::menu(&menu).show(|ui| self.mode_menu(ui, cx, window));
        self.has_menu = menu.is_some();
        ui.add_space(6.0);
        if button(ui, self.zoom < 1.0, Icon::ZoomIn, "Zoom in (+)").clicked() {
            self.zoom_to(cx, self.zoom + ZOOM_STEP);
        }
        let percent = format!("{}%", (self.zoom * 100.0).round());
        let color = Color32::from_white_alpha(160);
        let percent = egui::RichText::new(percent).size(13.0).color(color);
        let percent = ui.add(egui::Label::new(percent).sense(Sense::click()));
        if percent.on_hover_text("Fit (0)").clicked() {
            self.zoom_to(cx, 1.0);
        }
        if button(ui, self.zoom > 0.5, Icon::ZoomOut, "Zoom out (−)").clicked() {
            self.zoom_to(cx, self.zoom - ZOOM_STEP);
        }
    }

    fn mode_menu(&mut self, ui: &mut egui::Ui, cx: &Cx<'_>, window: Rect) {
        let manga = &cx.settings.manga;
        let save = |change: &dyn Fn(&mut MangaSettings)| {
            let mut settings = cx.settings.clone();
            change(&mut settings.manga);
            cx.backend.save_settings(settings);
        };
        menu_label(ui, "Reading mode");
        for (mode, label, _) in MODES {
            if menu_choice(ui, manga.reading_mode == mode, label) {
                save(&|manga| manga.reading_mode = mode);
            }
        }
        if self.is_in_strips() || manga.reading_mode == ReadingMode::LongStrip {
            return;
        }
        ui.separator();
        menu_label(ui, "Reading direction");
        for (direction, label) in [
            (ReadingDirection::Rtl, "Right to left (manga)"),
            (ReadingDirection::Ltr, "Left to right"),
        ] {
            if menu_choice(ui, manga.direction == direction, label) {
                save(&|manga| manga.direction = direction);
            }
        }
        if manga.reading_mode != ReadingMode::Double {
            return;
        }
        ui.separator();
        if is_tall(window) {
            menu_label(ui, "One page at a time in a tall window");
        } else if let Some(id) = self.chapter().map(|c| c.id.clone()) {
            let is_shifted = self.shifted.contains(&id);
            if menu_choice(ui, is_shifted, "Shift pairs by one page") && !self.shifted.remove(&id) {
                self.shifted.insert(id);
            }
        }
    }
}

/// A chapter's title, or its number when it has none.
pub fn chapter_name(chapter: &Chapter) -> String {
    match (chapter.title.trim(), chapter.chapter.as_str()) {
        ("", "") => "Special".to_owned(),
        ("", number) => format!("Chapter {number}"),
        (title, _) => title.to_owned(),
    }
}

fn is_fullscreen(ui: &egui::Context) -> bool {
    ui.input(|i| i.viewport().fullscreen).unwrap_or(false)
}

fn toggle_fullscreen(ui: &egui::Context) {
    let is_full = is_fullscreen(ui);
    ui.send_viewport_cmd(ViewportCommand::Fullscreen(!is_full));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_pages_of_a_pair_are_as_tall() {
        let ratio = |page| [0.6, 0.8][page];
        let space = |width, height| Rect::from_min_size(pos2(0.0, 0.0), vec2(width, height));
        // Also in a window too narrow for two whole pages.
        for space in [space(2000.0, 1000.0), space(700.0, 1000.0)] {
            let placed = places(&[0, 1], ratio, space, 1.0, false);
            let (left, right) = (placed[0].1, placed[1].1);
            assert!((left.height() - right.height()).abs() < 0.01);
            assert!((left.right() - right.left()).abs() < 0.01);
            assert!((left.top() - right.top()).abs() < 0.01);
            assert!(space.expand(0.01).contains_rect(left.union(right)));
        }
        let wide = places(&[0, 1], ratio, space(2000.0, 1000.0), 1.0, true);
        assert_eq!((wide[0].0, wide[1].0), (1, 0));
        assert_eq!(wide[0].1.height(), 1000.0);
        let small = places(&[0], ratio, space(2000.0, 1000.0), 0.5, true);
        assert_eq!(small[0].1.size(), vec2(300.0, 500.0));
    }

    #[test]
    fn names_chapters() {
        let mut chapter = Chapter::default();
        assert_eq!(chapter_name(&chapter), "Special");
        chapter.chapter = "12.5".into();
        assert_eq!(chapter_name(&chapter), "Chapter 12.5");
        chapter.title = "The end".into();
        assert_eq!(chapter_name(&chapter), "The end");
    }
}
