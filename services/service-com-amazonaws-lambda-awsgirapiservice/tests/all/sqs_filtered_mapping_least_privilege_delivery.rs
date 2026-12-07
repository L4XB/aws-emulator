// SPDX-License-Identifier: CC0-1.0

//! What an `Enabled` Amazon SQS event source mapping carrying `FilterCriteria` delivers when
//! its function runs as a LEAST-PRIVILEGE execution role — the role written through IAM's own
//! calls, granted exactly the calls Lambda makes to consume the mapped queue and the one write
//! the handler itself makes — with the mapping's OWN poller doing the reading and nothing in
//! this suite driving a pass.
//!
//! RULE: `FilterCriteria` is "an object that defines the filter criteria that determine whether
//! Lambda should process an event", and `Enabled` is "when true, the event source mapping is
//! active" — so the decision is made per MESSAGE: the mapping hands its function exactly the
//! messages at least one `Filter.Pattern` matches, hands over none of the messages no pattern
//! matches, and either way the message LEAVES the queue — the admitted one because the
//! invocation it was handed to succeeded, the rejected one because nothing else would ever take
//! it. Which message arrived first, how many rejected ones surround an admitted one, and whether
//! one read took them together or a read of its own took each, change none of that. The reads
//! are Lambda's on the function's behalf, made as that function's execution role, so a role
//! granted exactly `sqs:ReceiveMessage`, `sqs:DeleteMessage` and `sqs:GetQueueAttributes` on the
//! mapped queue — the set `AWSLambdaSQSQueueExecutionRole` grants, scoped to this one source —
//! is the whole grant the delivery takes.
//!
//! What is reached only HERE, beside the sibling suites over the same rule
//! ([`crate::sqs_event_source_filter_criteria`] drives the passes itself;
//! [`crate::sqs_filter_criteria_background_poller`] tables where a pattern's clause points): a
//! filtered mapping whose role is written by `CreateRole`/`PutRolePolicy` and carries NOTHING
//! beyond those four grants, with the rejected message sent BEFORE the admitted one — the order
//! in which a client that wires a queue to a function observes the suppression leg before its
//! control — and with a source queue whose `VisibilityTimeout` is the one such a client sets.
//!
//! The rows differ along what the rule generalises over: the ORDER the two messages are sent in,
//! how MANY rejected messages surround the admitted one, and whether the admitted message is
//! taken by the same read as the rejected ones or by a read of its own. Every body is its row's
//! own, so a forwarded record belongs to exactly one row, and every row sends both a message its
//! criteria admit and at least one they reject — so a row that delivered nothing and a row that
//! delivered everything fail it alike.
//!
//! Nothing here waits out a span of its own choosing. Each wait is for a CONDITION with a
//! generous deadline, and the two conditions are what make the negative assertion race-free: a
//! rejected message is dropped with no invocation and an admitted one is deleted only once its
//! invocation has SUCCEEDED, so a source queue that holds nothing is a mapping that has finished
//! with every message it was sent — and what the sink holds then is final.
//!
//! The suite RUNS handlers, so it takes this target's one invocation stream
//! ([`crate::invoke_request_id::one_invocation_stream_at_a_time`]).

use std::collections::BTreeSet;

use serde_json::{json, Value};

use crate::event_source_mapping_role_access::{allow, given_role};
use crate::event_source_mappings::{
    await_mapping_state, create_mapping, create_queue, create_running_function_as,
    forwarded_records, queue_held, router_with_queues_and_iam, send_message,
    until_the_queue_holds_nothing, DELIVERY_BUDGET, RECORD_FORWARDING_HANDLER, SINK_VARIABLE,
    STATE_ENABLED,
};
use crate::invoke_request_id::one_invocation_stream_at_a_time;

/// The `VisibilityTimeout` every source queue of this suite hides a delivered batch for, in the
/// seconds the attribute is stated in: the span a client that wires a queue to a function sets
/// on it, which has to outlast the function it maps onto.
const VISIBILITY_TIMEOUT_SECONDS: &str = "60";

/// How long one run of the handler below is given, in the seconds `Timeout` is stated in — well
/// inside [`VISIBILITY_TIMEOUT_SECONDS`], because a queue only maps onto a function it outlasts.
const FUNCTION_TIMEOUT: i64 = 10;

/// `BatchSize`: the count a client wiring a queue to a function states, and the default for a
/// queue source.
const BATCH_SIZE: i64 = 10;

/// The IAM action namespace Amazon SQS' calls are named under.
const SQS: &str = "sqs";

/// The calls Lambda makes ON the mapped queue to consume it — the reads
/// `AWSLambdaSQSQueueExecutionRole` grants, which are the whole of what the delivery takes on
/// the source.
const CONSUMING_CALLS: [&str; 3] = ["ReceiveMessage", "DeleteMessage", "GetQueueAttributes"];

