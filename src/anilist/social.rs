//! What people do on AniList: their profiles, and what they've watched, read
//! and written.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::{Value, json};
use url::form_urlencoded::byte_serialize;

use super::client::{ApiError, Client, MEDIA_FIELDS, PageInfo};
use super::service::AniList;
use super::types::{Media, Nodes, PersonImage, PersonName, Viewer, or_default};
use crate::util::{Error, Result};

/// How long what was fetched is still good.
const FRESH: Duration = Duration::from_secs(90);

const USER_FIELDS: &str = "id name avatar { large }";

/// A user's page on AniList.
pub fn user_address(name: &str) -> String {
    let name: String = byte_serialize(name.as_bytes()).collect();
    format!("https://anilist.co/user/{name}")
}

/// Where a post and its replies are on AniList.
pub fn activity_address(id: i64) -> String {
    format!("https://anilist.co/activity/{id}")
}

pub fn character_address(id: i64) -> String {
    format!("https://anilist.co/character/{id}")
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Profile {
    pub id: i64,
    pub name: String,
    #[serde(deserialize_with = "or_default")]
    pub avatar: PersonImage,
    #[serde(deserialize_with = "or_default")]
    pub banner_image: String,
    #[serde(deserialize_with = "or_default")]
    pub created_at: i64,
    #[serde(deserialize_with = "or_default")]
    pub is_following: bool,
    #[serde(deserialize_with = "or_default")]
    pub is_follower: bool,
    #[serde(deserialize_with = "or_default")]
    pub statistics: Totals,
    #[serde(deserialize_with = "or_default")]
    pub favourites: Favorites,
    /// The user who's logged in.
    #[serde(skip)]
    pub is_own: bool,
    /// `None` if AniList didn't say.
    #[serde(skip)]
    pub follows: Option<Follows>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Totals {
    pub anime: AnimeTotals,
    pub manga: MangaTotals,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AnimeTotals {
    pub count: i64,
    pub episodes_watched: i64,
    pub minutes_watched: i64,
    pub mean_score: f64,
    /// Those with the most anime.
    pub genres: Vec<GenreTotal>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct MangaTotals {
    pub chapters_read: i64,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct GenreTotal {
    pub genre: String,
    pub count: usize,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Favorites {
    pub anime: Nodes<Arc<Media>>,
    pub manga: Nodes<Arc<Media>>,
    pub characters: Nodes<Character>,
}

impl Favorites {
    pub fn are_empty(&self) -> bool {
        self.anime.nodes.is_empty()
            && self.manga.nodes.is_empty()
            && self.characters.nodes.is_empty()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Character {
    pub id: i64,
    pub name: PersonName,
    pub image: PersonImage,
}

/// Who someone follows, and who follows them.
#[derive(Debug, Clone, Default)]
pub struct Follows {
    pub following: People,
    pub followers: People,
}

/// The first of some people, by name.
#[derive(Debug, Clone, Default)]
pub struct People {
    pub first: Vec<User>,
    /// How many there are, as far as AniList says.
    pub count: usize,
    /// There are more than that.
    pub has_more: bool,
}

impl People {
    fn new(page: PageInfo, first: Vec<User>) -> Self {
        let count = usize::try_from(page.total).unwrap_or(0).max(first.len());
        Self {
            has_more: page.has_next_page && count <= first.len(),
            count,
            first,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct User {
    pub id: i64,
    pub name: String,
    #[serde(deserialize_with = "or_default")]
    pub avatar: PersonImage,
}

/// Whose activity to show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Feed {
    /// Of those the logged in user follows.
    Following,
    /// Of the user with this id.
    Of(i64),
}

/// Something someone watched or read, or a post of theirs.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Activity {
    pub id: i64,
    /// Like `watched episode`; empty for a post.
    #[serde(deserialize_with = "or_default")]
    pub status: String,
    /// Which episodes or chapters, like `5` or `3 - 7`.
    #[serde(deserialize_with = "or_default")]
    pub progress: String,
    /// A post's, with AniList's markup.
    #[serde(deserialize_with = "or_default")]
    pub text: String,
    #[serde(deserialize_with = "or_default")]
    pub created_at: i64,
    pub like_count: usize,
    pub reply_count: usize,
    #[serde(deserialize_with = "or_default")]
    pub is_liked: bool,
    #[serde(deserialize_with = "or_default")]
    pub user: User,
    pub media: Option<Arc<Media>>,
}

impl Activity {
    /// "Watched episode 5 of", "Completed", "Plans to watch": as AniList says
    /// it.
    pub fn sentence(&self) -> String {
        let status = self.status.trim();
        let mut letters = status.chars();
        let first = letters.next().map(|c| c.to_uppercase().to_string());
        let status = first.unwrap_or_default() + letters.as_str();
        if self.progress.is_empty() {
            status
        } else {
            format!("{status} {} of", self.progress)
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct ActivityPage {
    pub items: Vec<Activity>,
    pub has_more: bool,
}

/// How an activity is liked after that was changed.
#[derive(Debug, Clone, Copy, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Likes {
    pub like_count: usize,
    pub is_liked: bool,
}

/// AniList telling that something related to the user's list was added.
#[derive(Debug, Clone, Default, serde::Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Addition {
    pub id: i64,
    pub created_at: i64,
    pub media: Option<Arc<Media>>,
}

/// What was fetched a moment ago, so going back to it doesn't ask again.
struct Recent<T>(Mutex<HashMap<String, (Instant, Arc<T>)>>);

impl<T> Default for Recent<T> {
    fn default() -> Self {
        Self(Mutex::default())
    }
}

impl<T> Recent<T> {
    fn get(&self, key: &str) -> Option<Arc<T>> {
        let kept = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let (at, value) = kept.get(key)?;
        (at.elapsed() < FRESH).then(|| Arc::clone(value))
    }

    fn keep(&self, key: String, value: T) -> Arc<T> {
        let value = Arc::new(value);
        let mut kept = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        kept.retain(|_, (at, _)| at.elapsed() < FRESH);
        kept.insert(key, (Instant::now(), Arc::clone(&value)));
        value
    }

    fn forget(&self) {
        let mut kept = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        kept.clear();
    }
}

#[derive(Default)]
pub(super) struct Social {
    profiles: Recent<Profile>,
    feeds: Recent<ActivityPage>,
}

impl Social {
    pub(super) fn forget(&self) {
        self.profiles.forget();
        self.feeds.forget();
    }
}

impl AniList {
    /// Asks AniList as the user who's logged in.
    fn ask<T>(&self, ask: impl FnOnce(&Client, &Viewer) -> Result<T, ApiError>) -> Result<T> {
        let (number, client, viewer) = self.account();
        let viewer = viewer.ok_or_else(|| Error::new("Log in with AniList first."))?;
        ask(&client, &viewer).map_err(|e| {
            if e == ApiError::Unauthorized {
                self.expire(number);
            }
            e.into()
        })
    }

    /// The page of the user called `name`, or of the one who's logged in.
    /// Asked for again it's new, and so are the activities.
    pub fn profile(&self, name: Option<&str>, again: bool) -> Result<Arc<Profile>> {
        if again {
            self.social.forget();
        }
        let key = name.unwrap_or_default().to_lowercase();
        if let Some(profile) = self.social.profiles.get(&key) {
            return Ok(profile);
        }
        let mut profile = self.ask(|client, viewer| {
            let mut profile = client.profile(name, viewer.id).map_err(|e| match name {
                Some(name) if e == ApiError::NotFound => {
                    ApiError::Refused(format!("there's no user called {name}"))
                }
                _ => e,
            })?;
            profile.is_own = profile.id == viewer.id;
            Ok(profile)
        })?;
        // Without these it still shows, and isn't kept.
        match self.ask(|client, _| client.follows(profile.id)) {
            Ok(follows) => {
                profile.follows = Some(follows);
                Ok(self.social.profiles.keep(key, profile))
            }
            Err(e) => {
                crate::log!("anilist: who follows whom: {e}");
                Ok(Arc::new(profile))
            }
        }
    }

    /// A page of a feed, counted from 1.
    pub fn activity(&self, feed: Feed, page: u32, hide_adult: bool) -> Result<Arc<ActivityPage>> {
        let key = format!("{feed:?}:{page}:{hide_adult}");
        if let Some(page) = self.social.feeds.get(&key) {
            return Ok(page);
        }
        let mut page = self.ask(|client, _| client.activity(feed, page))?;
        page.items.retain(|item| {
            let is_shown = |media: &Arc<Media>| !(hide_adult && media.is_adult);
            item.id != 0 && item.media.as_ref().is_none_or(is_shown)
        });
        Ok(self.social.feeds.keep(key, page))
    }

    /// Likes an activity, or takes that back.
    pub fn toggle_like(&self, id: i64) -> Result<Likes> {
        let likes = self.ask(|client, _| client.toggle_like(id))?;
        self.social.forget();
        Ok(likes)
    }

    /// Follows a user, or stops. Says whether they're followed now.
    pub fn toggle_follow(&self, id: i64) -> Result<bool> {
        let is_followed = self.ask(|client, _| client.toggle_follow(id))?;
        self.social.forget();
        Ok(is_followed)
    }

    /// What AniList told the user about additions, the latest first.
    pub fn additions(&self) -> Result<Vec<Addition>> {
        self.ask(|client, _| client.additions())
    }
}

/// GraphQL's `Page`, with whichever list was asked for.
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Page {
    page_info: PageInfo,
    following: Vec<User>,
    followers: Vec<User>,
    activities: Vec<Activity>,
    notifications: Vec<Addition>,
}

impl Client {
    fn profile(&self, name: Option<&str>, viewer: i64) -> Result<Profile, ApiError> {
        let query = format!(
            "query ($id: Int, $name: String) {{
                User(id: $id, name: $name) {{
                    id name createdAt bannerImage isFollowing isFollower
                    avatar {{ large }}
                    statistics {{
                        anime {{
                            count episodesWatched minutesWatched meanScore
                            genres(limit: 8, sort: COUNT_DESC) {{ genre count }}
                        }}
                        manga {{ chaptersRead }}
                    }}
                    favourites {{
                        anime(perPage: 18) {{ nodes {{ {MEDIA_FIELDS} }} }}
                        manga(perPage: 18) {{ nodes {{ {MEDIA_FIELDS} }} }}
                        characters(perPage: 18) {{ nodes {{ id name {{ full }} image {{ large }} }} }}
                    }}
                }}
            }}"
        );
        self.query(
            &query,
            match name {
                Some(name) => json!({ "name": name }),
                None => json!({ "id": viewer }),
            },
        )
    }

    fn follows(&self, id: i64) -> Result<Follows, ApiError> {
        #[derive(Default, Deserialize)]
        #[serde(default)]
        struct Both {
            following: Page,
            followers: Page,
        }
        // Its id can't be null there, so it's declared to never be.
        let query = format!(
            "query ($id: Int!) {{
                following: Page(perPage: 50) {{
                    pageInfo {{ total hasNextPage }}
                    following(userId: $id, sort: USERNAME) {{ {USER_FIELDS} }}
                }}
                followers: Page(perPage: 50) {{
                    pageInfo {{ total hasNextPage }}
                    followers(userId: $id, sort: USERNAME) {{ {USER_FIELDS} }}
                }}
            }}"
        );
        let both: Both = self.query_all(&query, json!({ "id": id }))?;
        let Both {
            following,
            followers,
        } = both;
        Ok(Follows {
            following: People::new(following.page_info, following.following),
            followers: People::new(followers.page_info, followers.followers),
        })
    }

    fn activity(&self, feed: Feed, page: u32) -> Result<ActivityPage, ApiError> {
        let query = format!(
            "query ($page: Int, $userId: Int, $following: Boolean) {{
                Page(page: $page, perPage: 25) {{
                    pageInfo {{ hasNextPage }}
                    activities(userId: $userId, isFollowing: $following, type_in: [ANIME_LIST, MANGA_LIST, TEXT], sort: ID_DESC) {{
                        ... on ListActivity {{
                            id status progress createdAt likeCount replyCount isLiked
                            user {{ {USER_FIELDS} }}
                            media {{ {MEDIA_FIELDS} }}
                        }}
                        ... on TextActivity {{
                            id text(asHtml: false) createdAt likeCount replyCount isLiked
                            user {{ {USER_FIELDS} }}
                        }}
                    }}
                }}
            }}"
        );
        let variables = match feed {
            Feed::Following => json!({ "page": page, "following": true }),
            Feed::Of(id) => json!({ "page": page, "userId": id }),
        };
        let page: Page = self.query(&query, variables)?;
        Ok(ActivityPage {
            items: page.activities,
            has_more: page.page_info.has_next_page,
        })
    }

    fn toggle_like(&self, id: i64) -> Result<Likes, ApiError> {
        let query = "mutation ($id: Int) {
            ToggleLikeV2(id: $id, type: ACTIVITY) {
                ... on ListActivity { likeCount isLiked }
                ... on TextActivity { likeCount isLiked }
            }
        }";
        self.query(query, json!({ "id": id }))
    }

    fn toggle_follow(&self, id: i64) -> Result<bool, ApiError> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Followed {
            is_following: bool,
        }
        let query = "mutation ($id: Int) { ToggleFollow(userId: $id) { isFollowing } }";
        let followed: Followed = self.query(query, json!({ "id": id }))?;
        Ok(followed.is_following)
    }

    fn additions(&self) -> Result<Vec<Addition>, ApiError> {
        // They stay unread on AniList itself.
        let query = format!(
            "{{
                Page(page: 1, perPage: 25) {{
                    notifications(type_in: [RELATED_MEDIA_ADDITION], resetNotificationCount: false) {{
                        ... on RelatedMediaAdditionNotification {{
                            id createdAt media {{ {MEDIA_FIELDS} }}
                        }}
                    }}
                }}
            }}"
        );
        let page: Page = self.query(&query, Value::Null)?;
        Ok(page.notifications)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_what_was_done() {
        let mut activity = Activity {
            status: "watched episode".into(),
            progress: "3 - 5".into(),
            ..Activity::default()
        };
        assert_eq!(activity.sentence(), "Watched episode 3 - 5 of");
        (activity.status, activity.progress) = ("completed".into(), String::new());
        assert_eq!(activity.sentence(), "Completed");
    }

    #[test]
    fn counts_people_as_far_as_anilist_says() {
        let page = |total, has_next_page| PageInfo {
            total,
            has_next_page,
        };
        let two = vec![User::default(), User::default()];
        let people = People::new(page(120, true), two.clone());
        assert_eq!((people.count, people.has_more), (120, false));
        let people = People::new(page(0, true), two);
        assert_eq!((people.count, people.has_more), (2, true));
    }

    #[test]
    fn reads_what_anilist_answers() {
        let answer = json!({
            "id": 7, "name": "someone", "avatar": null, "bannerImage": null,
            "createdAt": null, "isFollowing": null, "isFollower": true,
            "statistics": {"anime": {"count": 3, "genres": [{"genre": "Drama", "count": 2}]}},
            "favourites": {"characters": {"nodes": [{"id": 1, "name": {"full": "A"}}]}},
        });
        let profile: Profile = serde_json::from_value(answer).unwrap();
        assert!(profile.is_follower && !profile.is_following);
        assert_eq!(profile.statistics.anime.genres[0].count, 2);
        assert_eq!(profile.favourites.characters.nodes[0].name.full, "A");
        // An activity of a kind that wasn't asked for is empty.
        let answer = json!({"activities": [{}, {"id": 5, "progress": null, "user": null}]});
        let page: Page = serde_json::from_value(answer).unwrap();
        assert_eq!(page.activities[1].id, 5);
    }
}
