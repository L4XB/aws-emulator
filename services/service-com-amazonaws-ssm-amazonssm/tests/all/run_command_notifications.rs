// SPDX-License-Identifier: CC0-1.0

//! The Amazon SNS notifications Run Command publishes about a command it was sent with a
//! `NotificationConfig`, read off the Amazon SQS queue subscribed to that topic.
//!
//! RULE under test: A COMMAND SENT WITH A NOTIFICATION CONFIGURATION PUBLISHES A SUMMARY TO THE
//! TOPIC IT NAMES FOR EVERY STATUS THE CONFIGURATION ASKED ABOUT, AND FOR NO OTHER. "An Amazon
//! Resource Name (ARN) for an Amazon Simple Notification Service (Amazon SNS) topic. Run Command
//! pushes notifications about command status changes to this topic"
//! (`smithy_query(query="shape", shape="NotificationConfig",
//! model_path="services/service-com-amazonaws-ssm-amazonssm/smithy-model/com-amazonaws-ssm-amazonssm.json")`),
//! so:
//!
//! 1. the publication is filtered by the EVENTS the configuration listed — one of
//!    `All`, `InProgress`, `Success`, `TimedOut`, `Cancelled`, `Failed`
//!    (`smithy_query(query="shape", shape="NotificationEvent")`) — so a configuration listing
//!    only an event the command never reached is published nothing while its twin on the same
//!    topic is published the status the command did reach;
//! 2. and by the LEVEL it asked about — "`Command`: Receive notification when the status of a
//!    command changes" against "`Invocation`: For commands sent to multiple managed nodes,
//!    receive notification on a per-node basis when the status of a command changes"
//!    (`NotificationConfig$NotificationType`) — so a per-node notification names the node it is
//!    about and the command's own does not;
//! 3. and it reaches the topic WITH NOTHING BUT THE CLOCK RUNNING: the statuses a command
//!    reaches are owed to the clock, and a client driving its automation off these
//!    notifications calls Amazon SNS and nothing of Systems Manager — so this suite makes no
//!    read of the command until the notifications it waited for have arrived.
//!
//! The summary states the command the status is of, the document it ran, the instants the
//! command was requested and the status was reached at, the bucket a send that named one stores
//! its output in, and the status in both the readings the command carries — and what it states
//! is held against what the SAME command's own control-plane surface reports, never against a
//! value this suite put there alone.
//!
//! Every call goes through a front door: `AmazonSSM.SendCommand` over `awsJson1_1`, the topic
//! and its subscription over Amazon SNS's `awsQuery` wire, and the queue over
//! `AmazonSQS.<Operation>`. Nothing reaches into a state struct.
//!
//! The rows span what the rule generalises over: which events a configuration lists (one event,
//! another event the command does not reach, the wildcard, none at all), which level it asks
//! about, and whether the send named an output bucket.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::ec2_instance_managed_nodes::{Emulator, REGION};
use crate::run_command_in_the_guest::node;

/// The document every row runs, which is what each summary must name.
const DOCUMENT: &str = "AWS-RunShellScript";

/// The script every row runs: one that succeeds, so the status the rows differ about is the
/// one a command that ran reaches.
const SCRIPT: &str = "echo notified";

/// The `NotificationEvent` values a configuration may list
/// (`smithy_query(query="shape", shape="NotificationEvent")`), spelled out here rather than
/// imported from the service crate so a wrong constant in the implementation cannot make this
/// suite pass.
const ALL_EVENT: &str = "All";
const SUCCESS_EVENT: &str = "Success";
const FAILED_EVENT: &str = "Failed";

/// The `NotificationType` values, read the same way
/// (`smithy_query(query="shape", shape="NotificationType")`).
const COMMAND_TYPE: &str = "Command";
const INVOCATION_TYPE: &str = "Invocation";

/// The status a command that ran successfully reaches, which is the event the rows below are
/// published for ("Success: The command successfully ran on all invocations",
/// `Command$StatusDetails`).
const SUCCESS: &str = "Success";

/// The status a send ANSWERS with, which no value of `NotificationEvent` names — so no row is
/// ever published a summary of it.
const PENDING: &str = "Pending";

/// The bucket one row names as where its command's output is stored, which that row's summary
/// must state.
const OUTPUT_BUCKET: &str = "run-command-notification-output";

/// How long a poll loop looks for a notification before failing the case.
///
/// Generous on purpose: the loop waits for the NOTIFICATIONS, looked for again until they are
/// there, so this deadline only bounds one that never arrives — a loaded or a slow host still
/// sees one that does.
const POLL_DEADLINE: Duration = Duration::from_secs(60);