/// The one write the handler itself makes, granted on the sink alone.
const SINK_WRITE: [&str; 1] = ["SendMessage"];

/// The one function every mapping of this suite invokes, and the role it runs as. It runs the
/// handler every suite that reads the RECORDS a mapping delivered runs
/// ([`RECORD_FORWARDING_HANDLER`]).
const FUNCTION: &str = "esm-least-privilege-filter-fn";
/// See [`FUNCTION`].
const ROLE_NAME: &str = "esm-least-privilege-filter-role";

/// The `eventSource` every record of a queue-sourced event carries.
const EVENT_SOURCE: &str = "aws:sqs";

/// The pattern every mapping below filters with, written as a client writes it — a clause on a
/// member of the message's JSON body, in the event-pattern language `FilterCriteria$Filters`
/// takes.
const PATTERN: &str = r#"{"body": {"kind": ["wanted"]}}"#;

/// One row: the body its criteria admit, the bodies they reject, and whether the admitted
/// message is sent after the source has been drained of the rejected ones — which is what makes
/// a read of its own take it.
struct Row {
    case: &'static str,
    /// The bodies sent BEFORE the admitted one, in order.
    rejected_first: &'static [&'static str],
    /// The one body the criteria admit.
    admitted: &'static str,
    /// The bodies sent after it, in order.
    rejected_after: &'static [&'static str],
    /// Whether this row waits for the queue to hold nothing before it sends the admitted
    /// message, so that no read can take it together with a rejected one.
    drain_between: bool,
}

