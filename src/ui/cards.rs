//! Anime, manga and episodes as pictures with a few words below.

use std::sync::Arc;

use egui::{
    Align2, Color32, CursorIcon, Popup, Rect, Response, Role, Sense, Stroke, StrokeKind, Ui,
    WidgetInfo, pos2, vec2,
};
use lucide_icons::Icon;

use super::cx::{Cx, Route};
use super::theme::{self, RADIUS, Theme};
use super::widgets::{
    badge, colored_badge, fit_text, menu_choice, menu_item, menu_label, paint_icon, paint_line,
    paint_picture,
};
use crate::anilist::{ListEntry, Media, MediaKind, Status};
use crate::manga::Start;
use crate::player::Play;
use crate::settings::{CardSize, UiSettings};
use crate::util::format::{countdown, file_size, sentence};
use crate::views::{self, Card, ContinueItem, EpisodeView, Tag};

/// How narrow a poster gets, and how wide it is in a row.
pub fn poster_width(ui: &UiSettings) -> f32 {
    match ui.card_size {
        CardSize::Small => 130.0,
        CardSize::Medium => 160.0,
        CardSize::Large => 205.0,
    }
}
pub const EPISODE_WIDTH: f32 = 240.0;
pub const CONTINUE_WIDTH: f32 = 380.0;

/// The words under a card's picture.
const WORDS_HEIGHT: f32 = 50.0;
/// How far a card's labels are from its picture's corner.
const INSET: f32 = 10.0;

pub fn poster_height(width: f32) -> f32 {
    width * 1.5 + WORDS_HEIGHT
}

pub fn episode_height(width: f32) -> f32 {
    width * 9.0 / 16.0 + WORDS_HEIGHT
}

/// A card that was clicked, or is pointed at.
struct Frame {
    response: Response,
    /// Where its picture is now: it rises a little under the pointer.
    picture: Rect,
    /// How much of that it did, 0 to 1.
    lift: f32,
}

impl Frame {
    fn new(ui: &mut Ui, rect: Rect, id: impl egui::AsIdSalt, label: &str) -> Self {
        let id = ui.scope_id().with(id);
        let response = ui.interact(rect, id, Sense::click());
        response.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
        // Also over the buttons on it.
        let is_up = ui.rect_contains_pointer(rect) || response.has_focus();
        let lift = ui
            .ctx()
            .animate_bool_with_time(id.with("lift"), is_up, 0.18);
        let still = rect.with_max_y(rect.bottom() - WORDS_HEIGHT);
        Self {
            response: response.on_hover_cursor(CursorIcon::PointingHand),
            picture: still.translate(vec2(0.0, -4.0 * lift)),
            lift,
        }
    }

    fn paint_picture(&self, ui: &Ui, cx: &mut Cx<'_>, url: &str, strength: f32) {
        let theme = Theme::of(ui.ctx());
        ui.painter()
            .rect_filled(self.picture, RADIUS, theme.surface);
        paint_picture(ui, cx.images, url, self.picture, RADIUS, strength);
        let line = theme.ink(0.07 + 0.2 * self.lift);
        let line = Stroke::new(1.0, line);
        ui.painter()
            .rect_stroke(self.picture, RADIUS, line, StrokeKind::Inside);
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
        painter.rect_filled(bottom, radius, Color32::from_black_alpha(130));
        let done = bottom.with_max_x(bottom.left() + bottom.width() * share.min(1.0));
        painter.rect_filled(done, radius, theme.accent_on_art());
    }

