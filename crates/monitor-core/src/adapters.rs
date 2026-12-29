//! Detection of active virtual private network (VPN) adapters on Windows and a
//! thread-safe cache of their local IP addresses.
//!
//! Traffic whose local endpoint belongs to one of these adapters is classified
//! as [`crate::filter::TrafficScope::Tunneled`] instead of direct Internet
//! traffic, so VPN encapsulation is not counted twice in top-level totals.

use crate::filter::{self, TrafficScope};
use std::collections::HashSet;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::{Arc, RwLock, mpsc};
use std::thread::{self, JoinHandle};
use std::time::Duration;

/// How often active VPN adapters are re-enumerated.
pub const ADAPTER_REFRESH_INTERVAL: Duration = Duration::from_secs(5);

const IF_TYPE_PPP: u32 = 23;
const IF_TYPE_SOFTWARE_LOOPBACK: u32 = 24;
const IF_TYPE_PROP_VIRTUAL: u32 = 53;
const IF_TYPE_TUNNEL: u32 = 131;

/// Virtual/system adapters that are never treated as VPN tunnels even when their
/// interface type looks tunnel-like or their names contain a VPN keyword.
const NON_VPN_TERMS: &[&str] = &[
    "hyper-v",
    "vethernet",
    "wsl",
    "docker",
    "vmware",
    "vmnet",
    "virtualbox",
    "vbox",
    "bluetooth",
    "teredo",
    "isatap",
    "6to4",
    "wi-fi direct",
    "wifi direct",
    "kernel debug",
];

/// Case-insensitive keywords (in the adapter's friendly name or description)
/// that identify a virtual private network adapter.
const VPN_TERMS: &[&str] = &[
    "wintun",
    "wireguard",
    "tap-windows",
    "tap-nordvpn",
    "openvpn",
    "cloudflare",
    "warp",
    "tailscale",
    "zerotier",
    "proton",
    "mullvad",
    "nordlynx",
    "anyconnect",
    "fortinet",
    "globalprotect",
    "pangp",
    "pulse secure",
    "expressvpn",
    "surfshark",
    "windscribe",
    "cyberghost",
];

/// Snapshot of currently active VPN adapters: their unicast local IPs and
/// friendly names.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VpnAdapterSnapshot {
    /// Local IP addresses assigned to active VPN adapters.
    pub ips: HashSet<IpAddr>,
    /// Friendly names of active VPN adapters.
    pub adapter_names: Vec<String>,
}

/// Decide whether an adapter (already known to be operationally up) is a VPN
/// adapter based on its NDIS interface type and name/description text.
///
/// Non-VPN virtual/system adapters are excluded first. Otherwise interface
/// types PPP, tunnel, and proprietary virtual match, as does any name or
/// description containing a known VPN keyword (case-insensitive).
pub fn is_vpn_adapter(if_type: u32, friendly_name: &str, description: &str) -> bool {
    if if_type == IF_TYPE_SOFTWARE_LOOPBACK {
        return false;
    }

    let haystack = format!("{friendly_name} {description}").to_lowercase();
    if NON_VPN_TERMS.iter().any(|term| haystack.contains(term)) {
        return false;
    }

    if matches!(if_type, IF_TYPE_PPP | IF_TYPE_TUNNEL | IF_TYPE_PROP_VIRTUAL) {
        return true;
    }

    VPN_TERMS.iter().any(|term| haystack.contains(term))
}

/// Thread-safe cache of the latest [`VpnAdapterSnapshot`].
pub struct AdapterTracker {
    snapshot: RwLock<VpnAdapterSnapshot>,
}

impl AdapterTracker {
    /// Create a tracker and enumerate adapters immediately.
    pub fn new() -> Self {
        let tracker = Self::from_snapshot(VpnAdapterSnapshot::default());
        tracker.refresh();
        tracker
    }

    /// Create a tracker initialized with an explicit snapshot (without querying
    /// the operating system). IP address sets are normalized on insertion.
    pub fn from_snapshot(snapshot: VpnAdapterSnapshot) -> Self {
        Self {
            snapshot: RwLock::new(normalize_snapshot(snapshot)),
        }
    }

    /// Re-enumerate adapters and replace the cached snapshot on success.
    pub fn refresh(&self) {
        if let Some(snapshot) = try_enumerate_vpn_adapters() {
            *self
                .snapshot
                .write()
                .unwrap_or_else(|poisoned| poisoned.into_inner()) = normalize_snapshot(snapshot);
        }
    }

