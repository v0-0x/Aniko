//! What's playing, for the desktop: its media keys, its lock screen and
//! other remotes find Sabiko over D-Bus, as MPRIS describes it.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use serde_json::json;
use zbus::blocking::Connection;
use zbus::interface;
use zbus::object_server::SignalEmitter;
use zbus::zvariant::{ObjectPath, OwnedValue, Value};

use super::{Request, Window};
use crate::backend::Backend;
use crate::player::outside::{Now, Outside};
use crate::settings::TitleLanguage;

const NAME: &str = "org.mpris.MediaPlayer2.sabiko";
const PATH: &str = "/org/mpris/MediaPlayer2";
const TRACK: &str = "/moe/sabiko/track";
/// A position this far from where it'd be by itself, in seconds, was jumped
/// to.
const JUMP: f64 = 2.0;
/// Of a second: how the desktop counts time.
const MICRO: f64 = 1e6;

/// What's asked of the video that plays.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Order {
    Pause(bool),
    TogglePause,
    Stop,
    Next,
    Previous,
    /// In seconds.
    SeekBy(f64),
    SeekTo(f64),
    /// In percent.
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

/// Shared with the connection's own thread.
struct Shared {
    told: Mutex<Told>,
    orders: Mutex<Vec<Order>>,
    window: Window,
    outside: Arc<Outside>,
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
    On(Connection),
    /// There's no session bus, or it said no.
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
                *link = match connect(&self.shared) {
                    Ok(connection) => Link::On(connection),
                    Err(e) => {
                        crate::log!("media keys: {e}");
                        Link::Refused
                    }
                };
            }
            Link::On(connection) => {
                if let Err(e) = announce(connection, changes) {
                    crate::log!("media keys: {e}");
                }
            }
            Link::Refused => {}
        }
    }
}

fn connect(shared: &Arc<Shared>) -> zbus::Result<Connection> {
    let player = PlayerSide(Arc::clone(shared));
    let program = ProgramSide(Arc::clone(shared));
    zbus::blocking::connection::Builder::session()?
        .serve_at(PATH, program)?
        .serve_at(PATH, player)?
        .name(NAME)?
        .build()
}

