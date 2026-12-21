// SPDX-License-Identifier: CC0-1.0

//! The NOTIFICATION CONFIGURATION Run Command publishes command status changes with:
//! "configurations for sending notifications"
//! (`smithy_query(query="shape",shape="NotificationConfig")`), and what a write that states one
//! has to carry for those notifications to be publishable at all.
//!
//! The structure is stated in two places — on a send ("configurations for sending notifications
//! about command status changes", `SendCommandRequest$NotificationConfig`) and inside a
//! maintenance-window task's `RUN_COMMAND` parameters ("configurations for sending notifications
//! about command status changes on a per-managed node basis",
//! `MaintenanceWindowRunCommandParameters$NotificationConfig`) — so the one reading of it lives
//! here and both writes read it the same way:
//!
//! * A configuration CONFIGURES notifications when it names the topic to publish to, asks for
//!   events to be notified of, or names the type of notification wanted
//!   ([`configures_notifications`]); one that states none of the three asks for nothing, so a
//!   write carrying it is a write that configured no notification.
//! * A configuration that DOES configure notifications needs every member the publishing takes.
//!   On a SEND, a member that is missing is refused in the one sentence this service words such a
//!   configuration in ([`required_to_enable_notification_message`]), which names the member and
//!   nothing else of the request — the topic the notifications go to
//!   ([`NOTIFICATION_ARN_MEMBER`]) is stated beside the configuration there. A
//!   maintenance-window task write reads the same configuration but words its own refusal of the
//!   missing publishing role ([`SERVICE_ROLE_ARN_MEMBER`]) as the cross-member rule over the
//!   task's invocation parameters that it is
//!   ([`super::maintenance_window_task_parameters::notification_role_violation`]).
//!
//! # What is published, and when
//!
//! "Run Command pushes notifications about command status changes to this topic"
//! ([`NOTIFICATION_ARN_MEMBER`]), so every status a command — or one node's invocation of it —
//! REACHES is published to the topic the configuration names, filtered twice and by nothing
//! else:
//!
//! * by the LEVEL the configuration asked about — "`Command`: Receive notification when the
//!   status of a command changes" against "`Invocation`: For commands sent to multiple managed
//!   nodes, receive notification on a per-node basis when the status of a command changes"
//!   (`NotificationConfig$NotificationType`), so a configuration asking about the command is
//!   published the command's own changes and nothing per node ([`notifies_level`]);
//! * by the EVENTS it listed ([`asks_for`]) — a configuration listing one event is published
//!   nothing for the others, and one listing [`NOTIFICATION_EVENT_ALL`] is published every one
//!   of them. Each value of that type other than the wildcard is spelled exactly as the status
//!   that reaches it ([`notified_event`]), so a status outside the type — the `Pending` a send
//!   answers with, the `Cancelling` a cancel is accepted as — is notified to nobody.
//!
//! Nothing here decides WHAT was reached: the statuses are the ones the clock carried the
//! records to, taken once each from the same drain the status-change events leave from
//! ([`super::command_events::take_command_status_changes`]), so one status reached is one
//! notification published and a status nothing reached publishes none.
//!
//! The message is the command SUMMARY a subscriber reads ([`summary`]): which command and
//! document it is about, the nodes it is about — every node the command was sent to, or the one
//! node a per-node notification is of — when the command was requested, when it expires, where
//! its output is stored for a send that named a bucket, the status reached and the instant it
//! was reached at — every field read off the record the clock carried, so the notification
//! states what a read of the same instant states and never a second, invented copy of it.
//!
//! Publication is made with NO store lock held, through this workspace's one construction of
//! the in-process Amazon SNS client ([`::service_common::sns_client`]), so this crate names no
//! other service's crate. It is best effort, as the OpsItem notifications beside it are
//! ([`super::ops_item_notifications`]): a topic that is gone, and an emulator with no Amazon SNS
//! mounted, have nowhere to deliver to, so a failure is logged and the command's own answer
//! stands.

