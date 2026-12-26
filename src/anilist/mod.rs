//! The user's AniList account and AniList's catalogue.

mod client;
mod post;
mod progress;
mod service;
mod social;
mod types;

pub use client::{MediaPage, SearchParams, Tag};
pub use post::plain_post;
pub use service::{AniList, Discover};
pub use social::{
    Activity, ActivityPage, Addition, Feed, Likes, People, Profile, User, activity_address,
    character_address, user_address,
};
pub use types::{
    AiringEpisode, Collection, EntryUpdate, Linked, ListEntry, Media, MediaId, MediaKind, Status,
};
#[cfg(test)]
pub use types::{Link, Title};
