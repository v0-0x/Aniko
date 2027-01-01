//! Who this computer is to the others, and how requests between two of them
//! are proven.
//!
//! Each has a key pair (X25519), and is known by a fingerprint of its public
//! key. Two of them get the same secret from their keys, with which one signs
//! its requests and the other its answers: with their time and a number that's
//! used once, so nobody else can make them, change them or send them again.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use axum::http::HeaderMap;
use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use data_encoding::{BASE32_NOPAD, HEXLOWER};
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use url::form_urlencoded;
use x25519_dalek::{PublicKey, StaticSecret};

use super::peers::clean_name;
use crate::db::Db;
use crate::util::{Error, Result};

const KEY: &str = "share:identity";

const ID: &str = "x-kumo-peer-id";
const PUBLIC_KEY: &str = "x-kumo-peer-key";
const NAME: &str = "x-kumo-peer-name";
const PORT: &str = "x-kumo-peer-port";
const TOKEN: &str = "x-kumo-peer-token";
/// The AniList account that's logged in there; left out without one.
const USER: &str = "x-kumo-peer-user";
/// When a request was made, by the clock of who it goes to.
const TIME: &str = "x-kumo-peer-time";
const NONCE: &str = "x-kumo-peer-nonce";
/// Proves that an answer comes from who was asked.
pub const REPLY: &str = "x-kumo-peer-reply";

/// Proves what an answer says. Aniko doesn't send it.
pub const REPLY_BODY: &str = "x-kumo-peer-reply-body";

/// How far a request's time may be from the clock here, in seconds.
pub const CLOCK_SKEW: i64 = 5 * 60;
/// How long a player may go on asking for a file with the headers it got.
const TICKET_FOR: i64 = 12 * 3600;

/// The path a ticket is for.
pub const FILE: &str = "/api/peer/local/file";

const EMPTY: &str = "";

/// The nonces kept before those whose time is over are dropped.
const MANY_NONCES: usize = 4096;
const PRUNE_EVERY: Duration = Duration::from_secs(10);

#[derive(Serialize, Deserialize)]
struct Saved {
    private: String,
}

pub struct Identity {
    pub id: String,
    secret: StaticSecret,
    public: PublicKey,
    used: Mutex<Used>,
}

/// The nonces that were used, and until when they count.
#[derive(Default)]
struct Used {
    nonces: HashMap<String, i64>,
    pruned: Option<Instant>,
}

/// Another computer's public key, which its id is the fingerprint of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeerKey(PublicKey);

impl PeerKey {
    pub fn parse(id: &str, base64: &str) -> Result<Self> {
        let bytes = BASE64_STANDARD.decode(base64).ok();
        let bytes: [u8; 32] = bytes
            .and_then(|b| b.try_into().ok())
            .ok_or_else(|| Error::new("bad public key"))?;
        if fingerprint(&bytes) != id {
            return Err(Error::new("the public key doesn't match the ID"));
        }
        Ok(Self(PublicKey::from(bytes)))
    }

    pub fn to_base64(&self) -> String {
        BASE64_STANDARD.encode(self.0.as_bytes())
    }
}

fn fingerprint(public: &[u8]) -> String {
    BASE32_NOPAD
        .encode(&Sha256::digest(public)[..10])
        .to_lowercase()
}

pub fn random<const N: usize>() -> Result<[u8; N]> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(|e| Error::new(e.to_string()))?;
    Ok(bytes)
}

/// A request, before who it's from is known to be true.
pub struct Asked<'a> {
    pub method: &'a str,
    /// With its query, as it was sent.
    pub path: &'a str,
    pub headers: &'a HeaderMap,
    pub body: &'a [u8],
}

impl Asked<'_> {
    fn header(&self, name: &str) -> &str {
        let value = self.headers.get(name);
        value.and_then(|v| v.to_str().ok()).unwrap_or_default()
    }

    /// Who it says it's from.
    pub fn id(&self) -> &str {
        self.header(ID)
    }

    fn is_ticket(&self) -> bool {
        let path = self.path.split('?').next();
        self.method == "GET" && path == Some(FILE)
    }
}

/// Who a request is from, once that's proven.
#[derive(Debug, Clone)]
pub struct Sender {
    pub id: String,
    pub key: PeerKey,
    pub name: String,
    pub port: u16,
    /// 0 without an AniList account.
    pub user: i64,
    /// It's a player's, which repeats it and may be elsewhere.
    pub is_ticket: bool,
}