use super::command_events::{
    CommandEvent, COMMAND_INVOCATION_STATUS_CHANGE, COMMAND_STATUS_CHANGE,
};
use crate::ops::types::NotificationConfig;

/// The member a configuration names the topic its notifications are published TO in, as the
/// model spells it: "an Amazon Resource Name (ARN) for an Amazon Simple Notification Service
/// (Amazon SNS) topic. Run Command pushes notifications about command status changes to this
/// topic" (`NotificationConfig$NotificationArn`).
pub const NOTIFICATION_ARN_MEMBER: &str = "NotificationArn";

/// The member a configuration names the role its notifications are published BY in, as the
/// model spells it: "the ARN of the Identity and Access Management (IAM) service role to use to
/// publish Amazon Simple Notification Service (Amazon SNS) notifications for Run Command
/// commands" (`SendCommandRequest$ServiceRoleArn`), which a maintenance-window task states in
/// the `RUN_COMMAND` parameters its dispatch sends the command with
/// (`MaintenanceWindowRunCommandParameters$ServiceRoleArn`).
pub const SERVICE_ROLE_ARN_MEMBER: &str = "ServiceRoleArn";

/// Whether `config` CONFIGURES notifications at all: whether it names the topic to publish to,
/// asks for events to be notified of, or names the type of notification wanted.
///
/// A member a request set to nothing is read the way an omitted one is
/// ([`super::non_empty`]), so a structure stating only empty members asks for nothing — and
/// neither does an empty one, which is what an SDK sends for a block the caller filled in no
/// member of.
#[must_use]
pub fn configures_notifications(config: &NotificationConfig) -> bool {
    super::non_empty(config.notification_arn.as_deref()).is_some()
        || config
            .notification_events
            .as_deref()
            .is_some_and(|events| !events.is_empty())
        || super::non_empty(config.notification_type.as_deref()).is_some()
}

/// How Run Command words a notification configuration that asks for notifications without
/// carrying a member the publishing needs: fixed text naming the member the configuration needs
/// to enable what it asked for, with nothing else of the request in it.
///
/// The one sentence a SEND answers for this error class, whichever member is missing — the topic
/// it has to name ([`NOTIFICATION_ARN_MEMBER`]) — so the member is its only variable part.
#[must_use]
pub fn required_to_enable_notification_message(member: &str) -> String {
    format!("{member} is a required parameter to enable notification.")
}

/// The `NotificationType` whose notifications are about the COMMAND's own status changes:
/// "`Command`: Receive notification when the status of a command changes"
/// (`smithy_query(query="shape", shape="NotificationConfig")`, member `NotificationType`).
///
/// What a configuration naming no type at all is read as: the member states the type of
/// notification wanted, and the notification Run Command pushes is about "command status
/// changes" ([`NOTIFICATION_ARN_MEMBER`]) unless the per-node reading is asked for.
pub const NOTIFICATION_TYPE_COMMAND: &str = "Command";

/// The `NotificationType` whose notifications are about ONE NODE's invocation of the command:
/// "`Invocation`: For commands sent to multiple managed nodes, receive notification on a
/// per-node basis when the status of a command changes" (same member).
pub const NOTIFICATION_TYPE_INVOCATION: &str = "Invocation";

/// The `NotificationEvent` that asks for every event instead of naming one
/// (`smithy_query(query="shape", shape="NotificationEvent")`, whose values are `All`,
/// `InProgress`, `Success`, `TimedOut`, `Cancelled` and `Failed`).
pub const NOTIFICATION_EVENT_ALL: &str = "All";

/// The events of that type a record REACHES: the five values beside the wildcard, each spelled
/// exactly as the `CommandStatus` / `CommandInvocationStatus` member that reaches it
/// (`crate::ops::types::COMMAND_STATUS_VALUES`, `COMMAND_INVOCATION_STATUS_VALUES`) — which is
/// why reading the event off a status is a lookup in this catalog rather than a second table.
const NOTIFIED_EVENTS: &[&str] = &[
    super::commands::COMMAND_STATUS_IN_PROGRESS,
    super::commands::INVOCATION_STATUS_SUCCESS,
    super::commands::INVOCATION_STATUS_TIMED_OUT,
    super::commands::STATUS_CANCELLED,
    super::commands::INVOCATION_STATUS_FAILED,
];

