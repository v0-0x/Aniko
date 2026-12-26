//! What's playing for macOS: its media keys, and the controls it shows in the
//! menu bar and on headphones.

use std::io;
use std::ptr::NonNull;
use std::sync::Arc;

use block2::RcBlock;
use objc2::AnyThread;
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::AnyObject;
use objc2_app_kit::NSImage;
use objc2_core_foundation::CGSize;
use objc2_foundation::{NSArray, NSData, NSMutableDictionary, NSNumber, NSString};
use objc2_media_player::{
    MPChangePlaybackPositionCommandEvent, MPChangePlaybackRateCommandEvent, MPMediaItemArtwork,
    MPMediaItemPropertyAlbumTitle, MPMediaItemPropertyArtist, MPMediaItemPropertyArtwork,
    MPMediaItemPropertyPlaybackDuration, MPMediaItemPropertyTitle, MPNowPlayingInfoCenter,
    MPNowPlayingInfoPropertyElapsedPlaybackTime, MPNowPlayingInfoPropertyPlaybackRate,
    MPNowPlayingPlaybackState, MPRemoteCommand, MPRemoteCommandCenter, MPRemoteCommandEvent,
    MPRemoteCommandHandlerStatus,
};

use super::{Changes, Order, Shared, Told};
use crate::util::http;
use crate::{images, paths};

/// How far its keys to go back and forward go, in seconds.
const STEP: f64 = 10.0;

pub struct Remote(Arc<Shared>);

impl Remote {
    pub fn start(shared: &Arc<Shared>) -> io::Result<Self> {
        let remote = Self(Arc::clone(shared));
        autoreleasepool(|_| remote.listen());
        remote.announce(Changes::default())?;
        Ok(remote)
    }

    fn listen(&self) {
        // SAFETY: macOS has one center for each app, and copies the handlers.
        unsafe {
            let center = MPRemoteCommandCenter::sharedCommandCenter();
            self.on(&center.playCommand(), |_| Order::Pause(false));
            self.on(&center.pauseCommand(), |_| Order::Pause(true));
            self.on(&center.togglePlayPauseCommand(), |_| Order::TogglePause);
            self.on(&center.stopCommand(), |_| Order::Stop);
            self.on(&center.nextTrackCommand(), |_| Order::Next);
            self.on(&center.previousTrackCommand(), |_| Order::Previous);
            for command in [center.skipForwardCommand(), center.skipBackwardCommand()] {
                command.setPreferredIntervals(&NSArray::from_retained_slice(&[NSNumber::new_f64(
                    STEP,
                )]));
            }
            self.on(&center.skipForwardCommand(), |_| Order::SeekBy(STEP));
            self.on(&center.skipBackwardCommand(), |_| Order::SeekBy(-STEP));
            self.on(&center.changePlaybackRateCommand(), |event| {
                let speed = event.downcast_ref::<MPChangePlaybackRateCommandEvent>();
                Order::SetSpeed(speed.map_or(1.0, |event| event.playbackRate().into()))
            });
            self.on(&center.changePlaybackPositionCommand(), |event| {
                let time = event.downcast_ref::<MPChangePlaybackPositionCommandEvent>();
                Order::SeekTo(time.map_or(0.0, |event| event.positionTime()))
            });
        }
    }

    /// # Safety
    /// `command` is one of the center's.
    unsafe fn on(
        &self,
        command: &MPRemoteCommand,
        order: impl Fn(&MPRemoteCommandEvent) -> Order + 'static,
    ) {
        let shared = Arc::clone(&self.0);
        let handler = RcBlock::new(move |event: NonNull<MPRemoteCommandEvent>| {
            // SAFETY: the event is there until this returns.
            shared.order(order(unsafe { event.as_ref() }));
            MPRemoteCommandHandlerStatus::Success
        });
        // SAFETY: the handler takes and gives what it's declared with.
        unsafe { command.addTargetWithHandler(&handler) };
    }

