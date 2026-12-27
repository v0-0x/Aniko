//! Where plugins say they want to go: the paths of Seanime's pages.

use serde_json::{Value, json};

use crate::anilist::MediaId;
use crate::extensions::plugins::plain;
use crate::ui::cx::Route;
use crate::ui::pages::settings::parts::named;

/// The path of one of Sabiko's pages, and what's asked for there.
pub fn of(route: &Route) -> (&'static str, Value) {
    let path = match route {
        Route::Home => "/",
        Route::Search | Route::SearchManga | Route::Genre(..) | Route::Find(_) => "/search",
        Route::Discover => "/discover",
        Route::Library | Route::LibraryTools(_) => "/library",
        Route::Lists | Route::List(..) => "/lists",
        Route::Schedule => "/schedule",
        Route::Settings | Route::SettingsAt(_) => "/settings",
        Route::Downloads => "/downloads",
        Route::Torrents => "/torrent-list",
        Route::AutoDownloader => "/auto-downloader",
        Route::Extensions | Route::Marketplace => "/extensions",
        Route::Playlists | Route::Playlist(_) => "/playlists",
        Route::Stats => "/stats",
        Route::Server => "/server",
        Route::Profile(None) => "/profile",
        Route::Profile(Some(user)) => return ("/profile", json!({ "user": user })),
        Route::Year(_) => "/year",
        Route::Manga => "/manga",
        Route::Anime(id) | Route::AnimeDetails(id) | Route::AnimeTorrents(id, _) => {
            return ("/entry", json!({ "id": id.to_string() }));
        }
        Route::MangaEntry(id) => return ("/manga/entry", json!({ "id": id.to_string() })),
        Route::MangaReader(id, _) => return ("/manga/read", json!({ "id": id.to_string() })),
        Route::Plugin { plugin, page } => {
            return ("/webview", json!({ "plugin": plugin, "id": page }));
        }
    };
    (path, json!({}))
}

/// The page a path leads to: Home, when there's none like it.
pub fn route(path: &str, query: &Value) -> Route {
    let (path, in_path) = path.split_once('?').unwrap_or((path, ""));
    let asked = |name: &str| {
        let mut pairs = url::form_urlencoded::parse(in_path.as_bytes());
        let found = pairs.find(|(key, _)| key == name);
        found.map_or_else(|| plain(&query[name]), |(_, value)| value.into_owned())
    };
    let media = |to: fn(MediaId) -> Route, or: Route| asked("id").parse().map_or(or, to);
    match path.trim_end_matches('/') {
        "/entry" => media(Route::Anime, Route::Home),
        "/manga/entry" | "/manga/read" => media(Route::MangaEntry, Route::Manga),
        "/webview" => Route::Plugin {
            plugin: asked("plugin"),
            page: asked("id"),
        },
        "/search" => Route::Search,
        "/discover" => Route::Discover,
        "/library" | "/local" => Route::Library,
        "/lists" | "/anilist" => Route::Lists,
        "/profile" => Route::Profile(Some(asked("user")).filter(|user| !user.is_empty())),
        "/schedule" => Route::Schedule,
        "/settings" => named(&asked("tab")).map_or(Route::Settings, Route::SettingsAt),
        "/downloads" => Route::Downloads,
        "/torrent-list" => Route::Torrents,
        "/auto-downloader" => Route::AutoDownloader,
        "/extensions" => Route::Extensions,
        "/playlists" => Route::Playlists,
        "/stats" => Route::Stats,
        "/server" => Route::Server,
        "/year" => Route::Year(None),
        "/manga" => Route::Manga,
        _ => Route::Home,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::cx::Section;

    #[test]
    fn leads_there_and_back() {
        let plugin = Route::Plugin {
            plugin: "a".to_owned(),
            page: "webview1".to_owned(),
        };
        for there in [
            Route::Home,
            Route::Anime(21),
            Route::MangaEntry(5),
            Route::Extensions,
            plugin,
        ] {
            let (path, query) = of(&there);
            assert_eq!(route(path, &query), there);
        }
        let none = Value::Null;
        assert_eq!(route("/entry?id=7", &none), Route::Anime(7));
        assert_eq!(route("/entry", &none), Route::Home);
        assert_eq!(route("/elsewhere", &none), Route::Home);
        assert_eq!(route("/settings", &none), Route::Settings);
        let torrents = Route::SettingsAt(Section::Torrents);
        assert_eq!(route("/settings?tab=torrent-client", &none), torrents);
        assert_eq!(route("/settings", &json!({ "tab": "torrents" })), torrents);
    }
}
