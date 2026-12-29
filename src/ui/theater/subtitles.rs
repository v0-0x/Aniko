//! Finding subtitles for the episode that plays, in a dialog over it.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use egui::{Align2, Color32, CursorIcon, Rect, Role, Sense, Ui, WidgetInfo, pos2, vec2};

use super::Theater;
use crate::anilist::MediaId;
use crate::backend::Backend;
use crate::jobs::Fetch;
use crate::subtitles::{self, Found};
use crate::ui::cx::Cx;
use crate::ui::theme::{self, RADIUS, Theme};
use crate::ui::widgets::{
    dialog, dialog_note, dialog_scrolled, dropdown_of, empty, failed, fit_text, focus_line,
    loading, paint_spinner, words,
};

const WIDTH: f32 = 560.0;
const LINE: f32 = 56.0;

pub(super) struct SubtitleFinder {
    id: MediaId,
    episode: i32,
    /// The video's own file, if it's on this computer.
    video: Option<PathBuf>,
    found: Fetch<Vec<Found>>,
    /// The language that's shown.
    language: String,
    /// The one being downloaded, by its place in what was found.
    getting: Option<usize>,
    file: Fetch<PathBuf>,
}

impl SubtitleFinder {
    fn look(&mut self, cx: &Cx<'_>) {
        let (id, episode) = (self.id, self.episode);
        let find = move |b: &Arc<Backend>| subtitles::find(b, id, episode);
        self.found.start(cx.backend.run(find));
    }

    fn get(&mut self, cx: &Cx<'_>, index: usize) {
        let Some(found) = self.found.get().and_then(|all| all.get(index)) else {
            return;
        };
        let (found, video) = (found.clone(), self.video.clone());
        let (id, episode) = (self.id, self.episode);
        let get = move |_: &Arc<Backend>| subtitles::get(&found, video.as_deref(), id, episode);
        self.getting = Some(index);
        self.file = Fetch::default();
        self.file.start(cx.backend.run(get));
    }

    /// Every language there is, with how many subtitles are in it.
    fn languages(&self) -> Vec<(String, String)> {
        let all = self.found.get().map_or(&[][..], Vec::as_slice);
        let mut languages: Vec<&str> = all.iter().map(|f| f.language.as_str()).collect();
        languages.sort_unstable();
        let each = languages.chunk_by(|a, b| a == b);
        each.map(|same| (same[0].to_owned(), format!("{} ({})", same[0], same.len())))
            .collect()
    }

    /// The first of the user's own languages there is, or else English.
    fn choose_language(&mut self, preferred: &str) {
        let languages = self.languages();
        let has = |name: &&str| languages.iter().any(|(language, _)| language == name);
        let own = preferred.split(',').map(crate::player::language_name);
        let chosen = own.chain(["English"]).find(has);
        let first = languages.first().map(|(language, _)| language.as_str());
        self.language = chosen.or(first).unwrap_or_default().to_owned();
    }

    /// Says which one was clicked.
    fn lines(&self, ui: &mut Ui, length: f64) -> Option<usize> {
        let all = self.found.get().map_or(&[][..], Vec::as_slice);
        let mut shown: Vec<_> = all.iter().enumerate().collect();
        shown.retain(|(_, found)| found.language == self.language);
        shown.sort_by(|(_, a), (_, b)| a.better(b, length));
        let mut clicked = None;
        for (index, found) in shown {
            let is_coming = self.getting == Some(index) && self.file.is_loading();
            if line(ui, found, found.fits(length), is_coming) {
                clicked = Some(index);
            }
        }
        clicked
    }
}

impl Theater {
    /// Opens the dialog, for an episode it can look for.
    pub(super) fn find_subtitles(&mut self, cx: &Cx<'_>) {
        let Some(request) = self.request() else {
            return;
        };
        let Some((id, episode)) = request.tracked() else {
            return;
        };
        let video = request
            .is_here()
            .then(|| PathBuf::from(&request.stream.url));
        let mut finder = SubtitleFinder {
            id,
            episode,
            video,
            found: Fetch::default(),
            language: String::new(),
            getting: None,
            file: Fetch::default(),
        };
        finder.look(cx);
        self.finder = Some(finder);
    }

