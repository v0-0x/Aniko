//! Anime, manga and episodes as pictures with a few words below.

mod episode;

pub use episode::{EpisodeAction, Offer, batch_card, episode_card, extra_card};

use std::sync::Arc;

use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{
    Align2, Color32, CursorIcon, Popup, Rect, Response, Role, Sense, Stroke, StrokeKind, Ui,
    UiBuilder, Vec2, WidgetInfo, pos2, vec2,
};
use lucide_icons::Icon;

use super::cx::{Cx, Route};
use super::library_menu::{files_menu, has_own_files};
use super::plugins;
use super::theme::{self, RADIUS, Theme};
use super::widgets::{
    Button, Hint, Size, badge, colored_badge, context_menu, ease, fit_text, focus_line, inside,
    menu, menu_choice, menu_item, menu_label, menu_line, paint_icon, paint_line, paint_picture,
    paint_solid, paint_waiting, step,
};
use crate::anilist::{ListEntry, Media, MediaKind, Status};
use crate::manga::Start;
use crate::player::{Once, Play};
use crate::settings::{CardSize, UiSettings};
use crate::shelf::Shelved;
use crate::util::format::{clock, countdown, sentence};
use crate::views::{self, Card, ContinueItem};

/// How narrow a poster gets, and how wide it is in a row.
pub fn poster_width(ui: &UiSettings) -> f32 {
    match ui.card_size {
        CardSize::Small => 130.0,
        CardSize::Medium => 160.0,
        CardSize::Large => 200.0,
    }
}
/// How wide it is in a row, whatever the grids have.
pub const ROW_WIDTH: f32 = 160.0;
pub const EPISODE_WIDTH: f32 = 240.0;
pub const CONTINUE_WIDTH: f32 = 400.0;

/// How far a card's labels are from its picture's corner.
const INSET: f32 = 14.0;
/// The space between a picture and the words below it.
const BELOW: f32 = 10.0;
/// How large the button of a menu next to the words is.
const WORDS_MENU: f32 = 32.0;

pub fn poster_height(width: f32) -> f32 {
    width * 1.5 + BELOW + 38.0
}

pub fn episode_height(width: f32) -> f32 {
    width * 9.0 / 16.0 + BELOW + 38.0
}

pub fn continue_height(width: f32) -> f32 {
    width * 9.0 / 16.0 + BELOW + 45.0
}

/// A card that was clicked, or is pointed at.
struct Frame {
    response: Response,
    /// Where its picture is, and where that is now: it rises a little under
    /// the pointer.
    still: Rect,
    picture: Rect,
    /// How much of that it did, 0 to 1.
    lift: f32,
    /// How far its buttons are from the picture's corner.
    corner: f32,
    /// What's there until the picture is.
    ground: Color32,
}

impl Frame {
    /// `shape` is how high the picture is for its width.
    fn new(ui: &mut Ui, rect: Rect, shape: f32, id: impl egui::AsIdSalt, label: &str) -> Self {
        let id = ui.scope_id().with(id);
        let response = ui.interact(rect, id, Sense::click());
        response.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
        // Also over the buttons on it.
        let is_up = ui.rect_contains_pointer(rect) || response.has_focus();
        let lift = ui.ctx().animate_bool_with_time(id.with("lift"), is_up, 0.2);
        let lift = ease(lift);
        let still = rect.with_max_y(rect.top() + rect.width() * shape);
        focus_line(ui.painter(), &response);
        step(&response);
        Self {
            response: response.on_hover_cursor(CursorIcon::PointingHand),
            still,
            picture: still.translate(vec2(0.0, -4.0 * lift)),
            lift,
            ground: Theme::of(ui.ctx()).on_dark().surface,
            corner: if shape > 1.0 { INSET - 2.0 } else { INSET },
        }
    }

