//! ETW capture of `Microsoft-Windows-Kernel-Network` send/receive events.

use crate::MonitorError;
use crate::adapters::AdapterTracker;
use crate::aggregator::{Direction, TrafficAggregator};
use crate::filter;
use crate::process::ProcessResolver;
use ferrisetw::parser::Parser;
use ferrisetw::provider::Provider;
use ferrisetw::trace::{UserTrace, stop_trace_by_name};
use ferrisetw::{EventRecord, GUID, SchemaLocator};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::Arc;

/// Name of the real-time ETW session owned by this monitor.
pub(crate) const TRACE_SESSION_NAME: &str = "NetWatchEtwSession";

/// `Microsoft-Windows-Kernel-Network` provider GUID.
const KERNEL_NETWORK_PROVIDER_GUID: u128 = 0x7dd42a49_5329_4832_8dfd_43d979153a88;

// Provider keywords: IPv4 (0x10) and IPv6 (0x20).
const KEYWORD_IPV4: u64 = 0x10;
const KEYWORD_IPV6: u64 = 0x20;
const TRACE_LEVEL_VERBOSE: u8 = 5;

// Microsoft-Windows-Kernel-Network event IDs for data sent/received.
const EVENT_TCP_V4_SEND: u16 = 10;
const EVENT_TCP_V4_RECV: u16 = 11;
const EVENT_TCP_V6_SEND: u16 = 26;
const EVENT_TCP_V6_RECV: u16 = 27;
const EVENT_UDP_V4_SEND: u16 = 42;
const EVENT_UDP_V4_RECV: u16 = 43;
const EVENT_UDP_V6_SEND: u16 = 58;
const EVENT_UDP_V6_RECV: u16 = 59;

// Opcode values for the send/receive opcodes shared by the IPv4 and IPv6 data events.
const OPCODE_TCP_SEND: u8 = 10;
const OPCODE_TCP_RECV: u8 = 11;
const OPCODE_UDP_SEND: u8 = 42;
const OPCODE_UDP_RECV: u8 = 43;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Protocol {
    Tcp,
    Udp,
}

/// Semantic kind of a Kernel-Network send/receive event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct EventKind {
    pub direction: Direction,
    pub protocol: Protocol,
}

fn kind_from_event_id(event_id: u16) -> Option<EventKind> {
    let kind = match event_id {
        EVENT_TCP_V4_SEND | EVENT_TCP_V6_SEND => EventKind {
            direction: Direction::Send,
            protocol: Protocol::Tcp,
        },
        EVENT_TCP_V4_RECV | EVENT_TCP_V6_RECV => EventKind {
            direction: Direction::Receive,
            protocol: Protocol::Tcp,
        },
        EVENT_UDP_V4_SEND | EVENT_UDP_V6_SEND => EventKind {
            direction: Direction::Send,
            protocol: Protocol::Udp,
        },
        EVENT_UDP_V4_RECV | EVENT_UDP_V6_RECV => EventKind {
            direction: Direction::Receive,
            protocol: Protocol::Udp,
        },
        _ => return None,
    };
    Some(kind)
}

fn kind_from_opcode(opcode: u8) -> Option<EventKind> {
    let kind = match opcode {
        OPCODE_TCP_SEND => EventKind {
            direction: Direction::Send,
            protocol: Protocol::Tcp,
        },
        OPCODE_TCP_RECV => EventKind {
            direction: Direction::Receive,
            protocol: Protocol::Tcp,
        },
        OPCODE_UDP_SEND => EventKind {
            direction: Direction::Send,
            protocol: Protocol::Udp,
        },
        OPCODE_UDP_RECV => EventKind {
            direction: Direction::Receive,
            protocol: Protocol::Udp,
        },
        _ => return None,
    };
    Some(kind)
}

