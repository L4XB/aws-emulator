// SPDX-License-Identifier: CC0-1.0

//! What this emulator OBSERVED crossing an elastic network interface — the flows a flow log's
//! records report — and the ONE place those flows are recorded.
//!
//! # The rule this module implements
//!
//! "Flow log data for a monitored network interface is recorded as flow log records, which are
//! log events consisting of fields that describe the traffic flow" (`CreateFlowLogs`), and the
//! `action` of such a record is what the VPC's filters did with that traffic: "ACCEPT — The
//! recorded traffic was permitted by the security groups and network ACLs. REJECT — The
//! recorded traffic was not permitted by the security groups or network ACLs" (Amazon VPC User
//! Guide, "Flow log records"). So a record exists for a flow that CROSSED an interface, and
//! what it reports is the decision the filters on that interface took about it.
//!
//! This emulator carries traffic between two machines of the account in exactly one place: a
//! program inside one guest opening a connection, or making a request, to an address of
//! another ([`super::guest_network_paths`]), which is decided by the security groups on the two
//! interfaces, the routes between their subnets and the firewall endpoints the routes send the
//! packets through. Every such attempt is therefore a flow of the account's own network, and
//! each is accounted here to the interfaces it crossed:
//!
//! * to the interface the packets LEFT, as an egress flow whose `action` is what the groups on
//!   that interface did with them — a flow their outbound rules do not admit is a REJECT
//!   record of the interface that tried to send it;
//! * and to the interface they ARRIVED at, as an ingress flow whose `action` is what the groups
//!   on THAT interface did with them — which is how a connection to a port a server's own
//!   groups do not admit is observable as a REJECT record of the server's interface while the
//!   client's interface records the same flow as ACCEPT.
//!
//! An attempt the network carried NOTHING for — no route between the two subnets, or a packet a
//! firewall endpoint on the path dropped — is accounted to no interface past the point it got
//! to: an interface no packet reached observes no flow.
//!
//! What a record reports of the flow is what the emulator modelled of it and no more
//! ([`CONNECTION_PACKETS`]), and the quantities it holds nothing for are written as the
//! record's own "no value" symbol ([`FLOW_LOG_FIELD_WITHOUT_A_VALUE`]).
//!
//! The flows are kept BESIDE the flow logs, bounded ([`MAX_CAPTURED_FLOWS`]): a flow crosses an
//! interface whether or not anything is capturing it, and every flow log whose scope contains
//! that interface reports the same flow — which is what makes a VPC flow log, a subnet one and
//! an interface one agree about the traffic they all saw.
//!
//! Split out of the [`crate::state`] module root so each file holds one concern, and
//! re-exported from it, so a handler reaches these as `crate::state::<item>` like every other
//! primitive there.

use ::std::collections::VecDeque;
use ::std::time::SystemTime;

use super::guest_network_paths::GuestConnectionAttempt;
use super::{ComAmazonawsEc2Amazonec2State as Ec2State, *};

/// The protocol number a connection's records carry: "The IANA protocol number of the traffic"
/// (the `protocol` field), which for the Transmission Control Protocol is 6 (IANA, "Protocol
/// Numbers") — the protocol a connection a guest's program opens is carried over
/// ([`super::guest_network_paths::CONNECTION_PROTOCOL`]).
pub const TCP_PROTOCOL_NUMBER: i32 = 6;

/// What ONE connection attempt accounts for on each interface it crossed: one packet, and the
/// octets that packet holds.
///
/// The segment that OPENS a connection is one packet carrying no payload, and this emulator
/// models exactly that about an attempt: whether the filters let it through. So the count is
/// what it carried — one packet of the minimum size an IPv4 TCP segment has, a 20-octet
/// internet header (RFC 791, "Internet Header Format") and a 20-octet TCP header with no
/// options (RFC 9293, "Header Format") — rather than a volume of traffic nothing moved.
const CONNECTION_PACKETS: u64 = 1;
const CONNECTION_BYTES: u64 = 40;

/// The traffic families the `type` field names: "The possible values are: IPv4 | IPv6 | EFA"
/// (Amazon VPC User Guide, "Flow log records" — the `type` field). The addresses of this
/// emulator's own network decide which of the two address families a flow is of.
pub const TRAFFIC_FAMILY_IPV4: &str = "IPv4";
pub const TRAFFIC_FAMILY_IPV6: &str = "IPv6";

