//! What's playing for Windows: its media keys and the controls it shows next
//! to the volume. They come with a player of Windows' own, which plays
//! nothing here and needs no window.

use std::sync::Arc;

use windows::Foundation::{TimeSpan, TypedEventHandler, Uri};
use windows::Media::Playback::MediaPlayer;
use windows::Media::{
    MediaPlaybackStatus, MediaPlaybackType,
    PlaybackPositionChangeRequestedEventArgs as PositionChange,
    PlaybackRateChangeRequestedEventArgs as SpeedChange, SystemMediaTransportControls,
    SystemMediaTransportControlsButton as Button,
    SystemMediaTransportControlsButtonPressedEventArgs as ButtonPress,
    SystemMediaTransportControlsTimelineProperties,
};
use windows::Storage::Streams::RandomAccessStreamReference;
use windows::core::{HSTRING, Ref, Result};

use super::{Changes, Order, Shared, Told};

/// How far its keys to go back and forward go, in seconds.
const STEP: f64 = 10.0;

pub struct Remote {
    player: MediaPlayer,
    controls: SystemMediaTransportControls,
    shared: Arc<Shared>,
}

impl Remote {
    pub fn start(shared: &Arc<Shared>) -> Result<Self> {
        let player = MediaPlayer::new()?;
        // It would answer the keys itself.
        player.CommandManager()?.SetIsEnabled(false)?;
        let controls = player.SystemMediaTransportControls()?;
        controls.SetIsPlayEnabled(true)?;
        controls.SetIsPauseEnabled(true)?;
        controls.SetIsStopEnabled(true)?;
        controls.SetIsFastForwardEnabled(true)?;
        controls.SetIsRewindEnabled(true)?;
        let to = Arc::clone(shared);
        controls.ButtonPressed(&TypedEventHandler::new(
            move |_, pressed: Ref<'_, ButtonPress>| {
                let order = match pressed.ok()?.Button()? {
                    Button::Play => Order::Pause(false),
                    Button::Pause => Order::Pause(true),
                    Button::Stop => Order::Stop,
                    Button::Next => Order::Next,
                    Button::Previous => Order::Previous,
                    Button::FastForward => Order::SeekBy(STEP),
                    Button::Rewind => Order::SeekBy(-STEP),
                    _ => return Ok(()),
                };
                to.order(order);
                Ok(())
            },
        ))?;
        let to = Arc::clone(shared);
        controls.PlaybackPositionChangeRequested(&TypedEventHandler::new(
            move |_, wanted: Ref<'_, PositionChange>| {
                let time = wanted.ok()?.RequestedPlaybackPosition()?;
                to.order(Order::SeekTo(seconds(time)));
                Ok(())
            },
        ))?;
        let to = Arc::clone(shared);
        controls.PlaybackRateChangeRequested(&TypedEventHandler::new(
            move |_, wanted: Ref<'_, SpeedChange>| {
                to.order(Order::SetSpeed(wanted.ok()?.RequestedPlaybackRate()?));
                Ok(())
            },
        ))?;
        let remote = Self {
            player,
            controls,
            shared: Arc::clone(shared),
        };
        remote.announce(Changes {
            track: true,
            status: true,
            ..Changes::default()
        })?;
        remote.controls.SetIsEnabled(true)?;
        Ok(remote)
    }

    /// Says what changed.
    pub fn announce(&self, changes: Changes) -> Result<()> {
        let told = self.shared.told();
        if changes.track {
            self.controls.SetIsNextEnabled(told.can_go_next)?;
            self.controls.SetIsPreviousEnabled(told.can_go_previous)?;
            self.describe(&told)?;
        }
        if changes.track || changes.speed {
            self.controls.SetPlaybackRate(told.speed)?;
        }
        if changes.status {
            self.controls.SetPlaybackStatus(if told.is_paused {
                MediaPlaybackStatus::Paused
            } else {
                MediaPlaybackStatus::Playing
            })?;
        }
        if changes.track || changes.status || changes.jumped {
            let times = SystemMediaTransportControlsTimelineProperties::new()?;
            times.SetEndTime(time(told.length))?;
            times.SetMaxSeekTime(time(told.length))?;
            times.SetPosition(time(told.position))?;
            self.controls.UpdateTimelineProperties(&times)?;
        }
        Ok(())
    }

    fn describe(&self, told: &Told) -> Result<()> {
        let shown = self.controls.DisplayUpdater()?;
        shown.ClearAll()?;
        shown.SetType(MediaPlaybackType::Video)?;
        let names = shown.VideoProperties()?;
        names.SetTitle(&HSTRING::from(&told.title))?;
        names.SetSubtitle(&HSTRING::from(&told.anime))?;
        if !told.art.is_empty() {
            let picture = Uri::CreateUri(&HSTRING::from(&told.art))?;
            shown.SetThumbnail(&RandomAccessStreamReference::CreateFromUri(&picture)?)?;
        }
        shown.Update()
    }
}

impl Drop for Remote {
    fn drop(&mut self) {
        let _ = self.controls.SetIsEnabled(false);
        let _ = self.player.Close();
    }
}

/// Windows counts in tenths of a microsecond.
fn time(seconds: f64) -> TimeSpan {
    TimeSpan {
        Duration: (seconds * 1e7) as i64,
    }
}

fn seconds(time: TimeSpan) -> f64 {
    time.Duration as f64 / 1e7
}
