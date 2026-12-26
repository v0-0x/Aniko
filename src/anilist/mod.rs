//! The user's AniList account and AniList's catalogue.

mod client;
mod progress;
mod service;
mod types;

pub use client::{MediaPage, SearchParams};
pub use service::{AniList, Discover};
#[cfg(test)]
pub use types::Title;
pub use types::{
    AiringEpisode, Collection, EntryUpdate, ListEntry, Media, MediaId, MediaKind, Status,
};
