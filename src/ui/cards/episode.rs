//! An anime's episodes, and other videos of it.

use egui::{Align2, Color32, Popup, Rect, Ui, vec2};
use lucide_icons::Icon;

use super::{Frame, INSET};
use crate::anilist::Media;
use crate::library::{Kind, LocalFile};
use crate::player::{Once, Play};
use crate::settings::{PlaybackSettings, Screen};
use crate::shelf::Batch;
use crate::ui::cx::{Cx, Route};
use crate::ui::theme::{self, Theme};
use crate::ui::widgets::{colored_badge, menu_item, menu_label, paint_icon, paint_line};
use crate::util::format::{ago, clock, file_size, ranges};
use crate::views::{EpisodeView, Tag};

/// What was done with an episode's card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EpisodeAction {
    /// The usual way, or another this time.
    Play(Option<Once>),
    /// It and those before it were watched, or it wasn't.
    MarkWatched(bool),
    /// Save it from where it's watched online.
    Download,
    FindTorrent,
    AddToPlaylist,
    /// The same with those after it.
    AddRest,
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

    /// The player it isn't played in usually.
    fn elsewhere(self, settings: &PlaybackSettings) -> &'static str {
        let screen = match self {
            Self::File => settings.screen,
            Self::Online | Self::Missing => settings.stream_screen,
        };
        match screen {
            Screen::Here => "Play in mpv's own window",
            Screen::Mpv => "Play in Sabiko",
        }
    }

    pub fn has(self, episode: &EpisodeView) -> bool {
        match self {
            Self::File => episode.file.is_some(),
            Self::Online | Self::Missing => episode.has_aired,
        }
    }
}

/// One of an anime's `episodes`, faint when there's nothing to play.
pub fn episode_card(
    ui: &mut Ui,
    cx: &mut Cx<'_>,
    media: &Media,
    episodes: &[EpisodeView],
    index: usize,
    offer: Offer,
    rect: Rect,
) -> Option<EpisodeAction> {
    let episode = &episodes[index];
    let can_play = offer.has(episode);
    let is_hidden = cx.settings.ui.blur_unwatched && !episode.is_watched;
    let is_movie = media.is_movie();
    let title = match (is_movie, is_hidden) {
        (true, _) => cx.title(media),
        (_, true) => "",
        _ => &episode.title,
    };
    let label = format!("Episode {} {title}", episode.number);
    let frame = Frame::new(ui, rect, ("episode", episode.number), &label);
    let image = if is_hidden { "" } else { &episode.image };
    let strength = match (can_play, episode.is_watched) {
        (false, _) => 0.4,
        (true, true) => 0.7 + 0.3 * frame.lift,
        (true, false) => 1.0,
    };
    frame.paint_picture(ui, cx, image, strength);
    if image.is_empty() {
        let center = frame.picture.center();
        let number = episode.number.to_string();
        let (font, color) = (theme::bold(28.0), Theme::of(ui.ctx()).ink(0.15));
        ui.painter()
            .text(center, Align2::CENTER_CENTER, number, font, color);
    }
    paint_tag(ui, &frame, episode.tag);
    frame.paint_progress(ui, episode.progress);
    if can_play {
        frame.paint_play_mark(ui);
    }
    let number = (!is_movie).then_some(episode.number);
    words(ui, &frame, number, title, episode, can_play);

    let (mark, symbol) = if episode.is_watched {
        ("Mark as unwatched", Icon::CheckCheck)
    } else {
        ("Mark as watched", Icon::Check)
    };
    let mark_watched = EpisodeAction::MarkWatched(!episode.is_watched);
    let get = offer.download().filter(|_| episode.has_aired);
    let can_mark = episode.has_aired || episode.file.is_some();
    let mut action = None;
    if can_mark
        && let Some(button) = frame.corner_button(ui, 1, symbol, mark)
        && button.clicked()
    {
        action = Some(mark_watched);
    } else if let Some((get, symbol, label)) = get
        && let Some(button) = frame.corner_button(ui, 2, symbol, label)
        && button.clicked()
    {
        action = Some(get);
    } else if frame.response.clicked() && can_play {
        action = Some(EpisodeAction::Play(None));
    }
    let has_rest = can_play && episodes[index + 1..].iter().any(|e| offer.has(e));
    frame.menu(ui, |ui| {
        if offer == Offer::File
            && let Some(file) = &episode.file
        {
            ui.set_max_width(320.0);
            menu_label(ui, &file.name());
        }
        if can_play {
            play_items(ui, cx, episode.resume_at, offer, &mut action);
        }
        if let Some((get, symbol, label)) = get
            && menu_item(ui, symbol, label)
        {
            action = Some(get);
        }
        if can_play && menu_item(ui, Icon::ListPlus, "Add to playlist…") {
            action = Some(EpisodeAction::AddToPlaylist);
        }
        if has_rest && menu_item(ui, Icon::ListEnd, "Add it and those after it…") {
            action = Some(EpisodeAction::AddRest);
        }
        let mark = match episode.is_watched {
            true => mark,
            false if episode.number > 1 => "Mark as watched, and those before it",
            false => mark,
        };
        if can_mark && menu_item(ui, symbol, mark) {
            action = Some(mark_watched);
        }
    });
    if !is_hidden && !episode.summary.is_empty() {
        frame.response.on_hover_text(&episode.summary);
    }
    action
}