    /// Clone the current adapter snapshot.
    pub fn snapshot(&self) -> VpnAdapterSnapshot {
        self.snapshot
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    /// Friendly names of currently active VPN adapters.
    pub fn adapter_names(&self) -> Vec<String> {
        self.snapshot
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .adapter_names
            .clone()
    }

    /// Whether `ip` is assigned to an active VPN adapter.
    pub fn is_vpn_ip(&self, ip: IpAddr) -> bool {
        let normalized = filter::normalize_ip(ip);
        let guard = self
            .snapshot
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        guard.ips.contains(&normalized) || guard.ips.contains(&ip)
    }

    /// Classify a transfer using the current VPN adapter IP set.
    pub fn classify(&self, local_ip: Option<IpAddr>, remote_ip: IpAddr) -> TrafficScope {
        let guard = self
            .snapshot
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        filter::classify_with_vpn(local_ip, remote_ip, &guard.ips)
    }
}

impl Default for AdapterTracker {
    fn default() -> Self {
        Self::new()
    }
}

/// Enumerate current VPN adapters, returning an empty snapshot on failure.
pub fn enumerate_vpn_adapters() -> VpnAdapterSnapshot {
    try_enumerate_vpn_adapters().unwrap_or_default()
}

fn normalize_snapshot(mut snapshot: VpnAdapterSnapshot) -> VpnAdapterSnapshot {
    snapshot.ips = snapshot.ips.into_iter().map(filter::normalize_ip).collect();
    snapshot.adapter_names.sort();
    snapshot.adapter_names.dedup();
    snapshot
}

/// Owns the background thread that refreshes [`AdapterTracker`] every
/// [`ADAPTER_REFRESH_INTERVAL`].
pub(crate) struct AdapterRefresher {
    shutdown_tx: Option<mpsc::Sender<()>>,
    handle: Option<JoinHandle<()>>,
}

impl AdapterRefresher {
    pub(crate) fn spawn(tracker: Arc<AdapterTracker>) -> std::io::Result<Self> {
        let (shutdown_tx, shutdown_rx) = mpsc::channel();
        let handle = thread::Builder::new()
            .name("netwatch-adapter-refresher".to_string())
            .spawn(move || {
                loop {
                    match shutdown_rx.recv_timeout(ADAPTER_REFRESH_INTERVAL) {
                        Ok(()) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
                        Err(mpsc::RecvTimeoutError::Timeout) => tracker.refresh(),
                    }
                }
            })?;
        Ok(Self {
            shutdown_tx: Some(shutdown_tx),
            handle: Some(handle),
        })
    }

    pub(crate) fn shutdown(mut self) {
        self.signal_and_join();
    }

    fn signal_and_join(&mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
        if let Some(handle) = self.handle.take()
            && handle.join().is_err()
        {
            eprintln!("monitor-core: adapter refresher thread panicked");
        }
    }
}

impl Drop for AdapterRefresher {
    fn drop(&mut self) {
        self.signal_and_join();
    }
}

#[cfg(windows)]
fn try_enumerate_vpn_adapters() -> Option<VpnAdapterSnapshot> {
    use std::mem::size_of;
    use windows_sys::Win32::Foundation::ERROR_BUFFER_OVERFLOW;
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER, GAA_FLAG_SKIP_MULTICAST,
        GetAdaptersAddresses, IP_ADAPTER_ADDRESSES_LH, IP_ADAPTER_UNICAST_ADDRESS_LH,
    };
    use windows_sys::Win32::NetworkManagement::Ndis::IfOperStatusUp;
    use windows_sys::Win32::Networking::WinSock::{
        AF_INET, AF_INET6, AF_UNSPEC, SOCKADDR_IN, SOCKADDR_IN6, SOCKET_ADDRESS,
    };

