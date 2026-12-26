//! The user's AniList account and AniList's catalogue.

mod client;
mod controls;
mod local;
mod progress;
mod service;
mod types;

pub use client::{MediaPage, SearchParams, Tag};
pub use local::LocalEntry;
pub use service::{AniList, Discover};
pub use types::{
    AiringEpisode, Collection, EntryUpdate, Linked, ListEntry, Media, MediaId, MediaKind, Status,
};
#[cfg(test)]
pub use types::{Link, Title};
