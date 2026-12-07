// SPDX-License-Identifier: CC0-1.0

//! What a client that watches two queues observes AFTER one of two rules sharing an
//! `EventPattern` is deleted: a SERIES of events published afterwards, each one reaching the
//! surviving rule's queue and none of them reaching the deleted rule's.
//!
//! THE RULE: a rule a successful `DeleteRule` removed is no longer part of the matching set
//! of its bus, so EVERY event published afterwards — not just the next one — reaches the
//! targets of the rules that are still there and no target of the deleted one; and deleting
//! one rule changes nothing about what a rule that was not deleted matches or delivers.
//! "When you delete a rule, incoming events might continue to match to the deleted rule.
//! Allow a short period of time for changes to take effect" (`DeleteRule`) bounds how long
//! that may lag; this emulator's store is the routing table, so the change is in force for
//! the next publication.
//!
//! What this adds to `tests/all/deleted_rule_stops_delivering.rs`, which pins ONE event
//! published after the delete: the observation a client actually makes of a fan-out it turned
//! off is a WATCH — it publishes again and again and reads both queues each time, and it
//! deletes nothing it has read, so everything it has already seen is on the queue in front of
//! what it is waiting for. Each row here therefore drains with `VisibilityTimeout: 0` ("the
//! parameter is applied to the messages that Amazon SQS returns in the response"), which
//! leaves the whole backlog visible, and still requires every freshly published marker to
//! reach the surviving rule's queue — the same promise `ReceiveMessage` makes a consumer that
//! repeats its request — while the deleted rule's queue gains nothing at all.
//!
//! The rows differ along what the rule generalises over: how many events are published after
//! the delete (one, a few, and more than one receive of a queue carries), which of the
//! siblings is deleted, and how many entries one publication carries. Each row runs on a
//! CUSTOM bus, with each queue's policy admitting `events.amazonaws.com` only for its own
//! rule's ARN, which is how a client scopes such a grant.
//!
//! Nothing here sleeps: every assertion is about what a publication delivered, read back as
//! soon as the publication was answered.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use crate::target_dispatch::{emulator, events, sqs, Emulator, DETAIL_TYPE, REGION, SOURCE};

/// The bus every row publishes onto: a custom bus, as a client that fans one event out to
/// several consumers makes.
const BUS: &str = "deleted-rule-series-bus";

/// The target id each rule's queue is written under.
const TARGET_ID: &str = "q0";

/// How many messages one drain below asks for: `ReceiveMessage` "retrieves one or more
/// messages (up to 10), from the specified queue", so this is the most one receive carries
/// and the bound a row's backlog is measured against.
const MAX_RECEIVE: usize = 10;

/// One row of the table.
struct Row {
    case: &'static str,
    /// How many rules on the bus carry the same `EventPattern`.
    siblings: usize,
    /// The 0-based position of the rule this row deletes.
    deleted: usize,
    /// How many events the row publishes after the delete.
    markers: usize,
    /// How many entries each of those publications carries.
    entries_per_publication: usize,
}

/// The queue policy a client writes for one rule's queue target: `events.amazonaws.com` may
/// send to this queue for THAT rule's ARN and no other, which is how such a grant is scoped.
fn granting_only(queue_arn: &str, rule_arn: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Sid": "AllowOneRule",
            "Effect": "Allow",
            "Principal": {"Service": "events.amazonaws.com"},
            "Action": "sqs:SendMessage",
            "Resource": queue_arn,
            "Condition": {"ArnEquals": {"aws:SourceArn": rule_arn}},
        }],
    })
    .to_string()
}

