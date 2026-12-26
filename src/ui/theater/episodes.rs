//! The anime's other episodes, beside the video.

use std::sync::Arc;

use egui::text::{LayoutJob, TextWrapping};
use egui::{
    Align, Color32, CornerRadius, CursorIcon, Layout, Popup, Pos2, Rect, ScrollArea, Sense, Stroke,
    StrokeKind, TextFormat, Ui, UiBuilder, pos2, vec2,
};
use lucide_icons::Icon;

use super::Theater;
use super::buttons::{Control, Sign, come};
use super::controls::SIDE;
use crate::anilist::Media;
use crate::backend::Backend;
use crate::episodes;
use crate::jobs::Task;
use crate::player::Play;
use crate::ui::cx::Cx;
use crate::ui::theme::{self, RADIUS, Theme};
use crate::ui::widgets::{
    Button, Hint, Look, Size, context_menu, ease, fit_text, menu_item, paint_icon, paint_picture,
};
use crate::views::{self, EntryView, EpisodeView};

/// How wide the panel is at least and at most, and of the window.
const NARROWEST: f32 = 352.0;
const WIDEST: f32 = 448.0;
const SHARE: f32 = 0.27;
/// How high at most, what's kept free above and below it, and below.
const HIGHEST: f32 = 544.0;
const FREE: f32 = 176.0;
const BELOW: f32 = 96.0;
const HEAD: f32 = 48.0;
const RANGES: f32 = 36.0;
/// An episode, and the space after it.
const EPISODE: f32 = 75.0;
const GAP: f32 = 2.0;
const PICTURE: egui::Vec2 = vec2(112.0, 63.0);
/// How many are shown at once: some anime have over a thousand.
const AT_ONCE: usize = 100;

/// The panel, while it's open.
pub struct EpisodesPanel {
    media: Arc<Media>,
    view: Option<EntryView>,
    task: Option<Task<EntryView>>,
    revision: u64,
    /// Which hundred is shown; the one with the current episode until then.
    range: Option<usize>,
    /// The current episode was brought into view.
    is_scrolled: bool,
    /// It's closed, and fades out.
    is_leaving: bool,
    /// Where the button is that opens and closes it.
    button: Rect,
}

/// Where to start an episode that's chosen.
#[derive(Clone, Copy)]
enum From {
    WhereLeft,
    Beginning,
}

impl EpisodesPanel {
    fn open(backend: &Arc<Backend>, media: Arc<Media>) -> Self {
        let mut panel = Self {
            media,
            view: None,
            task: None,
            revision: 0,
            range: None,
            is_scrolled: false,
            is_leaving: false,
            button: Rect::NOTHING,
        };
        panel.read(backend);
        panel
    }

    fn read(&mut self, backend: &Arc<Backend>) {
        self.revision = backend.revision();
        let media = Arc::clone(&self.media);
        self.task = Some(backend.run(move |b| {
            let episodes = episodes::known(&b.db, media.id).unwrap_or_default();
            views::entry(b, media, &episodes)
        }));
    }

    fn update(&mut self, backend: &Arc<Backend>) {
        if let Some(view) = self.task.as_ref().and_then(Task::take) {
            self.view = Some(view);
            self.task = None;
        }
        if self.task.is_none() && self.revision != backend.revision() {
            self.read(backend);
        }
    }
}

impl Theater {
    fn has_episodes(&self) -> bool {
        self.request()
            .is_some_and(|r| r.episode > 0 && r.media.is_some())
    }

    /// Not while it's on its way out.
    pub(super) fn are_episodes_open(&self) -> bool {
        self.episodes
            .as_ref()
            .is_some_and(|panel| !panel.is_leaving)
    }

    /// Says whether they were open.
    pub(super) fn close_episodes(&mut self) -> bool {
        let is_open = self.are_episodes_open();
        if let Some(panel) = &mut self.episodes {
            panel.is_leaving = true;
        }
        is_open
    }