/// The event `status` reaches, or `None` for a status no value of the type names — the
/// `Pending` a send answers with, and the `Cancelling` a cancel of a running command is
/// accepted as, neither of which a configuration can ask to hear about.
#[must_use]
pub fn notified_event(status: &str) -> Option<&'static str> {
    NOTIFIED_EVENTS
        .iter()
        .copied()
        .find(|event| *event == status)
}

/// Whether `config` asked to be notified of `event`: it listed the event, or it listed the
/// wildcard that asks for every one of them ([`NOTIFICATION_EVENT_ALL`]).
///
/// A configuration listing NO event asks for none, so such a send publishes nothing: the member
/// is "the different events for which you can receive notifications"
/// (`NotificationConfig$NotificationEvents`), and an empty list names none of them.
#[must_use]
pub fn asks_for(config: &NotificationConfig, event: &str) -> bool {
    config
        .notification_events
        .iter()
        .flatten()
        .any(|asked| asked == event || asked == NOTIFICATION_EVENT_ALL)
}

/// Whether `config` asked about the LEVEL a change of `detail_type` is a change of: the
/// command's own status ([`COMMAND_STATUS_CHANGE`]) or one node's invocation of it
/// ([`COMMAND_INVOCATION_STATUS_CHANGE`]).
#[must_use]
pub fn notifies_level(config: &NotificationConfig, detail_type: &str) -> bool {
    let asked = super::non_empty(config.notification_type.as_deref())
        .unwrap_or(NOTIFICATION_TYPE_COMMAND);
    if asked == NOTIFICATION_TYPE_INVOCATION {
        detail_type == COMMAND_INVOCATION_STATUS_CHANGE
    } else {
        detail_type == COMMAND_STATUS_CHANGE
    }
}

/// The topic `config` publishes to, or `None` for one that names none.
///
/// A member set to nothing names no topic ([`super::non_empty`]) and neither does an ARN of
/// anything but Amazon Simple Notification Service ([`super::SNS_TOPIC`]) — which is what a send
/// carrying one is refused for ([`crate::ops::send_command`]), and what a command stored before
/// that rule was applied is not published to, since the delivery could never arrive.
#[must_use]
pub fn published_to(config: &NotificationConfig) -> Option<&str> {
    super::non_empty(config.notification_arn.as_deref())
        .filter(|arn| super::SNS_TOPIC.admits(arn))
}

/// ONE command summary waiting to be published to the topic its command's configuration names.
#[derive(Debug, Clone)]
pub struct CommandNotice {
    /// The topic it is published to, as the configuration named it.
    pub topic: String,
    /// The `NotificationEvent` it is published for, which is the status the record reached.
    pub event: &'static str,
    /// The summary itself, as the message a subscriber receives.
    pub message: String,
}

/// The notifications `changes` owe the topics the commands they are about name — none for a
/// change whose command configured no notification, asked about the other level, or did not
/// list the event the change is of.
#[must_use]
pub fn notices(changes: &[CommandEvent]) -> Vec<CommandNotice> {
    changes.iter().filter_map(notice).collect()
}

/// The notification ONE status change owes, or `None` when the configuration did not ask for
/// it.
fn notice(change: &CommandEvent) -> Option<CommandNotice> {
    let config = change.notification_config.as_ref()?;
    let event = notified_event(&change.status)?;
    if !asks_for(config, event) || !notifies_level(config, change.detail_type) {
        return None;
    }
    let topic = published_to(config)?;
    Some(CommandNotice {
        topic: topic.to_string(),
        event,
        message: summary(change).to_string(),
    })
}