    fn paint_picture(&self, ui: &Ui, cx: &mut Cx<'_>, url: &str, strength: f32) {
        let theme = Theme::of(ui.ctx()).on_dark();
        ui.painter().rect_filled(self.picture, RADIUS, self.ground);
        paint_picture(ui, cx.images, url, self.picture, RADIUS, strength);
        let line = theme.ink(0.07 + 0.15 * self.lift);
        let line = Stroke::new(1.0, line);
        ui.painter()
            .rect_stroke(self.picture, RADIUS, line, StrokeKind::Inside);
    }

    /// An episode's number, in place of its picture.
    fn paint_number(&self, ui: &Ui, number: i32) {
        let theme = Theme::of(ui.ctx()).on_dark();
        let ground = self.picture.shrink(1.0);
        ui.painter().rect_filled(ground, RADIUS - 1, theme.raised);
        let (font, color) = (theme::bold(30.0), theme.over_art(0.15));
        let (center, middle) = (self.picture.center(), Align2::CENTER_CENTER);
        ui.painter()
            .text(center, middle, number.to_string(), font, color);
    }

    /// A line along the picture's bottom of how much is done.
    fn paint_progress(&self, ui: &Ui, share: f32) {
        if share <= 0.0 {
            return;
        }
        let theme = Theme::of(ui.ctx());
        let bottom = self.picture.with_min_y(self.picture.bottom() - 12.0);
        let painter = ui.painter().with_clip_rect(
            self.picture
                .with_min_y(self.picture.bottom() - 3.0)
                .intersect(ui.clip_rect()),
        );
        let radius = egui::CornerRadius {
            sw: RADIUS,
            se: RADIUS,
            ..egui::CornerRadius::ZERO
        };
        painter.rect_filled(bottom, radius, Color32::from_black_alpha(128));
        let done = bottom.with_max_x(bottom.left() + bottom.width() * share.min(1.0));
        painter.rect_filled(done, radius, theme.accent_on_art());
    }

    /// A small play mark in the corner, off the picture's middle.
    fn paint_play_mark(&self, ui: &Ui, radius: f32) {
        if self.lift > 0.0 {
            let inset = INSET + radius;
            let center = self.picture.left_bottom() + vec2(inset, -inset);
            let painter = ui.painter();
            painter.circle_filled(center, radius, Color32::WHITE.gamma_multiply(self.lift));
            let black = Color32::BLACK.gamma_multiply(self.lift);
            paint_solid(painter, center, Icon::Play, 14.0, black);
        }
    }

    /// The nth button from the picture's top right corner, there while the
    /// card is pointed at.
    fn corner_button(
        &self,
        ui: &mut Ui,
        nth: usize,
        symbol: Icon,
        label: &str,
    ) -> Option<Response> {
        let grounds = [191, 217].map(Color32::from_black_alpha);
        self.colored_button(ui, nth, symbol, label, grounds)
    }

    /// The same on another ground, which is the second one under the pointer.
    fn colored_button(
        &self,
        ui: &mut Ui,
        nth: usize,
        symbol: Icon,
        label: &str,
        [ground, lit]: [Color32; 2],
    ) -> Option<Response> {
        let is_open = Popup::is_id_open(ui.ctx(), self.menu_id(label));
        if self.lift == 0.0 && !is_open {
            return None;
        }
        let corner = self.picture.right_top() + vec2(-self.corner - nth as f32 * 32.0, self.corner);
        let rect = Align2::RIGHT_TOP.anchor_size(corner, vec2(28.0, 28.0));
        let id = self.response.id.with(label);
        let response = ui.interact(rect, id, Sense::click());
        response.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
        let strength = if is_open { 1.0 } else { self.lift };
        let ground = if response.hovered() { lit } else { ground };
        let painter = ui.painter();
        painter.rect_filled(rect, RADIUS, ground.gamma_multiply(strength));
        let white = Color32::WHITE.gamma_multiply(strength);
        paint_icon(painter, rect.center(), symbol, 16.0, white);
        Some(
            response
                .hint(label)
                .on_hover_cursor(CursorIcon::PointingHand),
        )
    }

