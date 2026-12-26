//! What this computer trusts, companies' own certificates among it.

use rustls_native_certs::load_native_certs;
use ureq::tls::RootCerts;

pub fn roots() -> RootCerts {
    RootCerts::PlatformVerifier
}

/// The same as certificates.
pub fn certificates() -> Vec<Vec<u8>> {
    let all = load_native_certs().certs.into_iter();
    all.map(|certificate| certificate.to_vec()).collect()
}
