//! What parental controls keep away: it's not in the lists, in what's found
//! or on Discover, and has no page.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use super::service::{AniList, BATCH, Discover};
use super::types::{AiringEpisode, Collection, Media, MediaId, MediaKind};
use crate::share::{Reason, Rules, Subject};
use crate::util::{Error, Result};

const KEEP_TAGS: Duration = Duration::from_secs(7 * 24 * 3600);

fn tags_key(id: MediaId) -> String {
    format!("mature-tags:{id}")
}

/// The rules that are on here, and the lists without what they keep away.
#[derive(Default)]
pub struct Controls(Mutex<State>);

#[derive(Default)]
struct State {
    rules: Option<Arc<Rules>>,
    lists: HashMap<MediaKind, Shown>,
}

struct Shown {
    /// What it was made of.
    all: Arc<Collection>,
    allowed: Arc<Collection>,
}

impl Controls {
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn rules(&self) -> Option<Arc<Rules>> {
        self.state().rules.clone()
    }
}

impl AniList {
    /// Hides what these keep away from now on.
    pub fn follow_rules(&self, rules: Option<Rules>) {
        *self.controls.state() = State {
            rules: rules.map(Arc::new),
            lists: HashMap::new(),
        };
    }

    /// Finds out which anime on the lists the rules keep away by their tags,
    /// which the lists don't have.
    pub fn look_up_tags(&self) {
        let Some(rules) = self.controls.rules() else {
            return;
        };
        if !rules.no_adult || !rules.look_inside() {
            return;
        }
        for kind in MediaKind::ALL {
            let list = self.whole_list(kind);
            let ids: Vec<MediaId> = list.entries().iter().map(|e| e.media_id).collect();
            self.mature(&ids, true);
        }
        self.controls.state().lists.clear();
    }

    /// Those of these that some rules keep away, and why. Asks AniList for
    /// what isn't known of them.
    pub fn blocked(&self, rules: &Rules, ids: &[MediaId]) -> HashMap<MediaId, Reason> {
        let media = if rules.look_inside() {
            self.media_batch(ids)
        } else {
            HashMap::new()
        };
        let known = |id: &MediaId| {
            media
                .get(id)
                .cloned()
                .unwrap_or_else(|| Arc::new(only(*id)))
        };
        self.check(rules, ids.iter().map(known).collect(), true)
    }

    /// The same for anime that are known, but for their tags.
    fn check(
        &self,
        rules: &Rules,
        media: Vec<Arc<Media>>,
        may_ask: bool,
    ) -> HashMap<MediaId, Reason> {
        let mature = if rules.no_adult && rules.look_inside() {
            let ids: Vec<MediaId> = media.iter().map(|m| m.id).collect();
            self.mature(&ids, may_ask)
        } else {
            HashSet::new()
        };
        let reason = |m: &Arc<Media>| {
            let subject = Subject::new(m, mature.contains(&m.id));
            Some((m.id, rules.reason(subject)?))
        };
        media.iter().filter_map(reason).collect()
    }

    /// Those of these that AniList's users tagged as sexual content.
    fn mature(&self, ids: &[MediaId], may_ask: bool) -> HashSet<MediaId> {
        let mut found = HashSet::new();
        let mut unknown = Vec::new();
        for id in ids {
            let known: Option<Vec<String>> = if may_ask {
                self.db.cached(&tags_key(*id))
            } else {
                self.db.cached_stale(&tags_key(*id))
            };
            match known {
                Some(tags) if !tags.is_empty() => {
                    found.insert(*id);
                }
                Some(_) => {}
                None => unknown.push(*id),
            }
        }
        if !may_ask {
            return found;
        }
        for chunk in unknown.chunks(BATCH) {
            match self.client().mature_tags(chunk) {
                Ok(all) => {
                    for (id, tags) in all {
                        self.db.cache(&tags_key(id), &tags, KEEP_TAGS);
                        if !tags.is_empty() {
                            found.insert(id);
                        }
                    }
                }
                Err(e) => {
                    crate::log!("anilist: {e}");
                    break;
                }
            }
        }
        found
    }

    // --- what's shown ---------------------------------------------------------

    /// A list without what's kept away.
    pub(super) fn allowed_list(&self, kind: MediaKind, all: Arc<Collection>) -> Arc<Collection> {
        let mut state = self.controls.state();
        let Some(rules) = state.rules.clone() else {
            return all;
        };
        if let Some(shown) = state.lists.get(&kind)
            && Arc::ptr_eq(&shown.all, &all)
        {
            return Arc::clone(&shown.allowed);
        }
        let media = all.entries().iter().map(|e| Arc::clone(&e.media));
        // Without asking: this is drawn right away.
        let blocked = self.check(&rules, media.collect(), false);
        let allowed = all
            .entries()
            .iter()
            .filter(|e| !blocked.contains_key(&e.media_id))
            .cloned();
        let shown = Shown {
            allowed: Arc::new(Collection::new(allowed)),
            all,
        };
        let allowed = Arc::clone(&shown.allowed);
        state.lists.insert(kind, shown);
        allowed
    }