    pub(super) fn episodes_button(&mut self, ui: &mut Ui, cx: &Cx<'_>) {
        if !self.has_episodes() {
            return;
        }
        let button = Control::icon(Icon::ListVideo, "Episodes (e)");
        let response = button.on(self.are_episodes_open()).show(ui);
        if let Some(panel) = &mut self.episodes {
            panel.button = response.rect;
        }
        if response.clicked() {
            self.toggle_episodes(cx);
        }
    }

    pub(super) fn toggle_episodes(&mut self, cx: &Cx<'_>) {
        if self.close_episodes() || !self.has_episodes() {
            return;
        }
        if let Some(media) = self.request().and_then(|r| r.media.clone()) {
            self.episodes = Some(EpisodesPanel::open(cx.backend, media));
        }
    }

    pub(super) fn show_episodes(&mut self, ui: &mut Ui, screen: Rect, cx: &mut Cx<'_>) {
        let is_open = self.are_episodes_open();
        let seconds = if is_open { 0.22 } else { 0.16 };
        let share = come(ui, "episodes", is_open, seconds);
        let Some(mut panel) = self.episodes.take() else {
            return;
        };
        if !is_open && share == 0.0 {
            return;
        }
        panel.update(cx.backend);
        let answer = self.paint_episodes(ui, screen, cx, &mut panel, share);
        let current = self.request().map_or(0, |r| r.episode);
        match answer.filter(|_| is_open) {
            None => {}
            Some(Answer::Close) => panel.is_leaving = true,
            Some(Answer::Play(episode, from)) if episode == current => {
                if matches!(from, From::Beginning) {
                    self.start_over();
                }
            }
            Some(Answer::Play(episode, from)) => {
                let play = self.request().map(|r| r.other(panel.media.id, episode));
                if let Some(play) = play {
                    let from = matches!(from, From::Beginning).then_some(0.0);
                    let play = here_or_online(cx.backend, play);
                    return self.start(ui.ctx(), cx.backend, play, from);
                }
            }
        }
        self.episodes = Some(panel);
    }

    /// The panel in the corner above the controls. `share` is how much of it
    /// is there.
    fn paint_episodes(
        &self,
        ui: &mut Ui,
        screen: Rect,
        cx: &mut Cx<'_>,
        panel: &mut EpisodesPanel,
        share: f32,
    ) -> Option<Answer> {
        let state = self.player.as_ref().map(|player| player.state());
        let playing = Playing {
            episode: self.request().map_or(0, |r| r.episode),
            progress: state
                .filter(|state| state.is_loaded())
                .map_or(0.0, |state| (state.position / state.duration) as f32),
        };
        let count = panel.view.as_ref().map_or(0, |view| view.episodes.len());
        let ranges = if count > AT_ONCE { RANGES } else { 0.0 };
        let list = count.min(AT_ONCE) as f32 * (EPISODE + GAP) - GAP + 8.0;
        let width = (screen.width() * SHARE).clamp(NARROWEST, WIDEST);
        let height = (HEAD + ranges + list.max(0.0) + 2.0)
            .min(HIGHEST)
            .min(screen.height() - FREE);
        let come = ease(share);
        let corner = screen.max - vec2(SIDE, BELOW) + vec2(0.0, 10.0 * (1.0 - come));
        let rect = Rect::from_min_max(corner - vec2(width, height), corner);
        ui.scope(|ui| {
            ui.multiply_opacity(come);
            let theme = Theme::of(ui.ctx());
            // What's below it isn't clicked through it.
            ui.interact(rect, ui.scope_id().with("episodes"), Sense::click());
            let painter = ui.painter();
            painter.add(ui.visuals().popup_shadow.as_shape(rect, 10.0));
            let ground = theme.panel.gamma_multiply(0.98);
            let line = Stroke::new(1.0, theme.strong);
            painter.rect(rect, 10.0, ground, line, StrokeKind::Inside);
            let inner = rect.shrink(1.0);
            let mut answer = head(ui, inner, count);
            if let Some(view) = &panel.view {
                let list = inner.with_min_y(inner.top() + HEAD);
                let chosen = ui.scope_builder(UiBuilder::new().max_rect(list), |ui| {
                    show_list(ui, cx, view, playing, &mut panel.range, panel.is_scrolled)
                });
                answer = answer.or(chosen.inner);
                panel.is_scrolled = true;
            }
            // A click anywhere else puts it away, and does what it does there.
            let is_beside = ui.input(|i| {
                let at = i.pointer.interact_pos().filter(|_| i.pointer.any_pressed());
                at.is_some_and(|at| !rect.contains(at) && !panel.button.contains(at))
            });
            if is_beside && !Popup::is_any_open(ui.ctx()) {
                answer = Some(Answer::Close);
            }
            answer
        })
        .inner
    }
}

