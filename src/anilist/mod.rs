//! The user's AniList account and AniList's catalogue.

mod client;
mod controls;
mod local;
mod post;
mod progress;
mod service;
mod social;
mod types;

pub use client::{MediaPage, SearchParams, Tag};
pub use local::LocalEntry;
pub use post::plain_post;
pub use service::{AniList, Discover};
pub use social::{
    Activity, ActivityPage, Addition, Character, Feed, Likes, People, Profile, User,
    activity_address, character_address, user_address,
};
pub use types::{
    AiringEpisode, CharacterEdge, Collection, EntryUpdate, FuzzyDate, Linked, ListEntry, Media,
    MediaId, MediaKind, Person, RelationEdge, Status,
};
#[cfg(test)]
pub use types::{Link, Title};