/// How long the loop hands the runtime back for between attempts: short enough that a
/// notification is seen as soon as it is delivered, long enough that the wait is not a spin.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// One row of the table: the configuration a send carries, and what the topic must be published
/// about it.
struct Row {
    /// What the row is, named in every assertion it makes.
    case: &'static str,
    /// The events its `NotificationConfig` lists.
    events: &'static [&'static str],
    /// The type it asks about, or `None` for a configuration that names none.
    notification_type: Option<&'static str>,
    /// The bucket its send names as where the command's output goes, or `None`.
    bucket: Option<&'static str>,
    /// Whether the topic must be published this command's `Success`.
    notified: bool,
    /// Whether the notification is the PER-NODE one, which names the node it is about.
    per_node: bool,
}

/// A topic called `name` with one Amazon SQS subscriber, answered as (the topic's ARN, the url
/// its notifications are read on).
///
/// The queue carries the policy AWS documents for an SQS subscriber — the queue's own policy is
/// what admits the delivery from the topic.
async fn given_topic_with_a_queue(emulator: &Emulator, case: &str, name: &str) -> (String, String) {
    let created = emulator.sns(case, "CreateTopic", &[("Name", name)]).await;
    let topic_arn = Emulator::answered(&created, "TopicArn")
        .unwrap_or_else(|| panic!("case {case:?}: CreateTopic({name}) reported no TopicArn"));

    let queue = emulator
        .sqs(case, "CreateQueue", &json!({"QueueName": name}))
        .await;
    let url = queue["QueueUrl"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: CreateQueue({name}) reported no QueueUrl"))
        .to_string();
    let attributes = emulator
        .sqs(
            case,
            "GetQueueAttributes",
            &json!({"QueueUrl": url, "AttributeNames": ["QueueArn"]}),
        )
        .await;
    let queue_arn = attributes["Attributes"]["QueueArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no QueueArn for {name} in {attributes}"))
        .to_string();
    let policy = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": {"Service": "sns.amazonaws.com"},
            "Action": "sqs:SendMessage",
            "Resource": queue_arn,
            "Condition": {"ArnEquals": {"aws:SourceArn": topic_arn}},
        }],
    })
    .to_string();
    emulator
        .sqs(
            case,
            "SetQueueAttributes",
            &json!({"QueueUrl": url, "Attributes": {"Policy": policy}}),
        )
        .await;
    emulator
        .sns(
            case,
            "Subscribe",
            &[
                ("TopicArn", topic_arn.as_str()),
                ("Protocol", "sqs"),
                ("Endpoint", queue_arn.as_str()),
                ("ReturnSubscriptionArn", "true"),
            ],
        )
        .await;
    (topic_arn, url)
}

/// Send `row`'s command to `instance` with the notification configuration it carries, and
/// answer the command id.
async fn send_with_notification(
    emulator: &Emulator,
    row: &Row,
    instance: &str,
    topic: &str,
) -> String {
    let mut config = json!({"NotificationArn": topic, "NotificationEvents": row.events});
    if let Some(notification_type) = row.notification_type {
        config["NotificationType"] = json!(notification_type);
    }
    let mut body = json!({
        "DocumentName": DOCUMENT,
        "InstanceIds": [instance],
        "Parameters": {"commands": [SCRIPT]},
        "NotificationConfig": config,
    });
    if let Some(bucket) = row.bucket {
        body["OutputS3BucketName"] = json!(bucket);
    }
    let (status, answered) = emulator.ssm(REGION, "SendCommand", &body).await;
    let case = row.case;
    assert_eq!(
        status, 200,
        "case {case:?}: the send must be served, got {status}: {answered}"
    );
    assert_eq!(
        answered["Command"]["Status"].as_str(),
        Some(PENDING),
        "case {case:?}: a send answers {PENDING}, got {answered}"
    );
    answered["Command"]["CommandId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the send must mint a command id: {answered}"))
        .to_string()
}