/// What's to be done, by a click in the panel.
enum Answer {
    Close,
    Play(i32, From),
}

/// The episode that's playing, and how much of it was.
#[derive(Clone, Copy)]
struct Playing {
    episode: i32,
    progress: f32,
}

/// An episode that's here plays from here, also while another is watched
/// online.
fn here_or_online(backend: &Backend, play: Play) -> Play {
    match play {
        Play::Online(id, episode, _) if backend.files().episode(id, episode).is_some() => {
            Play::Episode(id, episode)
        }
        play => play,
    }
}

fn head(ui: &mut Ui, panel: Rect, count: usize) -> Option<Answer> {
    let theme = Theme::of(ui.ctx());
    let painter = ui.painter();
    let middle = panel.top() + 26.0;
    let mut left = panel.left() + 14.0;
    let count = match count {
        0 => String::new(),
        count => count.to_string(),
    };
    let texts = [
        ("Episodes", theme::bold(14.0), theme.text),
        (&*count, theme::sans(12.0), theme.faint),
    ];
    for (text, font, color) in texts {
        let text = painter.layout_no_wrap(text.to_owned(), font, color);
        let width = text.size().x;
        painter.galley(pos2(left, middle - text.size().y / 2.0), text, color);
        left += width + 6.0;
    }
    let center = pos2(panel.right() - 28.0, middle);
    let button = Rect::from_center_size(center, vec2(28.0, 28.0));
    let response = ui.interact(button, ui.scope_id().with("close"), Sense::click());
    let hover = ui.ctx().animate_bool(response.id, response.hovered());
    let painter = ui.painter();
    painter.circle_filled(center, 14.0, theme.raised.gamma_multiply(hover));
    let color = theme.muted.lerp_to_gamma(theme.text, hover);
    paint_icon(painter, center, Icon::X, 16.0, color);
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    let response = response.hint("Close (e)");
    response.clicked().then_some(Answer::Close)
}

