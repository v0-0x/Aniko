//! Downloading the episodes missing from the library, from where the anime is
//! watched online.

use std::sync::Arc;

use egui::{Color32, Context, CursorIcon, Rect, Role, Sense, StrokeKind, Vec2};
use egui::{WidgetInfo, pos2, vec2};
use lucide_icons::Icon;

use super::cx::Cx;
use super::dialogs::Dialog;
use super::theme::{self, Theme};
use super::widgets::{
    Hint, Look, button, check_box, dialog, dialog_buttons, dialog_note, dialog_scrolled,
    dropdown_of, labeled, paint_in_line, paint_waiting, paragraph,
};
use crate::anilist::{Media, MediaId};
use crate::backend::{Backend, NoticeKind};
use crate::downloads::{self, QUALITIES};
use crate::jobs::Fetch;
use crate::languages::{self, Languages};
use crate::library::Missing;
use crate::online::{self, ANI_CLI, Online, Via};
use crate::settings::StreamMode;
use crate::util::format::{count, ranges};

pub struct DownloadMissing {
    media: Arc<Media>,
    missing: Missing,
    wants_gaps: bool,
    wants_newer: bool,
    quality: String,
    /// Once it's shown.
    via: Option<Via>,
    found: Fetch<Online>,
    languages: Fetch<Languages>,
}

/// What would happen to each episode that's wanted.
#[derive(Default)]
struct Plan {
    get: Vec<i32>,
    /// Those on their way already.
    coming: Vec<i32>,
    not_there: Vec<i32>,
}

impl DownloadMissing {
    pub fn new(media: Arc<Media>, missing: Missing) -> Self {
        Self {
            media,
            missing,
            wants_gaps: true,
            wants_newer: true,
            quality: "best".to_owned(),
            via: None,
            found: Fetch::default(),
            languages: Fetch::default(),
        }
    }

    fn find(&mut self, cx: &Cx<'_>, via: Via) {
        let media = Arc::clone(&self.media);
        self.via = Some(via.clone());
        self.found = Fetch::default();
        let find = move |b: &Arc<Backend>| online::find(b, &media, via, false);
        self.found.start(cx.backend.run(find));
    }

    fn start(&mut self, cx: &Cx<'_>) -> Via {
        let via = online::via_for(cx.backend, self.media.id);
        self.find(cx, via.clone());
        let (media, provider) = (Arc::clone(&self.media), via.provider.clone());
        let ask = move |b: &Arc<Backend>| Ok(languages::of(b, &media, &provider, false));
        self.languages.start(cx.backend.run(ask));
        via
    }

    fn plan(&self, cx: &Cx<'_>, online: &Online) -> Plan {
        let missing = &self.missing;
        let gaps = missing.gaps.iter().filter(|_| self.wants_gaps);
        let newer = missing.newer.iter().filter(|_| self.wants_newer);
        let coming = downloading(cx.backend, self.media.id);
        let mut plan = Plan::default();
        for number in gaps.chain(newer) {
            let is_it = |n: f64| n == f64::from(*number);
            if coming.contains(number) {
                plan.coming.push(*number);
            } else if online.episodes.iter().any(|e| is_it(e.number)) {
                plan.get.push(*number);
            } else {
                plan.not_there.push(*number);
            }
        }
        plan
    }
}

