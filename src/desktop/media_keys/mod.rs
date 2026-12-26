//! What's playing, for the desktop: its media keys, its lock screen and
//! other remotes.

#[cfg_attr(target_os = "linux", path = "linux.rs")]
#[cfg_attr(target_os = "macos", path = "macos.rs")]
#[cfg_attr(windows, path = "windows.rs")]
mod system;

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use serde_json::json;
use system::Remote;

use super::{Request, Window};
use crate::backend::Backend;
use crate::player::outside::{Now, Outside};
use crate::settings::TitleLanguage;

/// A position this far from where it'd be by itself, in seconds, was jumped
/// to.
const JUMP: f64 = 2.0;

/// What's asked of the video that plays.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Order {
    Pause(bool),
    #[cfg_attr(windows, expect(dead_code, reason = "Windows never asks for it"))]
    TogglePause,
    Stop,
    Next,
    Previous,
    /// In seconds.
    SeekBy(f64),
    SeekTo(f64),
    /// In percent.
    #[cfg_attr(
        not(target_os = "linux"),
        expect(dead_code, reason = "only Linux asks for it")
    )]
    SetVolume(f64),
    SetSpeed(f64),
}

/// What plays, and how.
#[derive(Debug, Clone)]
pub struct OnAir {
    pub now: Now,
    /// In percent.
    pub volume: f64,
    pub speed: f64,
    /// In an mpv of its own.
    pub is_outside: bool,
}

/// What the desktop was told last.
#[derive(Debug, Clone, Default, PartialEq)]
struct Told {
    /// Counts what was played: each is another track.
    number: u64,
    address: String,
    title: String,
    anime: String,
    art: String,
    page: String,
    episode: i32,
    /// In seconds.
    position: f64,
    length: f64,
    is_paused: bool,
    can_go_next: bool,
    can_go_previous: bool,
    volume: f64,
    speed: f64,
    is_outside: bool,
}

/// Shared with whom the desktop calls, on a thread of its own.
struct Shared {
    told: Mutex<Told>,
    orders: Mutex<Vec<Order>>,
    window: Window,
    outside: Arc<Outside>,
    #[cfg_attr(
        not(target_os = "linux"),
        expect(dead_code, reason = "others only control the video")
    )]
    ask: Box<dyn Fn(Request) + Send + Sync>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Shared {
    fn told(&self) -> Told {
        lock(&self.told).clone()
    }

    fn order(&self, order: Order) {
        if self.told().is_outside {
            return self.order_outside(order);
        }
        lock(&self.orders).push(order);
        self.window.redraw();
    }

    /// An mpv of its own also listens while the window is closed.
    fn order_outside(&self, order: Order) {
        let outside = &self.outside;
        match order {
            Order::Pause(paused) => outside.command(json!(["set_property", "pause", paused])),
            Order::TogglePause => outside.toggle_pause(),
            Order::Stop => outside.stop(),
            Order::SeekBy(seconds) => outside.seek_by(seconds),
            Order::SeekTo(seconds) => outside.command(json!(["seek", seconds, "absolute+exact"])),
            Order::SetVolume(volume) => outside.command(json!(["set_property", "volume", volume])),
            Order::SetSpeed(speed) => outside.command(json!(["set_property", "speed", speed])),
            Order::Next | Order::Previous => {}
        }
    }
}

/// Tells the desktop what plays, and hears from it. Only while something
/// does.
pub struct MediaKeys {
    shared: Arc<Shared>,
    connection: Mutex<Link>,
}

enum Link {
    Off,
    On(Remote),
    /// The desktop has nothing like it, or said no.
    Refused,
}

impl MediaKeys {
    pub fn new(
        window: Window,
        outside: Arc<Outside>,
        ask: impl Fn(Request) + Send + Sync + 'static,
    ) -> Self {
        Self {
            shared: Arc::new(Shared {
                told: Mutex::default(),
                orders: Mutex::default(),
                window,
                outside,
                ask: Box::new(ask),
            }),
            connection: Mutex::new(Link::Off),
        }
    }

    /// What was asked since the last time.
    pub fn take_orders(&self) -> Vec<Order> {
        std::mem::take(&mut lock(&self.shared.orders))
    }

