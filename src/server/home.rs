//! The home's network: which devices are on it.

use std::net::IpAddr;
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::{Duration, Instant};

use network_interface::{NetworkInterface, NetworkInterfaceConfig};

/// How long this computer's networks are taken to stay as they are: Wi-Fi
/// comes and goes.
const KEEP: Duration = Duration::from_secs(10);

/// A network this computer is on.
#[derive(Debug, Clone, Copy)]
struct Network {
    ip: IpAddr,
    /// How many of its bits are the network's.
    bits: u32,
}

impl Network {
    fn has(&self, ip: IpAddr) -> bool {
        match (self.ip, ip) {
            (IpAddr::V4(own), IpAddr::V4(ip)) => {
                // More than that isn't a home.
                let shift = 32 - self.bits.min(32);
                self.bits >= 8 && own.to_bits() >> shift == ip.to_bits() >> shift
            }
            (IpAddr::V6(own), IpAddr::V6(ip)) => {
                let shift = 128 - self.bits.min(128);
                self.bits >= 48 && own.to_bits() >> shift == ip.to_bits() >> shift
            }
            _ => false,
        }
    }
}

fn interfaces() -> Vec<NetworkInterface> {
    NetworkInterface::show().unwrap_or_else(|e| {
        crate::log!("network: {e}");
        Vec::new()
    })
}

fn networks() -> Vec<Network> {
    static KNOWN: Mutex<Option<(Instant, Vec<Network>)>> = Mutex::new(None);
    let mut known = KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((at, networks)) = &*known
        && at.elapsed() < KEEP
    {
        return networks.clone();
    }
    let addresses = interfaces().into_iter().flat_map(|i| i.addr);
    let networks: Vec<Network> = addresses
        .filter_map(|address| {
            let bits = match address.netmask()? {
                IpAddr::V4(mask) => mask.to_bits().leading_ones(),
                IpAddr::V6(mask) => mask.to_bits().leading_ones(),
            };
            let ip = address.ip();
            (!ip.is_loopback()).then_some(Network { ip, bits })
        })
        .collect();
    *known = Some((Instant::now(), networks.clone()));
    networks
}

/// Whether it's the address of a device at home, or on the user's own private
/// network.
pub fn is_at_home(ip: IpAddr) -> bool {
    let ip = ip.to_canonical();
    is_private(ip) || is_on_a_network_here(ip)
}

/// Whether it's on a network of this computer's, whatever kind of address it
/// is: devices at home often have IPv6 ones that aren't private.
pub fn is_on_a_network_here(ip: IpAddr) -> bool {
    networks().iter().any(|network| network.has(ip))
}

/// Whether it's an address no one on the internet has.
fn is_private(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            let [a, b, ..] = ip.octets();
            // The last is Tailscale's.
            ip.is_private() || ip.is_link_local() || (a == 100 && b & 0xc0 == 64)
        }
        IpAddr::V6(ip) => ip.is_unique_local() || ip.is_unicast_link_local(),
    }
}

/// This computer's name without its domain, in lowercase.
pub fn own_name() -> &'static str {
    static NAME: LazyLock<String> = LazyLock::new(|| {
        let name = gethostname::gethostname().to_string_lossy().to_lowercase();
        let name = name.trim();
        name.split_once('.').map_or(name, |(name, _)| name).into()
    });
    &NAME
}

/// Interfaces others don't reach this computer through: VPNs, containers and
/// virtual machines.
const VIRTUAL: &[&str] = &[
    "docker",
    "br-",
    "veth",
    "virbr",
    "vnet",
    "vmnet",
    "vboxnet",
    "lxc",
    "lxd",
    "podman",
    "cni",
    "flannel",
    "cali",
    "wg",
    "tun",
    "tap",
    "tailscale",
    "zt",
    "nordlynx",
    "proton",
    "mullvad",
    "utun",
    "ppp",
    "bluetooth",
    "vethernet",
    "vmware",
    "virtualbox",
    "openvpn",
];

pub fn is_virtual(name: &str) -> bool {
    let name = name.to_lowercase();
    VIRTUAL.iter().any(|start| name.starts_with(start))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_private_addresses() {
        for ip in [
            "192.168.1.4",
            "10.0.0.2",
            "172.20.1.1",
            "169.254.3.4",
            "100.64.0.1",
            "fd00::1",
            "fe80::1",
        ] {
            assert!(is_private(ip.parse().unwrap()), "{ip}");
        }
        for ip in ["8.8.8.8", "172.32.0.1", "100.128.0.1", "2001:db8::1"] {
            assert!(!is_private(ip.parse().unwrap()), "{ip}");
        }
    }

    #[test]
    fn knows_its_own_networks() {
        let network = |ip: &str, bits| Network {
            ip: ip.parse().unwrap(),
            bits,
        };
        let has = |n: Network, ip: &str| n.has(ip.parse().unwrap());
        // A provider's addresses, which aren't private.
        let home = network("2001:db8:1:2::5", 64);
        assert!(has(home, "2001:db8:1:2::77"));
        assert!(!has(home, "2001:db8:1:3::77"));
        assert!(has(network("81.2.3.4", 24), "81.2.3.200"));
        assert!(!has(network("81.2.3.4", 24), "81.2.4.4"));
        // The whole internet isn't a home.
        assert!(!has(network("81.2.3.4", 0), "8.8.8.8"));
        assert!(!has(network("2001:db8::1", 32), "2001:db8:5::1"));
    }

    #[test]
    fn knows_virtual_networks() {
        assert!(is_virtual("Docker0") && is_virtual("vEthernet (WSL)"));
        assert!(!is_virtual("wlan0") && !is_virtual("enp3s0"));
    }
}
