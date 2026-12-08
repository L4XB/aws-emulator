// SPDX-License-Identifier: CC0-1.0

//! What a mapping this account NO LONGER HOLDS answers, for as long as a client keeps asking —
//! the ABSENCE a `DeleteEventSourceMapping` leaves behind, watched over a window rather than
//! read once.
//!
//! RULE: a mapping is gone for good from the instant its delete is accepted — every further
//! call naming that `UUID` is refused the modelled `ResourceNotFoundException` (HTTP 404)
//! carrying the whole fixed sentence of its class, the removal the clock then owes makes
//! `GetEventSourceMapping` answer that same refusal and it keeps answering it however often it
//! is asked, the mapping is listed no more, and the source its poller was reading is read no
//! more: a message sent afterwards stays visible on that source and the queue the handler
//! relayed to keeps reporting no messages at all.
//! ("`DeleteEventSourceMapping` deletes an event source mapping … When you delete an event
//! source mapping, it enters a `Deleting` state and might not be completely deleted for several
//! seconds"; "`CreateEventSourceMapping` creates a mapping between an event source and an
//! Lambda function. Lambda reads items from the event source and invokes the function".)
//!
//! What is reached HERE and in no sibling suite is the absence as a client OBSERVES it, which is
//! what a client tearing a trigger down waits on:
//!
//! * the whole SENTENCE `GetEventSourceMapping` refuses a removed `UUID` with, and not its error
//!   code alone — the siblings assert the code there and the sentence only on the update;
//! * that the refusal HOLDS: every look through a quiet window is that same 404, so a removed
//!   mapping is not one a later read brings back;
//! * `DeleteEventSourceMapping` itself on the `UUID` it already removed, which is the retry a
//!   client whose first delete it never saw the answer to makes;
//! * the relay queue read through `ApproximateNumberOfMessages` — the attribute a client watching
//!   for a delivery that must not happen reads — rather than through a receive;
//! * and `ListEventSourceMappings` over the source, which must report the mapping no more.
//!
//! The sibling suites pin the other halves of the same teardown: `sqs_event_source_delete_stops_polling`
//! pins that no PASS of the mapping reads its queue once the delete is accepted (with the passes
//! the suite's own), `queue_mapping_wired_by_hand` the wiring a client builds call by call, and
//! `event_source_mapping_deletion` the record a delete leaves with no delivery at all.
//!
//! Everything is driven over the wire on ONE engine, through the services that own the halves:
//! Amazon SQS holds both queues, IAM holds the execution role the poller reads the source as and
//! the handler relays as, and Lambda holds the function and the mapping. The POSITIVE control is
//! run first in every row, because the absence means nothing without it: a mapping that never
//! consumed would pass every assertion below.
//!
//! The rows differ along what the rule generalises over: how the execution role is granted (the
//! policies AWS publishes for a queue-triggered function, or one inline least-privilege document
//! naming the three queue reads on this source and the one send on this sink), how many messages
//! one batch may hold, how many messages are relayed before the delete, and how many are sent
//! after it and what their bodies are (plain text, a JSON document, non-ASCII text).
//!
//! Every wait is for a CONDITION with a generous deadline, so a loaded host delays a row instead
//! of failing it. The suite RUNS handlers, so it takes this target's one invocation stream
//! ([`crate::invoke_request_id::one_invocation_stream_at_a_time`]).

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::event_source_mapping_role_access::{
    allow, given_role_with, BASIC_EXECUTION_POLICY, QUEUE_EXECUTION_POLICY,
    QUEUE_FULL_ACCESS_POLICY, QUEUE_READS,
};
use crate::event_source_mappings::{
    await_mapping_state, call, create_mapping, create_queue, create_running_function_as,
    forwarded_records, get_mapping, list_mappings, queue_attribute, router_with_queues_and_iam,
    send_message, taken_bodies, until_the_queue_holds_nothing, Answer, DELIVERY_BUDGET, LOOK_AGAIN,
    MAPPINGS_URI, RECORD_FORWARDING_HANDLER, SINK_VARIABLE, STATE_ENABLED, VISIBLE_MESSAGES,
};
use crate::invoke_request_id::one_invocation_stream_at_a_time;

/// The `State` a delete moves a mapping into
/// (`EventSourceMappingConfiguration$State`: "Deleting").
const STATE_DELETING: &str = "Deleting";

