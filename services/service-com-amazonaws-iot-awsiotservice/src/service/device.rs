// SPDX-License-Identifier: CC0-1.0

//! Opt-in embedded MQTT for registered certificates with non-exclusive attachments.
//! Only the verified peer supplied by the TLS transport identifies a device. Client IDs
//! and resource names come from the broker's decoded packets.

use crate::state::{
    certificate_id, evaluate_authorization, SimulatedConnection, AUTH_DECISION_ALLOWED,
};
use ::service_common::iot_mqtt_broker::wire::DevicePolicy;

/// Resolve live registry state on each decision, including deliveries.
pub struct RegisteredDevices(pub ::engine::ServiceState<crate::ComAmazonawsIotAwsiotserviceState>);

impl DevicePolicy for RegisteredDevices {
    fn permits(&self, peer: &[u8], client: &str, action: &str, target: &str) -> bool {
        let kind = match action {
            "iot:Connect" if client == target => "client",
            "iot:Publish" | "iot:Receive" => "topic",
            "iot:Subscribe" => "topicfilter",
            _ => return false,
        };
        let id = certificate_id(peer);
        let (policies, connection, resource) = {
            let store = self.0.lock();
            let Some(cert) = store.certificates.get(&id) else {
                return false;
            };
            if cert.status != "ACTIVE" {
                return false;
            }
            let principal = &cert.certificate_arn;
            let Some((prefix, suffix)) = principal.rsplit_once(":cert/") else {
                return false;
            };
            if suffix != id {
                return false;
            }
            let Ok(resolved) = store.resolve_policy_target(principal) else {
                return false;
            };
            let scope = store.policy_attachment_scope(&resolved, true);
            let attached = store.thing_principals(client).contains(principal);
            (
                store.policies_in_effect(&scope, &[], &[]),
                SimulatedConnection::for_device(client, attached),
                format!("{prefix}:{kind}/{target}"),
            )
        };
        let decision = evaluate_authorization(&policies, Some(action), &[resource], &connection);
        decision.decision == AUTH_DECISION_ALLOWED && decision.missing_context_values.is_empty()
    }
}
