//! AniList's GraphQL API.

use std::sync::{Arc, LazyLock};
use std::thread;
use std::time::Duration;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use super::types::{AiringEpisode, EntryUpdate, ListEntry, Media, MediaId, MediaKind, Viewer};
use crate::util::Error;
use crate::util::http::AGENT;

/// Where it's asked; `SABIKO_ANILIST` is for trying it against another one.
static ENDPOINT: LazyLock<String> = LazyLock::new(|| {
    std::env::var("SABIKO_ANILIST").unwrap_or_else(|_| "https://graphql.anilist.co".to_owned())
});
const ATTEMPTS: usize = 4;
const MAX_BODY: u64 = 64 << 20;

/// Why a request failed, as far as callers act on it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApiError {
    /// The token is invalid or expired.
    Unauthorized,
    /// No network, a timeout, AniList failing or its rate limit: the same
    /// request may work later.
    Unreachable(String),
    /// AniList answered, and said no. It may be it that's at fault: it says so
    /// while it's turned off, too.
    Refused(String),
    /// What was asked for isn't right, and never will be.
    Invalid(String),
    NotFound,
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unauthorized => f.write_str("your AniList login expired, please log in again"),
            Self::Unreachable(why) => write!(f, "AniList can't be reached just now ({why})"),
            Self::Refused(why) | Self::Invalid(why) => write!(f, "AniList: {why}"),
            Self::NotFound => f.write_str("AniList doesn't have that"),
        }
    }
}

impl From<ApiError> for crate::util::Error {
    fn from(e: ApiError) -> Self {
        Self(e.to_string())
    }
}

type ApiResult<T> = Result<T, ApiError>;

pub(super) const MEDIA_FIELDS: &str = "
    id idMal type format status season seasonYear episodes duration chapters volumes
    countryOfOrigin isAdult
    title { romaji english native userPreferred }
    synonyms
    coverImage { extraLarge large color }
    bannerImage genres averageScore meanScore popularity
    startDate { year month day }
    nextAiringEpisode { airingAt episode }";

const ENTRY_FIELDS: &str = "id mediaId status progress score(format: POINT_100) repeat updatedAt
    startedAt { year month day } completedAt { year month day }";

/// What a search asks for; everything left empty doesn't filter.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchParams {
    #[serde(rename = "type")]
    pub kind: MediaKind,
    pub search: Option<String>,
    pub genres: Vec<String>,
    pub genres_not: Vec<String>,
    pub tags: Vec<String>,
    pub tags_not: Vec<String>,
    pub season: Option<String>,
    pub season_year: Option<i32>,
    pub formats: Vec<String>,
    pub statuses: Vec<String>,
    pub country: Option<String>,
    pub sources: Vec<String>,
    pub start_after: Option<i32>,
    pub start_before: Option<i32>,
    pub score_above: Option<i32>,
    pub episodes_above: Option<i32>,
    pub episodes_below: Option<i32>,
    pub chapters_above: Option<i32>,
    pub chapters_below: Option<i32>,
    pub on_list: Option<bool>,
    pub sort: Vec<String>,
    pub is_adult: Option<bool>,
    pub ids: Vec<MediaId>,
    pub page: u32,
    pub per_page: u32,
}

