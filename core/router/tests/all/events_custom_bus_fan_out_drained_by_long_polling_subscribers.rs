// SPDX-License-Identifier: CC0-1.0

//! What a LONG-POLLING subscriber of a custom bus's rule is handed on its FIRST look,
//! driven against the emulator a customer STARTS — its own TLS data port, every call
//! signed as an SDK signs it.
//!
//! The RULE asserted here: **a `ReceiveMessage` that names a wait hands over what is
//! already on the queue AT ONCE and waits only when the queue has nothing — "the
//! duration (in seconds) for which the call waits for a message to arrive in the queue
//! before returning. If a message is available, the call returns sooner than
//! `WaitTimeSeconds`" (`ReceiveMessageRequest$WaitTimeSeconds`) — up to the
//! `MaxNumberOfMessages` the look asks for ("retrieves one or more messages (up to
//! 10)"). So a rule's deliveries are on its target queue by the time the `PutEvents`
//! that matched them has answered, and a subscriber drains its whole slice in one look
//! per ten messages however long a wait it names.**
//!
//! Why that is the axis worth its own suite: the sibling suites
//! [`crate::events_bulk_fan_out_onto_a_holding_queue`] (the started binary),
//! [`crate::custom_bus_fan_out_across_matcher_families`] and
//! [`crate::zz_bulk_profile`] (the assembled router) already pin WHICH events each of
//! the four matcher families selects, over a thousand-event workload, drained with
//! SHORT polls — a verdict no wait is part of. None of them can see what a WATCHING
//! consumer sees: an emulator that parked an available message until the span expired,
//! or handed one message over per look, would satisfy every one of them and still cost
//! a subscriber a whole wait per message. This suite asserts the two observations that
//! tell those apart, and nothing a sibling already covers:
//!
//! * the FIRST look at each rule's queue names the longest wait the member admits
//!   ("valid values: 0 to 20") and must be answered well inside it, carrying that
//!   rule's own events;
//! * the LOOKS a drain takes are counted, and must be no more than one per half-batch of
//!   the messages handed over plus the empty answers that end it — so a queue that
//!   dribbles its messages out a message at a time, or that only produces them on a later
//!   look, fails here rather than being paid for in waits. The slack is deliberate:
//!   "short poll … might not return all of your messages" (`ReceiveMessage`), so a look
//!   handing over fewer than it asked for is the service's own licence and must not fail
//!   this suite — one message per look is not.
//!
//! The first look's bound is the ONE assertion in this suite that reads elapsed time, and
//! it is deliberate: "returns sooner than `WaitTimeSeconds`" is a statement about that
//! span and cannot be observed without it. The margin is half of a twenty-second span
//! against an answer that is immediate, so it is not a measure of how fast the host is;
//! leave it wide.
//!
//! The rows are the matcher families a fan-out is partitioned by and the share of one
//! workload each selects: `prefix` (one tenant in [`TENANTS`]), a `numeric` range (the
//! upper half), a plain value list over `detail-type` (all of it), and `anything-but`
//! (the complement of the `prefix` row) — so the two observations above are made over
//! slices that differ in form and in size, from one message to every message. Nothing
//! is asserted about the ORDER anything arrived in: each row's verdict is read off the
//! SET it drained, the COUNT of messages and the COUNT of looks, which no permutation
//! of its observations changes.
//!
//! Starting the built binary is the harness
//! `cfn_deployed_pipeline_on_a_started_emulator` owns; this suite drives an emulator of
//! its own through it.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::cfn_deployed_pipeline_on_a_started_emulator::{Started, REGION};

/// The `Source` and `DetailType` every entry of the workload carries.
const SOURCE: &str = "com.example.long-polled-fan-out";
const DETAIL_TYPE: &str = "Fan Out Event";