fn kind_from_names(event_name: &str, opcode_name: &str) -> Option<EventKind> {
    let combined = format!("{event_name} {opcode_name}").to_lowercase();
    let direction = if combined.contains("send") || combined.contains("sent") {
        Direction::Send
    } else if combined.contains("recv") || combined.contains("receive") {
        Direction::Receive
    } else {
        return None;
    };
    let protocol = if combined.contains("udp") {
        Protocol::Udp
    } else {
        Protocol::Tcp
    };
    Some(EventKind {
        direction,
        protocol,
    })
}

/// Resolve an event's semantic kind from its ID, falling back to the opcode and
/// then to the schema/event names exposed by `ferrisetw`.
pub(crate) fn classify_event(
    event_id: u16,
    opcode: u8,
    event_name: &str,
    opcode_name: &str,
) -> Option<EventKind> {
    kind_from_event_id(event_id)
        .or_else(|| kind_from_opcode(opcode))
        .or_else(|| kind_from_names(event_name, opcode_name))
}

/// Decode an IPv4 (4 byte) or IPv6 (16 byte) address stored in network byte order.
pub(crate) fn parse_ip(bytes: &[u8]) -> Option<IpAddr> {
    match bytes.len() {
        4 => Some(IpAddr::V4(Ipv4Addr::new(
            bytes[0], bytes[1], bytes[2], bytes[3],
        ))),
        16 => {
            let octets: [u8; 16] = bytes.try_into().ok()?;
            Some(IpAddr::V6(Ipv6Addr::from(octets)))
        }
        _ => None,
    }
}

/// Normalize a parsed local endpoint, returning `None` for unspecified addresses.
pub(crate) fn normalize_local_ip(ip: IpAddr) -> Option<IpAddr> {
    let normalized = filter::normalize_ip(ip);
    if normalized.is_unspecified() {
        None
    } else {
        Some(normalized)
    }
}

/// Resolve `(local_ip, remote_ip)` from the raw endpoint fields according to
/// the event's protocol and direction. The remote endpoint is required; the
/// local endpoint is optional and unspecified local addresses become `None`.
pub(crate) fn direction_addresses(
    kind: EventKind,
    daddr: Option<IpAddr>,
    saddr: Option<IpAddr>,
) -> Option<(Option<IpAddr>, IpAddr)> {
    let (remote_raw, local_raw) = match (kind.protocol, kind.direction) {
        (Protocol::Udp, Direction::Receive) => (saddr, daddr),
        _ => (daddr, saddr),
    };
    let remote = filter::normalize_ip(remote_raw?);
    let local = local_raw.and_then(normalize_local_ip);
    Some((local, remote))
}

struct ParsedEvent {
    pid: u32,
    size: u64,
    local_ip: Option<IpAddr>,
    remote: IpAddr,
    direction: Direction,
}

fn parse_event(record: &EventRecord, schema_locator: &SchemaLocator) -> Option<ParsedEvent> {
    let schema = schema_locator.event_schema(record).ok()?;

    // Known event IDs are authoritative. Otherwise fall back to opcode / event
    // or opcode names so valid send/receive events are not missed.
    let kind = match kind_from_event_id(record.event_id()) {
        Some(kind) => kind,
        None => {
            let event_name = record.event_name();
            let opcode_name = schema.opcode_name();
            classify_event(
                record.event_id(),
                record.opcode(),
                &event_name,
                &opcode_name,
            )?
        }
    };

    let parser = Parser::create(record, &schema);

    // Kernel network events frequently carry PID 0 or 4 in the ETW header; the
    // payload's PID property names the process that owns the socket.
    let pid = parser
        .try_parse::<u32>("PID")
        .unwrap_or_else(|_| record.process_id());
    let size = u64::from(parser.try_parse::<u32>("size").ok()?);
    if size == 0 {
        return None;
    }
    let daddr = parser
        .try_parse::<Vec<u8>>("daddr")
        .ok()
        .and_then(|bytes| parse_ip(&bytes));
    let saddr = parser
        .try_parse::<Vec<u8>>("saddr")
        .ok()
        .and_then(|bytes| parse_ip(&bytes));
    let (local_ip, remote) = direction_addresses(kind, daddr, saddr)?;

    Some(ParsedEvent {
        pid,
        size,
        local_ip,
        remote,
        direction: kind.direction,
    })
}

