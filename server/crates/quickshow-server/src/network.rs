//! Network helpers: which peers are local (threat R7) and which address to announce.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket};

/// Returns whether an IPv4 address is private: RFC 1918, loopback, link-local or the
/// carrier-grade NAT range used by VPNs such as Tailscale (100.64.0.0/10).
#[must_use]
pub fn is_private_v4(ip: Ipv4Addr) -> bool {
    let [a, b, ..] = ip.octets();
    ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || (a == 100 && (64..128).contains(&b))
}

/// Returns whether an IPv6 address is private: loopback, unique local (`fc00::/7`),
/// link-local (`fe80::/10`), or an IPv4-mapped private address.
#[must_use]
pub fn is_private_v6(ip: Ipv6Addr) -> bool {
    if let Some(v4) = ip.to_ipv4_mapped() {
        return is_private_v4(v4);
    }
    let first = ip.segments()[0];
    ip.is_loopback() || (first & 0xFE00) == 0xFC00 || (first & 0xFFC0) == 0xFE80
}

/// Returns whether a peer may connect (threat R7: refuse public source addresses).
#[must_use]
pub fn is_private_peer(peer: &SocketAddr) -> bool {
    match peer.ip() {
        IpAddr::V4(ip) => is_private_v4(ip),
        IpAddr::V6(ip) => is_private_v6(ip),
    }
}

/// Finds the IPv4 address of the interface that routes to the LAN, for the ready line and
/// announcements. A connected UDP socket picks the route without sending anything.
#[must_use]
pub fn primary_ipv4() -> Option<Ipv4Addr> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    // TEST-NET-1: never routed on the internet, but selects the default route locally.
    socket.connect("192.0.2.1:9").ok()?;
    match socket.local_addr().ok()?.ip() {
        IpAddr::V4(ip) if !ip.is_unspecified() => Some(ip),
        _ => None,
    }
}

/// Unit tests for the address classification.
#[cfg(test)]
mod tests {
    use super::{is_private_peer, primary_ipv4};
    use std::net::SocketAddr;

    /// Private, loopback, link-local, CGNAT and ULA pass; public addresses do not.
    #[test]
    fn classification() {
        for private in [
            "192.168.1.2:1",
            "10.0.0.1:1",
            "172.31.0.1:1",
            "127.0.0.1:1",
            "169.254.1.1:1",
            "100.100.1.1:1",
            "[::1]:1",
            "[fd12::1]:1",
            "[fe80::1]:1",
            "[::ffff:192.168.0.1]:1",
        ] {
            assert!(
                is_private_peer(&private.parse::<SocketAddr>().unwrap()),
                "{private}"
            );
        }
        for public in [
            "8.8.8.8:1",
            "100.128.0.1:1",
            "172.32.0.1:1",
            "[2001:4860::8888]:1",
            "[::ffff:8.8.8.8]:1",
        ] {
            assert!(
                !is_private_peer(&public.parse::<SocketAddr>().unwrap()),
                "{public}"
            );
        }
    }

    /// The primary address, when found, is a usable IPv4 address.
    #[test]
    fn primary_address() {
        if let Some(ip) = primary_ipv4() {
            assert!(!ip.is_unspecified());
        }
    }
}