/// The SUMMARY one status change is published as.
///
/// The members of the command the change is about, each named as `Command`'s own member is in
/// the lower camel case a notification document is written in: the command and the document it
/// runs (`Command$CommandId`, `$DocumentName`), the nodes the change is about
/// (`$InstanceIds`) — every node the command was sent to for the command's own change and the
/// one node a per-node notification is of, which that notification names as the member the
/// invocation itself carries as well (`CommandInvocation$InstanceId`) — when the command was
/// requested and when it expires (`$RequestedDateTime`, `$ExpiresAfter`), where its output is
/// stored for a send that named a bucket (`$OutputS3BucketName`, `$OutputS3KeyPrefix`), the
/// status it reached in both the readings the command carries (`$Status`, `$StatusDetails`) and
/// the instant it reached it.
///
/// A member the command has nothing for is stated as the command itself states it: a send that
/// named no bucket reports the empty string for it rather than leaving the member out, so a
/// subscriber reads one document shape whatever the send carried. A per-node notification is
/// about one node and that node's own status rather than about the whole command, so it states
/// no expiry of the command.
#[must_use]
pub fn summary(change: &CommandEvent) -> ::serde_json::Value {
    /// One member of the summary, as the string a notification document states it as.
    fn text(value: impl Into<String>) -> ::serde_json::Value {
        ::serde_json::Value::String(value.into())
    }
    let mut document = ::serde_json::Map::new();
    document.insert("commandId".to_string(), text(change.command_id.clone()));
    document.insert("documentName".to_string(), text(change.document_name.clone()));
    if let Some(instance_id) = &change.instance_id {
        document.insert("instanceId".to_string(), text(instance_id.clone()));
    }
    // The nodes the change is ABOUT: every node the command was sent to for the command's own
    // change, and the one node a per-node notification is of.
    document.insert(
        "instanceIds".to_string(),
        ::serde_json::Value::Array(
            change
                .instance_ids
                .iter()
                .map(|instance_id| text(instance_id.clone()))
                .collect(),
        ),
    );
    document.insert(
        "requestedDateTime".to_string(),
        text(super::commands::iso8601(change.requested_at)),
    );
    if let Some(expires_after) = change.expires_after {
        document.insert(
            "expiresAfter".to_string(),
            text(super::commands::iso8601(expires_after)),
        );
    }
    // WHERE this command's output is stored, as the command itself reports it: a send that
    // named no bucket and no directory beneath one is reported with the empty string rather
    // than with the member left out, which is how every member a command has nothing for is
    // reported ([`super::commands::reported_notification_config`] is the same reading), so a
    // subscriber reads one document shape whatever the send carried.
    document.insert(
        "outputS3BucketName".to_string(),
        text(change.output_s3_bucket_name.clone().unwrap_or_default()),
    );
    document.insert(
        "outputS3KeyPrefix".to_string(),
        text(change.output_s3_key_prefix.clone().unwrap_or_default()),
    );
    document.insert("status".to_string(), text(change.status.clone()));
    document.insert(
        "detailedStatus".to_string(),
        text(change.status_details.clone()),
    );
    document.insert(
        "eventTime".to_string(),
        text(super::commands::iso8601(change.at)),
    );
    ::serde_json::Value::Object(document)
}

