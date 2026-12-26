//! Pictures: AniList's and others', kept here the way the window keeps them.

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::Router;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use serde::Deserialize;

use super::Of;
use crate::backend::Backend;
use crate::server::reply::{Answer, Failure, work};
use crate::util::picture;
use crate::{extensions, images, manga, paths};

pub fn routes() -> Router<Arc<Backend>> {
    Router::new().route("/api/picture", get(picture))
}

/// A picture with its kind. Nothing else is given: a file with a script in it
/// may call itself a picture too.
pub fn answer(bytes: Vec<u8>) -> Answer<Response> {
    let kind = match manga::picture_type(&bytes) {
        Some("jpg") => "image/jpeg",
        Some("png") => "image/png",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("avif") => "image/avif",
        // Browsers don't run what's in one that's shown as a picture, nor in
        // any answer from here.
        _ if picture::is_svg(&bytes) => "image/svg+xml",
        _ => {
            let text = "That isn't a picture.";
            return Err(Failure::new(StatusCode::UNSUPPORTED_MEDIA_TYPE, text));
        }
    };
    let headers = [
        (CONTENT_TYPE, kind),
        (CACHE_CONTROL, "private, max-age=604800"),
    ];
    Ok((headers, bytes).into_response())
}

#[derive(Deserialize)]
struct Asked {
    url: String,
}

async fn picture(State(backend): Of, Query(ask): Query<Asked>) -> Answer<Response> {
    if !ask.url.starts_with("https://") && !ask.url.starts_with("http://") {
        return Err(Failure::missing("That isn't a picture's address."));
    }
    work(backend, move |_| {
        // The address may be from anywhere: it mustn't lead into this home.
        let fetch = || extensions::picture(&ask.url, &BTreeMap::new());
        answer(images::kept(&paths::image_cache_dir(), &ask.url, fetch)?)
    })
    .await
}
