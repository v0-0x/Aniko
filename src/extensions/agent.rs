//! What passes on the streams of extensions to the browsers they're shared
//! with: like the extensions, it only reaches the internet.

use std::io;
use std::time::Duration;

use ureq::config::Config;
use ureq::http::Uri;
use ureq::tls::{RootCerts, TlsConfig};
use ureq::unversioned::resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{ConnectionDetails, Connector, DefaultConnector, NextTimeout};
use ureq::{Agent, Proxy};
use url::Url;

use super::fetch::BROWSER;
use super::reach;
use crate::util::Error;
use crate::util::http::stop_offline;

const TIMEOUT: Duration = Duration::from_secs(35);

pub fn agent() -> Agent {
    let tls = TlsConfig::builder().root_certs(RootCerts::PlatformVerifier);
    let config = Agent::config_builder()
        .timeout_global(Some(TIMEOUT))
        .http_status_as_error(false)
        .max_redirects_will_error(false)
        .user_agent(BROWSER)
        .middleware(stop_offline)
        .tls_config(tls.build())
        .build();
    let gate = Gate {
        proxy: config.proxy().cloned(),
    };
    let names = PublicOnly {
        names: DefaultResolver::default(),
        gate: gate.clone(),
    };
    Agent::with_parts(config, gate.chain(DefaultConnector::default()), names)
}

/// Asked before anything is connected to, also what an address leads to.
/// Behind a proxy that's the only check: names are looked up there.
#[derive(Debug, Clone)]
struct Gate {
    /// The user's own, which is often on this computer.
    proxy: Option<Proxy>,
}

impl Gate {
    fn is_proxy(&self, uri: &Uri) -> bool {
        let is_it = |proxy: &Proxy| {
            let port = uri.port_u16().unwrap_or(80);
            uri.host() == Some(proxy.host()) && port == proxy.port()
        };
        self.proxy.as_ref().is_some_and(is_it)
    }

    fn check(&self, uri: &Uri) -> Result<(), ureq::Error> {
        if self.is_proxy(uri) {
            return Ok(());
        }
        let url = Url::parse(&uri.to_string()).map_err(|e| refused(Error(e.to_string())))?;
        reach::host(&url).map(drop).map_err(refused)
    }
}

impl Connector for Gate {
    type Out = ();

    fn connect(
        &self,
        details: &ConnectionDetails<'_>,
        _: Option<()>,
    ) -> Result<Option<()>, ureq::Error> {
        self.check(details.uri).map(|()| None)
    }
}

/// Looks up names as usual, but only finds public addresses.
#[derive(Debug)]
struct PublicOnly {
    names: DefaultResolver,
    gate: Gate,
}

impl Resolver for PublicOnly {
    fn resolve(
        &self,
        uri: &Uri,
        config: &Config,
        timeout: NextTimeout,
    ) -> Result<ResolvedSocketAddrs, ureq::Error> {
        let found = self.names.resolve(uri, config, timeout)?;
        if !self.gate.is_proxy(uri) {
            reach::public(found.iter().copied()).map_err(refused)?;
        }
        Ok(found)
    }
}

fn refused(why: Error) -> ureq::Error {
    io::Error::new(io::ErrorKind::PermissionDenied, why.0).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_out_of_the_home() {
        let gate = Gate {
            proxy: Proxy::new("http://127.0.0.1:3128").ok(),
        };
        let is_open = |url: &str| gate.check(&url.parse().unwrap()).is_ok();
        assert!(is_open("https://example.com/a.m3u8"));
        assert!(is_open("http://127.0.0.1:3128/"));
        for url in [
            "http://127.0.0.1:8080/",
            "http://localhost/",
            "http://192.168.1.1/",
            "http://[::1]/",
            "http://nas.local/",
        ] {
            assert!(!is_open(url), "{url}");
        }
    }
}
