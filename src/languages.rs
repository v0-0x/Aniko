//! Watching anime subtitled or dubbed: which of the two there is, and which
//! the user wants.

use std::sync::Arc;
use std::thread;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::anilist::{Media, MediaId};
use crate::backend::Backend;
use crate::online::{self, ANI_CLI, Via};
use crate::settings::StreamMode;
use crate::util::Result;

const KEEP: Duration = Duration::from_secs(6 * 3600);

/// The languages a provider has an anime in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Languages {
    pub sub: bool,
    pub dub: bool,
}

impl Languages {
    pub const BOTH: Self = Self {
        sub: true,
        dub: true,
    };

    pub fn has(self, mode: StreamMode) -> bool {
        match mode {
            StreamMode::Sub => self.sub,
            StreamMode::Dub => self.dub,
        }
    }
}

/// Watches an anime in this language from now on, and also those no language
/// was ever chosen for.
pub fn choose(backend: &Arc<Backend>, id: MediaId, mode: StreamMode) -> Result<()> {
    backend.tracks.save_stream_mode(id, mode)?;
    let settings = backend.settings();
    if settings.ani_cli.default_mode != mode {
        let mut settings = (*settings).clone();
        settings.ani_cli.default_mode = mode;
        backend.save_settings(settings);
    }
    Ok(())
}

/// Asks a provider which languages it has an anime in. One it can't be asked
/// about counts as there. So do both when neither is found: the anime may
/// have to be chosen by hand first.
pub fn of(backend: &Backend, media: &Media, provider: &str, refresh: bool) -> Languages {
    if !online::supports_dub(backend, provider) {
        return Languages {
            sub: true,
            dub: false,
        };
    }
    let key = format!("languages:{provider}:{}", media.id);
    if !refresh && let Some(known) = backend.db.cached(&key) {
        return known;
    }
    let ask = |mode| {
        let via = Via {
            provider: provider.to_owned(),
            mode,
        };
        is_there(backend, media, via)
    };
    let (sub, dub) = thread::scope(|scope| {
        let sub = scope.spawn(|| ask(StreamMode::Sub));
        let dub = ask(StreamMode::Dub);
        (sub.join().ok().flatten(), dub)
    });
    let found = match (sub, dub) {
        (Some(false), Some(false)) => Languages::BOTH,
        _ => Languages {
            sub: sub != Some(false),
            dub: dub != Some(false),
        },
    };
    if sub.is_some() && dub.is_some() {
        backend.db.cache(&key, &found, KEEP);
    }
    found
}

/// `None` when it can't be told.
fn is_there(backend: &Backend, media: &Media, via: Via) -> Option<bool> {
    let found = online::find(backend, media, via.clone(), false).ok()?;
    let Some(first) = found.episodes.first().filter(|_| !found.is_unsure) else {
        return Some(false);
    };
    if via.provider != ANI_CLI {
        return Some(true);
    }
    // ani-cli lists the same episodes in both languages: only a stream tells.
    online::is_on_ani_cli(backend, media, first, via.mode).ok()
}