/// How many observed flows this store keeps.
///
/// A bound on what one process holds, not a retention policy: the delivery publishes a window's
/// flows within a window or two of their being observed ([`super::flow_log_delivery`]), so the
/// flows a pass still owes are the most recent ones, and the oldest are what a store at its
/// bound gives up.
const MAX_CAPTURED_FLOWS: usize = 1_024;

/// ONE flow this emulator observed on one interface, and WHEN it crossed it.
#[derive(Debug, Clone)]
struct CapturedFlow {
    /// The instant the flow crossed that interface, which is what decides the aggregation
    /// window its record belongs to.
    at: SystemTime,
    /// The interface it crossed — the `interface-id` of the records that report it.
    network_interface_id: String,
    /// The flow itself, as a record's fields report it.
    flow: ObservedFlow,
}

/// The flows this store has observed, newest last.
///
/// Held on the store, because that is what they are facts of: the account's own network carried
/// them, and which flow logs report them is a question asked afterwards.
#[derive(Debug, Default)]
pub struct FlowLogCapture {
    /// The flows, bounded by [`MAX_CAPTURED_FLOWS`].
    flows: VecDeque<CapturedFlow>,
}

impl FlowLogCapture {
    /// Keep `captured`, giving up the oldest flow this store holds once it is at its bound.
    fn record(&mut self, captured: CapturedFlow) {
        while self.flows.len() >= MAX_CAPTURED_FLOWS {
            self.flows.pop_front();
        }
        self.flows.push_back(captured);
    }

    /// The flows observed on `network_interface_id` in the window `[from, to)`, in the order
    /// they were observed.
    ///
    /// Half-open, because the windows of a capture are back to back: a flow at the instant a
    /// window ends belongs to the window that STARTS there, so no flow is reported twice.
    fn between(
        &self,
        network_interface_id: &str,
        from: SystemTime,
        to: SystemTime,
    ) -> Vec<ObservedFlow> {
        self.flows
            .iter()
            .filter(|captured| captured.network_interface_id == network_interface_id)
            .filter(|captured| captured.at >= from && captured.at < to)
            .map(|captured| captured.flow.clone())
            .collect()
    }
}

/// The `action` a record reports for a flow the filters on the interface admitted, and for one
/// they did not ([`FLOW_LOG_ACTION_ACCEPT`], [`FLOW_LOG_ACTION_REJECT`]).
fn action_of(admitted: bool) -> &'static str {
    if admitted {
        FLOW_LOG_ACTION_ACCEPT
    } else {
        FLOW_LOG_ACTION_REJECT
    }
}

/// The traffic family `address` belongs to: an address written with a colon is of the IPv6
/// family, and every other address of this network is of the IPv4 one.
fn traffic_family_of(address: &str) -> &'static str {
    if address.contains(':') {
        TRAFFIC_FAMILY_IPV6
    } else {
        TRAFFIC_FAMILY_IPV4
    }
}

impl Ec2State {
    /// Account the flows of `attempts` — the connections a guest's program opened, as the
    /// network between the machines decided them — to the interfaces they crossed, as of `at`.
    ///
    /// The ONE write of an observed flow, taken by every caller that performs a program in a
    /// guest once that program is over: the program runs with this store's guard given up, so
    /// what it attempted is recorded on the way back in.
    pub fn record_guest_connection_flows(
        &mut self,
        attempts: &[GuestConnectionAttempt],
        at: SystemTime,
    ) {
        for attempt in attempts {
            let ports = (
                Some(i32::from(attempt.source_port)),
                Some(i32::from(attempt.destination_port)),
            );
            // The flow as the interface the packets LEFT saw it: an egress flow whose action is
            // what the groups on that interface did with them.
            self.flow_log_capture.record(CapturedFlow {
                at,
                network_interface_id: attempt.source_interface_id.clone(),
                flow: ObservedFlow {
                    source_address: attempt.source_address.clone(),
                    destination_address: attempt.destination_address.clone(),
                    source_port: ports.0,
                    destination_port: ports.1,
                    protocol: TCP_PROTOCOL_NUMBER,
                    packets: Some(CONNECTION_PACKETS),
                    bytes: Some(CONNECTION_BYTES),
                    traffic_family: traffic_family_of(&attempt.source_address).to_string(),
                    action: action_of(attempt.egress_admitted).to_string(),
                    direction: FLOW_DIRECTION_EGRESS.to_string(),
                },
            });
            // ... and as the interface they ARRIVED at saw it, where they got there at all: an
            // ingress flow, whose action is what the groups on that other interface did.
            let (Some(network_interface_id), Some(admitted)) = (
                attempt.destination_interface_id.clone(),
                attempt.ingress_admitted,
            ) else {
                continue;
            };
            self.flow_log_capture.record(CapturedFlow {
                at,
                network_interface_id,
                flow: ObservedFlow {
                    source_address: attempt.source_address.clone(),
                    destination_address: attempt.destination_address.clone(),
                    source_port: ports.0,
                    destination_port: ports.1,
                    protocol: TCP_PROTOCOL_NUMBER,
                    packets: Some(CONNECTION_PACKETS),
                    bytes: Some(CONNECTION_BYTES),
                    traffic_family: traffic_family_of(&attempt.destination_address).to_string(),
                    action: action_of(admitted).to_string(),
                    direction: FLOW_DIRECTION_INGRESS.to_string(),
                },
            });
        }
    }