    pub(super) fn show_finder(&mut self, ui: &Ui, cx: &Cx<'_>) {
        let playing = self.request().and_then(|request| request.tracked());
        let length = self.player.as_ref().map_or(0.0, |p| p.state().duration);
        let Some(finder) = &mut self.finder else {
            return;
        };
        // Another episode plays by now.
        if playing != Some((finder.id, finder.episode)) {
            self.finder = None;
            return;
        }
        if finder.found.poll() {
            finder.choose_language(&cx.settings.playback.preferred_sub_lang);
        }
        let mut is_done = false;
        if finder.file.poll()
            && let (Some(file), Some(player)) = (finder.file.get(), &mut self.player)
        {
            player.add_subtitles(file);
            is_done = true;
        }
        let shown = dialog(ui, "find subtitles", "Find subtitles", WIDTH, |ui| {
            finder.show(ui, cx, length);
        });
        if is_done || shown.should_close() {
            self.finder = None;
        }
    }
}

impl SubtitleFinder {
    fn show(&mut self, ui: &mut Ui, cx: &Cx<'_>, length: f64) {
        dialog_note(ui, &where_from(self.episode, self.video.as_deref()));
        if let Some(e) = self.found.error() {
            let (why, is_trying) = (e.to_string(), self.found.is_loading());
            if failed(ui, "Couldn't look for subtitles", &why, is_trying) {
                self.look(cx);
            }
            return;
        }
        let languages = self.languages();
        if languages.is_empty() {
            if self.found.is_loading() {
                loading(ui);
            } else {
                let text = "No release of this episode has any that can be downloaded.";
                empty(ui, None, "No subtitles found", text);
            }
            ui.add_space(56.0);
            return;
        }
        dropdown_of(ui, "language", 200.0, &mut self.language, &languages);
        if let Some(e) = self.file.error() {
            let (why, color) = (e.to_string(), Theme::of(ui.ctx()).text);
            let text = format!("Couldn't download them: {why}");
            words(ui, text, theme::sans(13.0), color, 20.0);
        }
        ui.add_space(4.0);
        let mut clicked = None;
        dialog_scrolled(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            clicked = self.lines(ui, length);
        });
        if let Some(index) = clicked
            && !self.file.is_loading()
        {
            self.get(cx, index);
        }
    }
}

fn where_from(episode: i32, video: Option<&Path>) -> String {
    let kept = if video.is_some() {
        "The ones you pick are saved next to the video."
    } else {
        "The ones you pick are there again next time."
    };
    format!("For episode {episode}, from releases on AnimeTosho. {kept}")
}

/// Subtitles to choose, and the release they're from. Says whether they were
/// clicked.
fn line(ui: &mut Ui, found: &Found, fits: bool, is_coming: bool) -> bool {
    const PADDING: f32 = 12.0;
    let size = vec2(ui.available_width(), LINE);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let name = if !found.name.is_empty() {
        &found.name
    } else if found.is_signs {
        "Signs only"
    } else {
        &found.language
    };
    let about = format!("{name}, {}", found.release);
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &about));
    if !ui.is_rect_visible(rect) {
        return response.clicked();
    }
    let theme = Theme::of(ui.ctx());
    let painter = ui.painter();
    let hover = ui.ctx().animate_bool(response.id, response.hovered());
    painter.rect_filled(rect, RADIUS, theme.ink(0.04 + 0.06 * hover));
    focus_line(painter, &response);
    let mut inner = rect.shrink2(vec2(PADDING, 9.0));
    if is_coming {
        let center = pos2(inner.right() - 8.0, inner.center().y);
        let ring = Rect::from_center_size(center, vec2(16.0, 16.0));
        paint_spinner(painter, ring, theme.text);
        inner.max.x = ring.left() - PADDING;
    } else if fits {
        let (at, font) = (inner.right_center(), theme::medium(12.0));
        let align = Align2::RIGHT_CENTER;
        let text = painter.text(at, align, "Fits this video", font, theme.muted);
        inner.max.x = text.left() - PADDING;
    }
    let paint = |text: &str, font, color: Color32, y| {
        let text = fit_text(painter, text, font, color, inner.width(), 1);
        painter.galley(pos2(inner.left(), y), text, color);
    };
    paint(name, theme::medium(14.0), theme.text, inner.top());
    let release = inner.top() + 21.0;
    paint(&found.release, theme::sans(12.0), theme.muted, release);
    response.on_hover_cursor(CursorIcon::PointingHand).clicked()
}