fn announce(connection: &Connection, changes: Changes) -> zbus::Result<()> {
    let player = connection
        .object_server()
        .interface::<_, PlayerSide>(PATH)?;
    let to = player.signal_emitter().clone();
    let side = player.get();
    zbus::block_on(async {
        if changes.track {
            side.metadata_changed(&to).await?;
            side.can_go_next_changed(&to).await?;
            side.can_go_previous_changed(&to).await?;
        }
        if changes.status {
            side.playback_status_changed(&to).await?;
        }
        if changes.volume {
            side.volume_changed(&to).await?;
        }
        if changes.speed {
            side.rate_changed(&to).await?;
        }
        if changes.jumped {
            let position = micros(side.0.told().position);
            PlayerSide::seeked(&to, position).await?;
        }
        Ok(())
    })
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

fn micros(seconds: f64) -> i64 {
    (seconds * MICRO) as i64
}

fn track_of(told: &Told) -> String {
    format!("{TRACK}/{}", told.number)
}

/// Sabiko as a program.
struct ProgramSide(Arc<Shared>);

#[interface(name = "org.mpris.MediaPlayer2")]
impl ProgramSide {
    fn raise(&self) {
        (self.0.ask)(Request::Open(None));
    }

    fn quit(&self) {
        (self.0.ask)(Request::Quit);
    }

    #[zbus(property)]
    fn can_quit(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn can_raise(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn has_track_list(&self) -> bool {
        false
    }

    #[zbus(property)]
    fn identity(&self) -> &str {
        "Sabiko"
    }

    #[zbus(property)]
    fn desktop_entry(&self) -> &str {
        "sabiko"
    }

    #[zbus(property)]
    fn supported_uri_schemes(&self) -> Vec<String> {
        Vec::new()
    }

    #[zbus(property)]
    fn supported_mime_types(&self) -> Vec<String> {
        Vec::new()
    }
}

/// What Sabiko plays.
struct PlayerSide(Arc<Shared>);

#[interface(name = "org.mpris.MediaPlayer2.Player")]
impl PlayerSide {
    fn next(&self) {
        self.0.order(Order::Next);
    }

    fn previous(&self) {
        self.0.order(Order::Previous);
    }

    fn pause(&self) {
        self.0.order(Order::Pause(true));
    }

    fn play_pause(&self) {
        self.0.order(Order::TogglePause);
    }

    fn stop(&self) {
        self.0.order(Order::Stop);
    }

    fn play(&self) {
        self.0.order(Order::Pause(false));
    }

    fn seek(&self, offset: i64) {
        self.0.order(Order::SeekBy(offset as f64 / MICRO));
    }

    /// Nothing when it's about another track, or outside of this one.
    fn set_position(&self, track: ObjectPath<'_>, position: i64) {
        let told = self.0.told();
        if track.as_str() == track_of(&told) && (0..=micros(told.length)).contains(&position) {
            self.0.order(Order::SeekTo(position as f64 / MICRO));
        }
    }

    #[zbus(signal)]
    async fn seeked(to: &SignalEmitter<'_>, position: i64) -> zbus::Result<()>;

    #[zbus(property)]
    fn playback_status(&self) -> &str {
        match self.0.told() {
            told if told.number == 0 => "Stopped",
            told if told.is_paused => "Paused",
            _ => "Playing",
        }
    }

    #[zbus(property)]
    fn rate(&self) -> f64 {
        self.0.told().speed
    }

    #[zbus(property)]
    fn set_rate(&self, rate: f64) {
        if rate > 0.0 {
            self.0.order(Order::SetSpeed(rate));
        } else {
            self.0.order(Order::Pause(true));
        }
    }

    #[zbus(property)]
    fn metadata(&self) -> HashMap<String, OwnedValue> {
        metadata(&self.0.told())
    }

    #[zbus(property)]
    fn volume(&self) -> f64 {
        self.0.told().volume / 100.0
    }

    #[zbus(property)]
    fn set_volume(&self, volume: f64) {
        self.0.order(Order::SetVolume(volume * 100.0));
    }

    #[zbus(property(emits_changed_signal = "false"))]
    fn position(&self) -> i64 {
        micros(self.0.told().position)
    }

    #[zbus(property)]
    fn minimum_rate(&self) -> f64 {
        0.25
    }

    #[zbus(property)]
    fn maximum_rate(&self) -> f64 {
        4.0
    }

    #[zbus(property)]
    fn can_go_next(&self) -> bool {
        self.0.told().can_go_next
    }

    #[zbus(property)]
    fn can_go_previous(&self) -> bool {
        self.0.told().can_go_previous
    }

    #[zbus(property)]
    fn can_play(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn can_pause(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn can_seek(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn can_control(&self) -> bool {
        true
    }
}

fn metadata(told: &Told) -> HashMap<String, OwnedValue> {
    let mut facts: Vec<(&str, Value<'_>)> = Vec::new();
    if let Ok(track) = ObjectPath::try_from(track_of(told)) {
        facts.push(("mpris:trackid", Value::from(track)));
    }
    facts.push(("xesam:title", Value::from(told.title.as_str())));
    if told.length > 0.0 {
        facts.push(("mpris:length", Value::from(micros(told.length))));
    }
    if !told.anime.is_empty() {
        facts.push(("xesam:artist", Value::from(vec![told.anime.as_str()])));
        facts.push(("xesam:album", Value::from(told.anime.as_str())));
        facts.push(("xesam:url", Value::from(told.page.as_str())));
    }
    if told.episode > 0 {
        facts.push(("xesam:trackNumber", Value::from(told.episode)));
    }
    if !told.art.is_empty() {
        facts.push(("mpris:artUrl", Value::from(told.art.as_str())));
    }
    let owned = facts.into_iter().map(|(name, value)| {
        let value = OwnedValue::try_from(value).ok()?;
        Some((name.to_owned(), value))
    });
    owned.flatten().collect()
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

    #[test]
    fn describes_a_track() {
        let told = Told {
            number: 3,
            title: "2. The start".into(),
            anime: "Frieren".into(),
            episode: 2,
            length: 1.5,
            ..Told::default()
        };
        let facts = metadata(&told);
        let length: i64 = facts["mpris:length"].downcast_ref().unwrap();
        assert_eq!(length, 1_500_000);
        assert!(facts.contains_key("xesam:artist") && !facts.contains_key("mpris:artUrl"));
    }
}
