// SPDX-License-Identifier: CC0-1.0

//! What a PAUSED Amazon SQS event source mapping leaves its source queue to: the queue's own
//! other consumers.
//!
//! The RULE pinned here: **"when true, the event source mapping is active. When false, Lambda
//! pauses polling and invocation" (`CreateEventSourceMapping$Enabled`, which
//! `UpdateEventSourceMapping` carries too) — so while a mapping reports `Disabled` Lambda makes
//! no read of its source at all and that queue is entirely its other consumers': every message
//! sent during the pause is RECEIVABLE by any client exactly as a waiting message is, and when
//! the mapping reports `Enabled` again it hands its function exactly the messages STILL waiting
//! on the queue — never one a client consumed while it was paused.**
//!
//! Why this reading and not the absence alone: that a paused mapping has nothing invoked for it
//! is also true of a mapping that took every message, found nowhere to hand it and let the
//! visibility timeout give it back, and of one whose source had quietly been emptied. What tells
//! those apart is the SOURCE: a consumer reading the paused mapping's queue is handed the whole
//! backlog, and whatever that consumer takes out of the queue is gone from what the resumed
//! mapping delivers — so the backlog really is the queue's to hand over, and the resumed mapping
//! really reads it rather than replaying what it was once handed.
//!
//! What this adds to the suites beside it, named so the delta is checkable:
//! [`crate::event_source_mapping_pause_and_resume_delivery`] pins the withhold and the
//! resumption over HOW the mapping came to be paused;
//! [`crate::event_source_mapping_backlog_across_pause_cycles`] drives repeated cycles with the
//! suite's own passes; [`crate::queue_mapping_withheld_backlog_first_receipt`] reads how often
//! the queue had handed a withheld message out by the time it was delivered; and
//! [`crate::queue_mapping_wired_by_hand`] reads a message back off the source after the mapping
//! was DELETED. In none of them does another consumer READ the source while the mapping is
//! paused — the one reading that shows the backlog is the queue's rather than the mapping's — and
//! none of them pins what the resumed mapping delivers when that backlog CHANGED during the
//! pause.
//!
//! The rows differ along what the rule generalises over: how many messages wait through the
//! pause, how much of that backlog the other consumer takes (none of it, part of it, all of it),
//! and how many records one batch may hold. Every observation is one a client makes —
//! `ReceiveMessage` and `GetQueueAttributes` on the source queue, the bodies the handler
//! forwarded to a results queue, and the mapping's own `State` — and every wait is on a
//! CONDITION with a generous deadline, so a loaded host delays a row instead of weakening it.
//!
//! The suite RUNS a handler, so it takes this target's one invocation stream
//! ([`crate::invoke_request_id::one_invocation_stream_at_a_time`]).

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_lambda_awsgirapiservice::state::execution::{
    HOST_WAIT_CEILING, PERMIT_WAIT,
};
use service_com_amazonaws_lambda_awsgirapiservice::state::POLL_INTERVAL;
use smithy_server_runtime::MultiServiceRouter;

use crate::event_source_mapping_pause_and_resume_delivery::set_enabled;
use crate::event_source_mappings::{
    call_sqs, create_queue, create_running_function, given_enabled_mapping, queue_message_counts,
    router_with_queues, send_message, taken_bodies, FORWARDING_HANDLER, LOOK_AGAIN,
    RESULTS_QUEUE_URL,
};

/// How long an observation of work the emulator owes — a batch polled, a handler run, a message
/// forwarded — waits before it is a failure. Generous, and taken from what the emulator allows
/// ONE attempt rather than picked here: a row fails only when the work did not happen at all.
const BUDGET: Duration = PERMIT_WAIT
    .saturating_add(HOST_WAIT_CEILING)
    .saturating_add(Duration::from_secs(60));

/// How long an absence leg keeps LOOKING: taken from the poller's own interval, so the window
/// stays several passes wide if that interval ever changes and a delivery the rule forbids has
/// every chance to appear.
const QUIET_WINDOW: Duration = POLL_INTERVAL.saturating_mul(8);