    /// A small play mark in the corner, off the picture's middle.
    fn paint_play_mark(&self, ui: &Ui) {
        if self.lift > 0.0 {
            let center = self.picture.left_bottom() + vec2(INSET + 15.0, -INSET - 15.0);
            let painter = ui.painter();
            painter.circle_filled(center, 15.0, Color32::WHITE.gamma_multiply(self.lift));
            let black = Color32::BLACK.gamma_multiply(self.lift);
            paint_icon(painter, center + vec2(1.0, 0.0), Icon::Play, 14.0, black);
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
        let is_open = Popup::is_id_open(ui.ctx(), self.menu_id(label));
        if self.lift == 0.0 && !is_open {
            return None;
        }
        let corner = self.picture.right_top() + vec2(-INSET - nth as f32 * 32.0, INSET);
        let rect = Align2::RIGHT_TOP.anchor_size(corner, vec2(28.0, 28.0));
        let id = self.response.id.with(label);
        let response = ui.interact(rect, id, Sense::click());
        response.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
        let strength = if is_open { 1.0 } else { self.lift };
        let ground = Color32::from_black_alpha(if response.hovered() { 225 } else { 185 });
        let painter = ui.painter();
        painter.rect_filled(rect, 4.0, ground.gamma_multiply(strength));
        let white = Color32::WHITE.gamma_multiply(strength);
        paint_icon(painter, rect.center(), symbol, 15.0, white);
        Some(
            response
                .on_hover_text(label)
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
            Popup::menu(&button).id(self.menu_id(LABEL)).show(&mut add);
        }
        Popup::context_menu(&self.response).show(&mut add);
    }

    /// Where the words start.
    fn below(&self) -> egui::Pos2 {
        let top = self.response.rect.bottom() - WORDS_HEIGHT;
        pos2(self.response.rect.left() + 1.0, top + 9.0)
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

/// A manga to go on with: it opens where reading stopped.
pub fn reading_poster(ui: &mut Ui, cx: &mut Cx<'_>, card: &Card, rect: Rect) {
    let id = card.media.id;
    let page = (Icon::Info, "Manga page", Route::MangaEntry(id));
    if poster(ui, cx, &card.media, Mine::of(card), Some(page), rect) {
        cx.open(Route::MangaReader(id, Start::GoOn));
    }
}

/// What's the user's own about an anime or manga.
#[derive(Default, Clone, Copy)]
struct Mine<'a> {
    entry: Option<&'a ListEntry>,
    episodes_here: usize,
    new_chapters: i32,
}

impl<'a> Mine<'a> {
    fn of(card: &'a Card) -> Self {
        Self {
            entry: card.entry.as_ref(),
            episodes_here: card.episodes_here,
            new_chapters: card.new_chapters,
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
    let frame = Frame::new(ui, rect, media.id, &title);
    frame.paint_picture(ui, cx, media.cover(), 1.0);
    poster_labels(ui, &frame, media, mine);
    poster_words(ui, &frame, &title, media, mine.entry);
    frame.menu(ui, |ui| {
        if let Some((symbol, label, route)) = &page {
            if menu_item(ui, *symbol, label) {
                cx.open(route.clone());
            }
            ui.separator();
        }
        status_menu(ui, cx, media, mine.entry);
    });
    frame.response.clicked()
}

/// What's drawn on a cover.
fn poster_labels(ui: &Ui, frame: &Frame, media: &Media, mine: Mine<'_>) {
    let Mine {
        entry,
        episodes_here,
        new_chapters,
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
        at.y += 24.0;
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
    if let Some(score) = media.average_score
        && frame.lift > 0.5
    {
        let at = frame.picture.right_top() + vec2(-INSET - 34.0, INSET + 4.0);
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
    let right = frame.response.rect.right();
    paint_line(
        painter,
        at,
        title,
        theme::medium(13.0),
        theme.text,
        right - at.x,
    );

    let mut at = at + vec2(0.0, 19.0);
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

/// AniList's formats in words: "TV" stays as it is, "TV_SHORT" is "TV short".
pub fn format_name(format: &str) -> String {
    match format {
        "TV" | "OVA" | "ONA" => format.to_owned(),
        "TV_SHORT" => "TV short".to_owned(),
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
    ui.separator();
    if entry.is_some() && menu_item(ui, Icon::Trash2, "Remove from my list") {
        cx.backend.move_entry(media, None);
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
    let frame = Frame::new(ui, rect, ("continue", id), &label);
    frame.paint_picture(ui, cx, &item.image, 1.0);
    frame.paint_progress(ui, item.watched);
    frame.paint_play_mark(ui);
    let painter = ui.painter();
    if item.left > 0.0 {
        let text = format!("{} min left", (item.left / 60.0).ceil());
        let at = frame.picture.right_bottom() - vec2(INSET, INSET);
        badge(painter, Align2::RIGHT_BOTTOM, at, Some(Icon::Clock), &text);
    }

    let title = match item.title.as_str() {
        "" => format!("Episode {}", item.episode),
        title => title.to_owned(),
    };
    let width = rect.width() - 24.0;
    let at = frame.below();
    paint_line(painter, at, &title, theme::medium(15.0), theme.text, width);
    let at = at + vec2(0.0, 21.0);
    let total = item.media.total_episodes();
    let number = match total {
        0 => format!("Episode {}", item.episode),
        _ => format!("Episode {} of {total}", item.episode),
    };
    let detail = format!("{number} · {anime}");
    paint_line(painter, at, &detail, theme::sans(13.0), theme.muted, width);
    if item.is_here {
        let at = pos2(rect.right() - 8.0, at.y + 8.0);
        paint_icon(painter, at, Icon::HardDrive, 12.0, theme.faint);
    }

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
    Popup::context_menu(&frame.response).show(|ui| {
        let is_started = item.left > 0.0;
        let label = if is_started { "Resume" } else { "Play" };
        if menu_item(ui, Icon::Play, label) {
            cx.play(Play::Episode(id, item.episode));
        }
        if is_started && menu_item(ui, Icon::RotateCcw, "Play from the beginning") {
            cx.play(Play::FromStart(id, item.episode));
        }
        if menu_item(ui, Icon::Info, "Anime page") {
            cx.open(Route::Anime(id));
        }
        ui.separator();
        if menu_item(ui, Icon::Minus, "Remove from Continue watching") {
            hide(cx);
        }
    });
    frame.lift > 0.5
}

/// What was done with an episode's card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EpisodeAction {
    Play,
    /// It and those before it were watched, or it wasn't.
    MarkWatched(bool),
    /// Save it from where it's watched online.
    Download,
    FindTorrent,
    AddToPlaylist,
}

/// Where an episode would play from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Offer {
    File,
    /// As the anime is watched online.
    Online,
    /// It should be a file here, and isn't: it plays online instead.
    Missing,
}

impl Offer {
    /// How to get it here.
    fn download(self) -> Option<(EpisodeAction, Icon, &'static str)> {
        match self {
            Self::File => None,
            Self::Online => Some((EpisodeAction::Download, Icon::Download, "Download")),
            Self::Missing => Some((EpisodeAction::FindTorrent, Icon::Magnet, "Find a torrent")),
        }
    }
}

/// One of an anime's episodes, faint when there's nothing to play.
pub fn episode_card(
    ui: &mut Ui,
    cx: &mut Cx<'_>,
    episode: &EpisodeView,
    offer: Offer,
    rect: Rect,
) -> Option<EpisodeAction> {
    let can_play = offer == Offer::File || episode.has_aired;
    let theme = Theme::of(ui.ctx());
    let is_hidden = cx.settings.ui.blur_unwatched && !episode.is_watched;
    let title = if is_hidden { "" } else { &episode.title };
    let label = format!("Episode {} {title}", episode.number);
    let frame = Frame::new(ui, rect, ("episode", episode.number), &label);
    let image = if is_hidden { "" } else { &episode.image };
    let strength = match (can_play, episode.is_watched) {
        (false, _) => 0.4,
        (true, true) => 0.7 + 0.3 * frame.lift,
        (true, false) => 1.0,
    };
    frame.paint_picture(ui, cx, image, strength);
    let painter = ui.painter();
    if image.is_empty() {
        let center = frame.picture.center();
        let number = episode.number.to_string();
        let font = theme::bold(28.0);
        painter.text(center, Align2::CENTER_CENTER, number, font, theme.ink(0.15));
    }
    frame.paint_progress(ui, episode.progress);
    if can_play {
        frame.paint_play_mark(ui);
    }

    let mut at = frame.below();
    if episode.is_watched {
        paint_icon(
            painter,
            at + vec2(7.0, 8.0),
            Icon::Check,
            14.0,
            theme.good(),
        );
        at.x += 19.0;
    }
    let number = format!("Ep {}", episode.number);
    let number = paint_line(painter, at, &number, theme::medium(13.5), theme.muted, 80.0);
    at.x = number.right() + 6.0;
    let color = if can_play { theme.text } else { theme.muted };
    paint_line(
        painter,
        at,
        title,
        theme::medium(13.5),
        color,
        rect.right() - at.x,
    );
    let at = frame.below() + vec2(0.0, 20.0);
    paint_line(
        painter,
        at,
        &facts(episode),
        theme::sans(12.0),
        theme.muted,
        rect.width(),
    );

    let (mark, symbol) = if episode.is_watched {
        ("Mark as unwatched", Icon::CheckCheck)
    } else {
        ("Mark as watched", Icon::Check)
    };
    let mark_watched = EpisodeAction::MarkWatched(!episode.is_watched);
    let get = offer.download().filter(|_| episode.has_aired);
    let mut action = None;
    if episode.has_aired
        && let Some(button) = frame.corner_button(ui, 0, symbol, mark)
        && button.clicked()
    {
        action = Some(mark_watched);
    } else if let Some((get, symbol, label)) = get
        && let Some(button) = frame.corner_button(ui, 1, symbol, label)
        && button.clicked()
    {
        action = Some(get);
    } else if frame.response.clicked() && can_play {
        action = Some(EpisodeAction::Play);
    }
    Popup::context_menu(&frame.response).show(|ui| {
        if can_play && menu_item(ui, Icon::Play, "Play") {
            action = Some(EpisodeAction::Play);
        }
        if menu_item(ui, symbol, mark) {
            action = Some(mark_watched);
        }
        if let Some((get, symbol, label)) = get
            && menu_item(ui, symbol, label)
        {
            action = Some(get);
        }
        if can_play && menu_item(ui, Icon::ListPlus, "Add to playlist…") {
            action = Some(EpisodeAction::AddToPlaylist);
        }
    });
    if !is_hidden && !episode.summary.is_empty() {
        frame.response.on_hover_text(&episode.summary);
    }
    action
}

/// Length, air date, and the file's size and quality, on one line.
fn facts(episode: &EpisodeView) -> String {
    let runtime = match episode.runtime {
        0 => String::new(),
        minutes => format!("{minutes}m"),
    };
    let tag = match episode.tag {
        Some(Tag::Filler) => "Filler",
        Some(Tag::Recap) => "Recap",
        None => "",
    };
    let mut facts = vec![tag.to_owned(), runtime, episode.air_date.clone()];
    if let Some(file) = &episode.file {
        facts.push(file_size(file.size));
        facts.push(file.parsed.resolution.clone());
    } else if !episode.has_aired {
        facts.push("Not aired".to_owned());
    }
    facts.retain(|fact| !fact.is_empty());
    facts.join(" · ")
}
