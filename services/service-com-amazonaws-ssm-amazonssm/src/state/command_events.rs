// SPDX-License-Identifier: CC0-1.0

//! The EventBridge events RUN COMMAND publishes when a command, or one node's invocation of
//! it, reaches a new status.
//!
//! # The rule this module implements
//!
//! Systems Manager is an event SOURCE as well as a control plane a client reads: every
//! status a sent command and each of its invocations REACHES is published onto the account's
//! default event bus ([`super::parameter_events::DEFAULT_EVENT_BUS`]) under the `source` this
//! service owns ([`super::parameter_events::EVENT_SOURCE`]), the command's own change under
//! [`COMMAND_STATUS_CHANGE`] and one node's under [`COMMAND_INVOCATION_STATUS_CHANGE`],
//! carrying the nodes the command was sent to in the envelope's `resources` and, in the
//! `detail`, the command the change is about and the `status` it reached. A rule on that bus
//! whose `EventPattern` matches then delivers the envelope to that rule's targets — which is
//! how a command finishing starts a function or a notification without the client polling for
//! it.
//!
//! What is published is a CHANGE: the status a record was minted with is what it already
//! reported to the caller that minted it, so the first event about a command is the first
//! status it MOVED to ([`super::commands::CommandRecord::published_status`] is what each
//! record last published). Every later move publishes one more, so a client reading the
//! events sees the same sequence of statuses a client polling the command would.
//!
//! # How a transition becomes an event
//!
//! Nothing here decides what a command reached. The moves are carried by the CLOCK rather
//! than by a caller — an invocation finishes at the instant the send fixed, whether or not
//! anybody calls ([`super::commands::CommandRecord::materialize_due`]) — so the status each
//! record stands at is compared with the one it last published
//! ([`take_command_status_changes`]) and the difference is what is published. A record whose
//! status has not moved publishes nothing, so no caller can make one transition reach a
//! rule's targets twice.
//!
//! Publication is made with NO store lock held, through the framework's in-process callback
//! ([`::service_common::eventbridge_client`]), so this crate names no other service's crate.
//! It is best effort — an emulator with no EventBridge mounted has nowhere to publish — so a
//! failure is logged and the operation's own answer stands.
//!
//! # Who carries a change to the bus — and to the topic
//!
//! The moves are the CLOCK's, so nobody need call for one to happen; a publication, though, is
//! a call, and a client watching a command through the events or the notifications it publishes
//! calls EventBridge or Amazon SNS and nothing of this service. So the drain below is reached
//! from both sides: every operation that REPORTS a command takes it
//! ([`publish_due_command_events`]), and a send ARMS it for the instants its own records were
//! already owed their moves at ([`arm_due_command_events`]) — as does the end of a run recorded
//! outside a send ([`super::command_deliveries`]). Each drain publishes what the store owes at
//! that instant and nothing else, so no two of those paths publish one transition twice.
//!
//! The same drain feeds the NOTIFICATION the configuration a send carried asked for, which goes
//! to the topic that configuration names rather than onto the bus
//! ([`super::command_notifications`]).

use ::std::collections::BTreeMap;
use ::std::sync::Arc;
use ::std::time::{Duration, SystemTime};

use super::parameter_events::{DEFAULT_EVENT_BUS, EVENT_SOURCE};
use super::ComAmazonawsSsmAmazonssmState;
use crate::ops::types::NotificationConfig;

/// The `detail-type` of the event published when a COMMAND reaches a new status.
pub const COMMAND_STATUS_CHANGE: &str = "EC2 Command Status-change Notification";

/// The `detail-type` of the event published when ONE NODE's invocation of a command reaches
/// a new status.
pub const COMMAND_INVOCATION_STATUS_CHANGE: &str =
    "EC2 Command Invocation Status-change Notification";

/// How many entries one `PutEvents` request carries (the bound the serving service's
/// `PutEventsRequestEntryList` declares, `@length(min: 1, max: 10)`).
const MAX_PUT_EVENTS_ENTRIES: usize = 10;