/// How many events the workload publishes, and how many entries one request carries
/// ("you can batch multiple event entries into one request", bounded by `Entries`'
/// modelled maximum of 10). Enough that the largest slice takes several looks to drain
/// and the smallest takes one, which is what the look count is read against; the
/// thousand-event scale is pinned by the sibling suites named in the module docs.
const EVENTS: usize = 40;
const BATCH: usize = 10;

/// How many tenants the workload cycles through, so the `prefix` rule selects one in
/// [`TENANTS`] of the events and the complementary `anything-but` rule the rest.
const TENANTS: usize = 20;

/// How many messages one look asks for: "retrieves one or more messages (up to 10)"
/// (`ReceiveMessage`), which is the most `MaxNumberOfMessages` admits.
const PER_LOOK: usize = 10;

/// The longest wait a look may name: "valid values: 0 to 20" seconds
/// (`ReceiveMessageRequest$WaitTimeSeconds`). The first look at each queue names the
/// whole of it, so an emulator that waited a span out before answering would be
/// answering after twenty seconds.
const LONGEST_WAIT: u32 = 20;

/// The wait each look of a DRAIN names. Shorter than [`LONGEST_WAIT`] only so the empty
/// answers that end a drain are not what this suite spends its time on; what the drain
/// asserts is the look COUNT, which no wait is part of.
const WAIT: u32 = 2;

/// How far inside [`LONGEST_WAIT`] a look that has something to hand over must answer:
/// half of that span. Generous — a correct answer is immediate, so this leaves ten
/// seconds for a loaded host — while an emulator that held the look until its wait
/// expired takes the whole twenty seconds and fails.
const ANSWERED_WITHIN: Duration = Duration::from_secs(10);

/// The fewest messages a look that has something to hand over is held to, which is what
/// the look count is read against. HALF of what it asked for, because "short poll …
/// might not return all of your messages" (`ReceiveMessage`) — a service may hand over
/// fewer than the maximum, so the bound leaves room for half-full batches and still
/// fails an emulator that hands messages over one, two or three at a time.
const PER_LOOK_AT_LEAST: usize = PER_LOOK / 2;

/// How many answers carrying nothing end a drain. A delivery is made by the `PutEvents`
/// request that decided it and the workload is published before any look is taken, so
/// one empty answer already means the queue is drained; the repeat is what would make a
/// message handed over LATE show up rather than be missed.
const EMPTY_ANSWERS: usize = 2;

/// The most looks one drain may take before the suite calls the queue unquiet, so a
/// redelivery that never settles fails with a message rather than spinning: far above
/// the one-look-per-ten-messages bound each row then asserts exactly.
const LOOKS_AT_MOST: usize = EVENTS + EMPTY_ANSWERS + PER_LOOK;

/// One EventBridge call (`awsJson1_1`), which must answer 200.
fn events(started: &Started, case: &str, operation: &str, body: &Value) -> Value {
    let (status, text) = started.call(
        "events",
        "POST",
        "/",
        &[
            ("content-type", "application/x-amz-json-1.1"),
            ("x-amz-target", &format!("AWSEvents.{operation}")),
        ],
        body.to_string().into_bytes(),
    );
    assert_eq!(
        status, 200,
        "case {case:?}: EventBridge {operation} answered {status}: {text}"
    );
    serde_json::from_str(&text).unwrap_or(Value::Null)
}

/// One Amazon SQS call (`awsJson1_0`), which must answer 200.
fn sqs(started: &Started, case: &str, operation: &str, body: &Value) -> Value {
    let (status, text) = started.call(
        "sqs",
        "POST",
        "/",
        &[
            ("content-type", "application/x-amz-json-1.0"),
            ("x-amz-target", &format!("AmazonSQS.{operation}")),
        ],
        body.to_string().into_bytes(),
    );
    assert_eq!(
        status, 200,
        "case {case:?}: Amazon SQS {operation} answered {status}: {text}"
    );
    serde_json::from_str(&text).unwrap_or(Value::Null)
}