fn handle_event(
    record: &EventRecord,
    schema_locator: &SchemaLocator,
    aggregator: &TrafficAggregator,
    resolver: &ProcessResolver,
    adapters: &AdapterTracker,
) {
    let Some(event) = parse_event(record, schema_locator) else {
        return;
    };
    let meta = resolver.resolve(event.pid);
    let scope = adapters.classify(event.local_ip, event.remote);
    aggregator.record(&meta, scope, event.direction, event.size);
}

/// Stop any stale session left behind by a previous crashed run and start a new
/// real-time ETW session consuming Kernel-Network events into `aggregator`.
pub(crate) fn start_network_trace(
    aggregator: Arc<TrafficAggregator>,
    resolver: Arc<ProcessResolver>,
    adapters: Arc<AdapterTracker>,
) -> Result<UserTrace, MonitorError> {
    // Critical cleanup: an unclean shutdown leaves the named session running and
    // the next StartTraceW would fail with ERROR_ALREADY_EXISTS.
    let _ = stop_trace_by_name(TRACE_SESSION_NAME);

    let provider = Provider::by_guid(GUID::from_u128(KERNEL_NETWORK_PROVIDER_GUID))
        .any(KEYWORD_IPV4 | KEYWORD_IPV6)
        .level(TRACE_LEVEL_VERBOSE)
        .add_callback(
            move |record: &EventRecord, schema_locator: &SchemaLocator| {
                handle_event(record, schema_locator, &aggregator, &resolver, &adapters);
            },
        )
        .build();

    let trace = UserTrace::new()
        .named(TRACE_SESSION_NAME.to_string())
        .enable(provider)
        .stop_if_exist(true)
        .start_and_process()?;

    Ok(trace)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::IpAddr;

    fn kind(direction: Direction, protocol: Protocol) -> EventKind {
        EventKind {
            direction,
            protocol,
        }
    }

    #[test]
    fn known_event_ids_map_to_send_and_receive_kinds() {
        let cases = [
            (10, kind(Direction::Send, Protocol::Tcp)),
            (11, kind(Direction::Receive, Protocol::Tcp)),
            (26, kind(Direction::Send, Protocol::Tcp)),
            (27, kind(Direction::Receive, Protocol::Tcp)),
            (42, kind(Direction::Send, Protocol::Udp)),
            (43, kind(Direction::Receive, Protocol::Udp)),
            (58, kind(Direction::Send, Protocol::Udp)),
            (59, kind(Direction::Receive, Protocol::Udp)),
        ];
        for (id, expected) in cases {
            assert_eq!(
                classify_event(id, 0, "", ""),
                Some(expected),
                "event id {id}"
            );
        }
    }

    #[test]
    fn non_data_event_ids_are_ignored() {
        for id in [12u16, 13, 14, 15, 16, 17, 18, 28, 30, 34, 49, 99] {
            assert_eq!(classify_event(id, id as u8, "", ""), None, "event id {id}");
        }
    }

    #[test]
    fn opcode_fallback_recognizes_send_receive_events() {
        assert_eq!(
            classify_event(999, 10, "", ""),
            Some(kind(Direction::Send, Protocol::Tcp))
        );
        assert_eq!(
            classify_event(999, 11, "", ""),
            Some(kind(Direction::Receive, Protocol::Tcp))
        );
        assert_eq!(
            classify_event(999, 42, "", ""),
            Some(kind(Direction::Send, Protocol::Udp))
        );
        assert_eq!(
            classify_event(999, 43, "", ""),
            Some(kind(Direction::Receive, Protocol::Udp))
        );
        assert_eq!(classify_event(999, 14, "", ""), None);
    }

    #[test]
    fn name_fallback_recognizes_send_receive_events() {
        assert_eq!(
            classify_event(999, 99, "DataSent", ""),
            Some(kind(Direction::Send, Protocol::Tcp))
        );
        assert_eq!(
            classify_event(999, 99, "", "Datareceived."),
            Some(kind(Direction::Receive, Protocol::Tcp))
        );
        assert_eq!(
            classify_event(999, 99, "UDP Data Received", ""),
            Some(kind(Direction::Receive, Protocol::Udp))
        );
        assert_eq!(classify_event(999, 99, "ConnectionAttempted", ""), None);
    }

    #[test]
    fn parses_ipv4_and_ipv6_network_order_bytes() {
        assert_eq!(
            parse_ip(&[10, 2, 10, 11]),
            Some("10.2.10.11".parse::<IpAddr>().unwrap())
        );
        let v6 = "2001:4860:4860::8888"
            .parse::<std::net::Ipv6Addr>()
            .unwrap()
            .octets();
        assert_eq!(
            parse_ip(&v6),
            Some(IpAddr::V6("2001:4860:4860::8888".parse().unwrap()))
        );
        assert_eq!(parse_ip(&[1, 2, 3]), None);
        assert_eq!(parse_ip(&[]), None);
    }

    #[test]
    fn direction_addresses_follows_tcp_and_udp_rules() {
        let local: IpAddr = "192.168.1.10".parse().unwrap();
        let remote: IpAddr = "93.184.216.34".parse().unwrap();
        let expected = Some((Some(local), remote));

        // Sends (TCP and UDP): daddr is the remote end, saddr the local end.
        assert_eq!(
            direction_addresses(
                kind(Direction::Send, Protocol::Tcp),
                Some(remote),
                Some(local)
            ),
            expected
        );
        assert_eq!(
            direction_addresses(
                kind(Direction::Send, Protocol::Udp),
                Some(remote),
                Some(local)
            ),
            expected
        );
        // TCP receives: daddr is still the remote end, saddr the local end.
        assert_eq!(
            direction_addresses(
                kind(Direction::Receive, Protocol::Tcp),
                Some(remote),
                Some(local)
            ),
            expected
        );
        // UDP receives follow the packet: daddr is local and saddr is remote.
        assert_eq!(
            direction_addresses(
                kind(Direction::Receive, Protocol::Udp),
                Some(local),
                Some(remote)
            ),
            expected
        );
    }

    #[test]
    fn direction_addresses_handles_missing_and_unspecified_local_ip() {
        let local: IpAddr = "10.8.0.2".parse().unwrap();
        let remote: IpAddr = "93.184.216.34".parse().unwrap();

        assert_eq!(
            direction_addresses(
                kind(Direction::Send, Protocol::Tcp),
                Some(remote),
                Some(local)
            ),
            Some((Some(local), remote))
        );
        // Missing local endpoint still yields the remote endpoint.
        assert_eq!(
            direction_addresses(kind(Direction::Send, Protocol::Tcp), Some(remote), None),
            Some((None, remote))
        );
        // Missing remote endpoint means the event cannot be classified.
        assert_eq!(
            direction_addresses(kind(Direction::Send, Protocol::Tcp), None, Some(local)),
            None
        );
        // Unspecified local addresses become None.
        assert_eq!(
            direction_addresses(
                kind(Direction::Send, Protocol::Tcp),
                Some(remote),
                Some("0.0.0.0".parse().unwrap())
            ),
            Some((None, remote))
        );
        assert_eq!(
            direction_addresses(
                kind(Direction::Send, Protocol::Tcp),
                Some(remote),
                Some("::".parse().unwrap())
            ),
            Some((None, remote))
        );
    }

    #[test]
    fn unspecified_or_mapped_local_ips_are_normalized_and_sanitized() {
        assert_eq!(normalize_local_ip("0.0.0.0".parse().unwrap()), None);
        assert_eq!(normalize_local_ip("::".parse().unwrap()), None);
        assert_eq!(normalize_local_ip("::ffff:0.0.0.0".parse().unwrap()), None);
        assert_eq!(
            normalize_local_ip("::ffff:10.8.0.2".parse().unwrap()),
            Some("10.8.0.2".parse().unwrap())
        );
        assert_eq!(
            normalize_local_ip("10.8.0.2".parse().unwrap()),
            Some("10.8.0.2".parse().unwrap())
        );
    }
}
