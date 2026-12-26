//! What's playing over D-Bus, as MPRIS describes it.

use std::collections::HashMap;
use std::sync::Arc;

use zbus::blocking::Connection;
use zbus::interface;
use zbus::object_server::SignalEmitter;
use zbus::zvariant::{ObjectPath, OwnedValue, Value};

use super::{Changes, Order, Shared, Told};
use crate::desktop::Request;

const NAME: &str = "org.mpris.MediaPlayer2.sabiko";
const PATH: &str = "/org/mpris/MediaPlayer2";
const TRACK: &str = "/moe/sabiko/track";
/// Of a second: how the desktop counts time.
const MICRO: f64 = 1e6;

/// The connection it's all said over, for as long as something plays.
pub struct Remote(Connection);

impl Remote {
    pub fn start(shared: &Arc<Shared>) -> zbus::Result<Self> {
        let player = PlayerSide(Arc::clone(shared));
        let program = ProgramSide(Arc::clone(shared));
        zbus::blocking::connection::Builder::session()?
            .serve_at(PATH, program)?
            .serve_at(PATH, player)?
            .name(NAME)?
            .build()
            .map(Self)
    }

    /// Says what changed.
    pub fn announce(&self, changes: Changes) -> zbus::Result<()> {
        let player = self.0.object_server().interface::<_, PlayerSide>(PATH)?;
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