/// The source queue's `VisibilityTimeout` in seconds, and the mapped function's own `Timeout`:
/// Lambda takes a queue mapping only while the queue hides a message for at least as long as the
/// function may run.
const VISIBILITY_TIMEOUT: i64 = 30;
/// See [`VISIBILITY_TIMEOUT`].
const FUNCTION_TIMEOUT: i64 = 10;

/// The `VisibilityTimeout` the other consumer's LOOK asks for: "the duration (in seconds) that
/// the received messages are hidden from subsequent retrieve requests after being retrieved by a
/// `ReceiveMessage` request" (`ReceiveMessageRequest$VisibilityTimeout`) — none of it, so a look
/// that takes nothing out of the queue leaves every message it was handed to the consumers after
/// it, this suite's own resumed mapping included.
const LOOK_ONLY: i64 = 0;

/// The most messages one of this suite's reads asks for: the ceiling
/// `ReceiveMessageRequest$MaxNumberOfMessages` documents ("the maximum number of messages to
/// return ... Valid values: 1 to 10", from
/// `smithy_query(query="doc", shape="ReceiveMessageRequest", member="MaxNumberOfMessages")` on
/// the Amazon SQS model), which is more than any row sends.
const MOST_PER_READ: usize = 10;

/// The bodies of one `ReceiveMessage` answer.
fn bodies_of(case: &str, answered: &Value) -> BTreeSet<String> {
    answered["Messages"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|message| {
            message["Body"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: a message with no Body in {answered}"))
                .to_string()
        })
        .collect()
}

/// Every body the queue `url` addresses hands a consumer that only LOOKS: the messages are
/// handed over and left visible, so the mapping this suite paused still finds them.
///
/// One read answers with "up to" the messages it asked for
/// (`ReceiveMessageRequest$MaxNumberOfMessages`: "Amazon SQS never returns more messages than
/// this value (however, fewer messages might be returned)"), so the looks are repeated until the
/// consumer has been handed everything `wanted` names, which is the reading the rule is about, or
/// the row's deadline passes.
async fn looked_at_bodies(
    router: &MultiServiceRouter,
    case: &str,
    url: &str,
    wanted: &BTreeSet<String>,
) -> BTreeSet<String> {
    let deadline = Instant::now() + BUDGET;
    let mut seen: BTreeSet<String> = BTreeSet::new();
    loop {
        let (status, answered) = call_sqs(
            router,
            "ReceiveMessage",
            &json!({
                "QueueUrl": url,
                "MaxNumberOfMessages": MOST_PER_READ,
                "VisibilityTimeout": LOOK_ONLY,
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected ReceiveMessage on the source queue to answer 200, got \
             {status} {answered}"
        );
        seen.extend(bodies_of(case, &answered));
        if wanted.iter().all(|body| seen.contains(body)) {
            return seen;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the paused mapping's source queue to hand a consumer that \
             asks {wanted:?}, it handed over {seen:?}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// Take `count` messages out of the queue `url` addresses the way a consumer that PROCESSES them
/// does — received and deleted — answering the bodies it took.
///
/// One read answers with "up to" what it asked for, so the reads are repeated until that many
/// have really been taken or the row's deadline passes.
async fn consumed_bodies(
    router: &MultiServiceRouter,
    case: &str,
    url: &str,
    count: usize,
) -> BTreeSet<String> {
    let deadline = Instant::now() + BUDGET;
    let mut taken: BTreeSet<String> = BTreeSet::new();
    loop {
        let (status, answered) = call_sqs(
            router,
            "ReceiveMessage",
            &json!({
                "QueueUrl": url,
                "MaxNumberOfMessages": count.saturating_sub(taken.len()),
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected ReceiveMessage on the source queue to answer 200, got \
             {status} {answered}"
        );
        for message in answered["Messages"].as_array().cloned().unwrap_or_default() {
            let (status, deleted) = call_sqs(
                router,
                "DeleteMessage",
                &json!({
                    "QueueUrl": url,
                    "ReceiptHandle": message["ReceiptHandle"].as_str().unwrap_or_default(),
                }),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected DeleteMessage on the source queue to answer 200, got \
                 {status} {deleted}"
            );
        }
        taken.extend(bodies_of(case, &answered));
        if taken.len() >= count {
            return taken;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the other consumer to be able to take {count} message(s) out \
             of the paused mapping's queue, it took {taken:?}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// Read the queue `url` addresses until it holds `waiting` messages and none of them is in
/// flight, which is what a source nothing has taken from looks like.
async fn awaited_waiting(router: &MultiServiceRouter, case: &str, url: &str, waiting: u32) {
    let deadline = Instant::now() + BUDGET;
    loop {
        let counts = queue_message_counts(router, case, url).await;
        if counts == (waiting, 0, 0) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {waiting} message(s) waiting on the mapping's source queue \
             and none in flight, it reports {counts:?} as (visible, in flight, delayed)"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// Read the results queue until every body in `wanted` has been forwarded, answering every body
/// seen on the way.
async fn awaited_forwards(
    router: &MultiServiceRouter,
    case: &str,
    url: &str,
    wanted: &BTreeSet<String>,
) -> BTreeSet<String> {
    let deadline = Instant::now() + BUDGET;
    let mut seen: BTreeSet<String> = BTreeSet::new();
    loop {
        seen.extend(taken_bodies(router, case, url).await);
        if wanted.iter().all(|body| seen.contains(body)) {
            return seen;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the mapping to hand the handler {wanted:?}, it forwarded \
             {seen:?}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// Watch the results queue over a window of many poll intervals, failing as soon as anything is
/// forwarded.
async fn nothing_is_forwarded(router: &MultiServiceRouter, case: &str, url: &str, why: &str) {
    let until = Instant::now() + QUIET_WINDOW;
    loop {
        let forwarded = taken_bodies(router, case, url).await;
        assert!(
            forwarded.is_empty(),
            "case {case:?}: {why}, so the handler can forward nothing, but it forwarded \
             {forwarded:?}"
        );
        if Instant::now() >= until {
            return;
        }
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// One row: the batch the mapping asks for, what is delivered before the pause, what is sent
/// during it, and how many of those the queue's other consumer takes out.
struct Row {
    case: &'static str,
    /// How many records one invocation may be handed.
    batch_size: i64,
    /// The body sent while the mapping polls — the calibration of the row: what a paused mapping
    /// withholds says nothing unless the same mapping delivers when it polls.
    calibration: &'static str,
    /// The bodies sent while it reports `Disabled`.
    through_the_pause: &'static [&'static str],
    /// How many of those the other consumer receives and deletes while the mapping is still
    /// paused.
    consumed_by_the_client: usize,
}

/// RULE: a paused mapping reads nothing of its source, so the whole backlog is receivable by the
/// queue's other consumers, and the resumed mapping hands its function exactly the messages still
/// waiting there.
#[tokio::test]
async fn a_paused_mappings_source_queue_is_its_other_consumers_to_read() {
    let _stream = crate::invoke_request_id::one_invocation_stream_at_a_time().await;
    let rows = [
        Row {
            case: "a backlog the other consumer only looks at",
            batch_size: 1,
            calibration: "other-consumer-calibration-one",
            through_the_pause: &["other-consumer-untouched"],
            consumed_by_the_client: 0,
        },
        Row {
            case: "a backlog the other consumer takes part of",
            batch_size: 10,
            calibration: "other-consumer-calibration-part",
            through_the_pause: &[
                "other-consumer-part-a",
                "other-consumer-part-b",
                "other-consumer-part-c",
            ],
            consumed_by_the_client: 1,
        },
        Row {
            case: "a backlog the other consumer takes all of",
            batch_size: 2,
            calibration: "other-consumer-calibration-all",
            through_the_pause: &["other-consumer-all-a", "other-consumer-all-b"],
            consumed_by_the_client: 2,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let router = router_with_queues();
        let (results_url, _) = create_queue(
            &router,
            case,
            &format!("other-consumer-results-{index}"),
            &json!({}),
        )
        .await;
        let (source_url, source_arn) = create_queue(
            &router,
            case,
            &format!("other-consumer-source-{index}"),
            &json!({ "VisibilityTimeout": VISIBILITY_TIMEOUT.to_string() }),
        )
        .await;
        let function = format!("other-consumer-fn-{index}");
        create_running_function(
            &router,
            case,
            &function,
            FORWARDING_HANDLER,
            FUNCTION_TIMEOUT,
            &json!({ RESULTS_QUEUE_URL: results_url }),
        )
        .await;
        let uuid = given_enabled_mapping(
            &router,
            case,
            &json!({
                "FunctionName": function,
                "EventSourceArn": source_arn,
                "BatchSize": row.batch_size,
                "Enabled": true,
            }),
        )
        .await;

        // The calibration: while it polls, the mapping hands the handler what its queue holds.
        let calibration = BTreeSet::from([row.calibration.to_string()]);
        send_message(&router, case, &source_url, row.calibration, None).await;
        let calibrated = awaited_forwards(&router, case, &results_url, &calibration).await;
        assert_eq!(
            calibrated, calibration,
            "case {case:?}: the polling mapping must hand the handler exactly the message it was \
             sent, it forwarded {calibrated:?}"
        );
        awaited_waiting(&router, case, &source_url, 0).await;

        // Paused: the backlog sent now is WAITING on the source queue, nothing of it taken.
        set_enabled(&router, case, &uuid, false).await;
        for body in row.through_the_pause {
            send_message(&router, case, &source_url, body, None).await;
        }
        let waiting = u32::try_from(row.through_the_pause.len()).expect("a row sends few messages");
        awaited_waiting(&router, case, &source_url, waiting).await;

        // The queue is its other consumers' to read: a client's own receive is handed the whole
        // backlog, and a look that takes nothing out of it leaves every message where it was.
        let backlog: BTreeSet<String> = row
            .through_the_pause
            .iter()
            .map(|body| (*body).to_string())
            .collect();
        let looked_at = looked_at_bodies(&router, case, &source_url, &backlog).await;
        assert_eq!(
            looked_at, backlog,
            "case {case:?}: a paused mapping reads nothing, so the source queue must hand its \
             whole backlog to the consumer that asks for it, it handed over {looked_at:?}"
        );
        awaited_waiting(&router, case, &source_url, waiting).await;

        // And whatever that consumer TAKES is gone from the queue, so it is gone from what the
        // resumed mapping has to deliver.
        let consumed = if row.consumed_by_the_client == 0 {
            BTreeSet::new()
        } else {
            consumed_bodies(&router, case, &source_url, row.consumed_by_the_client).await
        };
        assert_eq!(
            consumed.len(),
            row.consumed_by_the_client,
            "case {case:?}: expected the other consumer to take {} message(s) out of the paused \
             mapping's queue, it took {consumed:?}",
            row.consumed_by_the_client
        );
        assert!(
            consumed.is_subset(&backlog),
            "case {case:?}: the other consumer may only be handed bodies the queue holds, it took \
             {consumed:?} of {backlog:?}"
        );
        // Nothing of any of it reached the handler: the mapping is paused.
        nothing_is_forwarded(
            &router,
            case,
            &results_url,
            "a paused mapping invokes nothing",
        )
        .await;

        // Enabled again: the mapping hands over exactly what is still waiting — the backlog less
        // what the other consumer took — and its queue is left holding nothing.
        let left: BTreeSet<String> = backlog.difference(&consumed).cloned().collect();
        set_enabled(&router, case, &uuid, true).await;
        if left.is_empty() {
            nothing_is_forwarded(
                &router,
                case,
                &results_url,
                "a resumed mapping hands over what is waiting on its source, and another consumer \
                 had emptied it",
            )
            .await;
        } else {
            let delivered = awaited_forwards(&router, case, &results_url, &left).await;
            assert_eq!(
                delivered, left,
                "case {case:?}: the resumed mapping must hand the handler exactly the messages \
                 still waiting on its queue and nothing else, it forwarded {delivered:?}"
            );
        }
        awaited_waiting(&router, case, &source_url, 0).await;
    }
}