    fn menu_id(&self, label: &str) -> egui::Id {
        self.response.id.with((label, "menu"))
    }

    /// A menu on a right click, and under a "…" button.
    fn menu(&self, ui: &mut Ui, mut add: impl FnMut(&mut Ui)) {
        const LABEL: &str = "More options";
        if let Some(button) = self.corner_button(ui, 0, Icon::Ellipsis, LABEL) {
            menu(&button).id(self.menu_id(LABEL)).show(&mut add);
        }
        context_menu(&self.response).show(&mut add);
    }

    /// The same with the button next to the words, always there.
    fn words_menu(&self, ui: &mut Ui, mut add: impl FnMut(&mut Ui)) {
        let center = self.still.right_bottom() + vec2(-12.0, 22.0);
        let rect = Rect::from_center_size(center, Vec2::splat(WORDS_MENU));
        let button = inside(ui, self.response.id.with("more"), rect, |ui| {
            Button::icon(Icon::Ellipsis, "").size(Size::Small).show(ui)
        });
        menu(&button).show(&mut add);
        context_menu(&self.response).show(&mut add);
    }

    /// How wide the words are next to that button.
    fn words_width(&self) -> f32 {
        self.still.width() - WORDS_MENU - 2.0
    }

    /// Where the words start.
    fn below(&self) -> egui::Pos2 {
        self.still.left_bottom() + vec2(2.0, BELOW)
    }
}

// --- anime ------------------------------------------------------------------------

/// An anime or manga of the user's own.
pub fn my_poster(ui: &mut Ui, cx: &mut Cx<'_>, card: &Card, rect: Rect) {
    let mine = Mine::of(card);
    if poster(ui, cx, &card.media, mine, None, rect) {
        cx.open_media(&card.media);
    }
}

/// An anime of the library's.
pub fn shelved_poster(ui: &mut Ui, cx: &mut Cx<'_>, anime: &Shelved, rect: Rect) {
    let mine = Mine {
        entry: anime.entry.as_ref(),
        episodes_here: anime.episodes.len(),
        is_shelved: true,
        ..Mine::default()
    };
    if poster(ui, cx, &anime.media, mine, None, rect) {
        cx.open_media(&anime.media);
    }
}

/// A manga to go on with: it opens where reading stopped.
pub fn reading_poster(ui: &mut Ui, cx: &mut Cx<'_>, card: &Card, rect: Rect) {
    let id = card.media.id;
    let page = (Icon::Info, "Manga page", Route::MangaEntry(id));
    if poster(ui, cx, &card.media, Mine::of(card), Some(page), rect) {
        cx.open(Route::MangaReader(id, Start::GoOn));
    }
}

/// Where one will be once it's there.
pub fn waiting_poster(ui: &Ui, rect: Rect) {
    let cover = rect.with_max_y(rect.top() + rect.width() * 1.5);
    paint_waiting(ui, cover, 10);
    let words = Rect::from_min_size(
        cover.left_bottom() + vec2(0.0, BELOW),
        vec2(rect.width() * 0.75, 14.0),
    );
    paint_waiting(ui, words, 4);
}

/// What's the user's own about an anime or manga.
#[derive(Default, Clone, Copy)]
struct Mine<'a> {
    entry: Option<&'a ListEntry>,
    episodes_here: usize,
    new_chapters: i32,
    /// It's shown for its files.
    is_shelved: bool,
}

impl<'a> Mine<'a> {
    fn of(card: &'a Card) -> Self {
        Self {
            entry: card.entry.as_ref(),
            episodes_here: card.episodes_here,
            new_chapters: card.new_chapters,
            is_shelved: false,
        }
    }
}

/// Any anime or manga of AniList's.
pub fn found_poster(ui: &mut Ui, cx: &mut Cx<'_>, media: &Arc<Media>, rect: Rect) {
    let entry = cx.backend.anilist.entry(media.id);
    let mine = Mine {
        entry: entry.as_ref(),
        ..Mine::default()
    };
    if poster(ui, cx, media, mine, None, rect) {
        cx.open_media(media);
    }
}

