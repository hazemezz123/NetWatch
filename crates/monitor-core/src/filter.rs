//! Classification of endpoint IP addresses into local (LAN), direct Internet,
//! and VPN-tunneled traffic.

use std::collections::HashSet;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

/// Whether a connection belongs to local (LAN), direct Internet, or VPN-tunneled traffic.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TrafficScope {
    /// Loopback, private, link-local, multicast, broadcast, or unspecified addresses.
    Local,
    /// Public Internet traffic sent over a physical (non-VPN) local address.
    Internet,
    /// Public Internet traffic sent over a detected VPN adapter's local address.
    Tunneled,
}

/// Normalize IPv4-mapped IPv6 addresses (`::ffff:a.b.c.d`) to IPv4.
pub(crate) fn normalize_ip(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => IpAddr::V4(v4),
            None => ip,
        },
        IpAddr::V4(_) => ip,
    }
}

/// Classify a remote IP address as local (LAN) or Internet traffic.
///
/// IPv4-mapped IPv6 addresses (`::ffff:a.b.c.d`) are classified using the IPv4 rules.
pub fn classify(ip: IpAddr) -> TrafficScope {
    match normalize_ip(ip) {
        IpAddr::V4(v4) => classify_v4(v4),
        IpAddr::V6(v6) => classify_v6(v6),
    }
}

/// Classify a transfer using both endpoints and the set of local IPs assigned
/// to active VPN adapters.
///
/// A public remote endpoint is `Tunneled` when the connection's local endpoint
/// is one of `vpn_ips`; otherwise it is direct `Internet`. Local/private remote
/// endpoints always remain `Local`, even when reached through a VPN adapter.
/// Missing or unspecified local addresses cannot be tunneled.
pub fn classify_with_vpn(
    local_ip: Option<IpAddr>,
    remote_ip: IpAddr,
    vpn_ips: &HashSet<IpAddr>,
) -> TrafficScope {
    if classify(remote_ip) == TrafficScope::Local {
        return TrafficScope::Local;
    }

    let Some(local_ip) = local_ip else {
        return TrafficScope::Internet;
    };

    let normalized_local = normalize_ip(local_ip);
    if normalized_local.is_unspecified() {
        return TrafficScope::Internet;
    }

    let is_vpn = vpn_ips.contains(&normalized_local)
        || vpn_ips.contains(&local_ip)
        || vpn_ips
            .iter()
            .any(|candidate| normalize_ip(*candidate) == normalized_local);

    if is_vpn {
        TrafficScope::Tunneled
    } else {
        TrafficScope::Internet
    }
}

fn classify_v4(ip: Ipv4Addr) -> TrafficScope {
    let [a, b, ..] = ip.octets();
    let is_local = ip.is_loopback()               // 127.0.0.0/8
        || a == 10                                // 10.0.0.0/8
        || (a == 172 && (16..=31).contains(&b))   // 172.16.0.0/12
        || (a == 192 && b == 168)                 // 192.168.0.0/16
        || (a == 169 && b == 254)                 // 169.254.0.0/16
        || ip.is_multicast()                      // 224.0.0.0/4
        || ip.is_broadcast()                      // 255.255.255.255
        || ip.is_unspecified(); // 0.0.0.0

    if is_local {
        TrafficScope::Local
    } else {
        TrafficScope::Internet
    }
}