/// Every notification waiting on the queue at `url`, oldest first, taken off it.
///
/// Drained in several receives because one `ReceiveMessage` answers at most ten messages and a
/// received message is invisible afterwards, so the loop sees each message once. What is
/// answered is the SUMMARY each notification carried, parsed out of the Amazon SNS envelope the
/// queue holds (`Message`).
async fn drain(emulator: &Emulator, case: &str, url: &str) -> Vec<Value> {
    /// How many `ReceiveMessage` calls one drain makes at most.
    const MAX_RECEIVES: usize = 4;
    let mut summaries = Vec::new();
    for _ in 0..MAX_RECEIVES {
        let received = emulator
            .sqs(
                case,
                "ReceiveMessage",
                &json!({"QueueUrl": url, "MaxNumberOfMessages": 10}),
            )
            .await;
        let messages = received["Messages"].as_array().cloned().unwrap_or_default();
        if messages.is_empty() {
            break;
        }
        for message in messages {
            let envelope: Value =
                serde_json::from_str(message["Body"].as_str().unwrap_or_default())
                    .unwrap_or(Value::Null);
            let body = envelope["Message"].as_str().unwrap_or_default().to_string();
            summaries.push(serde_json::from_str(&body).unwrap_or(Value::String(body)));
        }
    }
    summaries
}

/// Poll the queue at `url` until every command id in `wanted` has been published a summary, or
/// until [`POLL_DEADLINE`] passes.
///
/// The case waits for the NOTIFICATIONS rather than for a span, and makes no read of Systems
/// Manager while it waits: the statuses are owed to the clock, so a summary that only arrived
/// because something read the command would not be the behaviour under test. A drain takes what
/// it reports off the queue, so what each attempt collects is kept.
async fn notified_about(
    emulator: &Emulator,
    case: &str,
    url: &str,
    wanted: &BTreeSet<String>,
) -> Vec<Value> {
    let deadline = Instant::now() + POLL_DEADLINE;
    let mut summaries: Vec<Value> = Vec::new();
    loop {
        summaries.extend(drain(emulator, case, url).await);
        let seen: BTreeSet<String> = summaries
            .iter()
            .filter_map(|summary| summary["commandId"].as_str().map(str::to_string))
            .collect();
        if wanted.is_subset(&seen) {
            return summaries;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected a summary for each of {wanted:?} on {url:?} within \
             {POLL_DEADLINE:?}, got {summaries:?}"
        );
        // Hand the runtime back, so the publication the emulator owes this command's move
        // makes progress between attempts rather than only when this task happens to block.
        ::tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The summaries of `summaries` that are about the command `command_id`.
fn about<'a>(summaries: &'a [Value], command_id: &str) -> Vec<&'a Value> {
    summaries
        .iter()
        .filter(|summary| summary["commandId"] == json!(command_id))
        .collect()
}