/// The ways to play it.
fn play_items(
    ui: &mut Ui,
    cx: &Cx<'_>,
    resume_at: f64,
    offer: Offer,
    action: &mut Option<EpisodeAction>,
) {
    let usual = match offer {
        Offer::Missing => "Watch online",
        _ if resume_at > 0.0 => "Resume",
        _ => "Play",
    };
    if menu_item(ui, Icon::Play, usual) {
        *action = Some(EpisodeAction::Play(None));
    }
    if resume_at > 0.0 && menu_item(ui, Icon::RotateCcw, "Play from the beginning") {
        *action = Some(EpisodeAction::Play(Some(Once::FromStart)));
    }
    let elsewhere = offer.elsewhere(&cx.settings.playback);
    if menu_item(ui, Icon::MonitorPlay, elsewhere) {
        *action = Some(EpisodeAction::Play(Some(Once::Elsewhere)));
    }
}

/// That an episode can be skipped, on its picture.
fn paint_tag(ui: &Ui, frame: &Frame, tag: Option<Tag>) {
    const AMBER: Color32 = Color32::from_rgb(0xfb, 0xbf, 0x24);
    const SKY: Color32 = Color32::from_rgb(0x7d, 0xd3, 0xfc);
    let (text, ground) = match tag {
        Some(Tag::Filler) => ("Filler", AMBER),
        Some(Tag::Recap) => ("Recap", SKY),
        None => return,
    };
    let at = frame.picture.left_top() + vec2(INSET, INSET);
    let (painter, corner) = (ui.painter(), Align2::LEFT_TOP);
    colored_badge(painter, corner, at, None, text, ground, Color32::BLACK);
}

/// The number, title and facts below an episode's picture.
fn words(
    ui: &Ui,
    frame: &Frame,
    number: Option<i32>,
    title: &str,
    episode: &EpisodeView,
    can_play: bool,
) {
    let theme = Theme::of(ui.ctx());
    let painter = ui.painter();
    let rect = frame.response.rect;
    let mut at = frame.below();
    if episode.is_watched {
        let center = at + vec2(7.0, 8.0);
        paint_icon(painter, center, Icon::Check, 14.0, theme.good());
        at.x += 19.0;
    }
    let font = theme::medium(13.5);
    if let Some(number) = number {
        let number = format!("Ep {number}");
        let shown = paint_line(painter, at, &number, font.clone(), theme.muted, 80.0);
        at.x = shown.right() + 6.0;
    }
    let color = if can_play { theme.text } else { theme.muted };
    paint_line(painter, at, title, font, color, rect.right() - at.x);
    let at = frame.below() + vec2(0.0, 20.0);
    let (font, width) = (theme::sans(12.0), rect.width());
    paint_line(painter, at, &facts(episode), font, theme.muted, width);
}