/// Something a title is about, finer than a genre.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Tag {
    pub name: String,
    pub description: String,
    pub category: String,
    pub is_adult: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct MediaPage {
    pub page_info: PageInfo,
    pub media: Vec<Arc<Media>>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PageInfo {
    pub has_next_page: bool,
    /// How many there are on all pages, if that was asked for.
    pub total: i64,
}

/// The lists as AniList sends them, also how a copy is kept for offline use.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct RawCollection {
    pub lists: Vec<RawList>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct RawList {
    pub is_custom_list: bool,
    pub entries: Vec<ListEntry>,
}

impl RawCollection {
    pub fn entries(self) -> impl Iterator<Item = ListEntry> {
        self.lists
            .into_iter()
            .filter(|l| !l.is_custom_list)
            .flat_map(|l| l.entries)
    }
}

/// Variables without those that aren't set: AniList takes `null` for one, and
/// an empty list for none of them.
fn set_only(mut variables: Value) -> Value {
    if let Some(variables) = variables.as_object_mut() {
        variables.retain(|_, v| !v.is_null() && v.as_array().is_none_or(|all| !all.is_empty()));
    }
    variables
}

/// Runs queries, as the account of `token` when there's one.
#[derive(Debug, Clone, Default)]
pub struct Client {
    pub token: Option<String>,
}

impl Client {
    pub fn viewer(&self) -> ApiResult<Viewer> {
        self.query("{ Viewer { id name avatar { large } } }", Value::Null)
    }

    pub fn collection(&self, user_id: i64, kind: MediaKind) -> ApiResult<RawCollection> {
        self.query(
            &format!(
                "query ($userId: Int, $type: MediaType) {{
                    MediaListCollection(userId: $userId, type: $type, forceSingleCompletedList: true) {{
                        lists {{ isCustomList entries {{ {ENTRY_FIELDS} media {{ {MEDIA_FIELDS} }} }} }}
                    }}
                }}"
            ),
            json!({ "userId": user_id, "type": kind }),
        )
    }

    /// An anime with everything its page shows.
    pub fn media(&self, id: MediaId) -> ApiResult<Media> {
        self.query(
            &format!(
                "query ($id: Int) {{
                    Media(id: $id) {{
                        {MEDIA_FIELDS}
                        description(asHtml: false)
                        source(version: 3)
                        endDate {{ year month day }}
                        tags {{ name rank isMediaSpoiler }}
                        rankings {{ rank context season year }}
                        trailer {{ id site thumbnail }}
                        streamingEpisodes {{ title thumbnail }}
                        studios(isMain: true) {{ nodes {{ name }} }}
                        relations {{ edges {{ relationType(version: 2) node {{ {MEDIA_FIELDS} }} }} }}
                        recommendations(perPage: 14, sort: RATING_DESC) {{
                            nodes {{ mediaRecommendation {{ {MEDIA_FIELDS} }} }}
                        }}
                        characters(sort: [ROLE, RELEVANCE, ID], perPage: 16) {{
                            edges {{
                                role
                                node {{ name {{ full }} image {{ large }} }}
                                voiceActors(language: JAPANESE, sort: RELEVANCE) {{ name {{ full }} image {{ large }} }}
                            }}
                        }}
                    }}
                }}"
            ),
            json!({ "id": id }),
        )
    }

    pub fn search(&self, params: &SearchParams) -> ApiResult<MediaPage> {
        self.query(
            &format!(
                "query ($type: MediaType, $page: Int, $perPage: Int, $search: String, $genres: [String], $genresNot: [String],
                        $tags: [String], $tagsNot: [String], $season: MediaSeason, $seasonYear: Int, $formats: [MediaFormat],
                        $statuses: [MediaStatus], $country: CountryCode, $sources: [MediaSource], $startAfter: FuzzyDateInt,
                        $startBefore: FuzzyDateInt, $scoreAbove: Int, $episodesAbove: Int, $episodesBelow: Int,
                        $chaptersAbove: Int, $chaptersBelow: Int, $onList: Boolean, $sort: [MediaSort],
                        $isAdult: Boolean, $ids: [Int]) {{
                    Page(page: $page, perPage: $perPage) {{
                        pageInfo {{ hasNextPage }}
                        media(type: $type, search: $search, genre_in: $genres, genre_not_in: $genresNot, tag_in: $tags,
                              tag_not_in: $tagsNot, season: $season, seasonYear: $seasonYear, format_in: $formats,
                              status_in: $statuses, countryOfOrigin: $country, source_in: $sources,
                              startDate_greater: $startAfter, startDate_lesser: $startBefore,
                              averageScore_greater: $scoreAbove, episodes_greater: $episodesAbove,
                              episodes_lesser: $episodesBelow, chapters_greater: $chaptersAbove,
                              chapters_lesser: $chaptersBelow, onList: $onList, sort: $sort,
                              isAdult: $isAdult, id_in: $ids) {{ {MEDIA_FIELDS} }}
                    }}
                }}"
            ),
            set_only(json!(params)),
        )
    }

    /// Every tag there is.
    pub fn tags(&self) -> ApiResult<Vec<Tag>> {
        let query = "{ MediaTagCollection { name description category isAdult } }";
        self.query(query, Value::Null)
    }

    /// The tags of these that are sexual content, as far as enough of
    /// AniList's users say so.
    pub fn mature_tags(&self, ids: &[MediaId]) -> ApiResult<Vec<(MediaId, Vec<String>)>> {
        const ENOUGH: i32 = 60;
        #[derive(Default, Deserialize)]
        #[serde(default)]
        struct Page {
            media: Vec<Tagged>,
        }
        #[derive(Default, Deserialize)]
        #[serde(default)]
        struct Tagged {
            id: MediaId,
            tags: Vec<RankedTag>,
        }
        #[derive(Deserialize)]
        struct RankedTag {
            #[serde(flatten)]
            tag: Tag,
            #[serde(default)]
            rank: i32,
        }
        let query = "query ($ids: [Int]) {
            Page(perPage: 50) { media(id_in: $ids) { id tags { name category rank isAdult } } }
        }";
        let page: Page = self.query(query, json!({ "ids": ids }))?;
        let is_mature = |t: &RankedTag| {
            let category = t.tag.category.to_lowercase();
            t.tag.is_adult || category.starts_with("sexual content") && t.rank >= ENOUGH
        };
        let mature = |tags: Vec<RankedTag>| {
            let tags = tags.into_iter().filter(is_mature);
            tags.map(|t| t.tag.name).collect()
        };
        let media = page.media.into_iter();
        Ok(media.map(|m| (m.id, mature(m.tags))).collect())
    }

    /// Anime with what's related to them, only as far as [`Media`]'s id.
    pub fn with_relations(&self, ids: &[MediaId]) -> ApiResult<Vec<Media>> {
        let page: MediaPage = self.query(
            &format!(
                "query ($ids: [Int]) {{
                    Page(perPage: 50) {{
                        media(id_in: $ids, type: ANIME) {{
                            {MEDIA_FIELDS}
                            relations {{ edges {{ relationType(version: 2) node {{ id type }} }} }}
                        }}
                    }}
                }}"
            ),
            json!({ "ids": ids }),
        )?;
        Ok(page.media.into_iter().map(Arc::unwrap_or_clone).collect())
    }

    /// The episodes airing between two times, soonest first.
    pub fn schedule(&self, start: i64, end: i64) -> ApiResult<Vec<AiringEpisode>> {
        #[derive(Default, Deserialize)]
        #[serde(default, rename_all = "camelCase")]
        struct Page {
            page_info: PageInfo,
            airing_schedules: Vec<AiringEpisode>,
        }
        const MAX_PAGES: u32 = 12;
        let query = format!(
            "query ($page: Int, $start: Int, $end: Int) {{
                Page(page: $page, perPage: 50) {{
                    pageInfo {{ hasNextPage }}
                    airingSchedules(airingAt_greater: $start, airingAt_lesser: $end, sort: TIME) {{
                        airingAt episode media {{ {MEDIA_FIELDS} }}
                    }}
                }}
            }}"
        );
        let mut all = Vec::new();
        for page in 1..=MAX_PAGES {
            let got: Page =
                self.query(&query, json!({ "page": page, "start": start, "end": end }))?;
            all.extend(got.airing_schedules);
            if !got.page_info.has_next_page {
                break;
            }
        }
        Ok(all)
    }

    /// The episodes of some anime that aired since a time, the latest first.
    pub fn aired(&self, ids: &[MediaId], since: i64, now: i64) -> ApiResult<Vec<AiringEpisode>> {
        #[derive(Default, Deserialize)]
        #[serde(default, rename_all = "camelCase")]
        struct Page {
            airing_schedules: Vec<AiringEpisode>,
        }
        let query = format!(
            "query ($ids: [Int], $since: Int, $now: Int) {{
                Page(perPage: 50) {{
                    airingSchedules(mediaId_in: $ids, airingAt_greater: $since, airingAt_lesser: $now, sort: TIME_DESC) {{
                        airingAt episode media {{ {MEDIA_FIELDS} }}
                    }}
                }}
            }}"
        );
        let page: Page = self.query(&query, json!({ "ids": ids, "since": since, "now": now }))?;
        Ok(page.airing_schedules)
    }

    /// The user's entry for one anime as AniList has it now.
    pub fn list_entry(&self, user_id: i64, id: MediaId) -> ApiResult<Option<ListEntry>> {
        let entry = self.query(
            &format!(
                "query ($userId: Int, $mediaId: Int) {{
                    MediaList(userId: $userId, mediaId: $mediaId) {{ {ENTRY_FIELDS} }}
                }}"
            ),
            json!({ "userId": user_id, "mediaId": id }),
        );
        match entry {
            Err(ApiError::NotFound) => Ok(None),
            other => other.map(Some),
        }
    }

    pub fn save_entry(&self, update: &EntryUpdate) -> ApiResult<()> {
        let mut variables = Map::new();
        let mut set = |name: &str, value: Option<Value>| {
            if let Some(value) = value {
                variables.insert(name.to_owned(), value);
            }
        };
        set("mediaId", Some(json!(update.media_id)));
        set("status", update.status.map(|s| json!(s)));
        set("progress", update.progress.map(Value::from));
        set("scoreRaw", update.score.map(|s| json!(s.round() as i32)));
        set("repeat", update.repeat.map(Value::from));
        set("startedAt", update.started_at.map(|d| json!(d)));
        set("completedAt", update.completed_at.map(|d| json!(d)));
        self.query::<Value>(
            "mutation ($mediaId: Int, $status: MediaListStatus, $progress: Int, $scoreRaw: Int, $repeat: Int,
                       $startedAt: FuzzyDateInput, $completedAt: FuzzyDateInput) {
                SaveMediaListEntry(mediaId: $mediaId, status: $status, progress: $progress, scoreRaw: $scoreRaw,
                                   repeat: $repeat, startedAt: $startedAt, completedAt: $completedAt) { id }
            }",
            Value::Object(variables),
        )?;
        Ok(())
    }

    pub fn delete_entry(&self, entry_id: i64) -> ApiResult<()> {
        self.query::<Value>(
            "mutation ($id: Int) { DeleteMediaListEntry(id: $id) { deleted } }",
            json!({ "id": entry_id }),
        )?;
        Ok(())
    }

    /// Runs a query with a single root field, and returns that field.
    pub(super) fn query<T: DeserializeOwned>(&self, query: &str, variables: Value) -> ApiResult<T> {
        parse_root_field(self.ask(query, variables)?)
    }

    /// The same with several root fields, as one.
    pub(super) fn query_all<T: DeserializeOwned>(
        &self,
        query: &str,
        variables: Value,
    ) -> ApiResult<T> {
        parse(Value::Object(self.ask(query, variables)?))
    }

    /// Runs any query, and returns all it answers. Waits and tries again when
    /// AniList's rate limit says to.
    pub fn ask(&self, query: &str, variables: Value) -> ApiResult<Map<String, Value>> {
        let body = json!({ "query": query, "variables": variables });
        for attempt in 1..=ATTEMPTS {
            let last = attempt == ATTEMPTS;
            match self.send(&body) {
                Ok(Answer::Data(data)) => return Ok(data),
                Ok(Answer::RateLimited(wait)) if !last => thread::sleep(wait),
                Ok(Answer::RateLimited(_)) => {
                    return Err(ApiError::Unreachable("too many requests".into()));
                }
                // The connection failing once is often just that.
                Err(ApiError::Unreachable(_)) if attempt < 2 => {
                    thread::sleep(Duration::from_secs(1));
                }
                Err(e) => return Err(e),
            }
        }
        unreachable!("the last attempt always returns")
    }

    fn send(&self, body: &Value) -> ApiResult<Answer> {
        let mut request = AGENT
            .post(ENDPOINT.as_str())
            .header("Accept", "application/json");
        if let Some(token) = &self.token {
            request = request.header("Authorization", format!("Bearer {token}"));
        }
        let mut response = request
            .send_json(body)
            .map_err(|e| ApiError::Unreachable(Error::from(e).0))?;
        let status = response.status().as_u16();
        if status == 429 {
            let wait = response
                .headers()
                .get("Retry-After")
                .and_then(|v| v.to_str().ok()?.trim().parse::<u64>().ok())
                .unwrap_or(5);
            return Ok(Answer::RateLimited(Duration::from_secs(wait.clamp(1, 65))));
        }
        let raw = response
            .body_mut()
            .with_config()
            .limit(MAX_BODY)
            .read_to_vec()
            .map_err(|e| ApiError::Unreachable(Error::from(e).0))?;
        read_answer(status, &raw).map(Answer::Data)
    }
}

