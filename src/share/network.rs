//! The home's network: this computer's addresses on it, and which others are.

use std::net::{IpAddr, Ipv4Addr, UdpSocket};

use network_interface::{Addr, NetworkInterface, NetworkInterfaceConfig};

use crate::server::home;
use crate::util::{Error, Result};

/// A cable or Wi-Fi that others at home reach this computer through.
#[derive(Debug, Clone)]
pub struct Interface {
    pub index: u32,
    pub ip: Ipv4Addr,
    mask: Ipv4Addr,
    pub mac: Option<Mac>,
}

pub fn interfaces() -> Vec<Interface> {
    let all = NetworkInterface::show().unwrap_or_else(|e| {
        crate::log!("network: {e}");
        Vec::new()
    });
    let outside = all
        .into_iter()
        .filter(|i| !i.internal && !home::is_virtual(&i.name));
    outside
        .filter_map(|interface| {
            let (ip, mask) = interface.addr.iter().find_map(|address| match address {
                Addr::V4(v4) => Some((v4.ip, v4.netmask.unwrap_or(Ipv4Addr::BROADCAST))),
                Addr::V6(_) => None,
            })?;
            Some(Interface {
                index: interface.index,
                ip,
                mask,
                mac: interface.mac_addr.as_deref().and_then(Mac::parse),
            })
        })
        .filter(|i| i.mask.to_bits().leading_ones() >= 8)
        .collect()
}

/// Whether it's the address of a device at home, or of this computer: the only
/// ones anything is shared with.
pub fn is_at_home(ip: IpAddr) -> bool {
    ip.to_canonical().is_loopback() || home::is_at_home(ip)
}

/// Where others reach this computer.
pub fn addresses(port: u16) -> Vec<String> {
    let own = interfaces().into_iter().filter(|i| !i.ip.is_link_local());
    own.map(|i| format!("{}:{port}", i.ip)).collect()
}

/// The address of a network card, which can wake its computer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mac([u8; 6]);

impl Mac {
    pub fn parse(text: &str) -> Option<Self> {
        let mut bytes = [0; 6];
        let mut parts = text.trim().split([':', '-']);
        for byte in &mut bytes {
            let part = parts.next().filter(|part| part.len() == 2)?;
            *byte = u8::from_str_radix(part, 16).ok()?;
        }
        parts.next().is_none().then_some(Self(bytes))
    }

    /// What a card that's listening while its computer sleeps wakes it for.
    fn magic_packet(self) -> Vec<u8> {
        [vec![0xff; 6], self.0.repeat(16)].concat()
    }
}

impl std::fmt::Display for Mac {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let [a, b, c, d, e, g] = self.0;
        write!(f, "{a:02x}:{b:02x}:{c:02x}:{d:02x}:{e:02x}:{g:02x}")
    }
}

/// This computer's network cards.
pub fn own_macs() -> Vec<String> {
    let mut macs: Vec<String> = Vec::new();
    for mac in interfaces().iter().filter_map(|i| i.mac) {
        let mac = mac.to_string();
        if !macs.contains(&mac) {
            macs.push(mac);
        }
    }
    macs
}

/// The addresses among what another computer says its cards have.
pub fn clean_macs(macs: &[String]) -> Vec<String> {
    let macs = macs.iter().filter_map(|mac| Mac::parse(mac));
    macs.take(8).map(|mac| mac.to_string()).collect()
}

/// The ports cards listen on for it.
const WAKE_PORTS: [u16; 2] = [9, 7];

/// Wakes the computer with these cards, wherever at home it is now.
pub fn wake(macs: &[String], last: Option<IpAddr>) -> Result<()> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
    socket.set_broadcast(true)?;
    let everyone = |i: Interface| Ipv4Addr::from_bits(i.ip.to_bits() | !i.mask.to_bits());
    let mut to: Vec<IpAddr> = vec![Ipv4Addr::BROADCAST.into()];
    to.extend(interfaces().into_iter().map(everyone).map(IpAddr::from));
    to.extend(last.filter(IpAddr::is_ipv4));
    let mut result = Err(Error::new("no network card to wake"));
    for packet in macs
        .iter()
        .filter_map(|mac| Mac::parse(mac))
        .map(Mac::magic_packet)
    {
        for address in to.iter().flat_map(|ip| WAKE_PORTS.map(|port| (*ip, port))) {
            match socket.send_to(&packet, address) {
                Ok(_) => result = Ok(()),
                Err(e) if result.is_err() => result = Err(e.into()),
                Err(_) => {}
            }
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_who_is_at_home() {
        for ip in ["192.168.1.4", "127.0.0.1", "100.70.0.1", "::1", "fd00::1"] {
            assert!(is_at_home(ip.parse().unwrap()), "{ip}");
        }
        for ip in ["8.8.8.8", "100.128.0.1", "2001:db8::1"] {
            assert!(!is_at_home(ip.parse().unwrap()), "{ip}");
        }
    }

    #[test]
    fn makes_the_packet_that_wakes() {
        let mac = Mac::parse("AA-bb:cc:00:11:22").unwrap();
        assert_eq!(mac.to_string(), "aa:bb:cc:00:11:22");
        let packet = mac.magic_packet();
        assert_eq!(packet.len(), 102);
        assert_eq!(packet[..8], [255, 255, 255, 255, 255, 255, 0xaa, 0xbb]);
        assert_eq!(packet[96..], [0xaa, 0xbb, 0xcc, 0, 0x11, 0x22]);
        for bad in ["", "aa:bb", "aa:bb:cc:00:11:22:33", "zz:bb:cc:00:11:22"] {
            assert_eq!(Mac::parse(bad), None, "{bad}");
        }
        let many = vec!["aa:bb:cc:00:11:22".to_owned(); 9];
        assert_eq!(clean_macs(&many).len(), 8);
    }
}
