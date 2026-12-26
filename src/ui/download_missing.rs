//! Downloading the episodes missing from the library, from where the anime is
//! watched online.

use std::sync::Arc;

use egui::{Context, Rect, Sense, vec2};
use lucide_icons::Icon;

use super::cx::Cx;
use super::dialogs::Dialog;
use super::theme::Theme;
use super::widgets::{Look, button, check_box, choices, dialog, line, muted, name_and_facts};
use crate::anilist::{Media, MediaId};
use crate::backend::{Backend, NoticeKind};
use crate::downloads::{self, QUALITIES, mode_name};
use crate::jobs::Fetch;
use crate::languages::{self, Languages};
use crate::library::Missing;
use crate::online::{self, Online, Via};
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
        let shown = dialog(ui, "download missing", &title, 480.0, |ui| {
            ui.spacing_mut().item_spacing.y = 10.0;
            muted(ui, "To your library, from where you watch it online.");
            let modes = [StreamMode::Sub, StreamMode::Dub];
            let modes = modes.map(|mode| (mode, mode_name(mode)));
            let modes: Vec<_> = modes
                .into_iter()
                .filter(|(mode, _)| languages.has(*mode))
                .collect();
            choices(ui, &mut via.mode, &modes);
            let Missing { gaps, newer } = &self.missing;
            wanted(ui, &mut self.wants_gaps, "Missing in between", gaps);
            wanted(ui, &mut self.wants_newer, "Out since your last one", newer);
            choices(
                ui,
                &mut self.quality,
                &QUALITIES.map(|(q, n)| (q.into(), n)),
            );
            let plan = match (self.found.get(), self.found.error()) {
                (Some(online), _) => {
                    let plan = self.plan(cx, online);
                    explain(ui, &plan);
                    plan
                }
                (None, Some(e)) => {
                    let text = "Choose what it is under Watch online on its page, then try again.";
                    muted(ui, format!("{e} {text}"));
                    Plan::default()
                }
                (None, None) => {
                    ui.spinner();
                    Plan::default()
                }
            };
            line(ui, |ui| {
                let label = format!("Download {}", count(plan.get.len(), "episode"));
                let go = |ui: &mut egui::Ui| {
                    button(ui, Look::Filled, Some(Icon::Download), &label).clicked()
                };
                if ui.add_enabled_ui(!plan.get.is_empty(), go).inner {
                    queue(cx.backend, &self.media, &via, &plan.get, &self.quality);
                    is_done = true;
                }
            });
        });
        if via != before {
            self.find(cx, via);
        }
        !is_done && !shown.should_close()
    }
}

/// Some episodes to download, or not.
fn wanted(ui: &mut egui::Ui, is_on: &mut bool, name: &str, episodes: &[i32]) {
    if episodes.is_empty() {
        return;
    }
    let theme = Theme::of(ui.ctx());
    let size = vec2(ui.available_width(), 40.0);
    let (rect, row) = ui.allocate_exact_size(size, Sense::click());
    let square = Rect::from_center_size(rect.left_center() + vec2(14.0, 0.0), vec2(28.0, 28.0));
    if check_box(ui, square, *is_on, name) || row.clicked() {
        *is_on = !*is_on;
    }
    let text = rect.with_min_x(square.right() + 10.0);
    name_and_facts(ui, text, name, &ranges(episodes), theme.muted);
}

fn explain(ui: &mut egui::Ui, plan: &Plan) {
    if !plan.coming.is_empty() {
        let coming = ranges(&plan.coming);
        muted(ui, format!("Already on their way: {coming}."));
    }
    if !plan.not_there.is_empty() {
        let not_there = ranges(&plan.not_there);
        muted(
            ui,
            format!("Not there: {not_there}. Look for torrents of them."),
        );
    }
}

/// The episodes of an anime that are being downloaded.
pub fn downloading(backend: &Backend, id: MediaId) -> Vec<i32> {
    let downloads = backend.downloads.all();
    let of_it = downloads
        .iter()
        .filter(|d| d.media_id == id && d.status.is_active());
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