    fn wide_ptr_to_string(ptr: *const u16) -> String {
        if ptr.is_null() {
            return String::new();
        }
        // SAFETY: `ptr` comes from a NUL-terminated OS string in the adapter buffer.
        unsafe {
            let mut len = 0usize;
            while *ptr.add(len) != 0 {
                len += 1;
            }
            String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len))
        }
    }

    fn socket_address_ip(address: &SOCKET_ADDRESS) -> Option<IpAddr> {
        if address.lpSockaddr.is_null() || address.iSockaddrLength <= 0 {
            return None;
        }
        // SAFETY: the OS guarantees `lpSockaddr` points to a socket address of
        // `iSockaddrLength` bytes; we check the family and size before casting.
        unsafe {
            let sockaddr = &*address.lpSockaddr;
            let family = sockaddr.sa_family;
            let length = address.iSockaddrLength as usize;
            if family == AF_INET && length >= size_of::<SOCKADDR_IN>() {
                let sin = &*address.lpSockaddr.cast::<SOCKADDR_IN>();
                let octets = sin.sin_addr.S_un.S_un_b;
                return Some(IpAddr::V4(Ipv4Addr::new(
                    octets.s_b1,
                    octets.s_b2,
                    octets.s_b3,
                    octets.s_b4,
                )));
            }
            if family == AF_INET6 && length >= size_of::<SOCKADDR_IN6>() {
                let sin6 = &*address.lpSockaddr.cast::<SOCKADDR_IN6>();
                let octets = sin6.sin6_addr.u.Byte;
                return Some(IpAddr::V6(Ipv6Addr::from(octets)));
            }
            let _ = sockaddr;
        }
        None
    }

    fn parse_adapters(head: *const IP_ADAPTER_ADDRESSES_LH) -> VpnAdapterSnapshot {
        let mut names = Vec::new();
        let mut ips = HashSet::new();
        let mut current = head;
        while !current.is_null() {
            // SAFETY: adapter entries are linked within the caller's buffer.
            let (adapter, next) = unsafe {
                let adapter = &*current;
                (adapter, adapter.Next)
            };
            if adapter.OperStatus == IfOperStatusUp {
                let friendly_name = wide_ptr_to_string(adapter.FriendlyName);
                let description = wide_ptr_to_string(adapter.Description);
                if is_vpn_adapter(adapter.IfType, &friendly_name, &description) {
                    let name = if friendly_name.is_empty() {
                        description
                    } else {
                        friendly_name
                    };
                    if !name.is_empty() {
                        names.push(name);
                    }
                    let mut unicast: *const IP_ADAPTER_UNICAST_ADDRESS_LH =
                        adapter.FirstUnicastAddress;
                    while !unicast.is_null() {
                        // SAFETY: unicast entries are linked within the buffer.
                        let entry = unsafe { &*unicast };
                        if let Some(ip) = socket_address_ip(&entry.Address) {
                            ips.insert(filter::normalize_ip(ip));
                        }
                        unicast = entry.Next;
                    }
                }
            }
            current = next;
        }
        names.sort();
        names.dedup();
        VpnAdapterSnapshot {
            ips,
            adapter_names: names,
        }
    }

    let flags = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
    let mut size: u32 = 16 * 1024;
    for _ in 0..5 {
        // Use u64 words so the buffer is aligned for IP_ADAPTER_ADDRESSES_LH.
        let words = (size as usize).div_ceil(size_of::<u64>()).max(1);
        let mut buffer = vec![0u64; words];
        let mut requested = size;
        // SAFETY: buffer is valid for `requested` bytes and `requested` points
        // to a live u32; the API writes at most `requested` bytes on success.
        let result = unsafe {
            GetAdaptersAddresses(
                AF_UNSPEC as u32,
                flags,
                std::ptr::null(),
                buffer.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>(),
                &mut requested,
            )
        };
        if result == ERROR_BUFFER_OVERFLOW {
            size = requested.max(1);
            continue;
        }
        if result != 0 {
            return None;
        }
        return Some(parse_adapters(
            buffer.as_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>(),
        ));
    }
    None
}

