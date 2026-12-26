//! The HTTP client shared by everything that talks to the internet.

use std::io::Read;
use std::sync::LazyLock;
use std::time::Duration;

use serde::de::DeserializeOwned;
use ureq::tls::{RootCerts, TlsConfig};
use ureq::typestate::WithoutBody;
use ureq::{Agent, RequestBuilder};

use super::{Error, Result};

const MAX_BODY: u64 = 64 << 20;

/// Status codes aren't errors here: AniList explains its failures in the body.
pub static AGENT: LazyLock<Agent> = LazyLock::new(|| {
    Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(25)))
        .http_status_as_error(false)
        .user_agent(concat!("Sabiko/", env!("CARGO_PKG_VERSION")))
        .tls_config(
            TlsConfig::builder()
                .root_certs(RootCerts::PlatformVerifier)
                .build(),
        )
        .build()
        .into()
});

/// For programs on this computer or in this home: no proxy leads to those.
pub static LOCAL: LazyLock<Agent> = LazyLock::new(|| {
    Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(15)))
        .http_status_as_error(false)
        .proxy(None)
        .build()
        .into()
});

pub fn get_bytes(url: &str) -> Result<Vec<u8>> {
    get_bytes_with(url, [])
}

/// The same with headers; those without a value are left out.
pub fn get_bytes_with<'a>(
    url: &str,
    headers: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> Result<Vec<u8>> {
    let mut response = request(url, headers)
        .call()
        .map_err(|e| Error::new(e.to_string()))?;
    if !response.status().is_success() {
        return Err(Error(format!("{url}: {}", response.status())));
    }
    response
        .body_mut()
        .with_config()
        .limit(MAX_BODY)
        .read_to_vec()
        .map_err(|e| Error::new(e.to_string()))
}

/// The start of a file as text: enough of a playlist, without fetching all
/// of a video when it's that.
pub fn get_start<'a>(
    url: &str,
    headers: impl IntoIterator<Item = (&'a str, &'a str)>,
    timeout: Duration,
) -> Result<String> {
    let request = request(url, headers);
    let mut response = request
        .config()
        .timeout_global(Some(timeout))
        .build()
        .call()
        .map_err(|e| Error::new(e.to_string()))?;
    let mut start = Vec::new();
    let body = response.body_mut().as_reader();
    body.take(4 << 20).read_to_end(&mut start)?;
    Ok(String::from_utf8_lossy(&start).into_owned())
}

fn request<'a>(
    url: &str,
    headers: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> RequestBuilder<WithoutBody> {
    let headers = headers.into_iter().filter(|(_, value)| !value.is_empty());
    headers.fold(AGENT.get(url), |request, (name, value)| {
        request.header(name, value)
    })
}

pub fn get_json<T: DeserializeOwned>(url: &str) -> Result<T> {
    serde_json::from_slice(&get_bytes(url)?).map_err(|e| Error(format!("{url}: {e}")))
}