fn show_list(
    ui: &mut Ui,
    cx: &mut Cx<'_>,
    view: &EntryView,
    playing: Playing,
    range: &mut Option<usize>,
    is_scrolled: bool,
) -> Option<Answer> {
    let number_at = |index: usize| view.episodes.get(index).map_or(0, |e| e.number);
    let at = view.episodes.iter();
    let at = at.clone().position(|e| e.number == playing.episode);
    let at = at.unwrap_or_default();
    let shown = range.unwrap_or(at / AT_ONCE);
    let ranges = view.episodes.len().div_ceil(AT_ONCE);
    ui.spacing_mut().item_spacing = vec2(4.0, 0.0);
    if ranges > 1 {
        let size = vec2(ui.available_width(), RANGES);
        let layout = Layout::left_to_right(Align::Min);
        ui.allocate_ui_with_layout(size, layout, |ui| {
            let row = ScrollArea::horizontal().id_salt("ranges");
            row.show(ui, |ui| {
                ui.add_space(14.0 - 4.0);
                for index in 0..ranges {
                    let first = number_at(index * AT_ONCE);
                    let last = ((index + 1) * AT_ONCE).min(view.episodes.len());
                    let label = format!("{first}–{}", number_at(last - 1));
                    let look = if index == shown {
                        Look::Chosen
                    } else {
                        Look::Quiet
                    };
                    let button = Button::new(&label).look(look).size(Size::Tiny).show(ui);
                    if index == shown && !is_scrolled {
                        button.scroll_to_me(Some(Align::Center));
                    }
                    if button.clicked() {
                        *range = Some(index);
                    }
                }
                ui.add_space(14.0 - 4.0);
            });
        });
    }
    let first = shown * AT_ONCE;
    let episodes = view.episodes.iter().skip(first).take(AT_ONCE);
    let episodes: Vec<_> = episodes.collect();
    let row = EPISODE + GAP;
    let mut area = ScrollArea::vertical()
        .id_salt(("episodes", shown))
        .auto_shrink(false);
    if !is_scrolled {
        // With the one that's playing in the middle of the whole panel.
        let middle = (at % AT_ONCE) as f32 * row + EPISODE / 2.0;
        let above = if ranges > 1 { HEAD + RANGES } else { HEAD };
        let offset = middle - (ui.available_height() - above) / 2.0;
        area = area.vertical_scroll_offset(offset.max(0.0));
    }
    let mut chosen = None;
    area.show_viewport(ui, |ui, seen| {
        // Less space after the last one than between two and the edge.
        ui.set_height(episodes.len() as f32 * row - GAP + 8.0);
        let origin = ui.max_rect().min;
        let width = ui.max_rect().width();
        let from = (seen.top() / row).max(0.0) as usize;
        let to = ((seen.bottom() / row) as usize + 1).min(episodes.len());
        for (index, episode) in episodes.iter().enumerate().take(to).skip(from) {
            let at = origin + vec2(8.0, index as f32 * row);
            let rect = Rect::from_min_size(at, vec2(width - 16.0, EPISODE));
            if let Some(from) = show_episode(ui, cx, view, episode, playing, rect) {
                chosen = Some(Answer::Play(episode.number, from));
            }
        }
    });
    chosen
}

/// Says where to play it from, if it's to be played.
fn show_episode(
    ui: &mut Ui,
    cx: &mut Cx<'_>,
    view: &EntryView,
    episode: &EpisodeView,
    playing: Playing,
    rect: Rect,
) -> Option<From> {
    let theme = Theme::of(ui.ctx());
    let is_current = episode.number == playing.episode;
    let can_be_online = cx.settings.online_stream.enabled;
    let can_play = is_current || episode.file.is_some() || (can_be_online && episode.has_aired);
    let id = ui.scope_id().with(("episode", episode.number));
    let response = ui.interact(rect, id, Sense::click());
    let is_pointed = can_play && response.hovered();
    // What gives it away isn't shown before it's watched, if that's wanted.
    let is_hidden = cx.settings.ui.blur_unwatched && !episode.is_watched && !is_current;
    let number = format!("Episode {}", episode.number);
    let has_name = !is_hidden && !episode.title.is_empty();
    let name = if has_name { &episode.title } else { &number };

    let painter = ui.painter();
    if is_current || is_pointed {
        let strength = if is_current { 0.1 } else { 0.06 };
        painter.rect_filled(rect, 8.0, theme.ink(strength));
    }
    let strength = if can_play { 1.0 } else { 0.4 };
    let is_cut_short = ui.scope(|ui| {
        ui.multiply_opacity(strength);
        let picture = Rect::from_min_size(rect.min + vec2(6.0, 6.0), PICTURE);
        ui.painter().rect_filled(picture, RADIUS, theme.raised);
        let (image, strength) = if is_hidden || episode.image.is_empty() {
            (view.media.banner(), 0.6)
        } else {
            (episode.image.as_str(), 1.0)
        };
        paint_picture(ui, cx.images, image, picture, RADIUS, strength);
        if is_current {
            let painter = ui.painter();
            painter.rect_filled(picture, RADIUS, Color32::from_black_alpha(115));
            Sign::Solid(Icon::Play).paint(painter, picture.center(), 16.0, Color32::WHITE);
        }
        let progress = match () {
            () if is_current => playing.progress,
            () if episode.is_watched => 1.0,
            () => episode.progress,
        };
        paint_progress(ui, picture, progress);

        let is_checked = episode.is_watched && !is_current;
        let left = picture.right() + 12.0;
        let mut right = rect.right() - 6.0;
        if is_checked {
            let at = pos2(right - 12.0, rect.center().y);
            paint_icon(ui.painter(), at, Icon::Check, 16.0, theme.faint);
            right -= 32.0;
        }
        let color = if is_current || is_pointed {
            theme.text
        } else {
            theme.ink(0.85)
        };
        let state = match () {
            () if can_play => "",
            () if episode.has_aired => "Not downloaded",
            () => "Not out yet",
        };
        let length = match episode.runtime {
            0 => String::new(),
            minutes => format!("{minutes}m"),
        };
        let first = match () {
            () if is_current => "Playing",
            () if has_name => &number,
            () => "",
        };
        let mut facts = vec![first, &length, state];
        facts.retain(|fact| !fact.is_empty());
        let middle = pos2(left, rect.center().y);
        paint_words(ui, middle, right - left, name, color, &facts.join(" · "))
    });

    if !can_play {
        return None;
    }
    let mut from = response.clicked().then_some(From::WhereLeft);
    context_menu(&response).show(|ui| from = from.or(episode_menu(ui, episode, is_current)));
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    if is_cut_short.inner {
        response.hint(name);
    }
    from
}

