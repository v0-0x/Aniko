//! What the server answers with.

use std::sync::Arc;

use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::Serialize;
use serde_json::json;

use super::guard::Caller;
use crate::backend::Backend;
use crate::util::{Error, Result};

/// Why something can't be done, for the page to show.
#[derive(Debug)]
pub struct Failure(pub StatusCode, pub String);

impl Failure {
    pub fn new(status: StatusCode, text: impl Into<String>) -> Self {
        Self(status, text.into())
    }

    pub fn missing(text: &str) -> Self {
        Self::new(StatusCode::NOT_FOUND, text)
    }
}

impl From<Error> for Failure {
    fn from(e: Error) -> Self {
        Self(StatusCode::INTERNAL_SERVER_ERROR, e.0)
    }
}

impl From<std::io::Error> for Failure {
    fn from(e: std::io::Error) -> Self {
        Error::from(e).into()
    }
}

impl IntoResponse for Failure {
    fn into_response(self) -> Response {
        (self.0, Json(json!({ "error": self.1 }))).into_response()
    }
}

pub type Answer<T> = std::result::Result<T, Failure>;

/// Does something that takes a while off the threads that serve.
pub async fn work<T: Send + 'static>(
    backend: Arc<Backend>,
    job: impl FnOnce(&Arc<Backend>) -> Answer<T> + Send + 'static,
) -> Answer<T> {
    tokio::task::spawn_blocking(move || job(&backend))
        .await
        .unwrap_or_else(|e| Err(Error(format!("Aniko couldn't do that: {e}")).into()))
}

/// The same for what's answered as JSON.
pub async fn json<T: Serialize + Send + 'static>(
    backend: Arc<Backend>,
    job: impl FnOnce(&Arc<Backend>) -> Result<T> + Send + 'static,
) -> Answer<Json<T>> {
    work(backend, |b| Ok(Json(job(b)?))).await
}

/// Refuses other devices what only someone at this computer may do.
pub fn only_here(caller: Caller) -> Answer<()> {
    if caller.is_here() {
        return Ok(());
    }
    Err(Failure::new(
        StatusCode::FORBIDDEN,
        "That can only be changed on the computer Aniko runs on.",
    ))
}

/// Refuses other devices to delete what can't be brought back, unless they had
/// to give a password: without one anybody at home could.
pub fn may_delete(caller: Caller, backend: &Backend) -> Answer<()> {
    if caller.is_here() || !backend.settings().server.password.is_empty() {
        return Ok(());
    }
    Err(Failure::new(
        StatusCode::FORBIDDEN,
        "To delete from other devices, set a network password in Settings › Devices & network \
         on the computer Aniko runs on. Or delete it there.",
    ))
}