/// Says whether it was clicked. `page` comes first in its menu.
fn poster(
    ui: &mut Ui,
    cx: &mut Cx<'_>,
    media: &Arc<Media>,
    mine: Mine<'_>,
    page: Option<(Icon, &str, Route)>,
    rect: Rect,
) -> bool {
    let title = cx.title(media).to_owned();
    let mut frame = Frame::new(ui, rect, 1.5, media.id, &title);
    let color = Color32::from_hex(&media.cover_image.color);
    frame.ground = color.unwrap_or(frame.ground);
    frame.paint_picture(ui, cx, media.cover(), 1.0);
    poster_labels(ui, &frame, media, mine);
    poster_words(ui, &frame, &title, media, mine.entry);
    frame.menu(ui, |ui| {
        if let Some((symbol, label, route)) = &page {
            if menu_item(ui, *symbol, label) {
                cx.open(route.clone());
            }
            menu_line(ui);
        }
        let has_files = media.kind() == MediaKind::Anime && has_own_files(cx, media.id);
        if has_files && mine.is_shelved {
            files_menu(ui, cx, media.id);
            menu_line(ui);
        }
        status_menu(ui, cx, media, mine.entry);
        if has_files && !mine.is_shelved {
            menu_line(ui);
            files_menu(ui, cx, media.id);
        }
        plugins::card_items(ui, cx, media);
    });
    frame.response.clicked()
}

/// What's drawn on a cover.
fn poster_labels(ui: &Ui, frame: &Frame, media: &Media, mine: Mine<'_>) {
    let Mine {
        entry,
        episodes_here,
        new_chapters,
        ..
    } = mine;
    let theme = Theme::of(ui.ctx());
    let painter = ui.painter();
    let progress = entry.map_or(0, |e| e.progress);
    let mut at = frame.picture.left_top() + vec2(INSET, INSET);
    let is_watched = entry.is_some_and(|e| e.status.is_watching());
    let new = match media.kind() {
        MediaKind::Anime if media.status == "RELEASING" => media.aired_episodes() - progress,
        MediaKind::Anime => 0,
        MediaKind::Manga => new_chapters,
    };
    if new > 0 && is_watched {
        let text = format!("{new} new");
        let (ground, color) = (theme.accent, theme.on_accent);
        colored_badge(painter, Align2::LEFT_TOP, at, None, &text, ground, color);
        at.y += 25.0;
    }
    if episodes_here > 0 {
        let text = episodes_here.to_string();
        badge(painter, Align2::LEFT_TOP, at, Some(Icon::HardDrive), &text);
    }
    if let Some(next) = &media.next_airing_episode {
        let left = next.airing_at - chrono::Utc::now().timestamp();
        let text = format!("Ep {} in {}", next.episode, countdown(left));
        let at = frame.picture.left_bottom() + vec2(INSET, -INSET);
        badge(painter, Align2::LEFT_BOTTOM, at, None, &text);
    }
    if let Some(score) = media.mean_score.or(media.average_score)
        && frame.lift > 0.5
    {
        let at = frame.picture.right_top() + vec2(-44.0, INSET);
        badge(
            painter,
            Align2::RIGHT_TOP,
            at,
            Some(Icon::Star),
            &format!("{score}%"),
        );
    }
    let total = media.total_episodes();
    if progress < total {
        frame.paint_progress(ui, progress as f32 / total as f32);
    }
}