#[cfg(not(windows))]
fn try_enumerate_vpn_adapters() -> Option<VpnAdapterSnapshot> {
    Some(VpnAdapterSnapshot::default())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::IpAddr;

    #[test]
    fn ppp_tunnel_and_prop_virtual_if_types_are_vpn_adapters() {
        for if_type in [23, 131, 53] {
            assert!(
                is_vpn_adapter(if_type, "Generic Dial-Up", "WAN Miniport"),
                "if_type {if_type}"
            );
        }
        assert!(!is_vpn_adapter(
            6,
            "Ethernet",
            "Intel(R) Ethernet Connection"
        ));
        assert!(!is_vpn_adapter(71, "Wi-Fi", "Intel(R) Wi-Fi 6 AX201"));
    }

    #[test]
    fn known_vpn_names_and_descriptions_match_case_insensitively() {
        let cases = [
            ("NordLynx", "Wintun Userspace Tunnel"),
            ("wg0", "WireGuard Tunnel"),
            ("Ethernet 3", "TAP-Windows Adapter V9"),
            ("NordVPN", "TAP-NordVPN Windows Adapter V9"),
            ("OpenVPN TAP-Windows6", "TAP-Windows Adapter V9"),
            ("CloudflareWARP", "Cloudflare WARP"),
            ("Tailscale", "Tailscale Tunnel"),
            ("ZeroTier One", "ZeroTier Virtual Port"),
            ("ProtonVPN", "Proton VPN TUN Adapter"),
            ("Mullvad", "Mullvad Tunnel"),
            (
                "Cisco AnyConnect",
                "Cisco AnyConnect Secure Mobility Client Virtual Miniport Adapter",
            ),
            ("Fortinet SSL VPN", "Fortinet Virtual Ethernet Adapter"),
            ("GlobalProtect", "PANGP Virtual Ethernet Adapter"),
            ("Pulse Secure", "Pulse Secure Virtual Adapter"),
            ("ExpressVPN", "ExpressVPN TAP Adapter"),
            ("Surfshark", "Surfshark WireGuard"),
            ("Windscribe", "Windscribe VPN"),
            ("CyberGhost", "CyberGhost VPN Adapter"),
            ("My Adapter", "Something using WinTun"),
        ];
        for (name, description) in cases {
            assert!(
                is_vpn_adapter(6, name, description),
                "expected VPN match for {name:?} / {description:?}"
            );
        }
        assert!(is_vpn_adapter(6, "TAILSCALE", ""));
        assert!(is_vpn_adapter(6, "", "WIREGUARD"));
    }

    #[test]
    fn non_vpn_virtual_system_adapters_are_excluded_before_vpn_matching() {
        let cases = [
            (
                "vEthernet (Default Switch)",
                "Hyper-V Virtual Ethernet Adapter",
            ),
            ("vEthernet (WSL)", "Hyper-V Virtual Ethernet Adapter"),
            ("DockerNAT", "Docker Virtual Ethernet Adapter"),
            (
                "VMware Network Adapter VMnet8",
                "VMware Virtual Ethernet Adapter for VMnet8",
            ),
            (
                "VirtualBox Host-Only Network",
                "VirtualBox Host-Only Ethernet Adapter",
            ),
            (
                "Bluetooth Network Connection",
                "Bluetooth Device (Personal Area Network)",
            ),
            (
                "Teredo Tunneling Pseudo-Interface",
                "Microsoft Teredo Tunneling Adapter",
            ),
            ("isatap.local", "Microsoft ISATAP Adapter"),
            ("6TO4 Adapter", "Microsoft 6to4 Adapter"),
            (
                "Local Area Connection* 2",
                "Microsoft Wi-Fi Direct Virtual Adapter",
            ),
            ("Kernel Debug", "Microsoft Kernel Debug Network Adapter"),
        ];
        for (name, description) in cases {
            assert!(
                !is_vpn_adapter(6, name, description),
                "expected non-VPN exclusion for {name:?} / {description:?}"
            );
            // Even virtual/tunnel if_types must not override the exclusions.
            assert!(
                !is_vpn_adapter(53, name, description),
                "expected non-VPN exclusion for virtual if_type: {name:?}"
            );
            assert!(
                !is_vpn_adapter(131, name, description),
                "expected non-VPN exclusion for tunnel if_type: {name:?}"
            );
        }
        assert!(!is_vpn_adapter(
            24,
            "Loopback Pseudo-Interface 1",
            "Software Loopback"
        ));
    }

    #[test]
    fn tracker_matches_vpn_ips_with_mapped_normalization_and_classifies() {
        let mut ips = HashSet::new();
        ips.insert("10.8.0.2".parse::<IpAddr>().unwrap());
        let tracker = AdapterTracker::from_snapshot(VpnAdapterSnapshot {
            ips,
            adapter_names: vec!["WireGuard Tunnel".to_string()],
        });

        assert_eq!(
            tracker.adapter_names(),
            vec!["WireGuard Tunnel".to_string()]
        );
        assert!(tracker.is_vpn_ip("10.8.0.2".parse().unwrap()));
        assert!(tracker.is_vpn_ip("::ffff:10.8.0.2".parse().unwrap()));
        assert!(!tracker.is_vpn_ip("192.168.1.5".parse().unwrap()));
        assert_eq!(
            tracker.classify(
                Some("10.8.0.2".parse().unwrap()),
                "8.8.8.8".parse().unwrap()
            ),
            filter::TrafficScope::Tunneled
        );
        assert_eq!(
            tracker.classify(
                Some("192.168.1.5".parse().unwrap()),
                "8.8.8.8".parse().unwrap()
            ),
            filter::TrafficScope::Internet
        );
    }

    #[test]
    fn tracker_refresh_and_enumeration_do_not_panic() {
        let tracker = AdapterTracker::new();
        tracker.refresh();
        let _ = tracker.snapshot();
        let _ = enumerate_vpn_adapters();
    }
}
