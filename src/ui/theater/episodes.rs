//! The anime's other episodes, beside the video.

use std::sync::Arc;

use egui::{
    Color32, CursorIcon, Frame, Margin, Rect, RichText, ScrollArea, Sense, Ui, UiBuilder, pos2,
    vec2,
};
use lucide_icons::Icon;

use super::Theater;
use crate::anilist::Media;
use crate::backend::Backend;
use crate::episodes;
use crate::jobs::Task;
use crate::player::Play;
use crate::ui::cx::Cx;
use crate::ui::theme::{self, Theme};
use crate::ui::widgets::{
    Look, button, context_menu, icon_button, menu_item, paint_icon, paint_line, paint_picture,
    progress_line, video_button,
};
use crate::views::{self, EntryView, EpisodeView};

const WIDTH: f32 = 420.0;
const ROW: f32 = 76.0;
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

    pub(super) fn episodes_button(&mut self, ui: &mut Ui, cx: &Cx<'_>) {
        if self.has_episodes() && video_button(ui, Icon::List, 20.0, "Episodes (e)").clicked() {
            self.toggle_episodes(cx);
        }
    }

    pub(super) fn toggle_episodes(&mut self, cx: &Cx<'_>) {
        if self.episodes.take().is_some() || !self.has_episodes() {
            return;
        }
        if let Some(media) = self.request().and_then(|r| r.media.clone()) {
            self.episodes = Some(EpisodesPanel::open(cx.backend, media));
        }
    }

    pub(super) fn show_episodes(&mut self, ui: &mut Ui, screen: Rect, cx: &mut Cx<'_>) {
        let Some(mut panel) = self.episodes.take() else {
            return;
        };
        let current = self.request().map_or(0, |r| r.episode);
        panel.update(cx.backend);
        let behind = ui.interact(screen, ui.scope_id().with("beside"), Sense::click());
        if behind.clicked() {
            return;
        }
        let height = (screen.height() - 190.0).min(620.0);
        let corner = pos2(screen.right() - 24.0, screen.bottom() - 96.0);
        let rect = Rect::from_min_max(corner - vec2(WIDTH, height), corner);
        ui.interact(rect, ui.scope_id().with("episodes"), Sense::click());
        let theme = Theme::of(ui.ctx());
        ui.painter().rect_filled(rect, theme::RADIUS, theme.surface);
        let mut chosen = None;
        let mut stays = true;
        let frame = Frame::new().inner_margin(Margin::same(14));
        ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
            frame.show(ui, |ui| {
                stays = head(ui, &panel);
                if let Some(view) = &panel.view {
                    chosen = list(ui, cx, view, current, &mut panel.range, panel.is_scrolled);
                    panel.is_scrolled = true;
                }
            });
        });
        match chosen {
            Some((episode, from)) if episode == current => {
                if matches!(from, From::Beginning) {
                    self.start_over();
                }
            }
            Some((episode, from)) => {
                let play = self.request().map(|r| r.other(panel.media.id, episode));
                if let Some(play) = play {
                    let from = matches!(from, From::Beginning).then_some(0.0);
                    let play = here_or_online(cx.backend, play);
                    return self.start(ui.ctx(), cx.backend, play, from);
                }
            }
            None => {}
        }
        if stays {
            self.episodes = Some(panel);
        }
    }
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

/// Says whether the panel stays open.
fn head(ui: &mut Ui, panel: &EpisodesPanel) -> bool {
    let theme = Theme::of(ui.ctx());
    let mut stays = true;
    ui.horizontal(|ui| {
        let title = RichText::new("Episodes").font(theme::bold(16.0));
        ui.label(title.color(theme.text));
        if let Some(view) = &panel.view {
            let number = view.episodes.len().to_string();
            ui.label(RichText::new(number).size(13.0).color(theme.faint));
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            stays = !icon_button(ui, Icon::X, "Close (e)").clicked();
        });
    });
    stays
}