    /// The flows this emulator OBSERVED on the interface `network_interface_id` between `from`
    /// and `to` — the flows the records of that window report.
    ///
    /// What the account's own network carried there in that span, and nothing else: no flow is
    /// synthesised for an interface no traffic crossed, which is the window AWS publishes a
    /// record of no data for ([`FLOW_LOG_STATUS_NODATA`]).
    ///
    /// A READ: it answers from what the store holds and writes nothing.
    #[must_use]
    pub fn observed_interface_flows(
        &self,
        network_interface_id: &str,
        from: SystemTime,
        to: SystemTime,
    ) -> Vec<ObservedFlow> {
        self.flow_log_capture
            .between(network_interface_id, from, to)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An instant the fixtures are stamped with, and the one `offset` seconds after it.
    fn at(offset: u64) -> SystemTime {
        SystemTime::UNIX_EPOCH + ::std::time::Duration::from_secs(1_793_000_000 + offset)
    }

    /// The attempt one program made, as the network decided it.
    fn attempt(
        destination_interface_id: Option<&str>,
        destination_port: u16,
        egress_admitted: bool,
        ingress_admitted: Option<bool>,
    ) -> GuestConnectionAttempt {
        GuestConnectionAttempt {
            source_interface_id: "eni-0000000000000client".to_string(),
            source_address: "10.0.1.10".to_string(),
            source_port: 49_152,
            destination_interface_id: destination_interface_id.map(str::to_string),
            destination_address: "10.0.2.20".to_string(),
            destination_port,
            egress_admitted,
            ingress_admitted,
        }
    }

    /// One row of the accounting table: the case, the attempt, and the `(interface, action,
    /// direction)` of every record it is observed as.
    type AccountedRow = (
        &'static str,
        GuestConnectionAttempt,
        Vec<(&'static str, &'static str, &'static str)>,
    );

    /// RULE: a connection attempt is observed on the interface its packets left, as an egress
    /// flow carrying what the groups there did with them, and on the interface they arrived at,
    /// as an ingress flow carrying what the groups THERE did — and on no interface the packets
    /// did not reach.
    #[test]
    fn an_attempt_is_observed_on_each_interface_it_crossed() {
        let rows: Vec<AccountedRow> = vec![
            (
                "a connection both sides' groups admitted",
                attempt(Some("eni-0000000000000server"), 443, true, Some(true)),
                vec![
                    ("eni-0000000000000client", FLOW_LOG_ACTION_ACCEPT, FLOW_DIRECTION_EGRESS),
                    ("eni-0000000000000server", FLOW_LOG_ACTION_ACCEPT, FLOW_DIRECTION_INGRESS),
                ],
            ),
            (
                "a connection the server's groups do not admit",
                attempt(Some("eni-0000000000000server"), 8080, true, Some(false)),
                vec![
                    ("eni-0000000000000client", FLOW_LOG_ACTION_ACCEPT, FLOW_DIRECTION_EGRESS),
                    ("eni-0000000000000server", FLOW_LOG_ACTION_REJECT, FLOW_DIRECTION_INGRESS),
                ],
            ),
            (
                "one the client's own groups do not let out",
                attempt(Some("eni-0000000000000server"), 25, false, None),
                vec![(
                    "eni-0000000000000client",
                    FLOW_LOG_ACTION_REJECT,
                    FLOW_DIRECTION_EGRESS,
                )],
            ),
            (
                "one nothing carried to the other interface",
                attempt(None, 443, true, None),
                vec![(
                    "eni-0000000000000client",
                    FLOW_LOG_ACTION_ACCEPT,
                    FLOW_DIRECTION_EGRESS,
                )],
            ),
        ];
        for (case, attempt, expected) in rows {
            let mut store = Ec2State::default();
            store.record_guest_connection_flows(&[attempt], at(0));
            let mut observed: Vec<(&str, String, String)> = Vec::new();
            for interface in ["eni-0000000000000client", "eni-0000000000000server"] {
                for flow in store.observed_interface_flows(interface, at(0), at(1)) {
                    observed.push((interface, flow.action.clone(), flow.direction.clone()));
                }
            }
            let reported: Vec<(&str, &str, &str)> = observed
                .iter()
                .map(|(interface, action, direction)| {
                    (*interface, action.as_str(), direction.as_str())
                })
                .collect();
            assert_eq!(
                reported, expected,
                "case {case:?}: expected the records {expected:?}, got {reported:?}"
            );
        }
    }

    /// RULE: a flow is observed in the window that CONTAINS the instant it crossed the
    /// interface, and in no other one — the windows being half-open, so a flow at a window's
    /// end belongs to the window that starts there.
    #[test]
    fn a_flow_is_observed_in_the_window_that_contains_it() {
        let mut store = Ec2State::default();
        store.record_guest_connection_flows(
            &[attempt(Some("eni-0000000000000server"), 443, true, Some(true))],
            at(10),
        );
        // (case, the window asked about, how many flows of the client interface it holds)
        let cases: [(&str, (SystemTime, SystemTime), usize); 4] = [
            ("the window the flow is in", (at(5), at(15)), 1),
            ("the window before it", (at(0), at(5)), 0),
            ("the window after it", (at(15), at(20)), 0),
            ("a window opening at the flow's own instant", (at(10), at(12)), 1),
        ];
        for (case, (from, to), expected) in cases {
            let observed = store.observed_interface_flows("eni-0000000000000client", from, to);
            assert_eq!(
                observed.len(),
                expected,
                "case {case:?}: expected {expected} flow(s), got {observed:?}"
            );
        }
    }

    /// RULE: what a record reports of a flow is what the emulator carried for it — one packet
    /// of the minimum TCP segment, the ports and addresses of the attempt, the protocol number
    /// of the connection, and the address family of its addresses.
    #[test]
    fn a_record_reports_what_the_emulator_carried_for_the_flow() {
        let mut store = Ec2State::default();
        store.record_guest_connection_flows(
            &[attempt(Some("eni-0000000000000server"), 443, true, Some(true))],
            at(0),
        );
        let observed = store.observed_interface_flows("eni-0000000000000client", at(0), at(1));
        let [flow] = observed.as_slice() else {
            panic!("expected exactly one observed flow, got {observed:?}");
        };
        let reported = (
            flow.source_address.as_str(),
            flow.destination_address.as_str(),
            flow.source_port,
            flow.destination_port,
            flow.protocol,
            flow.packets,
            flow.bytes,
            flow.traffic_family.as_str(),
        );
        let expected = (
            "10.0.1.10",
            "10.0.2.20",
            Some(49_152),
            Some(443),
            TCP_PROTOCOL_NUMBER,
            Some(CONNECTION_PACKETS),
            Some(CONNECTION_BYTES),
            TRAFFIC_FAMILY_IPV4,
        );
        assert_eq!(
            reported, expected,
            "expected the flow {expected:?}, got {reported:?}"
        );
    }

    /// RULE: the flows one store holds are bounded, and a store at its bound gives up the
    /// oldest rather than growing.
    #[test]
    fn the_observed_flows_are_bounded() {
        let mut store = Ec2State::default();
        for _ in 0..(MAX_CAPTURED_FLOWS + 16) {
            store.record_guest_connection_flows(&[attempt(None, 443, true, None)], at(0));
        }
        let held = store.flow_log_capture.flows.len();
        assert!(
            held <= MAX_CAPTURED_FLOWS,
            "expected at most {MAX_CAPTURED_FLOWS} flows, got {held}"
        );
    }

    /// The traffic family of an address is the family that address belongs to.
    #[test]
    fn the_traffic_family_is_the_address_family() {
        // (case, the address, the family its flows report)
        let cases: [(&str, &str, &str); 3] = [
            ("a private IPv4 address", "10.0.1.10", TRAFFIC_FAMILY_IPV4),
            ("a public IPv4 address", "203.0.113.7", TRAFFIC_FAMILY_IPV4),
            ("an IPv6 address", "2001:db8::1", TRAFFIC_FAMILY_IPV6),
        ];
        for (case, address, expected) in cases {
            let family = traffic_family_of(address);
            assert_eq!(
                family, expected,
                "case {case:?}: expected {expected:?}, got {family:?}"
            );
        }
    }
}