/// ONE status a command or an invocation of it really reached, waiting to be published.
///
/// Every field is read off the record the clock carried, so the event reports what a read of
/// the same instant reports and never a second, invented copy of it.
#[derive(Debug, Clone)]
pub struct CommandEvent {
    /// The Region the command was sent to, which is the Region the event is published in.
    pub region: String,
    /// Which kind of change this is — [`COMMAND_STATUS_CHANGE`] or
    /// [`COMMAND_INVOCATION_STATUS_CHANGE`].
    pub detail_type: &'static str,
    /// The command the change is about (`Command$CommandId`).
    pub command_id: String,
    /// The document that command runs, by the name it is held under
    /// (`Command$DocumentName`).
    pub document_name: String,
    /// The node whose invocation reached the status, for an invocation event; `None` for the
    /// command's own change, which is about every node it was sent to.
    pub instance_id: Option<String>,
    /// The nodes the envelope's `resources` names: the one node of an invocation event, and
    /// every node the command created an invocation for otherwise.
    pub instance_ids: Vec<String>,
    /// When the command was requested (`Command$RequestedDateTime`).
    pub requested_at: SystemTime,
    /// When the command expires (`Command$ExpiresAfter`), which the command's own event
    /// carries and an invocation's does not.
    pub expires_after: Option<SystemTime>,
    /// The parameter values the send supplied, which the command's own event carries.
    pub parameters: BTreeMap<String, Vec<String>>,
    /// The status the record reached, which is what a rule's `EventPattern` filters on.
    pub status: String,
    /// The DETAILED status it reached, in the spelling `Command$StatusDetails` /
    /// `CommandInvocation$StatusDetails` documents — what the notification published to the
    /// command's own topic states beside the status
    /// ([`super::command_notifications::summary`]).
    pub status_details: String,
    /// The notification configuration the SEND carried, which is the topic this change is
    /// published to, the level it is published about and the events it is published for
    /// ([`super::command_notifications`]); `None` for a command that configured none.
    pub notification_config: Option<NotificationConfig>,
    /// The bucket the send named, where a notification states this command's output is stored
    /// (`Command$OutputS3BucketName`), and the directory beneath it
    /// (`$OutputS3KeyPrefix`) — both `None` for a send that named neither.
    pub output_s3_bucket_name: Option<String>,
    /// See [`Self::output_s3_bucket_name`].
    pub output_s3_key_prefix: Option<String>,
    /// WHEN the record reached it — the instant the change was made, not the instant the
    /// event happened to be published.
    pub at: SystemTime,
}

impl CommandEvent {
    /// The event `detail` this change is reported in.
    ///
    /// Public because it IS the contract: the members a rule's `EventPattern` filters on,
    /// which is what a suite holds the published event to. The command's own change reports
    /// the whole request — when it expires and the parameter values it ran with — while an
    /// invocation's reports the node it ran on instead, because that is the one thing about
    /// it that the command's event cannot say.
    #[must_use]
    pub fn detail(&self) -> ::serde_json::Value {
        let mut detail = ::serde_json::Map::new();
        detail.insert(
            "command-id".to_string(),
            ::serde_json::Value::String(self.command_id.clone()),
        );
        detail.insert(
            "document-name".to_string(),
            ::serde_json::Value::String(self.document_name.clone()),
        );
        if let Some(instance_id) = &self.instance_id {
            detail.insert(
                "instance-id".to_string(),
                ::serde_json::Value::String(instance_id.clone()),
            );
        }
        if let Some(expires_after) = self.expires_after {
            detail.insert(
                "expire-after".to_string(),
                ::serde_json::Value::String(super::commands::iso8601(expires_after)),
            );
            // The parameter values travel with the rest of the request as the JSON TEXT of
            // the document the send ran with — each name against the list of values it
            // carried, the shape `Command$Parameters` holds them in — rather than as a
            // nested object of the detail: a consumer reads the member as the one string it
            // is and parses it where it needs the values.
            detail.insert(
                "parameters".to_string(),
                ::serde_json::Value::String(
                    ::serde_json::Value::Object(
                        self.parameters
                            .iter()
                            .map(|(name, values)| {
                                (
                                    name.clone(),
                                    ::serde_json::Value::Array(
                                        values
                                            .iter()
                                            .map(|value| {
                                                ::serde_json::Value::String(value.clone())
                                            })
                                            .collect(),
                                    ),
                                )
                            })
                            .collect(),
                    )
                    .to_string(),
                ),
            );
        }
        detail.insert(
            "requested-date-time".to_string(),
            ::serde_json::Value::String(super::commands::iso8601(self.requested_at)),
        );
        detail.insert(
            "status".to_string(),
            ::serde_json::Value::String(self.status.clone()),
        );
        ::serde_json::Value::Object(detail)
    }
}