/// What a request was signed with, which its answer is too.
#[derive(Debug, Clone)]
pub struct Signature {
    key: Vec<u8>,
    nonce: String,
}

impl Signature {
    /// What proves the answer, with the date it has.
    pub fn reply(&self, date: &str) -> String {
        HEXLOWER.encode(&mac(&self.key, ["reply", &self.nonce, date]))
    }

    pub fn is_reply(&self, reply: &str, date: &str) -> bool {
        is_proof(mac_of(&self.key, ["reply", &self.nonce, date]), reply)
    }

    /// The same for what the answer says.
    pub fn reply_body(&self, said: &Said<'_>) -> String {
        HEXLOWER.encode(&self.mac_of_body(said).finalize().into_bytes())
    }

    pub fn is_reply_body(&self, proof: &str, said: &Said<'_>) -> bool {
        is_proof(self.mac_of_body(said), proof)
    }

    fn mac_of_body(&self, said: &Said<'_>) -> Hmac<Sha256> {
        let (status, body) = (said.status.to_string(), digest(said.body));
        let parts = [
            "reply-body",
            &self.nonce,
            said.date,
            &status,
            said.kind,
            &body,
        ];
        mac_of(&self.key, parts)
    }

    /// Whether it's a ticket's: what comes for that is a file, sent as it's
    /// read.
    pub fn is_for_ticket(&self) -> bool {
        self.nonce.is_empty()
    }
}

/// An answer, as its proof is made of it.
pub struct Said<'a> {
    pub date: &'a str,
    pub status: u16,
    /// Its content type.
    pub kind: &'a str,
    pub body: &'a [u8],
}

/// What a request can't be answered for.
#[derive(Debug)]
pub struct Unproven {
    pub reason: Error,
    /// Set when it does come from who it says, but not at the right time: the
    /// answer proves what time it is here.
    pub signature: Option<Signature>,
}

fn unproven(reason: &str) -> Unproven {
    Unproven {
        reason: Error::new(reason),
        signature: None,
    }
}

/// Who asks, and as whom.
pub struct Asker {
    pub name: String,
    pub port: u16,
    pub user: i64,
}

impl Identity {
    /// This computer's, made the first time.
    pub fn load(db: &Db) -> Result<Self> {
        let saved = db.get_kv::<Saved>(KEY);
        let known = saved.and_then(|s| BASE64_STANDARD.decode(s.private).ok());
        if let Some(bytes) = known.and_then(|b| b.try_into().ok()) {
            return Ok(Self::new(bytes));
        }
        let bytes = random()?;
        let private = BASE64_STANDARD.encode(bytes);
        db.set_kv(KEY, &Saved { private })?;
        Ok(Self::new(bytes))
    }

    fn new(bytes: [u8; 32]) -> Self {
        let secret = StaticSecret::from(bytes);
        let public = PublicKey::from(&secret);
        Self {
            id: fingerprint(public.as_bytes()),
            secret,
            public,
            used: Mutex::default(),
        }
    }

    pub fn public_key(&self) -> String {
        BASE64_STANDARD.encode(self.public.as_bytes())
    }

    /// What this computer and that one have in common, for a purpose.
    fn secret(&self, peer: &PeerKey, purpose: &str) -> Result<Vec<u8>> {
        let shared = self.secret.diffie_hellman(&peer.0);
        if !shared.was_contributory() {
            return Err(Error::new("bad public key"));
        }
        let mut mac = keyed(shared.as_bytes());
        mac.update(purpose.as_bytes());
        Ok(mac.finalize().into_bytes().to_vec())
    }

    fn signing_key(&self, peer: &PeerKey, guest: &str, host: &str) -> Result<Vec<u8>> {
        self.secret(peer, &format!("kumo-share-v2|guest={guest}|host={host}"))
    }

    // --- secrets --------------------------------------------------------------

    fn cipher(&self, peer: &PeerKey, guest: &str, host: &str) -> Result<Aes256Gcm> {
        let purpose = format!("kumo-share-v1|seal|guest={guest}|host={host}");
        let key = self.secret(peer, &purpose)?;
        Aes256Gcm::new_from_slice(&key).map_err(|e| Error::new(e.to_string()))
    }