fn poster_words(ui: &Ui, frame: &Frame, title: &str, media: &Media, entry: Option<&ListEntry>) {
    let theme = Theme::of(ui.ctx());
    let painter = ui.painter();
    let at = frame.below();
    let right = frame.still.right() - 2.0;
    let (font, color) = (theme::medium(13.0), theme.ink(0.9 + 0.1 * frame.lift));
    paint_line(painter, at, title, font, color, right - at.x);

    let mut at = at + vec2(0.0, 22.0);
    let mut end = right;
    if let Some(entry) = entry {
        painter.circle_filled(at + vec2(3.0, 7.5), 3.0, status_color(entry.status));
        at.x += 12.0;
        let total = media.total_episodes();
        let progress = match entry.progress {
            progress if total > 0 => format!("{progress}/{total}"),
            0 => String::new(),
            chapter if media.kind() == MediaKind::Manga => format!("Ch. {chapter}"),
            episode => episode.to_string(),
        };
        if !progress.is_empty() {
            let text = fit_text(painter, &progress, theme::sans(12.0), theme.faint, 80.0, 1);
            end -= text.size().x + 6.0;
            painter.galley(pos2(end + 6.0, at.y), text, theme.faint);
        }
    }
    let format = format_name(&media.format);
    let detail = match media.year() {
        Some(year) => format!("{format} · {year}"),
        None => format,
    };
    paint_line(
        painter,
        at,
        &detail,
        theme::sans(12.0),
        theme.faint,
        end - at.x,
    );
}

fn status_color(status: Status) -> Color32 {
    match status {
        Status::Current | Status::Repeating => Color32::from_rgb(0x38, 0xbd, 0xf8),
        Status::Planning => Color32::from_rgb(0xa7, 0x8b, 0xfa),
        Status::Completed => Color32::from_rgb(0x34, 0xd3, 0x99),
        Status::Paused => Color32::from_rgb(0xfb, 0xbf, 0x24),
        Status::Dropped => Color32::from_rgb(0xfb, 0x71, 0x85),
    }
}

/// AniList's formats in words: "TV" stays as it is, "TV_SHORT" is "TV Short".
pub fn format_name(format: &str) -> String {
    match format {
        "TV" | "OVA" | "ONA" => format.to_owned(),
        "TV_SHORT" => "TV Short".to_owned(),
        "NOVEL" => "Light Novel".to_owned(),
        "ONE_SHOT" => "One Shot".to_owned(),
        other => sentence(other),
    }
}

/// A menu to put an anime or manga on a list, or take it off.
pub fn status_menu(ui: &mut Ui, cx: &Cx<'_>, media: &Arc<Media>, entry: Option<&ListEntry>) {
    let label = match entry {
        Some(entry) => format!("On your list: {}", entry.status.label(media.kind())),
        None => "Not on your list".to_owned(),
    };
    menu_label(ui, &label);
    for status in Status::ALL {
        let is_on = entry.is_some_and(|e| e.status == status);
        if menu_choice(ui, is_on, status.label(media.kind())) && !is_on {
            cx.backend.move_entry(media, Some(status));
        }
    }
    menu_line(ui);
    if entry.is_some() {
        if menu_item(ui, Icon::BookmarkX, "Remove from your list") {
            cx.backend.move_entry(media, None);
        }
        menu_line(ui);
    }
    if menu_item(ui, Icon::ExternalLink, "View on AniList") {
        let url = egui::OpenUrl::new_tab(media.address());
        ui.ctx().open_url(url);
    }
}

// --- episodes ----------------------------------------------------------------------