impl Dialog for DownloadMissing {
    fn show(&mut self, ui: &Context, cx: &mut Cx<'_>) -> bool {
        self.found.poll();
        self.languages.poll();
        let before = match &self.via {
            Some(via) => via.clone(),
            None => self.start(cx),
        };
        let mut via = before.clone();
        let languages = self.languages.get().copied().unwrap_or(Languages::BOTH);
        if !languages.has(via.mode) {
            via.mode = via.mode.other();
        }
        let mut is_done = false;
        let title = format!("Download {}", cx.title(&self.media));
        let shown = dialog(ui, "download missing", &title, 512.0, |ui| {
            let (with, who) = match via.provider.as_str() {
                ANI_CLI => (" with ani-cli", "ani-cli"),
                _ => ("", "The provider"),
            };
            dialog_note(ui, &format!("Saved to your library folder{with}."));
            let mut plan = Plan::default();
            dialog_scrolled(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 20.0;
                labeled(ui, "Version", "", |ui| {
                    versions(ui, &mut via, languages);
                });
                labeled(ui, "Episodes", "", |ui| {
                    ui.spacing_mut().item_spacing.y = 8.0;
                    let Missing { gaps, newer } = &self.missing;
                    let missing = match gaps.len() {
                        1 => "Missing episode",
                        _ => "Missing episodes",
                    };
                    wanted(ui, &mut self.wants_gaps, missing, gaps);
                    let name = "Aired since your last one";
                    wanted(ui, &mut self.wants_newer, name, newer);
                });
                let qualities = QUALITIES.map(|(quality, name)| (quality.to_owned(), name));
                let width = ui.available_width();
                labeled(ui, "Quality", "", |ui| {
                    dropdown_of(ui, "quality", width, &mut self.quality, &qualities)
                });
                match (self.found.get(), self.found.error()) {
                    (Some(online), _) => {
                        plan = self.plan(cx, online);
                        let has_sub = languages.has(StreamMode::Sub);
                        plan.explain(ui, who, via.mode, has_sub);
                    }
                    (None, Some(e)) => {
                        let how = adverb(via.mode);
                        let text = format!(
                            "{who} couldn't list this anime {how}: {e} Match it by hand under Watch online on its page, then try again."
                        );
                        let color = Theme::of(ui.ctx()).warning_link();
                        paragraph(ui, &text, theme::sans(13.0), color, 21.0, usize::MAX);
                    }
                    (None, None) => {
                        let size = vec2(width * 2.0 / 3.0, 20.0);
                        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                        paint_waiting(ui, rect, theme::RADIUS);
                    }
                }
            });
            dialog_buttons(ui, |ui| {
                let language = via.mode.as_str();
                let label = match plan.get.len() {
                    0 => "Download".to_owned(),
                    n => format!("Download {} ({language})", count(n, "episode")),
                };
                let go = |ui: &mut egui::Ui| {
                    button(ui, Look::Filled, Some(Icon::Download), &label).clicked()
                };
                if ui.add_enabled_ui(!plan.get.is_empty(), go).inner {
                    queue(cx.backend, &self.media, &via, &plan.get, &self.quality);
                    is_done = true;
                }
                is_done |= button(ui, Look::Quiet, None, "Cancel").clicked();
            });
        });
        if via != before {
            self.find(cx, via);
        }
        !is_done && !shown.should_close()
    }
}

impl Plan {
    /// Says it in words.
    fn explain(&self, ui: &mut egui::Ui, who: &str, mode: StreamMode, has_sub: bool) {
        let theme = Theme::of(ui.ctx());
        let how = match mode {
            StreamMode::Sub => "with subtitles",
            StreamMode::Dub => "dubbed",
        };
        let mut lines: Vec<(String, Color32)> = Vec::new();
        if !self.get.is_empty() {
            let text = format!("{} will be downloaded {how}.", ranges(&self.get));
            lines.push((text, theme.muted));
        }
        if !self.coming.is_empty() {
            let text = format!("Already downloading: {}.", ranges(&self.coming));
            lines.push((text, theme.muted));
        }
        if !self.not_there.is_empty() {
            let instead = match mode {
                StreamMode::Dub if has_sub => "Sub, or torrents",
                _ => "torrents",
            };
            let (missing, how) = (ranges(&self.not_there), adverb(mode));
            let text = format!("{who} doesn't have {missing} {how}: try {instead}.");
            lines.push((text, theme.warning_link()));
        }
        if lines.is_empty() {
            let text = "Pick which episodes to download.".to_owned();
            lines.push((text, theme.muted));
        }
        ui.spacing_mut().item_spacing.y = 4.0;
        for (text, color) in lines {
            paragraph(ui, &text, theme::sans(13.0), color, 21.0, usize::MAX);
        }
    }
}

/// How it's watched, as in "episode 3 dubbed".
fn adverb(mode: StreamMode) -> &'static str {
    match mode {
        StreamMode::Sub => "subbed",
        StreamMode::Dub => "dubbed",
    }
}