/// A queue called `name` whose policy admits the send of the rule at `rule_arn` only;
/// answers its url and the ARN a rule names it by.
async fn given_scoped_queue(emulator: &Emulator, name: &str, rule_arn: &str) -> (String, String) {
    let (status, body) = sqs(emulator, "CreateQueue", &json!({ "QueueName": name })).await;
    assert_eq!(status, 200, "case {name}: CreateQueue answered {status} {body}");
    let url = body["QueueUrl"]
        .as_str()
        .unwrap_or_else(|| panic!("case {name}: no QueueUrl in {body}"))
        .to_string();
    let arn = format!("arn:aws:sqs:{REGION}:{}:{name}", engine::emulator_account_id());
    let (status, body) = sqs(
        emulator,
        "SetQueueAttributes",
        &json!({
            "QueueUrl": url,
            "Attributes": {"Policy": granting_only(&arn, rule_arn)},
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {name}: SetQueueAttributes answered {status} {body}"
    );
    (url, arn)
}

/// The ARN the rule called `name` on [`BUS`] carries, which a queue's grant is scoped to.
fn rule_arn(name: &str) -> String {
    format!(
        "arn:aws:events:{REGION}:{}:rule/{BUS}/{name}",
        engine::emulator_account_id()
    )
}

/// A rule called `name` on [`BUS`] matching the published event, with the queue at
/// `queue_arn` as its one target.
async fn given_rule_on_the_bus(emulator: &Emulator, name: &str, queue_arn: &str) {
    let pattern = json!({ "source": [SOURCE], "detail-type": [DETAIL_TYPE] }).to_string();
    let (status, body) = events(
        emulator,
        "PutRule",
        &json!({
            "Name": name,
            "EventBusName": BUS,
            "EventPattern": pattern,
            "State": "ENABLED",
        }),
    )
    .await;
    assert_eq!(status, 200, "case {name}: PutRule answered {status} {body}");
    let (status, body) = events(
        emulator,
        "PutTargets",
        &json!({
            "Rule": name,
            "EventBusName": BUS,
            "Targets": [{ "Id": TARGET_ID, "Arn": queue_arn }],
        }),
    )
    .await;
    assert_eq!(status, 200, "case {name}: PutTargets answered {status} {body}");
    assert_eq!(
        body["FailedEntryCount"],
        json!(0),
        "case {name}: PutTargets reported a failed entry: {body}"
    );
}

/// Publish one marker onto [`BUS`] as `entries` entries of one request — the way a client
/// that batches its publications makes them — and assert every entry was accepted.
async fn publish_marker(emulator: &Emulator, case: &str, marker: &str, entries: usize) {
    let written: Vec<Value> = (0..entries)
        .map(|_| {
            json!({
                "EventBusName": BUS,
                "Source": SOURCE,
                "DetailType": DETAIL_TYPE,
                "Detail": json!({ "marker": marker }).to_string(),
            })
        })
        .collect();
    let (status, body) = events(emulator, "PutEvents", &json!({ "Entries": written })).await;
    assert_eq!(
        status, 200,
        "case {case:?}: PutEvents of {marker} answered {status} {body}"
    );
    assert_eq!(
        body["FailedEntryCount"],
        json!(0),
        "case {case:?}: PutEvents of {marker} reported a failed entry: {body}"
    );
}

/// Every marker the queue at `url` hands over, leaving what it hands over VISIBLE: the shape
/// of a consumer that reads a queue and deletes nothing from it.
async fn markers_on(emulator: &Emulator, case: &str, url: &str) -> Vec<String> {
    let (status, body) = sqs(
        emulator,
        "ReceiveMessage",
        &json!({
            "QueueUrl": url,
            "MaxNumberOfMessages": MAX_RECEIVE,
            "VisibilityTimeout": 0,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ReceiveMessage on {url} answered {status} {body}"
    );
    body["Messages"]
        .as_array()
        .map(|messages| {
            messages
                .iter()
                .filter_map(|message| {
                    let body = message["Body"].as_str()?;
                    let envelope: Value = serde_json::from_str(body).ok()?;
                    Some(envelope["detail"]["marker"].as_str()?.to_string())
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The markers `polls` receives of the queue at `url` reach together.
async fn markers_within(
    emulator: &Emulator,
    case: &str,
    url: &str,
    polls: usize,
) -> BTreeSet<String> {
    let mut reached: BTreeSet<String> = BTreeSet::new();
    for _ in 0..polls {
        reached.extend(markers_on(emulator, case, url).await);
    }
    reached
}

/// How many receives a row makes of one queue before it reads what they reached together:
/// enough that every message the queue holds has been handed over, whatever the order one
/// receive samples them in, plus room to spare. What a row asserts is which markers arrived,
/// never how few polls it took.
fn polls_for(messages: usize) -> usize {
    messages / MAX_RECEIVE + 3
}

/// RULE: after a successful delete, every event published afterwards reaches each surviving
/// sibling's queue and none of them reaches the deleted rule's queue — for a client that
/// keeps publishing and keeps reading both queues without deleting anything it read.
#[tokio::test]
async fn every_event_published_after_a_delete_reaches_the_surviving_rule_only() {
    let rows = [
        Row {
            case: "two rules, the first deleted, one event afterwards",
            siblings: 2,
            deleted: 0,
            markers: 1,
            entries_per_publication: 1,
        },
        Row {
            case: "two rules, the second deleted, a few events afterwards",
            siblings: 2,
            deleted: 1,
            markers: 4,
            entries_per_publication: 1,
        },
        Row {
            case: "two rules, more events afterwards than one receive carries",
            siblings: 2,
            deleted: 0,
            markers: 14,
            entries_per_publication: 1,
        },
        Row {
            case: "three rules, the middle one deleted, batched publications",
            siblings: 3,
            deleted: 1,
            markers: 5,
            entries_per_publication: 3,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let emulator = emulator();
        let case = row.case;
        let (status, body) = events(&emulator, "CreateEventBus", &json!({ "Name": BUS })).await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateEventBus answered {status} {body}"
        );

        // One rule per sibling, each with a queue of its own whose policy admits that rule
        // and nothing else.
        let mut rules: Vec<String> = Vec::new();
        let mut queues: Vec<String> = Vec::new();
        for sibling in 0..row.siblings {
            let rule = format!("series-rule-{index}-{sibling}");
            let (url, arn) = given_scoped_queue(
                &emulator,
                &format!("series-queue-{index}-{sibling}"),
                &rule_arn(&rule),
            )
            .await;
            given_rule_on_the_bus(&emulator, &rule, &arn).await;
            rules.push(rule);
            queues.push(url);
        }

        // Before the delete every rule delivers, which is what makes the rest of the row
        // about the delete and not about a rule that never matched.
        let control = format!("control-{index}");
        publish_marker(&emulator, case, &control, 1).await;
        for (sibling, url) in queues.iter().enumerate() {
            let reached = markers_within(&emulator, case, url, polls_for(1)).await;
            assert!(
                reached.contains(&control),
                "case {case:?}: rule {sibling}'s queue must receive the control event, got \
                 {reached:?}"
            );
        }

        // The rule this row deletes: its targets go first ("Before you can delete the rule,
        // you must remove all targets, using RemoveTargets"), then the rule itself.
        let deleted = rules[row.deleted].clone();
        let (status, body) = events(
            &emulator,
            "RemoveTargets",
            &json!({ "Rule": deleted, "EventBusName": BUS, "Ids": [TARGET_ID] }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: RemoveTargets answered {status} {body}"
        );
        assert_eq!(
            body["FailedEntryCount"],
            json!(0),
            "case {case:?}: RemoveTargets reported a failed entry: {body}"
        );
        let (status, body) = events(
            &emulator,
            "DeleteRule",
            &json!({ "Name": deleted, "EventBusName": BUS }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DeleteRule answered {status} {body}"
        );

        // What a client reads about the rule it deleted: it is gone from the bus, and the
        // bus holds exactly the siblings that were not deleted.
        let (status, described) = events(
            &emulator,
            "DescribeRule",
            &json!({ "Name": deleted, "EventBusName": BUS }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: DescribeRule on the deleted rule answered {status} {described}"
        );
        assert_eq!(
            described["message"].as_str(),
            Some(format!("Rule {deleted} does not exist on EventBus {BUS}.").as_str()),
            "case {case:?}: DescribeRule on the deleted rule must state the missing rule and \
             its bus, got {described}"
        );
        let (status, listed) = events(&emulator, "ListRules", &json!({ "EventBusName": BUS })).await;
        assert_eq!(status, 200, "case {case:?}: ListRules answered {status} {listed}");
        let named: BTreeSet<String> = listed["Rules"]
            .as_array()
            .map(|listed| {
                listed
                    .iter()
                    .filter_map(|rule| rule["Name"].as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        let surviving: BTreeSet<String> = rules
            .iter()
            .enumerate()
            .filter(|(sibling, _)| *sibling != row.deleted)
            .map(|(_, rule)| rule.clone())
            .collect();
        assert_eq!(
            named, surviving,
            "case {case:?}: the bus must hold only the rules that were not deleted"
        );

        // The watch: publish a fresh marker, read both queues, delete nothing — and do it
        // again. Every fresh marker reaches each surviving queue; the deleted rule's queue
        // gains nothing beyond the control event it was handed before the delete.
        let mut published: Vec<String> = Vec::new();
        for marker in 0..row.markers {
            let fresh = format!("fresh-{index}-{marker}");
            publish_marker(&emulator, case, &fresh, row.entries_per_publication).await;
            published.push(fresh.clone());

            // How many messages each queue holds by now, which is how many receives it takes
            // to have been handed all of them.
            let held = 1 + (marker + 1) * row.entries_per_publication;
            for (sibling, url) in queues.iter().enumerate() {
                let reached = markers_within(&emulator, case, url, polls_for(held)).await;
                if sibling == row.deleted {
                    let fresh_on_the_deleted: Vec<&String> = published
                        .iter()
                        .filter(|marker| reached.contains(*marker))
                        .collect();
                    assert!(
                        fresh_on_the_deleted.is_empty(),
                        "case {case:?}: the deleted rule's queue received {fresh_on_the_deleted:?} \
                         after the delete; it holds {reached:?}"
                    );
                    assert_eq!(
                        reached,
                        BTreeSet::from([control.clone()]),
                        "case {case:?}: the deleted rule's queue must still hold just the \
                         control event"
                    );
                } else {
                    assert!(
                        reached.contains(&fresh),
                        "case {case:?}: rule {sibling}'s queue must receive {fresh}, got \
                         {reached:?}"
                    );
                    let missing: Vec<&String> = published
                        .iter()
                        .filter(|marker| !reached.contains(*marker))
                        .collect();
                    assert!(
                        missing.is_empty(),
                        "case {case:?}: rule {sibling}'s queue must still hold every marker \
                         published since the delete; missing {missing:?} out of {reached:?}"
                    );
                }
            }
        }
    }
}