/// An episode to go on with. Says whether it's pointed at.
pub fn continue_card(ui: &mut Ui, cx: &mut Cx<'_>, item: &ContinueItem, rect: Rect) -> bool {
    let theme = Theme::of(ui.ctx());
    let anime = cx.title(&item.media).to_owned();
    let id = item.media.id;
    let label = format!("Play {anime}, episode {}", item.episode);
    let frame = Frame::new(ui, rect, 9.0 / 16.0, ("continue", id), &label);
    frame.paint_picture(ui, cx, &item.image, 1.0);
    if item.image.is_empty() {
        frame.paint_number(ui, item.episode);
    }
    frame.paint_progress(ui, item.watched);
    frame.paint_play_mark(ui, 16.0);
    let painter = ui.painter();
    if item.resume_at > 0.0 {
        let text = clock(item.resume_at);
        let at = frame.picture.right_bottom() - vec2(INSET, INSET);
        badge(painter, Align2::RIGHT_BOTTOM, at, Some(Icon::Clock), &text);
    }

    let title = match item.title.as_str() {
        "" => format!("Episode {}", item.episode),
        title => title.to_owned(),
    };
    let at = frame.below();
    let right = frame.still.right() - 2.0;
    // Its menu's button is at the end.
    let end = right - 30.0;
    let font = theme::medium(15.0);
    paint_line(
        painter,
        at + vec2(0.0, 2.0),
        &title,
        font,
        theme.text,
        end - at.x,
    );

    let at = at + vec2(0.0, 27.0);
    let small = theme::sans(12.0);
    let mut end = end;
    if let Some(minutes) = item.media.duration.filter(|minutes| *minutes > 0) {
        let length = format!("{minutes}m");
        let length = fit_text(painter, &length, small, theme.faint, 60.0, 1);
        end -= length.size().x;
        painter.galley(pos2(end, at.y + 0.5), length, theme.faint);
        end -= 8.0;
    }
    if item.is_here {
        let center = pos2(end - 6.0, at.y + 8.0);
        paint_icon(painter, center, Icon::HardDrive, 12.0, theme.faint);
        end -= 20.0;
    }
    let mut detail = LayoutJob::default();
    let mut add = |text: &str, color| {
        detail.append(text, 0.0, TextFormat::simple(theme::sans(13.5), color));
    };
    add(&format!("Episode {}", item.episode), theme.ink(0.8));
    if item.media.total_episodes() > 0 {
        add(&format!(" of {}", item.media.total_episodes()), theme.faint);
    }
    add(&format!(" · {anime}"), theme.faint);
    detail.wrap = TextWrapping::truncate_at_width(end - at.x);
    painter.galley(at, painter.layout_job(detail), theme.faint);

    let hide = |cx: &Cx<'_>| {
        let episode = item.episode;
        cx.backend.run(move |b| {
            if b.report(views::hide_from_continue(b, id, episode))
                .is_none()
            {
                return;
            }
            b.offer("Removed from Continue watching", "Undo", move |b| {
                b.run(move |b| b.report(views::show_in_continue(b, id)));
            });
        });
    };
    let remove = frame.corner_button(ui, 0, Icon::Minus, "Remove from Continue watching");
    let info = frame.corner_button(ui, 1, Icon::Info, "Anime page");
    if remove.is_some_and(|r| r.clicked()) {
        hide(cx);
    } else if info.is_some_and(|r| r.clicked()) {
        cx.open(Route::Anime(id));
    } else if frame.response.clicked() {
        cx.play(Play::Episode(id, item.episode));
    }
    let more = Rect::from_min_size(pos2(right - 26.0, at.y - 31.0), Vec2::splat(32.0));
    let builder = UiBuilder::new().max_rect(more);
    let more = Button::icon(Icon::Ellipsis, "More").size(Size::Small);
    let more = ui.scope_builder(builder, |ui| more.show(ui)).inner;
    let mut items = |ui: &mut Ui| {
        let is_started = item.left > 0.0;
        let label = if is_started { "Resume" } else { "Play" };
        if menu_item(ui, Icon::Play, label) {
            cx.play(Play::Episode(id, item.episode));
        }
        if is_started && menu_item(ui, Icon::RotateCcw, "Play from the beginning") {
            cx.play_once(Play::Episode(id, item.episode), Some(Once::FromStart));
        }
        if menu_item(ui, Icon::Info, "Anime page") {
            cx.open(Route::Anime(id));
        }
        menu_line(ui);
        if menu_item(ui, Icon::Minus, "Remove from Continue watching") {
            hide(cx);
        }
    };
    menu(&more).show(&mut items);
    context_menu(&frame.response).show(&mut items);
    frame.lift > 0.5
}
