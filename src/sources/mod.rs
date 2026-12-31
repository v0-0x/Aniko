//! The sites Aniko watches and reads from by itself. ani-cli and extensions
//! come next to them.

mod mangabats;
mod mangafreak;
mod players;

use std::sync::Arc;

use url::Url;

use self::mangabats::MangaBats;
use self::mangafreak::MangaFreak;
use self::players::Players;
use crate::backend::Backend;
use crate::providers::{MangaProvider, OnlineProvider};
use crate::util::{Error, Result};

/// All there are for watching but ani-cli. An extension that's on takes the
/// place of the source of its id: they know their manga by the same names.
pub fn online(backend: &Backend) -> Vec<Arc<dyn OnlineProvider>> {
    let mut all = backend.extensions.online_providers();
    if all.iter().all(|p| p.id() != Players.id()) {
        all.insert(0, Arc::new(Players));
    }
    all
}

/// All there are for reading. What was installed by hand comes first.
pub fn manga(backend: &Backend) -> Vec<Arc<dyn MangaProvider>> {
    let mut all = backend.extensions.manga_providers();
    let own: [Arc<dyn MangaProvider>; 2] = [Arc::new(MangaBats), Arc::new(MangaFreak)];
    for source in own {
        if all.iter().all(|p| p.id() != source.id()) {
            all.push(source);
        }
    }
    all
}

/// An address on a site, whatever is in the names it's made of.
fn address(site: &str, parts: &[&str]) -> Result<String> {
    let mut url = Url::parse(site).map_err(|e| Error(format!("{site}: {e}")))?;
    if let Ok(mut path) = url.path_segments_mut() {
        path.pop_if_empty().extend(parts);
    }
    Ok(url.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn makes_addresses() {
        let made = address("https://a.example", &["Find", "Who? Me/You"]).unwrap();
        assert_eq!(made, "https://a.example/Find/Who%3F%20Me%2FYou");
    }
}