enum Answer {
    Data(Map<String, Value>),
    RateLimited(Duration),
}

fn read_answer(status: u16, raw: &[u8]) -> ApiResult<Map<String, Value>> {
    #[derive(Deserialize)]
    struct Response {
        data: Option<Map<String, Value>>,
        #[serde(default)]
        errors: Vec<GraphQlError>,
    }
    #[derive(Deserialize)]
    struct GraphQlError {
        message: String,
        status: Option<u16>,
    }
    let failed = |status: u16, why: String| match status {
        401 => ApiError::Unauthorized,
        400 => ApiError::Invalid(why),
        404 => ApiError::NotFound,
        408 | 429 | 500.. => ApiError::Unreachable(why),
        _ => ApiError::Refused(why),
    };
    let Ok(response) = serde_json::from_slice::<Response>(raw) else {
        // Not AniList's own answer: a gateway's error page, a captive portal.
        return Err(match status {
            401 => ApiError::Unauthorized,
            _ => ApiError::Unreachable(format!("bad response, HTTP {status}")),
        });
    };
    if let Some(error) = response.errors.into_iter().next() {
        if error.message.to_lowercase().contains("invalid token") {
            return Err(ApiError::Unauthorized);
        }
        return Err(failed(error.status.unwrap_or(status), error.message));
    }
    response
        .data
        .ok_or_else(|| failed(status, format!("no data, HTTP {status}")))
}