    /// Encrypts something so that only `peer` can read it.
    pub fn seal(&self, peer: &PeerKey, guest: &str, host: &str, text: &str) -> Result<String> {
        let nonce: [u8; 12] = random()?;
        let cipher = self.cipher(peer, guest, host)?;
        let sealed = cipher
            .encrypt(&Nonce::from(nonce), text.as_bytes())
            .map_err(|e| Error::new(e.to_string()))?;
        Ok(BASE64_STANDARD.encode([&nonce[..], &sealed].concat()))
    }

    /// Reads what `peer` sealed for this computer.
    pub fn open(&self, peer: &PeerKey, guest: &str, host: &str, sealed: &str) -> Result<String> {
        let unreadable = || Error::new("what it sent can't be read");
        let bytes = BASE64_STANDARD.decode(sealed).map_err(|_| unreadable())?;
        let (nonce, sealed) = bytes.split_first_chunk::<12>().ok_or_else(unreadable)?;
        let plain = self
            .cipher(peer, guest, host)?
            .decrypt(&Nonce::from(*nonce), sealed)
            .map_err(|_| unreadable())?;
        String::from_utf8(plain).map_err(|_| unreadable())
    }

    // --- requests -------------------------------------------------------------

    /// The headers that prove a request to `host`, made at `now` by its clock.
    /// With a `ticket`, a player may repeat it for a while.
    pub fn sign(
        &self,
        (host, key): (&str, &PeerKey),
        asker: &Asker,
        (method, path, body): (&str, &str, &[u8]),
        now: i64,
        ticket: bool,
    ) -> Result<(Vec<(&'static str, String)>, Signature)> {
        let nonce = if ticket {
            String::new()
        } else {
            HEXLOWER.encode(&random::<16>()?)
        };
        let name: String = form_urlencoded::byte_serialize(asker.name.as_bytes()).collect();
        let port = asker.port.to_string();
        let user = if asker.user > 0 {
            asker.user.to_string()
        } else {
            String::new()
        };
        let time = now.to_string();
        let key = self.signing_key(key, &self.id, host)?;
        let parts = [
            "request",
            method,
            path,
            &time,
            &nonce,
            &name,
            &port,
            &user,
            &digest(body),
        ];
        let token = HEXLOWER.encode(&mac(&key, parts));
        let mut headers = vec![
            (ID, self.id.clone()),
            (PUBLIC_KEY, self.public_key()),
            (NAME, name),
            (PORT, port),
            (TIME, time),
            (NONCE, nonce.clone()),
            (TOKEN, token),
        ];
        if !user.is_empty() {
            headers.push((USER, user));
        }
        Ok((headers, Signature { key, nonce }))
    }

    /// Checks that a request comes from who it says, as it was made, now and
    /// for the first time.
    pub fn verify(&self, asked: &Asked<'_>, now: i64) -> Result<(Sender, Signature), Unproven> {
        let id = asked.id();
        let refused = |e: Error| Unproven {
            reason: e,
            signature: None,
        };
        let key = PeerKey::parse(id, asked.header(PUBLIC_KEY)).map_err(refused)?;
        let time = asked.header(TIME);
        if time.is_empty() {
            return Err(unproven("that one is older than this one: update it"));
        }
        let signing = self.signing_key(&key, id, &self.id).map_err(refused)?;
        let nonce = asked.header(NONCE);
        let parts = [
            "request",
            asked.method,
            asked.path,
            time,
            nonce,
            asked.header(NAME),
            asked.header(PORT),
            asked.header(USER),
            &digest(asked.body),
        ];
        let token = HEXLOWER.decode(asked.header(TOKEN).as_bytes());
        let is_right = token.is_ok_and(|t| mac_of(&signing, parts).verify_slice(&t).is_ok());
        if !is_right {
            return Err(unproven("wrong token"));
        }
        let signature = Signature {
            key: signing,
            nonce: nonce.to_owned(),
        };
        let is_ticket = nonce == EMPTY && asked.is_ticket();
        if let Err(reason) = self.check_time(time, nonce, is_ticket, now) {
            return Err(Unproven {
                reason: Error::new(reason),
                signature: Some(signature),
            });
        }
        let name = form_urlencoded::parse(asked.header(NAME).as_bytes()).next();
        let sender = Sender {
            id: id.to_owned(),
            key,
            name: clean_name(&name.map(|(name, _)| name).unwrap_or_default()),
            port: asked.header(PORT).parse().unwrap_or(0),
            user: asked.header(USER).parse().unwrap_or(0),
            is_ticket,
        };
        Ok((sender, signature))
    }

    fn check_time(
        &self,
        time: &str,
        nonce: &str,
        is_ticket: bool,
        now: i64,
    ) -> Result<(), &'static str> {
        const CLOCKS: &str = "the clocks of the two devices are too far apart";
        let at: i64 = time.parse().map_err(|_| "bad time")?;
        let oldest = if is_ticket { TICKET_FOR } else { CLOCK_SKEW };
        if !is_ticket && (nonce.is_empty() || nonce.len() > 64) {
            return Err("no nonce");
        }
        if at < now.saturating_sub(oldest) || at > now.saturating_add(CLOCK_SKEW) {
            return Err(CLOCKS);
        }
        if !is_ticket && !self.is_first_use(nonce, at + CLOCK_SKEW, now) {
            return Err("a request sent again");
        }
        Ok(())
    }