/// Publish the notifications `changes` owe, each to the topic its command's configuration
/// names.
///
/// Called with NO store lock held, after the transitions were recorded: a publication reaches
/// Amazon SNS's own handler, which fans the message out to that topic's subscriptions — and a
/// subscriber may call back into this service, so holding this store's lock across it would
/// deadlock the very call the notification set off.
///
/// Each topic is published to at ITS OWN Region, the one its ARN names, falling back to the
/// Region the command was sent to for an ARN that names none; a delivery failure is logged
/// rather than raised, as the module header says.
pub async fn publish(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    region: &str,
    changes: &[CommandEvent],
) {
    for notice in notices(changes) {
        let topic_region = ::service_common::arn::region_of(&notice.topic, super::SNS_TOPIC.vendor)
            .unwrap_or(region);
        let published = ::service_common::sns_client::sns_client(callback, topic_region)
            .publish()
            .topic_arn(&notice.topic)
            .message(&notice.message)
            .send()
            .await;
        if let Err(error) = published {
            ::tracing::warn!(
                topic = %notice.topic,
                event = %notice.event,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "a Run Command notification could not be published to the topic its command names"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_configuration_asks_for_notifications_through_any_of_its_three_members() {
        // (case, the configuration, whether it configures notifications)
        let rows: Vec<(&str, NotificationConfig, bool)> = vec![
            (
                "a topic alone",
                NotificationConfig {
                    notification_arn: Some(
                        "arn:aws:sns:us-west-2:123456789012:command-status".to_string(),
                    ),
                    ..NotificationConfig::default()
                },
                true,
            ),
            (
                "events alone",
                NotificationConfig {
                    notification_events: Some(vec!["All".to_string()]),
                    ..NotificationConfig::default()
                },
                true,
            ),
            (
                "a notification type alone",
                NotificationConfig {
                    notification_type: Some("Command".to_string()),
                    ..NotificationConfig::default()
                },
                true,
            ),
            (
                "nothing at all",
                NotificationConfig::default(),
                false,
            ),
            (
                "every member set to nothing",
                NotificationConfig {
                    notification_arn: Some(String::new()),
                    notification_events: Some(Vec::new()),
                    notification_type: Some(String::new()),
                },
                false,
            ),
        ];
        for (case, config, configures) in rows {
            assert_eq!(
                configures_notifications(&config),
                configures,
                "case {case:?}: expected configures_notifications to be {configures}, got \
                 {config:?}"
            );
        }
    }

    #[test]
    fn the_missing_member_refusal_names_the_member_and_nothing_else() {
        for member in [NOTIFICATION_ARN_MEMBER, SERVICE_ROLE_ARN_MEMBER] {
            assert_eq!(
                required_to_enable_notification_message(member),
                format!("{member} is a required parameter to enable notification."),
                "case {member:?}: expected the sentence the service words a notification \
                 configuration missing a member in"
            );
        }
    }

    /// The topic the rows below name, and a well-formed ARN of another service, which names no
    /// topic a notification could ever reach.
    const TOPIC: &str = "arn:aws:sns:us-west-2:123456789012:command-status";
    const NOT_A_TOPIC: &str = "arn:aws:sqs:us-west-2:123456789012:command-status";

    /// A configuration asking for `events` at `notification_type`, publishing to `topic`.
    fn configured(
        topic: &str,
        events: &[&str],
        notification_type: Option<&str>,
    ) -> NotificationConfig {
        NotificationConfig {
            notification_arn: Some(topic.to_string()),
            notification_events: Some(events.iter().map(|event| (*event).to_string()).collect()),
            notification_type: notification_type.map(str::to_string),
        }
    }

    /// One status change of `detail_type` that carried a command to `status`, as the drain
    /// hands it over.
    fn change(
        detail_type: &'static str,
        status: &str,
        config: Option<NotificationConfig>,
    ) -> CommandEvent {
        CommandEvent {
            region: "us-west-2".to_string(),
            detail_type,
            command_id: "11111111-2222-3333-4444-555555555555".to_string(),
            document_name: "AWS-RunShellScript".to_string(),
            instance_id: (detail_type == COMMAND_INVOCATION_STATUS_CHANGE)
                .then(|| "i-0123456789abcdef0".to_string()),
            instance_ids: vec!["i-0123456789abcdef0".to_string()],
            requested_at: ::std::time::SystemTime::UNIX_EPOCH
                + ::std::time::Duration::from_secs(1_700_000_000),
            expires_after: (detail_type == COMMAND_STATUS_CHANGE).then(|| {
                ::std::time::SystemTime::UNIX_EPOCH
                    + ::std::time::Duration::from_secs(1_700_003_600)
            }),
            parameters: ::std::collections::BTreeMap::new(),
            status: status.to_string(),
            status_details: status.to_string(),
            notification_config: config,
            output_s3_bucket_name: None,
            output_s3_key_prefix: None,
            at: ::std::time::SystemTime::UNIX_EPOCH
                + ::std::time::Duration::from_secs(1_700_000_003),
        }
    }

    /// One row of the table below: a configuration, the level and status of a change, and the
    /// topic that change is published to.
    type PublicationRow = (
        &'static str,
        Option<NotificationConfig>,
        &'static str,
        &'static str,
        Option<&'static str>,
    );

    /// RULE: a status change is published to the topic a configuration names exactly when that
    /// configuration asked about the LEVEL the change is of and listed the EVENT the status
    /// reaches — and to nowhere at all when it names no topic.
    #[test]
    fn a_change_is_published_only_where_the_configuration_asked_for_it() {
        // (case, the configuration, the level the change is of, the status reached, the topic
        // the change is published to)
        let rows: Vec<PublicationRow> = vec![
            (
                "the command's own Success, asked for",
                Some(configured(TOPIC, &[SUCCESS_EVENT], Some(NOTIFICATION_TYPE_COMMAND))),
                COMMAND_STATUS_CHANGE,
                super::super::commands::INVOCATION_STATUS_SUCCESS,
                Some(TOPIC),
            ),
            (
                "a per-node Success while the command's own level was asked about",
                Some(configured(TOPIC, &[SUCCESS_EVENT], Some(NOTIFICATION_TYPE_COMMAND))),
                COMMAND_INVOCATION_STATUS_CHANGE,
                super::super::commands::INVOCATION_STATUS_SUCCESS,
                None,
            ),
            (
                "a per-node Success asked about per node",
                Some(configured(
                    TOPIC,
                    &[SUCCESS_EVENT],
                    Some(NOTIFICATION_TYPE_INVOCATION),
                )),
                COMMAND_INVOCATION_STATUS_CHANGE,
                super::super::commands::INVOCATION_STATUS_SUCCESS,
                Some(TOPIC),
            ),
            (
                "the command's own Success while the per-node level was asked about",
                Some(configured(
                    TOPIC,
                    &[SUCCESS_EVENT],
                    Some(NOTIFICATION_TYPE_INVOCATION),
                )),
                COMMAND_STATUS_CHANGE,
                super::super::commands::INVOCATION_STATUS_SUCCESS,
                None,
            ),
            (
                "a Failed-only filter on a command that succeeded",
                Some(configured(TOPIC, &[FAILED_EVENT], Some(NOTIFICATION_TYPE_COMMAND))),
                COMMAND_STATUS_CHANGE,
                super::super::commands::INVOCATION_STATUS_SUCCESS,
                None,
            ),
            (
                "a Failed-only filter on a command that failed",
                Some(configured(TOPIC, &[FAILED_EVENT], Some(NOTIFICATION_TYPE_COMMAND))),
                COMMAND_STATUS_CHANGE,
                super::super::commands::INVOCATION_STATUS_FAILED,
                Some(TOPIC),
            ),
            (
                "the wildcard, on a command that timed out",
                Some(configured(
                    TOPIC,
                    &[NOTIFICATION_EVENT_ALL],
                    Some(NOTIFICATION_TYPE_COMMAND),
                )),
                COMMAND_STATUS_CHANGE,
                super::super::commands::INVOCATION_STATUS_TIMED_OUT,
                Some(TOPIC),
            ),
            (
                "the wildcard, on a command that was cancelled",
                Some(configured(
                    TOPIC,
                    &[NOTIFICATION_EVENT_ALL],
                    Some(NOTIFICATION_TYPE_COMMAND),
                )),
                COMMAND_STATUS_CHANGE,
                super::super::commands::STATUS_CANCELLED,
                Some(TOPIC),
            ),
            (
                "the wildcard, on a command still being cancelled",
                Some(configured(
                    TOPIC,
                    &[NOTIFICATION_EVENT_ALL],
                    Some(NOTIFICATION_TYPE_COMMAND),
                )),
                COMMAND_STATUS_CHANGE,
                super::super::commands::STATUS_CANCELLING,
                None,
            ),
            (
                "the wildcard, on the Pending a send answered",
                Some(configured(
                    TOPIC,
                    &[NOTIFICATION_EVENT_ALL],
                    Some(NOTIFICATION_TYPE_COMMAND),
                )),
                COMMAND_STATUS_CHANGE,
                super::super::commands::COMMAND_STATUS_PENDING,
                None,
            ),
            (
                "a configuration naming no type at all",
                Some(configured(TOPIC, &[SUCCESS_EVENT], None)),
                COMMAND_STATUS_CHANGE,
                super::super::commands::INVOCATION_STATUS_SUCCESS,
                Some(TOPIC),
            ),
            (
                "a configuration listing no event",
                Some(configured(TOPIC, &[], Some(NOTIFICATION_TYPE_COMMAND))),
                COMMAND_STATUS_CHANGE,
                super::super::commands::INVOCATION_STATUS_SUCCESS,
                None,
            ),
            (
                "a configuration naming something that is not a topic",
                Some(configured(
                    NOT_A_TOPIC,
                    &[SUCCESS_EVENT],
                    Some(NOTIFICATION_TYPE_COMMAND),
                )),
                COMMAND_STATUS_CHANGE,
                super::super::commands::INVOCATION_STATUS_SUCCESS,
                None,
            ),
            (
                "a send that configured no notification at all",
                None,
                COMMAND_STATUS_CHANGE,
                super::super::commands::INVOCATION_STATUS_SUCCESS,
                None,
            ),
        ];
        for (case, config, detail_type, status, published) in rows {
            let changed = change(detail_type, status, config);
            let notices = notices(::std::slice::from_ref(&changed));
            assert_eq!(
                notices.first().map(|notice| notice.topic.as_str()),
                published,
                "case {case:?}: expected the change to be published to {published:?}, got \
                 {notices:?}"
            );
            if let Some(notice) = notices.first() {
                assert_eq!(
                    notice.event, status,
                    "case {case:?}: expected the notification to be published for the status \
                     reached, got {:?}",
                    notice.event
                );
            }
        }
    }

    /// The events a configuration may list, from the model
    /// (`smithy_query(query="shape", shape="NotificationEvent")`), spelled out here rather than
    /// read off the implementation's own catalog.
    const SUCCESS_EVENT: &str = "Success";
    const FAILED_EVENT: &str = "Failed";

    /// RULE: the summary states the members of the command the change is about, read off the
    /// record the clock carried — the one node for a per-node notification, every node and the
    /// command's expiry for the command's own.
    #[test]
    fn the_summary_states_the_command_the_change_is_about() {
        // (case, the level the change is of, the members the summary must state)
        let rows: Vec<(&str, &'static str, Vec<&str>)> = vec![
            (
                "the command's own change",
                COMMAND_STATUS_CHANGE,
                vec!["instanceIds", "expiresAfter"],
            ),
            (
                "one node's change",
                COMMAND_INVOCATION_STATUS_CHANGE,
                vec!["instanceId", "instanceIds"],
            ),
        ];
        for (case, detail_type, named) in rows {
            let changed = change(
                detail_type,
                super::super::commands::INVOCATION_STATUS_SUCCESS,
                Some(configured(TOPIC, &[NOTIFICATION_EVENT_ALL], None)),
            );
            let summary = summary(&changed);
            for member in [
                "commandId",
                "documentName",
                "requestedDateTime",
                "outputS3BucketName",
                "outputS3KeyPrefix",
                "status",
                "detailedStatus",
                "eventTime",
            ]
            .iter()
            .chain(named.iter())
            {
                assert!(
                    summary.get(*member).is_some(),
                    "case {case:?}: expected the summary to state {member}, got {summary}"
                );
            }
            assert_eq!(
                summary["commandId"],
                ::serde_json::json!(changed.command_id),
                "case {case:?}: expected the command the change is about, got {summary}"
            );
            assert_eq!(
                summary["status"],
                ::serde_json::json!(changed.status),
                "case {case:?}: expected the status the record reached, got {summary}"
            );
            // A send that named no bucket states the empty string for it rather than a
            // destination nothing is stored at.
            assert_eq!(
                summary["outputS3BucketName"],
                ::serde_json::json!(""),
                "case {case:?}: expected no destination for a send that named none, got \
                 {summary}"
            );
        }
    }
}