fn parse_root_field<T: DeserializeOwned>(data: Map<String, Value>) -> ApiResult<T> {
    let (_, field) = data.into_iter().next().ok_or(ApiError::NotFound)?;
    if field.is_null() {
        return Err(ApiError::NotFound);
    }
    parse(field)
}

fn parse<T: DeserializeOwned>(answer: Value) -> ApiResult<T> {
    serde_json::from_value(answer).map_err(|e| ApiError::Refused(format!("unexpected answer: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_failures_apart() {
        let read = |status, raw: &str| read_answer(status, raw.as_bytes()).unwrap_err();
        assert_eq!(
            read(
                400,
                r#"{"data":null,"errors":[{"message":"Invalid token","status":400}]}"#
            ),
            ApiError::Unauthorized
        );
        assert_eq!(
            read(
                404,
                r#"{"data":{"Media":null},"errors":[{"message":"Not Found.","status":404}]}"#
            ),
            ApiError::NotFound
        );
        assert!(matches!(read(502, "<html>"), ApiError::Unreachable(_)));
        assert!(matches!(
            read(
                400,
                r#"{"errors":[{"message":"Bad variable","status":400}]}"#
            ),
            ApiError::Invalid(_)
        ));
        assert!(matches!(
            read(
                403,
                r#"{"data":null,"errors":[{"message":"Temporarily disabled","status":403}]}"#
            ),
            ApiError::Refused(_)
        ));
    }

    #[test]
    fn reads_the_root_field() {
        let data = read_answer(200, br#"{"data":{"Viewer":{"id":3,"name":"a"}}}"#).unwrap();
        assert_eq!(parse_root_field::<Viewer>(data).unwrap().id, 3);
    }
}
