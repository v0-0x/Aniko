//! Which of the programs that Aniko uses are there, looked for again while
//! the settings that say so are open.

use std::time::{Duration, Instant};

use egui::Ui;

use crate::anicli::AniCli;
use crate::jobs::Task;
use crate::programs;
use crate::server::transcode::{self, Programs};
use crate::settings::Settings;
use crate::ui::cx::Cx;

const LOOK_EVERY: Duration = Duration::from_secs(5);

/// What was found.
#[derive(Debug, Default)]
struct Found {
    /// The names of those that are there.
    names: Vec<&'static str>,
    /// The version of ani-cli, as it says itself.
    ani_cli: Option<String>,
}

#[derive(Default)]
pub struct Installed {
    found: Found,
    looked: Option<Instant>,
    looking: Option<Task<Found>>,
    /// Both parts of ffmpeg, with their versions.
    converters: Programs,
    /// Where those were looked for.
    converters_at: Option<(String, String)>,
    asking: Option<Task<Programs>>,
}

impl Installed {
    /// Looks for them, if that was a while ago.
    pub fn look(&mut self, ui: &Ui, cx: &Cx<'_>) {
        if let Some(found) = self.looking.as_ref().and_then(Task::take) {
            self.found = found;
            self.looking = None;
            self.looked = Some(Instant::now());
        }
        let is_old = self.looked.is_none_or(|at| at.elapsed() >= LOOK_EVERY);
        if self.looking.is_none() && is_old {
            self.looking = Some(cx.backend.run(|b| look(&b.settings())));
        }
        ui.ctx().request_repaint_after(LOOK_EVERY);
    }

    pub fn has(&self, name: &str) -> bool {
        self.found.names.contains(&name)
    }

    /// Whether anything is known already.
    pub fn is_known(&self) -> bool {
        self.looked.is_some()
    }

    /// The version of the ani-cli that's here.
    pub fn ani_cli(&self) -> Option<&str> {
        self.found.ani_cli.as_deref()
    }

    /// What converts videos, once it was asked for its version.
    pub fn converters(&mut self, cx: &Cx<'_>) -> Option<&Programs> {
        let settings = &cx.settings.transcode;
        let paths = (settings.ffmpeg_path.clone(), settings.ffprobe_path.clone());
        if self.converters_at.as_ref() != Some(&paths) {
            self.converters_at = Some(paths);
            let settings = settings.clone();
            self.asking = Some(cx.backend.run(move |_| transcode::programs(&settings)));
        }
        if let Some(programs) = self.asking.as_ref().and_then(Task::take) {
            self.converters = programs;
            self.asking = None;
        }
        self.asking.is_none().then_some(&self.converters)
    }
}

fn look(settings: &Settings) -> Found {
    let there = programs::ALL
        .iter()
        .filter(|program| program.is_installed(settings));
    Found {
        names: there.map(|program| program.name).collect(),
        ani_cli: AniCli::version(&settings.ani_cli),
    }
}