/// Length, air date, the file's size and quality, and where it was left, on
/// one line.
fn facts(episode: &EpisodeView) -> String {
    let runtime = match episode.runtime {
        0 => String::new(),
        minutes => format!("{minutes}m"),
    };
    let mut facts = vec![runtime, episode.air_date.clone()];
    if let Some(file) = &episode.file {
        facts.push(file_size(file.size));
        facts.push(file.parsed.resolution.clone());
        facts.extend(file.host.iter().map(|host| host.name.clone()));
    } else if !episode.has_aired {
        facts.push("Not aired".to_owned());
    }
    if episode.resume_at > 0.0 {
        facts.push(format!("at {}", clock(episode.resume_at)));
    }
    facts.retain(|fact| !fact.is_empty());
    facts.join(" · ")
}

/// A special, or an opening or the like, next to an anime's episodes.
pub fn extra_card(ui: &mut Ui, cx: &mut Cx<'_>, media: &Media, file: &LocalFile, rect: Rect) {
    let name = file.name();
    let frame = Frame::new(ui, rect, &file.path, &name);
    frame.paint_picture(ui, cx, media.banner(), 0.8 + 0.2 * frame.lift);
    frame.paint_play_mark(ui);
    let title = match file.parsed.episode_title.as_str() {
        "" => &name,
        title => title,
    };
    let kind = match file.kind {
        Kind::Main => "No number",
        Kind::Special => "Special",
        Kind::Extra => "Opening, ending or other extra",
    };
    let size = file_size(file.size);
    let facts = [kind, &size, &file.parsed.resolution];
    let facts = facts.into_iter().filter(|fact| !fact.is_empty());
    let facts = facts.collect::<Vec<_>>().join(" · ");
    two_lines(ui, &frame, title, &facts);

    let mut action = frame
        .response
        .clicked()
        .then_some(EpisodeAction::Play(None));
    frame.menu(ui, |ui| {
        ui.set_max_width(320.0);
        menu_label(ui, &name);
        play_items(ui, cx, 0.0, Offer::File, &mut action);
    });
    if let Some(EpisodeAction::Play(once)) = action {
        cx.play_once(Play::File(file.path.clone()), once);
    }
}

/// Episodes that came to the library on the same day.
pub fn batch_card(ui: &mut Ui, cx: &mut Cx<'_>, batch: &Batch, rect: Rect) {
    let media = &batch.media;
    let title = cx.title(media).to_owned();
    let frame = Frame::new(ui, rect, (media.id, batch.added), &title);
    let strength = if batch.is_watched { 0.7 } else { 1.0 };
    frame.paint_picture(ui, cx, media.banner(), strength);
    frame.paint_play_mark(ui);
    let episodes = match batch.episodes.as_slice() {
        _ if media.is_movie() => "Movie".to_owned(),
        [episode] => format!("Episode {episode}"),
        many => format!("Episodes {}", ranges(many)),
    };
    let facts = format!("{episodes} · added {}", ago(batch.added));
    two_lines(ui, &frame, &title, &facts);

    let info = frame.corner_button(ui, 0, Icon::Info, "Anime page");
    let mut plays = frame.response.clicked();
    let mut opens = info.is_some_and(|button| button.clicked());
    Popup::context_menu(&frame.response).show(|ui| {
        plays |= menu_item(ui, Icon::Play, "Play");
        opens |= menu_item(ui, Icon::Info, "Anime page");
    });
    if opens {
        cx.open(Route::Anime(media.id));
    } else if plays {
        cx.play(Play::File(batch.play.path.clone()));
    }
}

fn two_lines(ui: &Ui, frame: &Frame, title: &str, facts: &str) {
    let theme = Theme::of(ui.ctx());
    let (painter, width) = (ui.painter(), frame.response.rect.width());
    let at = frame.below();
    paint_line(painter, at, title, theme::medium(13.5), theme.text, width);
    let at = at + vec2(0.0, 20.0);
    paint_line(painter, at, facts, theme::sans(12.0), theme.muted, width);
}
