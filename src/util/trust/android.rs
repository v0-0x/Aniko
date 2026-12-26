//! What browsers trust, by a list that's a part of Sabiko: Android only tells
//! apps what it trusts, not their programs, and old versions miss the newest.

use ureq::tls::RootCerts;
use webpki_root_certs::TLS_SERVER_ROOT_CERTS;

pub fn roots() -> RootCerts {
    RootCerts::WebPki
}

/// The same as certificates.
pub fn certificates() -> Vec<impl AsRef<[u8]>> {
    TLS_SERVER_ROOT_CERTS.to_vec()
}