/// How much of it was watched, along the bottom of its picture.
fn paint_progress(ui: &Ui, picture: Rect, progress: f32) {
    if progress <= 0.01 {
        return;
    }
    let line = picture.with_min_y(picture.bottom() - 3.0);
    let round = CornerRadius {
        sw: RADIUS,
        se: RADIUS,
        ..CornerRadius::ZERO
    };
    let painter = ui.painter();
    // The picture's corners are cut off it.
    let clipped = painter.with_clip_rect(painter.clip_rect().intersect(line));
    let paint = |right: f32, color| {
        let clipped = clipped.with_clip_rect(clipped.clip_rect().intersect(line.with_max_x(right)));
        clipped.rect_filled(picture, round, color);
    };
    paint(line.right(), Color32::from_black_alpha(128));
    let accent = Theme::of(ui.ctx()).accent_on_art();
    paint(line.left() + line.width() * progress.min(1.0), accent);
}

/// A name on up to two lines and facts below it, around `middle`. Says whether
/// the name was cut short.
fn paint_words(ui: &Ui, middle: Pos2, width: f32, name: &str, color: Color32, facts: &str) -> bool {
    const LINE: f32 = 17.875;
    const FACTS: f32 = 16.0;
    let painter = ui.painter();
    let format = TextFormat {
        line_height: Some(LINE),
        ..TextFormat::simple(theme::medium(13.0), color)
    };
    let mut job = LayoutJob::single_section(name.to_owned(), format);
    job.wrap = TextWrapping {
        max_width: width,
        max_rows: 2,
        ..TextWrapping::default()
    };
    let name = painter.layout_job(job);
    let faint = Theme::of(ui.ctx()).faint;
    let facts = fit_text(painter, facts, theme::sans(12.0), faint, width, 1);
    let height = name.size().y + 2.0 + FACTS;
    let top = middle - vec2(0.0, height / 2.0);
    let below = top + vec2(0.0, height - (FACTS + facts.size().y) / 2.0);
    let is_cut_short = name.elided;
    painter.galley(top, name, color);
    painter.galley(below, facts, faint);
    is_cut_short
}

fn episode_menu(ui: &mut Ui, episode: &EpisodeView, is_current: bool) -> Option<From> {
    if is_current {
        return menu_item(ui, Icon::SkipBack, "Start over").then_some(From::Beginning);
    }
    let is_begun = episode.resume_at > 0.0;
    let mut from = None;
    if menu_item(ui, Icon::Play, if is_begun { "Resume" } else { "Play" }) {
        from = Some(From::WhereLeft);
    }
    if is_begun && menu_item(ui, Icon::RotateCcw, "Play from the beginning") {
        from = Some(From::Beginning);
    }
    from
}