/// Publish `events` onto the account's default EventBridge bus.
///
/// Called with NO store lock held, after the transition each event reports was recorded: a
/// publication reaches EventBridge's own handler, which matches the event against the
/// account's rules and delivers it to their targets — and a target may call back into this
/// service, so holding this store's lock across it would deadlock the very call the event set
/// off.
pub async fn publish(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    region: &str,
    events: &[CommandEvent],
) {
    if events.is_empty() {
        return;
    }
    let client = ::service_common::eventbridge_client::eventbridge_client(callback, region);
    for window in events.chunks(MAX_PUT_EVENTS_ENTRIES) {
        let mut request = client.put_events();
        for event in window {
            let mut entry = ::aws_sdk_eventbridge::types::PutEventsRequestEntry::builder()
                .event_bus_name(DEFAULT_EVENT_BUS)
                .source(EVENT_SOURCE)
                .detail_type(event.detail_type)
                // "The time stamp of the event, per RFC3339. If no time stamp is provided,
                // the time stamp of the PutEvents call is used"
                // (`PutEventsRequestEntry$Time`): the instant the change was made.
                .time(::aws_sdk_eventbridge::primitives::DateTime::from(event.at))
                .detail(event.detail().to_string());
            // "The Amazon Resource Names (ARNs) that identify the resources that are involved
            // in the event" — the managed nodes the command was sent to, each named by the
            // EC2 instance ARN every resource-level decision about that node is made against
            // ([`super::identity_authorization::instance_resource`]).
            for instance_id in &event.instance_ids {
                entry = entry.resources(super::identity_authorization::instance_resource(
                    region,
                    instance_id,
                ));
            }
            request = request.entries(entry.build());
        }
        if let Err(error) = request.send().await {
            ::tracing::warn!(
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "a Run Command status change could not be published to EventBridge"
            );
        }
    }
}

/// Materialise what the clock owes `region`'s commands and publish every status change that
/// materialisation — or an earlier one nothing has published yet — left behind.
///
/// The seam every operation that REPORTS a command reaches: the moves are owed to the clock,
/// so the request that next reports the surface is what carries them, and the events they
/// produce leave from the same call. Takes the store's guard only to read and write this
/// store, and publishes with none held.
pub async fn publish_due_command_events<Eng: Send + Sync + 'static>(
    engine: &Arc<Eng>,
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    region: &str,
) {
    let Some(state) = super::service_state(&**engine) else {
        return;
    };
    let changes = {
        let mut store = state.lock();
        store.materialize_due(SystemTime::now());
        store.take_command_status_changes(region)
    };
    publish(callback, region, &changes).await;
    // ... and the same changes are what the NOTIFICATION CONFIGURATION a send carried asked to
    // be told about, published to the topic it names rather than onto the bus
    // ([`super::command_notifications`]): the two sinks are fed from the one drain, so a status
    // a record reached is published once to each and a status nothing reached to neither.
    super::command_notifications::publish(callback, region, &changes).await;
}

/// How far ahead a command ARMS the task that publishes the moves its records are owed at their
/// own instants.
///
/// CHOSEN by this emulator, not an AWS figure, and the reading
/// [`super::parameter_policies::ARM_HORIZON`] makes of the same problem: the task exists so a
/// status nothing reads still reaches the bus and the topic, and a process gains nothing by
/// holding one waiting out a command's whole delivery timeout — "if this time is reached and
/// the command hasn't already started running, it won't run"
/// (`SendCommandRequest$TimeoutSeconds`, up to 30 days). A move further out than this is
/// published by the next read of that command, or by the end of the run it is waiting for
/// ([`publish_due_command_events`] is what both of those reach).
pub const ARM_HORIZON: Duration = Duration::from_secs(15 * 60);

/// How many instants ONE armed task waits for before it ends.
///
/// CHOSEN: a command's two levels move a few times at most — off `Pending`, into the run, to
/// what the run came to — and the moves of its many nodes fall in the same second, which is the
/// granularity the instants are taken at ([`wake_at`]), so this is comfortably the whole of
/// what one send can have armed. Past it the remaining moves are published by the next read.
const ARMED_WAKES: usize = 8;

/// A little past the due instant, so the task that wakes for a move finds the clock already at
/// or past it rather than a moment short of it.
const DUE_SLACK: Duration = Duration::from_millis(250);

/// The instant a task WAKES for a move owed at `at`: the end of the second that move falls in.
///
/// The moves of one command's invocations fall microseconds apart — one per node, each measured
/// from the instant its own run was taken at — so taking the instant to the second is what
/// makes a command of many nodes ONE wake rather than one wake per node, without ever waking
/// before the move it is for.
fn wake_at(at: SystemTime) -> SystemTime {
    let since_epoch = at
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default();
    let whole = Duration::from_secs(since_epoch.as_secs());
    let ceiling = if since_epoch == whole {
        whole
    } else {
        whole.saturating_add(Duration::from_secs(1))
    };
    SystemTime::UNIX_EPOCH + ceiling
}

