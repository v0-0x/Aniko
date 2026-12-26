//! How the computers at home find each other: each sends a few words about
//! itself to a multicast group every few seconds, and listens for the others.

use std::collections::HashSet;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use socket2::{Domain, InterfaceIndexOrAddress, Protocol, Socket, Type};

use super::network::{Interface, interfaces};
use crate::util::Result;

const PORT: u16 = 43212;
const GROUP: Ipv4Addr = Ipv4Addr::new(239, 255, 75, 77);

/// The version of what's said.
const VERSION: i32 = 1;

/// How long listening waits at most before it looks whether it's to end.
const PATIENCE: Duration = Duration::from_millis(500);

/// What one says about itself.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Beacon {
    /// Named after what Aniko was called first.
    #[serde(rename = "kumo")]
    pub version_of_this: i32,
    pub id: String,
    pub name: String,
    pub port: u16,
    pub key: String,
    /// The program's.
    pub version: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub platform: String,
    /// It answers another, and isn't to be answered.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub reply: bool,
    /// What's shared with who gets it changed: it's to ask again.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub ask: bool,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub role: String,
}

impl Beacon {
    fn parse(bytes: &[u8]) -> Option<Self> {
        let beacon: Self = serde_json::from_slice(bytes).ok()?;
        (beacon.version_of_this == VERSION && beacon.port > 0).then_some(beacon)
    }

    fn to_bytes(&self) -> Vec<u8> {
        let beacon = Self {
            version_of_this: VERSION,
            ..self.clone()
        };
        crate::db::to_json(&beacon).into_bytes()
    }
}

pub struct Discovery {
    socket: Socket,
    /// The same one, to read from.
    listener: UdpSocket,
    /// The interfaces whose groups were joined.
    joined: Mutex<HashSet<u32>>,
}

impl Discovery {
    pub fn start() -> Result<Self> {
        let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
        // Another one on this computer listens too.
        socket.set_reuse_address(true)?;
        #[cfg(all(unix, not(target_os = "linux")))]
        socket.set_reuse_port(true)?;
        socket.bind(&SocketAddr::from((Ipv4Addr::UNSPECIFIED, PORT)).into())?;
        socket.set_multicast_ttl_v4(1)?;
        socket.set_multicast_loop_v4(true)?;
        let listener: UdpSocket = socket.try_clone()?.into();
        listener.set_read_timeout(Some(PATIENCE))?;
        let discovery = Self {
            socket,
            listener,
            joined: Mutex::default(),
        };
        discovery.join();
        Ok(discovery)
    }

    /// Joins the group on every interface, also on those that came since.
    pub fn join(&self) {
        let mut joined = self.joined.lock().unwrap_or_else(PoisonError::into_inner);
        let now: HashSet<u32> = interfaces().iter().map(|i| i.index).collect();
        // One that went is joined again when it's back.
        joined.retain(|index| now.contains(index));
        for index in now {
            let interface = InterfaceIndexOrAddress::Index(index);
            if !joined.contains(&index)
                && self.socket.join_multicast_v4_n(&GROUP, &interface).is_ok()
            {
                joined.insert(index);
            }
        }
    }

    pub fn announce(&self, beacon: &Beacon) {
        let bytes = beacon.to_bytes();
        let group = SocketAddr::from((GROUP, PORT)).into();
        for Interface { ip, .. } in interfaces() {
            if self.socket.set_multicast_if_v4(&ip).is_ok() {
                // It's said again in a few seconds.
                let _ = self.socket.send_to(&bytes, &group);
            }
        }
    }

    /// Says it to one of them only.
    pub fn tell(&self, beacon: &Beacon, to: IpAddr) {
        let beacon = Beacon {
            reply: true,
            ..beacon.clone()
        };
        let _ = self.listener.send_to(&beacon.to_bytes(), (to, PORT));
    }

    /// The next beacon, if one comes soon.
    pub fn hear(&self) -> Option<(Beacon, IpAddr)> {
        let mut buffer = [0; 4096];
        let (length, from) = self.listener.recv_from(&mut buffer).ok()?;
        Some((Beacon::parse(&buffer[..length])?, from.ip()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speaks_like_aniko() {
        let heard = br#"{"kumo":1,"id":"abc","name":"TV","port":43211,"key":"k","version":"2.0.70","platform":"android","new":true}"#;
        let beacon = Beacon::parse(heard).unwrap();
        assert_eq!((beacon.name.as_str(), beacon.port), ("TV", 43211));
        assert_eq!(beacon.platform, "android");
        assert!(!beacon.reply && !beacon.ask);
        assert_eq!(Beacon::parse(br#"{"kumo":2,"port":1}"#), None);
        assert_eq!(Beacon::parse(br#"{"kumo":1,"port":0}"#), None);
        assert_eq!(Beacon::parse(b"hello"), None);

        let own = Beacon {
            id: "abc".into(),
            port: 1,
            ask: true,
            ..Beacon::default()
        };
        assert_eq!(
            String::from_utf8(own.to_bytes()).unwrap(),
            r#"{"kumo":1,"id":"abc","name":"","port":1,"key":"","version":"","ask":true}"#
        );
    }
}
