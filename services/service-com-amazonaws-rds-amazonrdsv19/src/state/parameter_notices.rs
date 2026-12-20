// SPDX-License-Identifier: CC0-1.0

//! A committed DB parameter edit produces RDS-EVENT-0037.
//! https://docs.aws.amazon.com/AmazonRDS/latest/UserGuide/USER_Events.Messages.html
//! https://docs.aws.amazon.com/AmazonRDS/latest/UserGuide/USER_Events.GrantingPermissions.html
//! Local deliveries use the RDS event detail, scoped to standard, unencrypted
//! topics in this account and Region. No outbound transport is involved.

use super::{
    BusEvent, ComAmazonawsRdsAmazonrdsv19State as Store, EventSubscriptionRecord, LifecycleEvent,
    ParameterSetting, EVENT_SUBSCRIPTION_STATUS_ACTIVE,
};
use service_common::iam_authorization::{resource_decision, Decision, Request};
use smithy_server_runtime::EmbeddedEmulator;

const CHANGE: LifecycleEvent = LifecycleEvent {
    source_type: "db-parameter-group",
    event_id: "RDS-EVENT-0037",
    category: "configuration change",
    message: "Updated parameter",
};

impl Store {
    pub(crate) fn record_parameter_change(
        &mut self,
        region: &str,
        group: &str,
        arn: &str,
        parameter: &str,
        setting: &ParameterSetting,
    ) {
        // The modified group already occupies this Region.
        let message = format!(
            "{} {parameter} to {} with apply method {}.",
            CHANGE.message, setting.value, setting.apply_method
        );
        let record = self
            .events
            .entry(region.to_owned())
            .or_default()
            .record_message_at(CHANGE, group, arn.to_owned(), setting.set_at, message);
        self.queue_bus_event(region, record);
    }
}

fn matches(sub: &EventSubscriptionRecord, group: &str) -> bool {
    sub.enabled
        && sub.status == EVENT_SUBSCRIPTION_STATUS_ACTIVE
        && sub
            .source_type
            .as_deref()
            .is_none_or(|kind| kind == CHANGE.source_type)
        && (sub.source_ids.is_empty()
            || sub
                .source_ids
                .iter()
                .any(|id| id.eq_ignore_ascii_case(group)))
        && (sub.event_categories.is_empty()
            || sub.event_categories.iter().any(|c| c == CHANGE.category))
}

/// Resolve destinations in the same critical section that drains the event.
pub(super) fn topics(store: &Store, event: &BusEvent) -> Vec<String> {
    if event.record.event_id != CHANGE.event_id || event.record.source_type != CHANGE.source_type {
        return Vec::new();
    }
    store
        .event_subscriptions_in(&event.region)
        .into_iter()
        .filter(|sub| matches(sub, &event.record.source_identifier))
        .map(|sub| sub.sns_topic_arn.clone())
        .collect()
}

fn grants_publish(policy: &str, topic: &str, arn: &str) -> bool {
    let principals = ["events.rds.amazonaws.com".to_owned()];
    let context = [
        ("aws:SourceArn".to_owned(), arn.to_owned()),
        (
            "aws:SourceAccount".to_owned(),
            engine::emulator_account_id().to_owned(),
        ),
    ];
    let keys = ["aws:SourceArn", "aws:SourceAccount"];
    let req = Request::new("sns:Publish", topic, &principals)
        .with_context(&context)
        .with_published_keys(&keys);
    resource_decision(policy, &req) == Decision::Allowed
}

/// Never hold the RDS lock across the in-process SNS request.
pub(super) async fn deliver(callback: &EmbeddedEmulator, event: &BusEvent, topics: &[String]) {
    if topics.is_empty() {
        return;
    }
    let client = service_common::sns_client::sns_client(callback, &event.region);
    for address in topics {
        let Some(topic) = service_common::arn::parse(address) else {
            continue;
        };
        if topic.vendor != "sns"
            || topic.region != event.region
            || topic.account != engine::emulator_account_id()
            || topic.resource.contains(':')
            || topic.resource.ends_with(".fifo")
        {
            continue;
        }
        let Ok(found) = client
            .get_topic_attributes()
            .topic_arn(address)
            .send()
            .await
        else {
            continue;
        };
        let Some(attrs) = found.attributes() else {
            continue;
        };
        if attrs
            .get("KmsMasterKeyId")
            .is_some_and(|key| !key.is_empty())
            || !attrs
                .get("Policy")
                .is_some_and(|p| grants_publish(p, address, &event.record.source_arn))
        {
            continue;
        }
        if client
            .publish()
            .topic_arn(address)
            .message(event.detail().to_string())
            .send()
            .await
            .is_err()
        {
            tracing::warn!("Failed to deliver a DB parameter group notice");
        }
    }
}