/// Arm the publication of the status changes `owed_at` are the instants of, so a command's moves
/// reach the account's bus and the topic its notification configuration names whether or not
/// anybody calls this service again.
///
/// Returns at once: a send has to answer the `Pending` it answers with while its invocations
/// have not moved yet, so the publications are made from a task of its own. The task does not
/// stand in for the clock — [`ComAmazonawsSsmAmazonssmState::materialize_due`] is what carries
/// every record, however it was reached — it only asks, at each instant a move was already owed
/// at, for whatever the store owes then: a command that was cancelled, or whose status another
/// caller's read already published, publishes nothing here.
///
/// An instant further ahead than [`ARM_HORIZON`] is left to the next read of that command, and
/// with no async runtime to spawn onto there is no task at all.
pub fn arm_due_command_events<Eng: Send + Sync + 'static>(
    engine: &Arc<Eng>,
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    region: &str,
    owed_at: &[SystemTime],
) {
    if ::tokio::runtime::Handle::try_current().is_err() {
        return;
    }
    let now = SystemTime::now();
    let mut wakes: Vec<SystemTime> = owed_at
        .iter()
        .filter(|at| at.duration_since(now).unwrap_or_default() <= ARM_HORIZON)
        .map(|at| wake_at(*at))
        .collect();
    wakes.sort_unstable();
    wakes.dedup();
    wakes.truncate(ARMED_WAKES);
    if wakes.is_empty() {
        return;
    }
    // The place this task holds among the armed ones, taken before it starts and given back
    // however it ends: past the ceiling nothing is armed, and the moves are published by the
    // next read of their command.
    let Some(place) = super::command_deliveries::Armed::take(&**engine) else {
        ::tracing::warn!(
            region = %region,
            "this process already holds every armed Run Command task it may; these status \
             changes are published on the next read of their command"
        );
        return;
    };
    let engine = Arc::clone(engine);
    let callback = callback.clone();
    let region = region.to_string();
    ::tokio::spawn(async move {
        let _place = place;
        for wake in wakes {
            // What is LEFT until that instant, read off the clock at this wake: a wait that
            // overran leaves the next one shorter rather than pushing it out.
            let left = wake
                .duration_since(SystemTime::now())
                .unwrap_or_default()
                .min(ARM_HORIZON);
            ::tokio::time::sleep(left.saturating_add(DUE_SLACK)).await;
            publish_due_command_events(&engine, &callback, &region).await;
        }
    });
}

impl ComAmazonawsSsmAmazonssmState {
    /// Every status change `region`'s commands and their invocations have reached since this
    /// was last asked, with each record's published status brought up to what it now stands
    /// at.
    ///
    /// Taken rather than copied: an event this hands back is published by the caller, and one
    /// published twice would reach a rule's targets twice. The invocation's change is reported
    /// BEFORE the command's own, because a command reaches a status by its invocations
    /// reaching theirs.
    pub fn take_command_status_changes(&mut self, region: &str) -> Vec<CommandEvent> {
        let at = SystemTime::now();
        let mut changes: Vec<CommandEvent> = Vec::new();
        for ((held_region, command_id), command) in &mut self.commands {
            if held_region != region {
                continue;
            }
            let nodes: Vec<String> = command.invocations.keys().cloned().collect();
            for (instance_id, invocation) in &mut command.invocations {
                if invocation.published_status == invocation.status {
                    continue;
                }
                invocation.published_status = invocation.status.clone();
                changes.push(CommandEvent {
                    region: region.to_string(),
                    detail_type: COMMAND_INVOCATION_STATUS_CHANGE,
                    command_id: command_id.clone(),
                    document_name: command.document_name.clone(),
                    instance_id: Some(instance_id.clone()),
                    instance_ids: vec![instance_id.clone()],
                    requested_at: command.requested_at,
                    expires_after: None,
                    parameters: BTreeMap::new(),
                    status: invocation.status.clone(),
                    status_details: invocation.status_details.clone(),
                    notification_config: command.notification_config.clone(),
                    output_s3_bucket_name: command.output_s3_bucket_name.clone(),
                    output_s3_key_prefix: command.output_s3_key_prefix.clone(),
                    at,
                });
            }
            if command.published_status == command.status {
                continue;
            }
            command.published_status = command.status.clone();
            changes.push(CommandEvent {
                region: region.to_string(),
                detail_type: COMMAND_STATUS_CHANGE,
                command_id: command_id.clone(),
                document_name: command.document_name.clone(),
                instance_id: None,
                instance_ids: nodes,
                requested_at: command.requested_at,
                expires_after: Some(command.expires_after()),
                parameters: command.parameters.clone(),
                status: command.status.clone(),
                status_details: command.status_details.clone(),
                notification_config: command.notification_config.clone(),
                output_s3_bucket_name: command.output_s3_bucket_name.clone(),
                output_s3_key_prefix: command.output_s3_key_prefix.clone(),
                at,
            });
        }
        changes
    }
}