/// The modelled error every call naming a mapping this account no longer holds is refused with,
/// and the whole of the sentence that error class carries — it interpolates nothing of the
/// request.
const RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";
/// See [`RESOURCE_NOT_FOUND`].
const NOT_FOUND_MESSAGE: &str = "The resource you requested does not exist.";

/// The `eventSource` every record of a queue-sourced event carries.
const EVENT_SOURCE: &str = "aws:sqs";

/// How long one invocation of the relay is given, as the function's own `Timeout`, in seconds:
/// well past what a run needs, because what is under test is the mapping's lifecycle and not how
/// fast an interpreter gets through a handler.
const FUNCTION_TIMEOUT: i64 = 20;

/// How long each source queue hides a message it hands over for, in seconds. A queue only maps
/// onto a function it outlasts, so this is above [`FUNCTION_TIMEOUT`] — and it is what makes the
/// absence leg sharp: a message a pass had taken would be hidden for this long, so a source that
/// still reports its messages VISIBLE is one nothing read.
const VISIBILITY_TIMEOUT: i64 = 120;

/// How long a row waits for work the clock owes it — the removal the delete owes, a source
/// draining — before the row is a failure. Patience, not a weakened expectation: every assertion
/// below is unchanged by it.
const WATCH_BUDGET: Duration = DELIVERY_BUDGET;

/// How long the absence is watched once the mapping is gone, and therefore how long a delivery
/// the rule forbids has to appear in: many times the span a mapping that still had a poller
/// would have taken to read its source and relay what it found.
const QUIET_WINDOW: Duration = Duration::from_secs(5);

/// How the row's execution role is granted what the delivery needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Grant {
    /// By ATTACHING the policies AWS publishes for a queue-triggered function.
    Published,
    /// By one inline document naming the three calls Lambda makes to consume THIS source and the
    /// one call the handler itself makes on THIS sink, and nothing else at all.
    LeastPrivilege,
}

/// One row: how its role is granted, how many messages one batch may hold, the bodies relayed
/// while the mapping is held, and the bodies sent once it is gone.
struct Row {
    case: &'static str,
    slug: &'static str,
    grant: Grant,
    batch_size: i64,
    before: &'static [&'static str],
    after: &'static [&'static str],
}

/// The catalog.
const ROWS: &[Row] = &[
    Row {
        case: "the published policies attached, one message per batch, one sent after the delete",
        slug: "gone-published",
        grant: Grant::Published,
        batch_size: 1,
        before: &["relayed-before-the-delete"],
        after: &["sent-after-the-delete"],
    },
    Row {
        case: "a least-privilege inline grant, a batch ceiling above what waits, three sent after",
        slug: "gone-least-privilege",
        grant: Grant::LeastPrivilege,
        batch_size: 10,
        before: &["first-relayed", "second-relayed"],
        after: &[
            "plain-text-after",
            r#"{"order":17,"items":["a","b"]}"#,
            "ünïcödé ⚑ after",
        ],
    },
];

/// Assert that `answered` is the modelled not-found, whole sentence included.
///
/// The ONE reading of that refusal in this suite: every leg below refuses the same way, so what
/// the class carries is read in one place and each caller only says which call it was.
fn assert_absent(case: &str, call_name: &str, answered: &Answer) {
    assert_eq!(
        (
            answered.status,
            answered.error_code().contains(RESOURCE_NOT_FOUND)
        ),
        (404, true),
        "case {case:?}: {call_name} on a mapping this account no longer holds must answer 404 \
         {RESOURCE_NOT_FOUND}, got {} {}",
        answered.status,
        answered.text()
    );
    assert_eq!(
        answered
            .string("Message")
            .or_else(|| answered.string("message"))
            .as_deref(),
        Some(NOT_FOUND_MESSAGE),
        "case {case:?}: the refusal {call_name} answers carries the whole fixed sentence of its \
         class, got {}",
        answered.text()
    );
}

/// `UpdateEventSourceMapping` on the mapping `uuid` names, asking for a `BatchSize` it does not
/// have — the change a client makes on a mapping it believes it still holds.
async fn update_mapping(router: &MultiServiceRouter, uuid: &str, batch_size: i64) -> Answer {
    call(
        router,
        "PUT",
        &format!("{MAPPINGS_URI}/{uuid}"),
        &json!({ "BatchSize": batch_size }),
    )
    .await
}