/// Subtitled or dubbed, next to each other on a ground of their own. One
/// that isn't there can't be chosen.
fn versions(ui: &mut egui::Ui, via: &mut Via, languages: Languages) {
    const PADDING: f32 = 16.0;
    let theme = Theme::of(ui.ctx());
    let words = [(StreamMode::Sub, "Sub"), (StreamMode::Dub, "Dub")].map(|(mode, name)| {
        let font = theme::medium(13.0);
        let painter = ui.painter();
        let words = painter.layout_no_wrap(name.to_owned(), font, Color32::PLACEHOLDER);
        (mode, name, words)
    });
    let width = words.iter().map(|(_, _, w)| w.size().x + 2.0 * PADDING);
    let size = vec2(width.sum::<f32>() + 4.0, 36.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect_filled(rect, 8.0, theme.ink(0.04));
    let mut left = rect.left() + 2.0;
    for (mode, name, words) in words {
        let size = vec2(words.size().x + 2.0 * PADDING, 32.0);
        let space = Rect::from_min_size(pos2(left, rect.top() + 2.0), size);
        left = space.right();
        let is_there = languages.has(mode);
        let is_on = via.mode == mode;
        let mut choice = ui.interact(space, ui.scope_id().with(name), Sense::click());
        choice.widget_info(|| WidgetInfo::selected(Role::Button, is_there, is_on, name));
        let painter = ui.painter();
        if is_on {
            painter.rect_filled(space, theme::RADIUS, theme.ink(0.1));
        }
        let color = match is_there {
            false => theme.muted.gamma_multiply(0.4),
            true if is_on || choice.hovered() => theme.text,
            true => theme.muted,
        };
        let at = space.center() - words.size() / 2.0;
        painter.galley(at, words, color);
        if is_there {
            choice = choice.on_hover_cursor(CursorIcon::PointingHand);
        } else {
            let other = match mode {
                StreamMode::Sub => "dubbed",
                StreamMode::Dub => "with subtitles",
            };
            choice = choice.hint(format!("It's only there {other}"));
        }
        if is_there && choice.clicked() {
            via.mode = mode;
        }
    }
}

/// Some episodes to download, or not.
fn wanted(ui: &mut egui::Ui, is_on: &mut bool, name: &str, episodes: &[i32]) {
    if episodes.is_empty() {
        return;
    }
    let theme = Theme::of(ui.ctx());
    let size = vec2(ui.available_width(), 58.0);
    let (rect, row) = ui.allocate_exact_size(size, Sense::click());
    let (line, ground) = match (*is_on, row.hovered()) {
        (true, _) => (theme.ink(0.15), theme.ink(0.05)),
        (false, true) => (theme.thin, theme.ink(0.03)),
        (false, false) => (theme.thin, Color32::TRANSPARENT),
    };
    let painter = ui.painter();
    painter.rect(rect, 8.0, ground, (1.0, line), StrokeKind::Inside);
    let at = pos2(rect.left() + 41.0, rect.top() + 11.0);
    let (width, font) = (rect.right() - 13.0 - at.x, theme::medium(14.0));
    paint_in_line(painter, at, 20.0, name, font, theme.text, width);
    let (at, font) = (at + vec2(0.0, 20.0), theme::sans(12.0));
    let which = ranges(episodes);
    paint_in_line(painter, at, 16.0, &which, font, theme.muted, width);
    let center = rect.left_center() + vec2(21.0, 0.0);
    let square = Rect::from_center_size(center, Vec2::splat(28.0));
    let row = row.on_hover_cursor(CursorIcon::PointingHand);
    if check_box(ui, square, *is_on, name) || row.clicked() {
        *is_on = !*is_on;
    }
}

/// The episodes of an anime that are being downloaded.
pub fn downloading(backend: &Backend, id: MediaId) -> Vec<i32> {
    let downloads = backend.downloads.all();
    let of_it = downloads
        .iter()
        .filter(|d| d.media_id == id && !d.status.is_finished());
    of_it.map(|d| d.episode).collect()
}

/// Puts episodes in the queue, and says so or why not.
pub fn queue(backend: &Backend, media: &Media, via: &Via, episodes: &[i32], quality: &str) {
    match downloads::queue(backend, media, via, episodes, quality) {
        Ok(()) => {
            let text = format!("Downloading {}", count(episodes.len(), "episode"));
            backend.notify(NoticeKind::Success, text);
        }
        Err(e) => backend.notify(NoticeKind::Error, e.0),
    }
}