    fn is_first_use(&self, nonce: &str, until: i64, now: i64) -> bool {
        let mut used = self.used.lock().unwrap_or_else(PoisonError::into_inner);
        let is_due = used.pruned.is_none_or(|at| at.elapsed() > PRUNE_EVERY);
        if used.nonces.len() > MANY_NONCES && is_due {
            used.nonces.retain(|_, until| *until >= now);
            used.pruned = Some(Instant::now());
        }
        used.nonces.insert(nonce.to_owned(), until).is_none()
    }
}

fn digest(body: &[u8]) -> String {
    HEXLOWER.encode(&Sha256::digest(body))
}

fn keyed(key: &[u8]) -> Hmac<Sha256> {
    <Hmac<Sha256> as KeyInit>::new_from_slice(key).expect("HMAC takes a key of any length")
}

fn is_proof(mac: Hmac<Sha256>, proof: &str) -> bool {
    let proof = HEXLOWER.decode(proof.as_bytes());
    proof.is_ok_and(|proof| mac.verify_slice(&proof).is_ok())
}

/// Each part with its length before it, so that none can pass for another.
fn mac_of<const N: usize>(key: &[u8], parts: [&str; N]) -> Hmac<Sha256> {
    let mut mac = keyed(key);
    for part in parts {
        mac.update(format!("{}:{part}", part.len()).as_bytes());
    }
    mac
}