fn classify_v6(ip: Ipv6Addr) -> TrafficScope {
    let first = ip.segments()[0];
    let is_local = ip.is_loopback()                     // ::1
        || ip.is_unspecified()                          // ::
        || (first & 0xfe00) == 0xfc00                   // fc00::/7 unique local
        || (first & 0xffc0) == 0xfe80                   // fe80::/10 link-local
        || ip.is_multicast(); // ff00::/8

    if is_local {
        TrafficScope::Local
    } else {
        TrafficScope::Internet
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::IpAddr;

    fn classify_str(s: &str) -> TrafficScope {
        classify(s.parse::<IpAddr>().expect("valid IP literal"))
    }

    #[test]
    fn ipv4_loopback_is_local() {
        assert_eq!(classify_str("127.0.0.1"), TrafficScope::Local);
        assert_eq!(classify_str("127.255.255.254"), TrafficScope::Local);
    }

    #[test]
    fn ipv4_private_ranges_are_local() {
        for ip in [
            "10.0.0.1",
            "10.255.255.255",
            "172.16.0.0",
            "172.31.255.255",
            "192.168.0.1",
            "192.168.255.255",
        ] {
            assert_eq!(classify_str(ip), TrafficScope::Local, "{ip}");
        }
    }

    #[test]
    fn ipv4_link_local_multicast_broadcast_unspecified_are_local() {
        for ip in [
            "169.254.0.1",
            "169.254.255.255",
            "224.0.0.1",
            "239.255.255.250",
            "255.255.255.255",
            "0.0.0.0",
        ] {
            assert_eq!(classify_str(ip), TrafficScope::Local, "{ip}");
        }
    }

    #[test]
    fn ipv4_public_addresses_are_internet() {
        for ip in [
            "8.8.8.8",
            "1.1.1.1",
            "11.0.0.1",
            "172.15.255.255",
            "172.32.0.0",
            "192.167.255.255",
            "192.169.0.1",
            "169.253.255.255",
            "169.255.0.1",
            "223.255.255.255",
            "100.64.0.1",
        ] {
            assert_eq!(classify_str(ip), TrafficScope::Internet, "{ip}");
        }
    }

    #[test]
    fn ipv6_local_ranges_are_local() {
        for ip in [
            "::1",
            "::",
            "fc00::1",
            "fd12:3456:789a::1",
            "fe80::1",
            "febf:ffff:ffff:ffff:ffff:ffff:ffff:ffff",
            "ff02::1",
            "ff00::",
        ] {
            assert_eq!(classify_str(ip), TrafficScope::Local, "{ip}");
        }
    }

    #[test]
    fn ipv6_global_unicast_is_internet() {
        for ip in [
            "2001:4860:4860::8888",
            "2606:4700:4700::1111",
            "fec0::1",
            "feff::1",
        ] {
            assert_eq!(classify_str(ip), TrafficScope::Internet, "{ip}");
        }
    }

    #[test]
    fn ipv4_mapped_ipv6_uses_ipv4_rules() {
        assert_eq!(classify_str("::ffff:127.0.0.1"), TrafficScope::Local);
        assert_eq!(classify_str("::ffff:192.168.1.10"), TrafficScope::Local);
        assert_eq!(classify_str("::ffff:8.8.8.8"), TrafficScope::Internet);
    }

    fn ip(s: &str) -> IpAddr {
        s.parse::<IpAddr>().expect("valid IP literal")
    }

    fn vpn_ips(entries: &[&str]) -> std::collections::HashSet<IpAddr> {
        entries.iter().map(|entry| ip(entry)).collect()
    }

    #[test]
    fn public_remote_over_physical_local_is_direct_internet() {
        let vpn = vpn_ips(&["10.8.0.2"]);
        let remote = ip("8.8.8.8");

        assert_eq!(
            classify_with_vpn(Some(ip("192.168.1.25")), remote, &vpn),
            TrafficScope::Internet
        );
        assert_eq!(
            classify_with_vpn(None, remote, &vpn),
            TrafficScope::Internet
        );
        assert_eq!(
            classify_with_vpn(Some(ip("0.0.0.0")), remote, &vpn),
            TrafficScope::Internet
        );
        assert_eq!(
            classify_with_vpn(Some(ip("::")), remote, &vpn),
            TrafficScope::Internet
        );
    }

    #[test]
    fn public_remote_over_vpn_local_is_tunneled() {
        let vpn = vpn_ips(&["10.8.0.2", "fd00:1234::2"]);
        assert_eq!(
            classify_with_vpn(Some(ip("10.8.0.2")), ip("8.8.8.8"), &vpn),
            TrafficScope::Tunneled
        );
        assert_eq!(
            classify_with_vpn(Some(ip("fd00:1234::2")), ip("2001:4860:4860::8888"), &vpn),
            TrafficScope::Tunneled
        );
    }

    #[test]
    fn private_or_loopback_remote_over_vpn_local_stays_local() {
        let vpn = vpn_ips(&["10.8.0.2"]);
        assert_eq!(
            classify_with_vpn(Some(ip("10.8.0.2")), ip("192.168.1.10"), &vpn),
            TrafficScope::Local
        );
        assert_eq!(
            classify_with_vpn(Some(ip("10.8.0.2")), ip("127.0.0.1"), &vpn),
            TrafficScope::Local
        );
        assert_eq!(
            classify_with_vpn(Some(ip("10.8.0.2")), ip("::1"), &vpn),
            TrafficScope::Local
        );
    }

    #[test]
    fn vpn_matching_normalizes_ipv4_mapped_ipv6() {
        let vpn = vpn_ips(&["10.8.0.2"]);
        assert_eq!(
            classify_with_vpn(Some(ip("::ffff:10.8.0.2")), ip("8.8.8.8"), &vpn),
            TrafficScope::Tunneled
        );
        assert_eq!(
            classify_with_vpn(Some(ip("10.8.0.2")), ip("::ffff:8.8.8.8"), &vpn),
            TrafficScope::Tunneled
        );
    }

    #[test]
    fn vpn_classification_requires_both_public_remote_and_vpn_local() {
        let vpn = vpn_ips(&["10.8.0.2"]);
        assert_eq!(
            classify_with_vpn(Some(ip("8.8.8.8")), ip("10.8.0.2"), &vpn),
            TrafficScope::Local
        );
        assert_eq!(
            classify_with_vpn(Some(ip("192.168.1.5")), ip("1.1.1.1"), &vpn),
            TrafficScope::Internet
        );
    }
}