    /// Says what plays: macOS is told everything at once.
    pub fn announce(&self, _: Changes) -> io::Result<()> {
        autoreleasepool(|_| {
            let told = self.0.told();
            // SAFETY: only asks for what's there, and gives it values of the
            // kinds it's documented to take.
            unsafe {
                let center = MPRemoteCommandCenter::sharedCommandCenter();
                center.nextTrackCommand().setEnabled(told.can_go_next);
                center
                    .previousTrackCommand()
                    .setEnabled(told.can_go_previous);
                let info = MPNowPlayingInfoCenter::defaultCenter();
                info.setNowPlayingInfo(Some(&describe(&told)));
                info.setPlaybackState(if told.is_paused {
                    MPNowPlayingPlaybackState::Paused
                } else {
                    MPNowPlayingPlaybackState::Playing
                });
            }
        });
        Ok(())
    }
}

impl Drop for Remote {
    fn drop(&mut self) {
        autoreleasepool(|_| {
            // SAFETY: takes away all of Sabiko's handlers, and what it said.
            unsafe {
                let center = MPRemoteCommandCenter::sharedCommandCenter();
                let commands = [
                    center.playCommand(),
                    center.pauseCommand(),
                    center.togglePlayPauseCommand(),
                    center.stopCommand(),
                    center.nextTrackCommand(),
                    center.previousTrackCommand(),
                    Retained::into_super(center.skipForwardCommand()),
                    Retained::into_super(center.skipBackwardCommand()),
                    Retained::into_super(center.changePlaybackRateCommand()),
                    Retained::into_super(center.changePlaybackPositionCommand()),
                ];
                for command in commands {
                    command.removeTarget(None);
                }
                let info = MPNowPlayingInfoCenter::defaultCenter();
                info.setNowPlayingInfo(None);
                info.setPlaybackState(MPNowPlayingPlaybackState::Stopped);
            }
        });
    }
}

fn describe(told: &Told) -> Retained<NSMutableDictionary<NSString, AnyObject>> {
    let facts = NSMutableDictionary::<NSString, AnyObject>::new();
    let text = |key: &NSString, value: &str| {
        if !value.is_empty() {
            facts.insert(key, NSString::from_str(value).as_ref());
        }
    };
    let number = |key: &NSString, value: f64| facts.insert(key, NSNumber::new_f64(value).as_ref());
    let speed = if told.is_paused { 0.0 } else { told.speed };
    // SAFETY: constants of the system's.
    unsafe {
        text(MPMediaItemPropertyTitle, &told.title);
        text(MPMediaItemPropertyArtist, &told.anime);
        text(MPMediaItemPropertyAlbumTitle, &told.anime);
        number(MPMediaItemPropertyPlaybackDuration, told.length);
        number(MPNowPlayingInfoPropertyElapsedPlaybackTime, told.position);
        number(MPNowPlayingInfoPropertyPlaybackRate, speed);
        if let Some(art) = artwork(&told.art) {
            facts.insert(MPMediaItemPropertyArtwork, art.as_ref());
        }
    }
    facts
}

/// The picture at an address, which was shown in the window before.
fn artwork(url: &str) -> Option<Retained<MPMediaItemArtwork>> {
    if url.is_empty() {
        return None;
    }
    let bytes = images::kept(&paths::image_cache_dir(), url, || http::get_bytes(url))
        .inspect_err(|e| crate::log!("media keys: {e}"))
        .ok()?;
    let image = NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(&bytes))?;
    let size = image.size();
    let picture = RcBlock::new(move |_: CGSize| NonNull::from(&*image));
    // SAFETY: the picture is there for as long as the block is.
    Some(unsafe {
        MPMediaItemArtwork::initWithBoundsSize_requestHandler(
            MPMediaItemArtwork::alloc(),
            size,
            &picture,
        )
    })
}
