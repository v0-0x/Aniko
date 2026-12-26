//! The HTTP client shared by everything that talks to the internet.

use std::sync::LazyLock;
use std::time::Duration;

use serde::de::DeserializeOwned;
use ureq::Agent;
use ureq::tls::{RootCerts, TlsConfig};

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

pub fn get_bytes(url: &str) -> Result<Vec<u8>> {
    let mut response = AGENT
        .get(url)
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

pub fn get_json<T: DeserializeOwned>(url: &str) -> Result<T> {
    serde_json::from_slice(&get_bytes(url)?).map_err(|e| Error(format!("{url}: {e}")))
}