/// `DeleteEventSourceMapping` on the mapping `uuid` names.
async fn delete_mapping(router: &MultiServiceRouter, uuid: &str) -> Answer {
    call(
        router,
        "DELETE",
        &format!("{MAPPINGS_URI}/{uuid}"),
        &Value::Null,
    )
    .await
}

/// Wait until `GetEventSourceMapping` on `uuid` is the modelled not-found, which is the removal
/// the accepted delete owed ("might not be completely deleted for several seconds").
async fn await_removed(router: &MultiServiceRouter, case: &str, uuid: &str) {
    let deadline = Instant::now() + WATCH_BUDGET;
    loop {
        let read = get_mapping(router, uuid).await;
        if read.status == 404 {
            assert_absent(case, "GetEventSourceMapping", &read);
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the removal the delete owed must fall due, and the mapping {uuid} \
             still reads {} {}",
            read.status,
            read.text()
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// How many messages the queue `url` addresses reports as waiting, as the attribute a client
/// watching for a delivery reads it — the string Amazon SQS publishes, unparsed, because that is
/// what the client compares.
async fn visible(router: &MultiServiceRouter, case: &str, url: &str) -> String {
    queue_attribute(router, case, url, VISIBLE_MESSAGES)
        .await
        .unwrap_or_else(|| panic!("case {case:?}: the queue {url} reports no {VISIBLE_MESSAGES}"))
}

/// RULE: a mapping this account no longer holds answers the modelled not-found to every call
/// naming it, for as long as it is asked, and its source is read no more.
#[tokio::test]
async fn a_removed_queue_mapping_stays_absent_and_its_source_stays_unread() {
    let _stream = one_invocation_stream_at_a_time().await;
    for row in ROWS {
        let case = row.case;
        let router = router_with_queues_and_iam();
        let (sink_url, sink_arn) =
            create_queue(&router, case, &format!("{}-sink", row.slug), &json!({})).await;
        let (source_url, source_arn) = create_queue(
            &router,
            case,
            &format!("{}-source", row.slug),
            &json!({ "VisibilityTimeout": VISIBILITY_TIMEOUT.to_string() }),
        )
        .await;

        let (statements, attached) = match row.grant {
            Grant::Published => (
                None,
                // The published grants a client attaches to a queue-triggered function: the
                // reads Lambda makes on its behalf, the log writes an execution role carries,
                // and the send its own handler makes.
                vec![
                    QUEUE_EXECUTION_POLICY,
                    BASIC_EXECUTION_POLICY,
                    QUEUE_FULL_ACCESS_POLICY,
                ],
            ),
            Grant::LeastPrivilege => (
                Some(json!([
                    allow("sqs", &QUEUE_READS, &source_arn),
                    allow("sqs", &["SendMessage"], &sink_arn),
                ])),
                Vec::new(),
            ),
        };
        let role = given_role_with(
            &router,
            case,
            &format!("{}-role", row.slug),
            statements,
            &attached,
        )
        .await;
        let function = format!("{}-relay", row.slug);
        create_running_function_as(
            &router,
            case,
            &function,
            &role,
            RECORD_FORWARDING_HANDLER,
            FUNCTION_TIMEOUT,
            &json!({ SINK_VARIABLE: &sink_url }),
        )
        .await;

        let created = create_mapping(
            &router,
            &json!({
                "FunctionName": &function,
                "EventSourceArn": &source_arn,
                "BatchSize": row.batch_size,
            }),
        )
        .await;
        assert_eq!(
            created.status,
            202,
            "case {case:?}: expected CreateEventSourceMapping to answer 202, got {} {}",
            created.status,
            created.text()
        );
        let uuid = created
            .string("UUID")
            .unwrap_or_else(|| panic!("case {case:?}: no UUID in {}", created.text()));
        await_mapping_state(&router, case, &uuid, STATE_ENABLED).await;

        // The POSITIVE control: while the mapping is held it reads its source, so every message
        // waiting there reaches a running handler, which relays the record it was handed.
        for body in row.before {
            send_message(&router, case, &source_url, body, None).await;
        }
        let relayed = forwarded_records(&router, &sink_url, row.before.len(), DELIVERY_BUDGET).await;
        for body in row.before {
            let Some(record) = relayed.get(*body) else {
                panic!(
                    "case {case:?}: a held mapping hands its function every message its queue \
                     holds, so {body:?} must have been relayed; the sink holds {:?}",
                    relayed.keys().collect::<Vec<_>>()
                );
            };
            assert_eq!(
                (
                    record["eventSource"].as_str(),
                    record["eventSourceARN"].as_str(),
                ),
                (Some(EVENT_SOURCE), Some(source_arn.as_str())),
                "case {case:?}: the record must be about this message on this source, got {record}"
            );
        }
        let held = until_the_queue_holds_nothing(&router, case, &source_url, WATCH_BUDGET).await;
        assert_eq!(
            held, 0,
            "case {case:?}: a message the invocation processed is deleted, so the source must be \
             drained, and it still holds {held}"
        );
        // The records the control read are HELD by that read for far longer than this row runs
        // ([`forwarded_records`] hides what it hands over), so they are none of the sink's
        // VISIBLE messages from here on: a message the sink comes to report as waiting is one
        // relayed after the delete and nothing else.
        let relayed_depth = visible(&router, case, &sink_url).await;
        assert_eq!(
            relayed_depth, "0",
            "case {case:?}: the relayed records are held by the control's own read, so the sink \
             must report no messages waiting before the delete, got {relayed_depth:?}"
        );

        // The delete is accepted, and the mapping is one a client reads back as being torn down.
        let deleted = delete_mapping(&router, &uuid).await;
        assert_eq!(
            (deleted.status, deleted.string("State").as_deref()),
            (202, Some(STATE_DELETING)),
            "case {case:?}: the delete must answer the mapping as being deleted, got {} {}",
            deleted.status,
            deleted.text()
        );

        // From that instant it is no mapping a further call may act on — before the removal the
        // clock owes has even fallen due.
        assert_absent(
            case,
            "UpdateEventSourceMapping",
            &update_mapping(&router, &uuid, row.batch_size + 1).await,
        );
        assert_absent(
            case,
            "DeleteEventSourceMapping",
            &delete_mapping(&router, &uuid).await,
        );

        // Every message sent now must stay where it was sent: nothing reads this source again.
        for body in row.after {
            send_message(&router, case, &source_url, body, None).await;
        }
        let waiting = row.after.len().to_string();

        // And the removal the delete owed falls due, after which the read of the mapping is the
        // same refusal as every other call naming it.
        await_removed(&router, case, &uuid).await;
        let listed = list_mappings(&router, &format!("FunctionName={function}")).await;
        assert_eq!(
            (listed.status, listed.listed_uuids().contains(&uuid)),
            (200, false),
            "case {case:?}: a mapping this account no longer holds is listed no more, got {} {}",
            listed.status,
            listed.text()
        );

        // The absence HOLDS: every look through the window is that same refusal, nothing further
        // reaches the relay queue, and the source keeps reporting every message it was sent.
        let quiet_until = Instant::now() + QUIET_WINDOW;
        loop {
            assert_absent(
                case,
                "GetEventSourceMapping",
                &get_mapping(&router, &uuid).await,
            );
            assert_absent(
                case,
                "UpdateEventSourceMapping",
                &update_mapping(&router, &uuid, row.batch_size + 1).await,
            );
            let sink_depth = visible(&router, case, &sink_url).await;
            assert_eq!(
                sink_depth, "0",
                "case {case:?}: a mapping that is gone invokes nothing, so the relay queue must \
                 keep reporting no messages, got {sink_depth:?}"
            );
            let source_depth = visible(&router, case, &source_url).await;
            assert_eq!(
                source_depth, waiting,
                "case {case:?}: nothing reads a source whose mapping is gone, so all {waiting} \
                 message(s) must stay visible on it, got {source_depth:?}"
            );
            if Instant::now() >= quiet_until {
                break;
            }
            tokio::time::sleep(LOOK_AGAIN).await;
        }

        // What stayed is still the queue's to hand over, body for body, which is what makes the
        // absence a withholding rather than a loss.
        let still_there: BTreeSet<String> = taken_bodies(&router, case, &source_url)
            .await
            .into_iter()
            .collect();
        assert_eq!(
            still_there,
            row.after
                .iter()
                .map(|body| (*body).to_string())
                .collect::<BTreeSet<String>>(),
            "case {case:?}: every message sent after the delete must still be receivable on the \
             source, got {still_there:?}"
        );
    }
}
