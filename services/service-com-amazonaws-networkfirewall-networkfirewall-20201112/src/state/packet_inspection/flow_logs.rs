// SPDX-License-Identifier: CC0-1.0

//! In-process delivery of one directional TCP flow at a ready endpoint.
//! The caller supplies an established client flow, not raw network traffic.
//! No address is dialled. Only configured, existing CloudWatch log groups
//! can receive records. The existing packet-only API remains side-effect free.

use super::{
    matching_stateful_actions, stateless_action_verdict, InspectedPacket, Inspection,
    PacketVerdict, StoredFirewalls, STATEFUL_ALERT, STATEFUL_DROP, STATEFUL_REJECT,
};
use crate::state::{log_destinations, reported_instants};
use serde_json::json;
use service_common::cloudwatch_logs::delivered_into_held_group_over;
use smithy_server_runtime::EmbeddedEmulator;

/// Observed routing decision and the writes acknowledged by the log store.
/// A logging failure does not alter a packet's disposition.
#[derive(Debug)]
pub struct FlowResult {
    pub verdict: PacketVerdict,
    pub stateful: bool,
    pub alert: bool,
    pub written: Vec<String>,
}

impl Inspection {
    /// Evaluate the strict-order, transport-only subset. The fragment switch
    /// applies to otherwise-unhandled fragments after reassembly. It does
    /// not attempt to reconstruct a TCP stream from individual IP packets.
    fn established_decision(&self, packet: &InspectedPacket, fragment: bool) -> Option<FlowResult> {
        if packet.protocol != "tcp"
            || packet.http.is_some()
            || !self.strict_rule_order
            || self.stateful_default_actions.iter().any(|a| {
                !matches!(
                    a.as_str(),
                    "aws:drop_established"
                        | "aws:alert_established"
                        | "aws:drop_strict"
                        | "aws:alert_strict"
                )
            })
        {
            return None;
        }
        let direct = if fragment {
            if !self.stateless_groups.is_empty() {
                return None;
            }
            stateless_action_verdict(&self.stateless_default_actions)
        } else {
            self.stateless_verdict(packet)
        };
        if let Some(verdict) = direct {
            return Some(FlowResult {
                verdict,
                stateful: false,
                alert: false,
                written: Vec::new(),
            });
        }
        let action = self
            .stateful_groups
            .iter()
            .find_map(|(_, group)| matching_stateful_actions(group, packet).into_iter().next());
        let alert = match action.as_deref() {
            Some(matched) => matches!(matched, STATEFUL_ALERT | STATEFUL_DROP | STATEFUL_REJECT),
            None => self
                .stateful_default_actions
                .iter()
                .any(|a| matches!(a.as_str(), "aws:alert_established" | "aws:alert_strict")),
        };
        Some(FlowResult {
            verdict: self.stateful_verdict(packet),
            stateful: true,
            alert,
            written: Vec::new(),
        })
    }
}

impl StoredFirewalls {
    /// Inspect a completed client-to-server TCP flow using the actual policy
    /// and the destinations attached when the endpoint processed the flow.
    /// Return None for missing endpoints or unsupported flow modes.
    pub async fn record_established_tcp(
        &self,
        callback: &EmbeddedEmulator,
        endpoint_id: &str,
        packet: &InspectedPacket,
        flow_id: u64,
        fragment: bool,
    ) -> Option<FlowResult> {
        let (inspection, name, region, zone, destinations) =
            self.read_endpoint(endpoint_id, |mut view, firewall, fragment_actions| {
                let (zone, _) = firewall
                    .sync_states
                    .iter()
                    .find(|(_, s)| s.endpoint_id == endpoint_id)?;
                if fragment {
                    view.stateless_default_actions = fragment_actions.to_vec();
                }
                let region = firewall.firewall_arn.split(':').nth(3)?;
                Some((
                    view,
                    firewall.firewall_name.clone(),
                    region.to_owned(),
                    zone.clone(),
                    firewall.log_destination_configs.clone(),
                ))
            })??;
        let mut outcome = inspection.established_decision(packet, fragment)?;
        if !outcome.stateful {
            return Some(outcome);
        }
        let now = reported_instants::as_date_time(std::time::SystemTime::now());
        let timestamp = now
            .fmt(aws_smithy_types::date_time::Format::DateTime)
            .ok()?;
        let hour = timestamp.get(..13)?.replace('T', "-");
        for destination in destinations {
            if destination.log_destination_type != log_destinations::LOG_DESTINATION_CLOUDWATCH_LOGS
            {
                continue;
            }
            let category = destination.log_type.as_str();
            let kind = match category {
                "FLOW" => "netflow",
                "ALERT" if outcome.alert => "alert",
                _ => continue,
            };
            let Some(group) = log_destinations::named_destination(&destination) else {
                continue;
            };
            let mut event = json!({
                "timestamp": timestamp, "flow_id": flow_id, "event_type":kind,
                "src_ip":packet.source, "src_port":packet.source_port,
                "dest_ip":packet.destination, "dest_port":packet.destination_port, "proto":"TCP"
            });
            if kind == "alert" {
                event["alert"] = json!({"action":if outcome.verdict==PacketVerdict::Drop {"blocked"} else {"allowed"}});
            }
            let record = json!({"firewall_name":name, "availability_zone":zone,
                "event_timestamp":now.secs().to_string(), "event":event});
            let stream = format!(
                "/aws/network-firewall/{}/{}_{}",
                category.to_ascii_lowercase(),
                name,
                hour
            );
            if delivered_into_held_group_over(
                callback,
                &region,
                group,
                &stream,
                &[record.to_string()],
            )
            .await
            {
                outcome.written.push(category.to_owned());
            }
        }
        Some(outcome)
    }
}