    /// Can be called for every frame.
    pub fn show(&self, backend: &Arc<Backend>, on_air: Option<OnAir>) {
        let before = self.shared.told();
        let settings = backend.settings();
        let mut told = match &on_air {
            Some(on_air) => describe(on_air, &before, settings.ui.title_language),
            None => Told::default(),
        };
        if settings.offline {
            // It's the desktop that would get it.
            told.art.clear();
        }
        if told == before {
            return;
        }
        *lock(&self.shared.told) = told.clone();
        let changes = Changes::between(&before, &told);
        if changes != Changes::default() {
            backend.run(move |b| b.media_keys.tell(changes));
        }
    }

    /// Brings the desktop up to date.
    fn tell(&self, changes: Changes) {
        let mut link = lock(&self.connection);
        if self.shared.told().number == 0 {
            if matches!(*link, Link::On(_)) {
                *link = Link::Off;
            }
            return;
        }
        match &*link {
            Link::Off => {
                *link = match Remote::start(&self.shared) {
                    Ok(remote) => Link::On(remote),
                    Err(e) => {
                        crate::log!("media keys: {e}");
                        Link::Refused
                    }
                };
            }
            Link::On(remote) => {
                if let Err(e) = remote.announce(changes) {
                    crate::log!("media keys: {e}");
                }
            }
            Link::Refused => {}
        }
    }
}

/// What the desktop has to be told about; the time goes on by itself.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Changes {
    track: bool,
    status: bool,
    volume: bool,
    speed: bool,
    jumped: bool,
}

impl Changes {
    fn between(before: &Told, now: &Told) -> Self {
        let on = now.position - before.position;
        let is_other = now.number != before.number;
        Self {
            track: is_other
                || (now.length - before.length).abs() > 0.5
                || (&now.title, &now.art) != (&before.title, &before.art)
                || now.can_go_next != before.can_go_next,
            status: now.is_paused != before.is_paused || is_other,
            volume: now.volume != before.volume,
            speed: now.speed != before.speed,
            jumped: !is_other && !(-0.5..JUMP).contains(&on),
        }
    }
}

fn describe(on_air: &OnAir, before: &Told, language: TitleLanguage) -> Told {
    let now = &on_air.now;
    let request = &now.request;
    let media = request.media.as_deref();
    let episode = match (request.episode, request.title.is_empty()) {
        (0, _) => request.title.clone(),
        (number, true) => format!("Episode {number}"),
        (number, false) => format!("{number}. {}", request.title),
    };
    let address = format!("{}#{}", request.stream.url, request.episode);
    let is_same = before.number > 0 && before.address == address;
    Told {
        number: if is_same {
            before.number
        } else {
            before.number + 1
        },
        address,
        title: episode,
        anime: media.map_or_else(String::new, |m| m.title(language).to_owned()),
        art: media.map_or_else(String::new, |m| m.cover().to_owned()),
        page: media.map_or_else(String::new, |m| {
            format!("https://anilist.co/anime/{}", m.id)
        }),
        episode: request.episode,
        position: now.position,
        length: now.duration,
        is_paused: now.paused,
        can_go_next: !on_air.is_outside && request.next.is_some(),
        can_go_previous: !on_air.is_outside && request.previous.is_some(),
        volume: on_air.volume,
        speed: on_air.speed,
        is_outside: on_air.is_outside,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_only_what_the_desktop_cant_know() {
        let told = Told {
            number: 1,
            position: 10.0,
            length: 100.0,
            speed: 1.0,
            ..Told::default()
        };
        let changes = |now: &Told| Changes::between(&told, now);
        let on = Told {
            position: 10.1,
            ..told.clone()
        };
        assert_eq!(changes(&on), Changes::default());
        for position in [50.0, 5.0] {
            let jumped = Told {
                position,
                ..told.clone()
            };
            assert!(changes(&jumped).jumped);
        }
        let paused = Told {
            is_paused: true,
            ..told.clone()
        };
        assert!(changes(&paused).status && !changes(&paused).track);
        let other = Told {
            number: 2,
            position: 0.0,
            ..told.clone()
        };
        assert!(changes(&other).track && !changes(&other).jumped);
    }
}
