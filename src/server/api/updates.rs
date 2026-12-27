//! Newer versions of Sabiko, and what's new in this one.

use std::sync::Arc;

use axum::extract::State;
use axum::routing::{get, post};
use axum::{Extension, Json, Router};
use serde_json::{Value, json};

use super::Of;
use crate::backend::Backend;
use crate::changes::RELEASES;
use crate::routes::{Route, Section, ToolsTab};
use crate::server::guard::Caller;
use crate::server::reply::{Answer, json, only_here};
use crate::updates::{self, Version, short};

pub fn routes() -> Router<Arc<Backend>> {
    Router::new()
        .route("/api/releases", get(releases))
        .route("/api/updates", get(status))
        .route("/api/updates/check", post(check))
        .route("/api/updates/later", post(put_off))
        .route("/api/updates/install", post(install))
        .route("/api/updates/restart", post(restart))
}

/// Where the browser's page has what the window has at `route`.
fn address(route: &Route) -> Option<String> {
    let section = |section| match section {
        Section::Account | Section::Alerts => "account",
        Section::Appearance => "look",
        Section::Playback | Section::Discord | Section::Mpv => "playback",
        Section::Library => "library",
        Section::Online => "online",
        Section::Torrents => "torrents",
        Section::Manga => "manga",
        Section::Extensions => "extensions",
        Section::Devices => "devices",
        Section::Network | Section::Conversion => "network",
        Section::Desktop => "desktop",
        Section::Data | Section::Logs => "data",
        Section::Updates => "updates",
    };
    let tools = |tab| match tab {
        ToolsTab::Folders => "folders",
        ToolsTab::Unmatched => "unmatched",
        ToolsTab::Missing => "missing",
        ToolsTab::CleanUp => "cleanup",
        ToolsTab::Files => "files",
        ToolsTab::Ignored => "ignored",
    };
    let page = match route {
        Route::Home => "",
        Route::Search => "search",
        Route::SearchManga => "search?type=MANGA",
        Route::Discover => "discover",
        Route::Library => "library",
        Route::LibraryTools(tab) => return Some(format!("tools?tab={}", tools(*tab))),
        Route::Lists => "lists",
        Route::Schedule => "schedule",
        Route::Settings => "settings",
        Route::SettingsAt(at) => return Some(format!("settings?tab={}", section(*at))),
        Route::Profile(None) => "profile",
        Route::Downloads => "downloads",
        Route::Torrents => "torrents",
        Route::AutoDownloader => "auto",
        Route::Extensions | Route::Marketplace => "extensions",
        Route::Playlists => "playlists",
        Route::Stats => "stats",
        Route::Year(_) => "year",
        Route::Manga => "manga",
        Route::Server => "server",
        _ => return None,
    };
    Some(page.to_owned())
}

/// The newest first.
async fn releases() -> Json<Value> {
    let releases = RELEASES.iter().map(|release| {
        let changes = release.changes.iter().map(|change| {
            json!({
                "title": change.title,
                "text": change.text,
                "page": change.page.as_ref().and_then(address),
            })
        });
        json!({
            "id": release.id,
            "title": release.title,
            "changes": changes.collect::<Vec<_>>(),
        })
    });
    Json(releases.collect())
}

async fn status(State(backend): Of, Extension(caller): Extension<Caller>) -> Answer<Json<Value>> {
    json(backend, move |b| {
        let (here, status) = (Version::here(), b.updates.status());
        let latest = status.latest.as_ref();
        let error = status.error.as_ref();
        let mut all = json!({
            "here": here.name(),
            "commit": short(&here.commit),
            "latest": latest.map(|v| json!({"name": v.name(), "page": v.page})),
            "isAvailable": status.is_available,
            "changes": status.changes,
            "changeCount": status.change_count,
            "note": status.note,
            "checkedAt": status.checked_at,
            "isChecking": status.is_checking,
            "error": error.map(|(what, hint)| json!({"what": what, "hint": hint})),
            "stage": status.stage,
            "isInstalling": status.is_installing(),
        });
        // Only someone at this computer can install it.
        if caller.is_here() {
            let (can_install, how) = match updates::can_install() {
                Ok(how) => (true, how.to_owned()),
                Err(why) => (false, why),
            };
            all["canInstall"] = can_install.into();
            all["how"] = how.into();
            all["isPutOff"] = latest.is_some_and(|v| updates::is_put_off(b, v)).into();
            all["progress"] = json!(status.progress);
            all["message"] = status.message.into();
            all["log"] = status.log.into();
            all["command"] = status.command.into();
        }
        Ok(all)
    })
    .await
}

async fn check(State(backend): Of, Extension(caller): Extension<Caller>) -> Answer<Json<()>> {
    only_here(caller)?;
    json(backend, |b| {
        updates::check(b);
        Ok(())
    })
    .await
}

/// Doesn't offer the newest version on Home again.
async fn put_off(State(backend): Of, Extension(caller): Extension<Caller>) -> Answer<Json<()>> {
    only_here(caller)?;
    json(backend, |b| {
        if let Some(latest) = b.updates.status().latest {
            updates::put_off(b, &latest);
        }
        Ok(())
    })
    .await
}

async fn install(State(backend): Of, Extension(caller): Extension<Caller>) -> Answer<Json<()>> {
    only_here(caller)?;
    json(backend, updates::install).await
}

async fn restart(State(backend): Of, Extension(caller): Extension<Caller>) -> Answer<Json<()>> {
    only_here(caller)?;
    backend.restart();
    Ok(Json(()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_news_lead_to_pages() {
        let pages = RELEASES.iter().flat_map(|release| release.changes);
        for page in pages.filter_map(|change| change.page.as_ref()) {
            assert!(address(page).is_some(), "{page:?}");
        }
        let updates = Route::SettingsAt(Section::Updates);
        assert_eq!(address(&updates).unwrap(), "settings?tab=updates");
    }
}