/// A queue called `name` whose policy admits this service's deliveries for any rule of
/// `bus`, scoped the way a fan-out subscriber's policy is written; answers its url and
/// the ARN a rule names it by.
fn given_queue(started: &Started, name: &str, bus: &str) -> (String, String) {
    let created = sqs(started, name, "CreateQueue", &json!({"QueueName": name}));
    let url = created["QueueUrl"]
        .as_str()
        .unwrap_or_else(|| panic!("case {name:?}: no QueueUrl in {created}"))
        .to_string();
    let attributes = sqs(
        started,
        name,
        "GetQueueAttributes",
        &json!({"QueueUrl": &url, "AttributeNames": ["QueueArn"]}),
    );
    let arn = attributes["Attributes"]["QueueArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {name:?}: no QueueArn in {attributes}"))
        .to_string();
    // "For Amazon SQS queues, EventBridge relies on resource-based policies"
    // (`PutTargets`): the grant names this service's principal, the send it makes, and
    // the rules of this bus as the source of the deliveries it admits.
    let policy = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Sid": "AllowEventBridge",
            "Effect": "Allow",
            "Principal": {"Service": "events.amazonaws.com"},
            "Action": "sqs:SendMessage",
            "Resource": &arn,
            "Condition": {"ArnLike": {"aws:SourceArn": format!(
                "arn:aws:events:{REGION}:{}:rule/{bus}/*",
                engine::EMULATOR_ACCOUNT_ID
            )}},
        }],
    })
    .to_string();
    sqs(
        started,
        name,
        "SetQueueAttributes",
        &json!({"QueueUrl": &url, "Attributes": {"Policy": policy}}),
    );
    (url, arn)
}

/// One look at the queue at `url`, naming `wait`: the `detail.id` of every message it
/// was handed, in the order they came, each deleted as it is read.
fn look(started: &Started, case: &str, url: &str, wait: u32) -> Vec<i64> {
    let received = sqs(
        started,
        case,
        "ReceiveMessage",
        &json!({
            "QueueUrl": url,
            "MaxNumberOfMessages": PER_LOOK,
            "WaitTimeSeconds": wait,
        }),
    );
    let messages = received["Messages"].as_array().cloned().unwrap_or_default();
    assert!(
        messages.len() <= PER_LOOK,
        "case {case:?}: a look asking for {PER_LOOK} messages was handed {}",
        messages.len()
    );
    let mut ids = Vec::with_capacity(messages.len());
    for message in messages {
        let text = message["Body"].as_str().unwrap_or_default();
        let envelope: Value = serde_json::from_str(text).unwrap_or_else(|error| {
            panic!("case {case:?}: a delivered body is not JSON ({error}): {text}")
        });
        ids.push(envelope["detail"]["id"].as_i64().unwrap_or_else(|| {
            panic!("case {case:?}: a delivered envelope names no published id: {envelope}")
        }));
        let receipt = message["ReceiptHandle"].as_str().unwrap_or_default();
        sqs(
            started,
            case,
            "DeleteMessage",
            &json!({"QueueUrl": url, "ReceiptHandle": receipt}),
        );
    }
    ids
}

/// What one subscriber watched its queue into: every id it was handed, and how many
/// looks it took to be handed them.
struct Watched {
    ids: Vec<i64>,
    looks: usize,
}

/// Watch the queue at `url` the way a subscriber of one rule does: a first look naming
/// the longest wait the member admits, which must be answered well inside it, then
/// looks until the queue answers [`EMPTY_ANSWERS`] times with nothing.
fn watched(started: &Started, case: &str, url: &str) -> Watched {
    let started_at = Instant::now();
    let mut ids = look(started, case, url, LONGEST_WAIT);
    let answered_in = started_at.elapsed();
    assert!(
        !ids.is_empty(),
        "case {case:?}: the first look must be handed the events this rule's target was \
         already delivered, got none"
    );
    // The documented bound, and the one observation a short-polled suite cannot make:
    // "if a message is available, the call returns sooner than WaitTimeSeconds".
    assert!(
        answered_in < ANSWERED_WITHIN,
        "case {case:?}: a look naming a {LONGEST_WAIT}s wait at a queue that already held \
         its messages must be answered at once, it answered in {answered_in:?}"
    );
    let mut looks = 1usize;
    let mut empty = 0usize;
    while empty < EMPTY_ANSWERS {
        assert!(
            looks < LOOKS_AT_MOST,
            "case {case:?}: the queue was still handing messages over after {looks} looks, \
             having handed over {}",
            ids.len()
        );
        let handed = look(started, case, url, WAIT);
        looks += 1;
        if handed.is_empty() {
            empty += 1;
        } else {
            empty = 0;
            ids.extend(handed);
        }
    }
    Watched { ids, looks }
}

