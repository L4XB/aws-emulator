// SPDX-License-Identifier: CC0-1.0

//! PrivateLink takes a snapshot of recipients when a connection changes. No EC2
//! state guard is held while the callback contacts the local SNS service.

use ::service_common::iam_authorization::{resource_decision, Decision, Request};

pub(crate) const CONNECTION_EVENTS: [&str; 4] = ["Accept", "Connect", "Delete", "Reject"];

pub(crate) fn notification_token_bytes(key: &(String, String)) -> usize {
    super::STORED_RECORD_OVERHEAD_BYTES + key.0.len() + key.1.len()
}

pub(crate) fn notification_topic(value: &str, region: &str) -> bool {
    ::service_common::arn::parse(value).is_some_and(|arn| {
        arn.vendor == "sns"
            && arn.region == region
            && arn.account.len() == 12
            && arn.account.bytes().all(|b| b.is_ascii_digit())
            && (1..=256).contains(&arn.resource.len())
            && arn
                .resource
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    })
}

fn permitted(policy: &str, topic: &str, source: &str, owner: &str) -> bool {
    let principals = ["vpce.amazonaws.com".to_owned()];
    let context = [
        ("aws:SourceArn".to_owned(), source.to_owned()),
        ("aws:SourceAccount".to_owned(), owner.to_owned()),
        ("aws:SourceOwner".to_owned(), owner.to_owned()),
    ];
    let keys = ["aws:SourceArn", "aws:SourceAccount", "aws:SourceOwner"];
    let request = Request::new("sns:Publish", topic, &principals)
        .with_context(&context)
        .with_published_keys(&keys);
    resource_decision(policy, &request) == Decision::Allowed
}

impl super::ComAmazonawsEc2Amazonec2State {
    /// Deliver only transitions of a registered subject to its authorized SNS topic.
    pub(crate) fn notify_vpc_connection(
        &self,
        ctx: &::smithy_server_runtime::OperationContext<'_>,
        endpoint_id: &str,
        event: &str,
    ) {
        let Some(connection) = self.vpc_endpoint_connections.get(endpoint_id) else {
            return;
        };
        let Some(service) = connection.service_id.as_deref() else {
            return;
        };
        let region = super::request_region(ctx.parts());
        let owner = ::engine::emulator_account_id().to_string();
        let mut targets = Vec::new();
        for n in self.vpc_endpoint_connection_notifications.values() {
            if n.connection_notification_state.as_deref() != Some("Enabled")
                || n.connection_notification_type.as_deref() != Some("Topic")
                || n.service_region.as_deref() != Some(region.as_str())
                || !n.connection_events.iter().flatten().any(|e| e == event)
            {
                continue;
            }
            let subject = match (n.service_id.as_deref(), n.vpc_endpoint_id.as_deref()) {
                (Some(s), None) if s == service => format!("vpc-endpoint-service/{s}"),
                (None, Some(e)) if e == endpoint_id => format!("vpc-endpoint/{e}"),
                _ => continue,
            };
            let Some(topic) = n.connection_notification_arn.as_deref() else {
                continue;
            };
            let Some(arn) = ::service_common::arn::parse(topic) else {
                continue;
            };
            if arn.account != owner || !notification_topic(topic, &region) {
                continue;
            }
            let source = format!("arn:{}:ec2:{region}:{owner}:{subject}", arn.partition);
            targets.push((topic.to_string(), source));
        }
        if targets.is_empty() {
            return;
        }
        let message = ::serde_json::json!({
            "Event": event, "ServiceId": service, "VpcEndpointId": endpoint_id,
            "VpcEndpointOwner": connection.vpc_endpoint_owner,
            "Region": region, "VpcEndpointConnectionId": connection.vpc_endpoint_connection_id
        })
        .to_string();
        let callback = ctx.callback().clone();
        ::tokio::spawn(async move {
            let client = ::service_common::sns_client::sns_client(&callback, &region);
            for (topic, source) in targets {
                let Ok(result) = client.get_topic_attributes().topic_arn(&topic).send().await
                else {
                    continue;
                };
                let Some(attrs) = result.attributes() else {
                    continue;
                };
                // Encrypted topics need a separate KMS grant, not modelled on this path.
                if attrs.get("KmsMasterKeyId").is_some_and(|k| !k.is_empty()) {
                    continue;
                }
                let Some(policy) = attrs.get("Policy") else {
                    continue;
                };
                if permitted(policy, &topic, &source, &owner) {
                    let _ = client
                        .publish()
                        .topic_arn(&topic)
                        .message(&message)
                        .send()
                        .await;
                }
            }
        });
    }
}