/// The catalog. Every `kind` other than `wanted` is a body [`PATTERN`] rejects.
const ROWS: &[Row] = &[
    Row {
        // The order a client observes the contract in: the message that must be suppressed is
        // already on the queue when the control is sent.
        case: "the rejected message sent first",
        rejected_first: &[r#"{"kind": "unwanted", "marker": "suppressed-before"}"#],
        admitted: r#"{"kind": "wanted", "marker": "control-after"}"#,
        rejected_after: &[],
        drain_between: false,
    },
    Row {
        case: "the admitted message sent first",
        rejected_first: &[],
        admitted: r#"{"kind": "wanted", "marker": "control-first"}"#,
        rejected_after: &[r#"{"kind": "unwanted", "marker": "suppressed-after"}"#],
        drain_between: false,
    },
    Row {
        case: "several rejected messages around the admitted one",
        rejected_first: &[
            r#"{"kind": "unwanted", "marker": "suppressed-1"}"#,
            r#"{"kind": "other", "marker": "suppressed-2"}"#,
        ],
        admitted: r#"{"kind": "wanted", "marker": "control-surrounded"}"#,
        rejected_after: &[r#"{"kind": "unwanted", "marker": "suppressed-3"}"#],
        drain_between: false,
    },
    Row {
        // The rejected message is gone from the queue before the admitted one is sent, so the
        // read that takes the control takes it alone: the decision is not a property of the
        // batch the two happened to share.
        case: "each message taken by a read of its own",
        rejected_first: &[r#"{"kind": "unwanted", "marker": "suppressed-alone"}"#],
        admitted: r#"{"kind": "wanted", "marker": "control-alone"}"#,
        rejected_after: &[],
        drain_between: true,
    },
];

/// Every body of `row` the criteria reject.
fn rejected_of(row: &Row) -> impl Iterator<Item = &&'static str> {
    row.rejected_first.iter().chain(row.rejected_after.iter())
}

/// Wait until the queue `url` addresses holds nothing at all — no message waiting, in flight or
/// delayed — and answer what it held when the wait ended.
async fn until_the_source_is_empty(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    url: &str,
) -> u32 {
    until_the_queue_holds_nothing(router, case, url, DELIVERY_BUDGET).await
}

/// The inline policy the one execution role of this suite carries: the consuming calls on EACH
/// source queue, and the handler's own send on the sink. Nothing else — a delivery that needed a
/// further grant would not be made here.
fn least_privilege_policy(sources: &[String], sink_arn: &str) -> Value {
    let mut statements: Vec<Value> = sources
        .iter()
        .map(|arn| allow(SQS, &CONSUMING_CALLS, arn))
        .collect();
    statements.push(allow(SQS, &SINK_WRITE, sink_arn));
    Value::Array(statements)
}

/// RULE: a mapping reporting `Enabled` over a queue invokes its function with exactly the
/// messages its `FilterCriteria` admit — whatever order they arrived in and whichever read took
/// them — a message no pattern matches reaches no invocation, both leave the queue, and a role
/// granted exactly the calls consuming the source takes is the whole grant that delivery needs.
#[tokio::test]
async fn a_filtered_mapping_of_a_least_privilege_role_delivers_only_what_its_criteria_admit() {
    let _stream = one_invocation_stream_at_a_time().await;
    let router = router_with_queues_and_iam();
    let case = "a filtered mapping running as a least-privilege role";

    // One source queue per row, and the one sink every row's handler forwards to.
    let (sink_url, sink_arn) =
        create_queue(&router, case, "esm-least-privilege-filter-sink", &json!({})).await;
    let mut source_urls: Vec<String> = Vec::new();
    let mut source_arns: Vec<String> = Vec::new();
    for (index, row) in ROWS.iter().enumerate() {
        let (url, arn) = create_queue(
            &router,
            row.case,
            &format!("esm-least-privilege-filter-source-{index}"),
            &json!({ "VisibilityTimeout": VISIBILITY_TIMEOUT_SECONDS }),
        )
        .await;
        source_urls.push(url);
        source_arns.push(arn);
    }

    // The role is written through IAM's own calls and carries nothing but the grants above, so
    // what the pollers and the handler may do is exactly what a client wrote for them.
    let role = given_role(
        &router,
        case,
        ROLE_NAME,
        Some(least_privilege_policy(&source_arns, &sink_arn)),
    )
    .await;
    create_running_function_as(
        &router,
        case,
        FUNCTION,
        &role,
        RECORD_FORWARDING_HANDLER,
        FUNCTION_TIMEOUT,
        &json!({ SINK_VARIABLE: sink_url }),
    )
    .await;

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let url = &source_urls[index];
        let created = create_mapping(
            &router,
            &json!({
                "FunctionName": FUNCTION,
                "EventSourceArn": source_arns[index],
                "BatchSize": BATCH_SIZE,
                "Enabled": true,
                "FilterCriteria": { "Filters": [ { "Pattern": PATTERN } ] },
            }),
        )
        .await;
        assert_eq!(
            created.status,
            202,
            "case {case:?}: a mapping whose role may consume the source must be accepted, got {} \
             {}",
            created.status,
            created.text()
        );
        let uuid = created
            .string("UUID")
            .unwrap_or_else(|| panic!("case {case:?}: no UUID in {}", created.text()));
        // The mapping's own poller is what reads from here on: this suite drives no pass.
        await_mapping_state(&router, case, &uuid, STATE_ENABLED).await;

        for body in row.rejected_first {
            send_message(&router, case, url, body, None).await;
        }
        if row.drain_between {
            let held = until_the_source_is_empty(&router, case, url).await;
            assert_eq!(
                held, 0,
                "case {case:?}: a message no pattern matches must be consumed from the source \
                 with no invocation, so the queue must come to hold nothing before the admitted \
                 message is sent, got {held} message(s) held"
            );
        }
        send_message(&router, case, url, row.admitted, None).await;
        for body in row.rejected_after {
            send_message(&router, case, url, body, None).await;
        }
    }

    // Every source queue comes to hold nothing with no client action at all: the mapping's own
    // poller consumed what its criteria admitted and dropped what they rejected.
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let held = until_the_source_is_empty(&router, case, &source_urls[index]).await;
        assert_eq!(
            held, 0,
            "case {case:?}: every message sent must leave the source — the admitted one because \
             its invocation succeeded, a rejected one because nothing else would take it — got \
             {held} message(s) held"
        );
    }

    // And the handler was invoked with exactly the admitted messages: the records the sink holds
    // are the ones a running handler forwarded.
    let admitted: BTreeSet<String> = ROWS.iter().map(|row| row.admitted.to_string()).collect();
    let records = forwarded_records(&router, &sink_url, admitted.len(), DELIVERY_BUDGET).await;
    let delivered: BTreeSet<String> = records.keys().cloned().collect();
    assert_eq!(
        delivered, admitted,
        "the function must be invoked with exactly the messages the criteria admit, got \
         {delivered:?}"
    );
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let record: &Value = records
            .get(row.admitted)
            .unwrap_or_else(|| panic!("case {case:?}: no record for {:?}", row.admitted));
        assert_eq!(
            (
                record["eventSource"].as_str(),
                record["eventSourceARN"].as_str()
            ),
            (Some(EVENT_SOURCE), Some(source_arns[index].as_str())),
            "case {case:?}: the record must be about the message that was sent, on this row's \
             own source, got {record}"
        );
        for rejected in rejected_of(row) {
            assert!(
                !records.contains_key(*rejected),
                "case {case:?}: a message no pattern matches must reach no invocation, so \
                 {rejected:?} can never be forwarded, got {records:?}"
            );
        }
    }

    // And nothing else was ever forwarded: the sink holds exactly those records, so no
    // invocation was made for a rejected message. The sources are empty, so this is final.
    let forwarded = queue_held(&router, "the sink", &sink_url).await;
    let expected = u32::try_from(admitted.len()).unwrap_or(u32::MAX);
    assert_eq!(
        forwarded, expected,
        "the sink must hold one record per admitted message and no more — a rejected message \
         must reach no invocation — got {forwarded} record(s) for {expected} admitted message(s)"
    );
}