/// RULE: a command publishes its status to the topic its configuration names, for the events
/// and at the level that configuration asked for, with nothing but the clock running.
#[tokio::test]
async fn a_command_notifies_its_topic_for_the_events_its_configuration_listed() {
    let case = "the notification table";
    let emulator = Emulator::new();
    let instance = node(&emulator, case, "command-notification-role").await;
    let (topic, queue) = given_topic_with_a_queue(&emulator, case, "command-notifications").await;

    let rows = [
        Row {
            case: "the command's own Success",
            events: &[SUCCESS_EVENT],
            notification_type: Some(COMMAND_TYPE),
            bucket: None,
            notified: true,
            per_node: false,
        },
        Row {
            case: "a Failed-only filter on a command that succeeds",
            events: &[FAILED_EVENT],
            notification_type: Some(COMMAND_TYPE),
            bucket: None,
            notified: false,
            per_node: false,
        },
        Row {
            case: "every event, per node",
            events: &[ALL_EVENT],
            notification_type: Some(INVOCATION_TYPE),
            bucket: None,
            notified: true,
            per_node: true,
        },
        Row {
            case: "one node's Success, with the output bucket the send named",
            events: &[SUCCESS_EVENT],
            notification_type: Some(INVOCATION_TYPE),
            bucket: Some(OUTPUT_BUCKET),
            notified: true,
            per_node: true,
        },
        Row {
            case: "a configuration naming the topic but listing no event",
            events: &[],
            notification_type: Some(COMMAND_TYPE),
            bucket: None,
            notified: false,
            per_node: false,
        },
        Row {
            case: "a configuration naming no type at all, which is the command's own",
            events: &[SUCCESS_EVENT],
            notification_type: None,
            bucket: None,
            notified: true,
            per_node: false,
        },
    ];

    // Every row's command is sent first, so the one wait below covers them all: each is owed
    // its move at the span the clock gives it, and the rows that must be published nothing are
    // decided against the same drain as the rows that must.
    let mut sent: Vec<(&Row, String)> = Vec::new();
    for row in &rows {
        let command_id = send_with_notification(&emulator, row, &instance, &topic).await;
        sent.push((row, command_id));
    }
    let wanted: BTreeSet<String> = sent
        .iter()
        .filter(|(row, _)| row.notified)
        .map(|(_, command_id)| command_id.clone())
        .collect();
    let summaries = notified_about(&emulator, case, &queue, &wanted).await;

    for (row, command_id) in &sent {
        let case = row.case;
        let published = about(&summaries, command_id);
        if !row.notified {
            assert!(
                published.is_empty(),
                "case {case:?}: a configuration that did not ask for the status this command \
                 reached is published nothing, got {published:?}"
            );
            continue;
        }
        assert!(
            !published.is_empty(),
            "case {case:?}: expected a summary for {command_id}, got {summaries:?}"
        );
        // The LAST summary is the status the command came to; an earlier one is a status it
        // really passed through, which only the wildcard row can be published at all.
        let reached: Vec<String> = published
            .iter()
            .map(|summary| summary["status"].as_str().unwrap_or_default().to_string())
            .collect();
        assert_eq!(
            reached.last().map(String::as_str),
            Some(SUCCESS),
            "case {case:?}: expected the command's Success to be the last status published, \
             got {published:?}"
        );
        for status in &reached {
            assert_ne!(
                status, PENDING,
                "case {case:?}: the status a send answered is no change, so nothing publishes \
                 it, got {published:?}"
            );
            assert!(
                row.events.contains(&ALL_EVENT) || row.events.contains(&status.as_str()),
                "case {case:?}: expected only the events {:?} to be published, got {status:?}",
                row.events
            );
        }
        let summary = published[published.len() - 1];
        assert_eq!(
            summary["documentName"],
            json!(DOCUMENT),
            "case {case:?}: expected the document the command runs, got {summary}"
        );
        assert_eq!(
            summary["detailedStatus"],
            json!(SUCCESS),
            "case {case:?}: expected the detailed status beside the status, got {summary}"
        );
        for member in ["requestedDateTime", "eventTime"] {
            assert!(
                summary[member]
                    .as_str()
                    .is_some_and(|at| at.contains('T') && at.ends_with('Z')),
                "case {case:?}: expected an ISO-8601 instant in {member}, got {summary}"
            );
        }
        if row.per_node {
            assert_eq!(
                summary["instanceId"],
                json!(instance),
                "case {case:?}: a per-node notification names the node it is about, got {summary}"
            );
        } else {
            assert_eq!(
                summary["instanceId"],
                Value::Null,
                "case {case:?}: the command's own notification is about every node it was sent \
                 to, so it names no single one, got {summary}"
            );
            assert!(
                summary["expiresAfter"]
                    .as_str()
                    .is_some_and(|at| at.ends_with('Z')),
                "case {case:?}: expected the instant the command expires at, got {summary}"
            );
        }
        // The nodes the notification is about, whichever level it is of: the one node this
        // command was sent to.
        assert_eq!(
            summary["instanceIds"],
            json!([instance]),
            "case {case:?}: expected the nodes the notification is about, got {summary}"
        );
        match row.bucket {
            Some(bucket) => assert_eq!(
                summary["outputS3BucketName"],
                json!(bucket),
                "case {case:?}: expected the bucket the send named, got {summary}"
            ),
            None => assert_eq!(
                summary["outputS3BucketName"],
                json!(""),
                "case {case:?}: a send that named no bucket states the empty string for it, \
                 got {summary}"
            ),
        }
    }

    // ... and what the summaries state is what the commands themselves report: the status and
    // the document are read back off each command's own control-plane surface, after the
    // notifications have arrived, so nothing of this check could have carried them there.
    for (row, command_id) in &sent {
        let case = row.case;
        let (status, listed) = emulator
            .ssm(REGION, "ListCommands", &json!({"CommandId": command_id}))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: ListCommands must be served, got {status}: {listed}"
        );
        let command = listed["Commands"]
            .as_array()
            .and_then(|commands| commands.first().cloned())
            .unwrap_or_else(|| panic!("case {case:?}: the command must be listed: {listed}"));
        assert_eq!(
            command["Status"],
            json!(SUCCESS),
            "case {case:?}: the command itself reports the status its summary stated, got \
             {command}"
        );
        assert_eq!(
            command["DocumentName"],
            json!(DOCUMENT),
            "case {case:?}: the command itself reports the document its summary stated, got \
             {command}"
        );
    }
}