fn mac<const N: usize>(key: &[u8], parts: [&str; N]) -> Vec<u8> {
    mac_of(key, parts).finalize().into_bytes().to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;

    // What the Electron Aniko makes of the same keys and requests.
    const GUEST: &str = "vkup75ydwufsff7u";
    const HOST: &str = "53jyliso66lwvxpf";
    const BODY: &[u8] = br#"[{"mediaId":1}]"#;
    const PATH: &str = "/api/peer/history?after=7&x=a%20b";
    const NONCE_USED: &str = "00112233445566778899aabbccddeeff";
    const PROOF: &str = "6bd681a6371861e4fad472738450d857421e77fc9d9123b7829c263b9925bb54";
    const DATE: &str = "Tue, 14 Nov 2023 22:13:20 GMT";
    const NOW: i64 = 1_700_000_000;

    fn identity(first: u8) -> Identity {
        Identity::new(std::array::from_fn(|i| first + i as u8))
    }

    fn key(of: &Identity) -> PeerKey {
        PeerKey::parse(&of.id, &of.public_key()).unwrap()
    }

    fn headers(list: Vec<(&'static str, String)>) -> HeaderMap {
        list.into_iter()
            .map(|(name, value)| (name.parse().unwrap(), value.parse().unwrap()))
            .collect::<HeaderMap>()
    }

    fn aniko_request() -> HeaderMap {
        let list = [
            (ID, GUEST),
            (PUBLIC_KEY, "B6N8vBQgk8i3VdwbEOhstCY3StFqqFPtC9/AsrhtHHw="),
            (NAME, "Caf%C3%A9+TV"),
            (PORT, "43311"),
            (USER, "42"),
            (TIME, "1700000000"),
            (NONCE, NONCE_USED),
            (TOKEN, PROOF),
        ];
        headers(list.map(|(name, value)| (name, value.to_owned())).into())
    }

    fn asked<'a>(headers: &'a HeaderMap, path: &'a str) -> Asked<'a> {
        Asked {
            method: "POST",
            path,
            headers,
            body: BODY,
        }
    }

    #[test]
    fn has_the_ids_aniko_gives() {
        assert_eq!(identity(1).id, GUEST);
        assert_eq!(identity(101).id, HOST);
        assert!(PeerKey::parse(GUEST, &identity(101).public_key()).is_err());
        assert!(PeerKey::parse(GUEST, "AAAA").is_err());
    }

    #[test]
    fn takes_anikos_requests_once() {
        let host = identity(101);
        let headers = aniko_request();
        let (sender, signature) = host.verify(&asked(&headers, PATH), NOW + 60).unwrap();
        assert_eq!(sender.name, "Café TV");
        assert_eq!((sender.port, sender.user), (43311, 42));
        assert!(!sender.is_ticket);
        let reply = signature.reply(DATE);
        assert_eq!(
            reply,
            "7a31dc7ace112f263a160695809650334a093bc50be2ca5dd8e50c68d8eb3513"
        );
        assert!(signature.is_reply(&reply, DATE));
        assert!(!signature.is_reply(&reply, "Tue, 14 Nov 2023 22:13:21 GMT"));

        let said = |status, body| Said {
            date: DATE,
            status,
            kind: "application/json",
            body,
        };
        let proof = signature.reply_body(&said(200, b"[]"));
        assert!(signature.is_reply_body(&proof, &said(200, b"[]")));
        assert!(!signature.is_reply_body(&proof, &said(200, b"[1]")));
        assert!(!signature.is_reply_body(&proof, &said(500, b"[]")));
        assert!(!signature.is_reply_body(&reply, &said(200, b"[]")));
        assert!(!signature.is_reply_body("", &said(200, b"[]")));

        let again = host.verify(&asked(&headers, PATH), NOW + 60).unwrap_err();
        assert_eq!(again.reason.0, "a request sent again");
    }

    #[test]
    fn refuses_what_was_changed_or_is_late() {
        let host = identity(101);
        let headers = aniko_request();
        let changed = host.verify(&asked(&headers, "/api/peer/history?after=8"), NOW);
        assert!(changed.unwrap_err().signature.is_none());
        let late = host.verify(&asked(&headers, PATH), NOW + 301).unwrap_err();
        // It's proven whose it is: the answer may say what time it is.
        assert!(late.signature.is_some());
        let mut unsigned = aniko_request();
        unsigned.remove(TIME);
        assert!(host.verify(&asked(&unsigned, PATH), NOW).is_err());
    }

    #[test]
    fn signs_what_it_takes_itself() {
        let (guest, host) = (identity(1), identity(101));
        let asker = Asker {
            name: "Café TV".into(),
            port: 43311,
            user: 0,
        };
        let path = "/api/peer/local/file?path=%2Fa";
        let request = ("GET", path, &b""[..]);
        let sign = |ticket| {
            let to = (host.id.as_str(), &key(&host));
            guest.sign(to, &asker, request, NOW, ticket).unwrap()
        };
        let verify = |headers: &HeaderMap, now| {
            let asked = Asked {
                method: "GET",
                path,
                headers,
                body: b"",
            };
            host.verify(&asked, now)
        };
        let (once, signature) = sign(false);
        let once = headers(once);
        let (sender, answer) = verify(&once, NOW).unwrap();
        assert_eq!((sender.id.as_str(), sender.user), (GUEST, 0));
        assert!(signature.is_reply(&answer.reply(DATE), DATE));
        assert!(verify(&once, NOW).is_err());

        // A player asks for a file as often as it needs, for some hours.
        let ticket = headers(sign(true).0);
        for now in [NOW, NOW, NOW + 11 * 3600] {
            assert!(verify(&ticket, now).unwrap().0.is_ticket);
        }
        assert!(verify(&ticket, NOW + 13 * 3600).is_err());
    }

    #[test]
    fn reads_what_aniko_seals() {
        let (guest, host) = (identity(1), identity(101));
        let sealed = "12LttivmBI2ULwlyyuHmMEA2KzPpjkC+1/YS3UHKAu/ceWjewA==";
        let open = |sealed: &str| guest.open(&key(&host), GUEST, HOST, sealed);
        assert_eq!(open(sealed).unwrap(), "the token");
        let own = host.seal(&key(&guest), GUEST, HOST, "mine").unwrap();
        assert_eq!(open(&own).unwrap(), "mine");
        assert!(guest.open(&key(&host), HOST, GUEST, sealed).is_err());
        assert!(open("AAAA").is_err());
    }
}