    /// Takes what's kept away out of a row.
    pub(super) fn keep_allowed(&self, media: &mut Vec<Arc<Media>>, may_ask: bool) {
        if let Some(rules) = self.controls.rules() {
            let blocked = self.check(&rules, media.clone(), may_ask);
            media.retain(|m| !blocked.contains_key(&m.id));
        }
    }

    pub(super) fn allowed_discover(&self, mut discover: Discover, may_ask: bool) -> Discover {
        for row in [
            &mut discover.trending,
            &mut discover.this_season,
            &mut discover.next_season,
            &mut discover.popular,
            &mut discover.top_rated,
        ] {
            self.keep_allowed(row, may_ask);
        }
        discover
    }

    pub(super) fn allowed_episodes(&self, mut episodes: Vec<AiringEpisode>) -> Vec<AiringEpisode> {
        if let Some(rules) = self.controls.rules() {
            let media = episodes.iter().filter_map(|e| e.media.clone()).collect();
            let blocked = self.check(&rules, media, true);
            episodes.retain(|e| {
                let id = e.media.as_ref().map(|m| m.id);
                !id.is_some_and(|id| blocked.contains_key(&id))
            });
        }
        episodes
    }

    /// An anime's page without others that are kept away; an error for one
    /// that is itself.
    pub(super) fn allowed_page(&self, media: Arc<Media>, may_ask: bool) -> Result<Arc<Media>> {
        let Some(rules) = self.controls.rules() else {
            return Ok(media);
        };
        let related = media.relations.edges.iter().filter_map(|e| e.node.clone());
        let recommended = media.recommendations.nodes.iter();
        let recommended = recommended.filter_map(|r| r.media_recommendation.clone());
        let all = std::iter::once(Arc::clone(&media))
            .chain(related)
            .chain(recommended)
            .collect();
        let blocked = self.check(&rules, all, may_ask);
        if let Some(reason) = blocked.get(&media.id) {
            return Err(Error(reason.message()));
        }
        let mut page = Arc::unwrap_or_clone(media);
        let is_allowed = |media: &Option<Arc<Media>>| {
            !media.as_ref().is_some_and(|m| blocked.contains_key(&m.id))
        };
        page.relations.edges.retain(|e| is_allowed(&e.node));
        page.recommendations
            .nodes
            .retain(|r| is_allowed(&r.media_recommendation));
        Ok(Arc::new(page))
    }

    /// Whether the rules here let it be shown, as far as it's known.
    pub fn is_allowed(&self, id: MediaId) -> bool {
        let Some(rules) = self.controls.rules() else {
            return true;
        };
        let media = self.known_media(id).unwrap_or_else(|| Arc::new(only(id)));
        self.check(&rules, vec![media], false).is_empty()
    }
}

/// An anime of which nothing else is known.
fn only(id: MediaId) -> Media {
    Media {
        id,
        ..Media::default()
    }
}

#[cfg(test)]
mod tests {
    use super::super::types::ListEntry;
    use super::*;
    use crate::db::Db;

    #[test]
    fn hides_what_isnt_allowed() {
        let db = Arc::new(Db::in_memory());
        let anilist = AniList::new(Arc::clone(&db));
        let entry = |id, genre: &str| ListEntry {
            media_id: id,
            media: Arc::new(Media {
                genres: vec![genre.to_owned()],
                ..only(id)
            }),
            ..ListEntry::default()
        };
        let all = Arc::new(Collection::new([
            entry(1, "Drama"),
            entry(2, "Horror"),
            entry(3, "Drama"),
        ]));
        let ids = |list: &Collection| {
            list.entries()
                .iter()
                .map(|e| e.media_id)
                .collect::<Vec<_>>()
        };
        let shown = || anilist.allowed_list(MediaKind::Anime, Arc::clone(&all));
        assert_eq!(ids(&shown()), [1, 2, 3]);
        anilist.follow_rules(Some(Rules {
            genres: vec!["Horror".into()],
            no_adult: true,
            ..Rules::default()
        }));
        assert_eq!(ids(&shown()), [1, 3]);
        // Its tags say what its genres don't.
        db.cache(&tags_key(3), &["Nudity"], KEEP_TAGS);
        anilist.controls.state().lists.clear();
        assert_eq!(ids(&shown()), [1]);
        assert!(!anilist.is_allowed(3) && anilist.is_allowed(1));
        let page = anilist.allowed_page(Arc::clone(&all.entries()[1].media), false);
        assert!(page.unwrap_err().0.contains("Horror"));
        anilist.follow_rules(None);
        assert_eq!(ids(&shown()), [1, 2, 3]);
    }
}