fn list(
    ui: &mut Ui,
    cx: &mut Cx<'_>,
    view: &EntryView,
    current: i32,
    range: &mut Option<usize>,
    is_scrolled: bool,
) -> Option<(i32, From)> {
    let at = view.episodes.iter().position(|e| e.number == current);
    let at = at.unwrap_or_default();
    let shown = range.unwrap_or(at / AT_ONCE);
    let ranges = view.episodes.len().div_ceil(AT_ONCE);
    if ranges > 1 {
        let row = ScrollArea::horizontal().id_salt("ranges");
        row.show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for index in 0..ranges {
                    let first = index * AT_ONCE + 1;
                    let last = ((index + 1) * AT_ONCE).min(view.episodes.len());
                    let look = if index == shown {
                        Look::Chosen
                    } else {
                        Look::Word
                    };
                    if button(ui, look, None, &format!("{first}–{last}")).clicked() {
                        *range = Some(index);
                    }
                }
            });
        });
    }
    let first = shown * AT_ONCE;
    let episodes = view.episodes.iter().skip(first).take(AT_ONCE);
    let episodes: Vec<_> = episodes.collect();
    let can_be_online = cx.settings.online_stream.enabled;
    let mut area = ScrollArea::vertical()
        .id_salt(("episodes", shown))
        .auto_shrink(false);
    if !is_scrolled {
        // The one before the current one is seen too.
        let row = (at % AT_ONCE).saturating_sub(1);
        area = area.vertical_scroll_offset(row as f32 * ROW);
    }
    let mut chosen = None;
    ui.spacing_mut().item_spacing.y = 0.0;
    area.show_rows(ui, ROW, episodes.len(), |ui, rows| {
        for episode in &episodes[rows] {
            let from = row(ui, cx, episode, episode.number == current, can_be_online);
            if let Some(from) = from {
                chosen = Some((episode.number, from));
            }
        }
    });
    chosen
}

/// Says where to play it from, if it's to be played.
fn row(
    ui: &mut Ui,
    cx: &mut Cx<'_>,
    episode: &EpisodeView,
    is_current: bool,
    can_be_online: bool,
) -> Option<From> {
    let theme = Theme::of(ui.ctx());
    let can_play = episode.file.is_some() || (can_be_online && episode.has_aired);
    let size = vec2(ui.available_width(), ROW);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let is_hidden = cx.settings.ui.blur_unwatched && !episode.is_watched && !is_current;
    let name = if is_hidden { "" } else { &episode.title };
    let number = format!("Episode {}", episode.number);
    let name = if name.is_empty() { &number } else { name };
    let painter = ui.painter();
    if is_current || (can_play && response.hovered()) {
        let strength = if is_current { 0.1 } else { 0.06 };
        painter.rect_filled(rect, theme::RADIUS, theme.ink(strength));
    }
    let picture = Rect::from_min_size(rect.min + vec2(6.0, (ROW - PICTURE.y) / 2.0), PICTURE);
    painter.rect_filled(picture, theme::RADIUS, theme.ink(0.06));
    let strength = if can_play { 1.0 } else { 0.35 };
    if !is_hidden {
        let image = &episode.image;
        paint_picture(ui, cx.images, image, picture, theme::RADIUS, strength);
    }
    if is_current {
        let dim = Color32::from_black_alpha(110);
        painter.rect_filled(picture, theme::RADIUS, dim);
        paint_icon(
            painter,
            picture.center(),
            Icon::AudioLines,
            22.0,
            Color32::WHITE,
        );
    }
    if episode.progress > 0.0 && !is_current {
        let line = picture.with_min_y(picture.bottom() - 3.0);
        progress_line(painter, line, episode.progress);
    }

    let color = if can_play { theme.text } else { theme.faint };
    let mut width = rect.right() - picture.right() - 26.0;
    if episode.is_watched {
        let at = pos2(rect.right() - 16.0, rect.center().y);
        paint_icon(painter, at, Icon::Check, 15.0, theme.good());
        width -= 18.0;
    }
    let at = picture.right_top() + vec2(12.0, 11.0);
    paint_line(painter, at, name, theme::medium(14.0), color, width);
    let state = match () {
        () if is_current => "Playing",
        () if !episode.has_aired => "Not out yet",
        () if !can_play => "Not downloaded",
        () => "",
    };
    let length = match episode.runtime {
        0 => String::new(),
        minutes => format!("{minutes}m"),
    };
    let mut facts = vec![state, number.as_str(), length.as_str()];
    if name == number {
        facts.remove(1);
    }
    facts.retain(|fact| !fact.is_empty());
    let facts = facts.join(" · ");
    let at = at + vec2(0.0, 21.0);
    paint_line(painter, at, &facts, theme::sans(12.5), theme.muted, width);

    if !can_play {
        return None;
    }
    let mut from = response.clicked().then_some(From::WhereLeft);
    context_menu(&response).show(|ui| {
        if is_current {
            if menu_item(ui, Icon::SkipBack, "Start over") {
                from = Some(From::Beginning);
            }
            return;
        }
        let is_begun = episode.progress > 0.0;
        if menu_item(ui, Icon::Play, if is_begun { "Resume" } else { "Play" }) {
            from = Some(From::WhereLeft);
        }
        if is_begun && menu_item(ui, Icon::SkipBack, "Play from the beginning") {
            from = Some(From::Beginning);
        }
    });
    response.on_hover_cursor(CursorIcon::PointingHand);
    from
}