/// One entry of the workload: which tenant it belongs to, the number the `numeric` rule
/// compares, and the id a drained message is recognised by.
fn entry(bus: &str, index: usize) -> Value {
    json!({
        "Source": SOURCE,
        "DetailType": DETAIL_TYPE,
        "EventBusName": bus,
        "Detail": json!({
            "tenant": format!("t-{:03}", index % TENANTS),
            "n": index,
            "id": i64::try_from(index).unwrap_or_default(),
        })
        .to_string(),
    })
}

/// RULE: a look that names a wait is handed what its rule's target already holds, at
/// once and ten at a time, so a subscriber drains its slice in one look per ten
/// messages whatever wait it names.
#[test]
fn a_long_polling_subscriber_is_handed_its_rules_slice_on_the_look_that_asks_for_it() {
    let started = Started::start();
    let bus = "long-polled-fan-out-bus";
    events(&started, bus, "CreateEventBus", &json!({"Name": bus}));

    // Each row: the rule, the pattern it selects events with, and which published index
    // that pattern selects. Sources: the EventBridge event-pattern reference for
    // `prefix`, `numeric` and `anything-but`, and a member's plain value list.
    type Row = (&'static str, Value, fn(usize) -> bool);
    /// One rule's subscriber: its queue, and the predicate deciding what must be on it.
    type Subscriber = (&'static str, String, fn(usize) -> bool);
    let rows: [Row; 4] = [
        (
            "prefix",
            json!({"source": [SOURCE], "detail": {"tenant": [{"prefix": "t-000"}]}}),
            |index| index % TENANTS == 0,
        ),
        (
            "numeric",
            json!({"source": [SOURCE], "detail": {"n": [{"numeric": [">=", EVENTS / 2]}]}}),
            |index| index >= EVENTS / 2,
        ),
        (
            "everything",
            json!({"source": [SOURCE], "detail-type": [DETAIL_TYPE]}),
            |_| true,
        ),
        (
            "anything-but",
            json!({"source": [SOURCE], "detail": {"tenant": [{"anything-but": ["t-000"]}]}}),
            |index| index % TENANTS != 0,
        ),
    ];

    let mut queues: Vec<Subscriber> = Vec::new();
    for (rule, pattern, selects) in &rows {
        let (url, arn) = given_queue(&started, &format!("long-polled-{rule}"), bus);
        events(
            &started,
            rule,
            "PutRule",
            &json!({
                "Name": rule,
                "EventBusName": bus,
                "EventPattern": pattern.to_string(),
                "State": "ENABLED",
            }),
        );
        let targeted = events(
            &started,
            rule,
            "PutTargets",
            &json!({
                "Rule": rule,
                "EventBusName": bus,
                "Targets": [{"Id": "q", "Arn": arn}],
            }),
        );
        assert_eq!(
            targeted["FailedEntryCount"],
            json!(0),
            "case {rule:?}: PutTargets reported a failed entry: {targeted}"
        );
        queues.push((rule, url, *selects));
    }

    // The workload, in requests of `BATCH` entries: every request answers
    // `FailedEntryCount` 0 with one `EventId` per entry, and no two entries are given
    // the same one.
    let mut minted: BTreeSet<String> = BTreeSet::new();
    for chunk in 0..EVENTS / BATCH {
        let entries: Vec<Value> = (0..BATCH)
            .map(|offset| entry(bus, chunk * BATCH + offset))
            .collect();
        let case = format!("batch {chunk}");
        let answered = events(&started, &case, "PutEvents", &json!({"Entries": entries}));
        assert_eq!(
            answered["FailedEntryCount"],
            json!(0),
            "case {case:?}: PutEvents reported a failed entry: {answered}"
        );
        let accepted = answered["Entries"].as_array().cloned().unwrap_or_default();
        assert_eq!(
            accepted.len(),
            BATCH,
            "case {case:?}: expected one answered entry per published entry, got {answered}"
        );
        for entry in accepted {
            let id = entry["EventId"]
                .as_str()
                .filter(|id| !id.is_empty())
                .unwrap_or_else(|| {
                    panic!("case {case:?}: an accepted entry carries no EventId: {entry}")
                })
                .to_string();
            assert!(
                minted.insert(id.clone()),
                "case {case:?}: the EventId {id} was minted for another entry too"
            );
        }
    }
    assert_eq!(
        minted.len(),
        EVENTS,
        "case \"workload\": expected one distinct EventId per accepted entry, got {}",
        minted.len()
    );

    // What each subscriber was handed, every queue watched at once: the first look of
    // each names the longest wait the member admits, so the waits of the four run
    // together rather than one after another.
    let emulator = &started;
    let subscribers = &queues;
    let watching: Vec<(&str, Watched)> = std::thread::scope(|scope| {
        let mut workers = Vec::with_capacity(subscribers.len());
        for (rule, url, _) in subscribers {
            let rule: &str = rule;
            let url: &str = url;
            workers.push(scope.spawn(move || (rule, watched(emulator, rule, url))));
        }
        workers
            .into_iter()
            .map(|worker| worker.join().expect("a watching subscriber finishes"))
            .collect()
    });

    for (rule, seen) in &watching {
        let selects = subscribers
            .iter()
            .find(|(named, _, _)| named == rule)
            .map(|(_, _, selects)| *selects)
            .unwrap_or_else(|| panic!("case {rule:?}: the suite watched a queue for this rule"));
        let expected: BTreeSet<i64> = (0..EVENTS)
            .filter(|index| selects(*index))
            .map(|index| i64::try_from(index).unwrap_or_default())
            .collect();
        let got: BTreeSet<i64> = seen.ids.iter().copied().collect();
        let missing: Vec<i64> = expected.difference(&got).copied().collect();
        let foreign: Vec<i64> = got.difference(&expected).copied().collect();
        assert!(
            missing.is_empty(),
            "case {rule:?}: expected the {} published ids this pattern selects to have been \
             handed over, {} are missing: {missing:?}",
            expected.len(),
            missing.len()
        );
        assert!(
            foreign.is_empty(),
            "case {rule:?}: expected no event this pattern rejects, got {foreign:?}"
        );
        // At least once: "a duplicate is legal, a drop is not".
        assert!(
            seen.ids.len() >= expected.len(),
            "case {rule:?}: expected at least the {} events this pattern selects to have been \
             handed over, got {} messages",
            expected.len(),
            seen.ids.len()
        );
        // One look per half-batch of the messages, plus the answers that end the drain
        // and the one look that may find the queue already empty: a queue that handed its
        // messages over a message at a time, or only produced them on a later look, takes
        // more looks than this and fails here, while a look that hands over fewer than it
        // asked for — which the service is free to do — does not.
        let at_most = seen.ids.len().div_ceil(PER_LOOK_AT_LEAST) + EMPTY_ANSWERS + 1;
        assert!(
            seen.looks <= at_most,
            "case {rule:?}: expected the {} messages this subscriber was handed to take at \
             most {at_most} looks (at least {PER_LOOK_AT_LEAST} per look, plus \
             {EMPTY_ANSWERS} empty answers), it took {}",
            seen.ids.len(),
            seen.looks
        );
    }
}
