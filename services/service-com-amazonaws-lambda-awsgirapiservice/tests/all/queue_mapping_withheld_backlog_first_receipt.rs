// SPDX-License-Identifier: CC0-1.0

//! What the SOURCE says about a message that waited through a pause: how many times its queue
//! has handed that message out by the time the resumed event source mapping delivers it.
//!
//! The RULE pinned here: **"when true, the event source mapping is active. When false, Lambda
//! pauses polling and invocation" (`CreateEventSourceMapping$Enabled`, carried by
//! `UpdateEventSourceMapping` too) — so a paused mapping makes NO read of its source at all,
//! not even one it gives back: a message that waited through the pause is handed to the function
//! by the resumed mapping on its FIRST receipt, and the record the handler is given says so
//! (`ApproximateReceiveCount` of 1), exactly as for a message delivered with no pause in
//! between.**
//!
//! Why the receipt count and not only the absence: an absence proves the function was not
//! invoked, and a mapping that kept READING its source while it reported `Disabled` — taking
//! each message, finding nowhere to hand it and letting the visibility timeout return it —
//! would leave exactly that same absence while quietly consuming the queue's own delivery
//! budget, so a client's `maxReceiveCount` would be spent on a consumer that was supposed to be
//! paused and the message dead-lettered for a pause rather than for a failure. The receipt count
//! the queue reports on the resumed delivery is what tells the two apart, and it is a reading of
//! the SOURCE's own bookkeeping rather than of this crate's.
//!
//! What this adds to the suites beside it, named so the delta is checkable:
//! [`crate::queue_mapping_gate_over_its_reported_objects`] drives this same wiring — whose
//! harness this suite SHARES rather than copies — and asserts WHICH bodies are reported,
//! treating a second report for a body as outside its rule; a receipt count is exactly what it
//! leaves unread. [`crate::event_source_mapping_backlog_across_pause_cycles`] drives repeated
//! cycles with the suite's own passes, and [`crate::event_source_mapping_processing_visibility`]
//! pins the hold ONE delivery takes. None of them reads how often a WITHHELD message was handed
//! out, which is the only reading that makes the pause's negative non-vacuous.
//!
//! The rows differ along what the rule generalises over: how many records one batch may hold
//! (`BatchSize`), how many messages are delivered before the pause, and whether what waits
//! through it fits in one batch or has to be handed over in several. Every wait is on a
//! CONDITION with a generous deadline, and the absence leg keeps LOOKING over a window of many
//! poll intervals rather than trusting one look, so a loaded host delays a row instead of
//! weakening it.
//!
//! The suite RUNS a handler, so it takes this target's one invocation stream
//! ([`crate::invoke_request_id::one_invocation_stream_at_a_time`]).

use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

use serde_json::json;
use serde_json::Value;
use smithy_server_runtime::MultiServiceRouter;

use crate::event_source_mapping_pause_and_resume_delivery::set_enabled;
use crate::event_source_mapping_role_access::given_role;
use crate::event_source_mappings::{
    create_queue, given_enabled_mapping, send_message, LOOK_AGAIN,
};
use crate::queue_mapping_gate_over_its_reported_objects::{
    awaited_drain, awaited_waiting, consumer_statements, emulator, given_reporting_function,
    no_reports_for, reported_keys, BUDGET,
};
use crate::s3_package_source::{s3_ok, s3_request};

/// The receipt count a message handed out for the first time carries
/// (`ApproximateReceiveCount`, which the shared handler writes into every report object it
/// leaves).
const FIRST_RECEIPT: u32 = 1;

/// What the reports in `bucket` say the SOURCE reported: for each message body, every receipt
/// count an invocation was handed it under, read through Amazon S3's own `GetObject` so what is
/// counted is what the handler really wrote.
async fn reported_receipts(
    router: &MultiServiceRouter,
    case: &str,
    bucket: &str,
) -> BTreeMap<String, BTreeSet<u32>> {
    let mut reported: BTreeMap<String, BTreeSet<u32>> = BTreeMap::new();
    for key in reported_keys(router, case, bucket).await {
        let answer = s3_request(router, "GET", &format!("/{bucket}/{key}"), &[]).await;
        assert_eq!(
            answer.status,
            200,
            "case {case:?}: expected GetObject {key:?} to answer 200, got {} {}",
            answer.status,
            String::from_utf8_lossy(&answer.body)
        );
        let text = String::from_utf8_lossy(&answer.body).to_string();
        let report: Value = serde_json::from_str(&text).unwrap_or_else(|error| {
            panic!("case {case:?}: {key:?} is not a report: {text} ({error})")
        });
        let body = report["body"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {case:?}: the report {key:?} carries no body: {report}")
            })
            .to_string();
        let received: u32 = report["attempt"]
            .as_str()
            .and_then(|count| count.parse().ok())
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: the report {key:?} must carry the receipt count the queue \
                     reported as a decimal string, got {report}"
                )
            });
        reported.entry(body).or_default().insert(received);
    }
    reported
}

/// Read the bucket until every body in `wanted` has been reported, answering what the reports
/// then say about the receipts.
async fn awaited_receipts(
    router: &MultiServiceRouter,
    case: &str,
    bucket: &str,
    wanted: &[&str],
) -> BTreeMap<String, BTreeSet<u32>> {
    let deadline = Instant::now() + BUDGET;
    loop {
        let reported = reported_receipts(router, case, bucket).await;
        if wanted.iter().all(|body| reported.contains_key(*body)) {
            return reported;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the mapping to hand the handler {wanted:?}, the bucket \
             holds reports for {reported:?}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// The reading this suite is about: the FIRST receipt the queue reported for each of `bodies`,
/// which is 1 for a message no consumer took before the delivery that reported it.
fn first_receipts(
    case: &str,
    reported: &BTreeMap<String, BTreeSet<u32>>,
    bodies: &[&str],
) -> BTreeMap<String, u32> {
    bodies
        .iter()
        .map(|body| {
            let counts = reported.get(*body).unwrap_or_else(|| {
                panic!("case {case:?}: nothing was reported for {body:?}: {reported:?}")
            });
            let first = *counts.iter().next().unwrap_or_else(|| {
                panic!("case {case:?}: the reports for {body:?} carry no receipt count")
            });
            ((*body).to_string(), first)
        })
        .collect()
}

/// What [`first_receipts`] must answer: every body handed over on its first receipt.
fn all_first(bodies: &[&str]) -> BTreeMap<String, u32> {
    bodies
        .iter()
        .map(|body| ((*body).to_string(), FIRST_RECEIPT))
        .collect()
}

/// One row: the batch the mapping asks for, what is delivered before the pause, and what waits
/// through it.
struct Row {
    case: &'static str,
    /// How many records one invocation may be handed.
    batch_size: i64,
    /// The bodies sent while the mapping reports `Enabled` — the calibration of the row: a
    /// receipt count measured against a pipeline that delivers nothing would say nothing.
    before_the_pause: &'static [&'static str],
    /// The bodies sent while it reports `Disabled`.
    through_the_pause: &'static [&'static str],
}

/// RULE: a paused queue mapping makes no read of its source, so a message that waited through
/// the pause is handed to the function by the resumed mapping on its first receipt, exactly as a
/// message delivered with no pause in between.
#[tokio::test]
async fn a_message_that_waited_through_a_pause_is_handed_over_on_its_first_receipt() {
    let _stream = crate::invoke_request_id::one_invocation_stream_at_a_time().await;
    let rows = [
        Row {
            case: "one record per batch, one message withheld",
            batch_size: 1,
            before_the_pause: &["receipt-calibration-one"],
            through_the_pause: &["receipt-withheld-one"],
        },
        Row {
            case: "a batch that holds the whole backlog",
            batch_size: 10,
            before_the_pause: &["receipt-calibration-first", "receipt-calibration-second"],
            through_the_pause: &["receipt-withheld-first", "receipt-withheld-second"],
        },
        Row {
            case: "a backlog that needs more than one batch",
            batch_size: 2,
            before_the_pause: &["receipt-calibration-alone"],
            through_the_pause: &[
                "receipt-withheld-a",
                "receipt-withheld-b",
                "receipt-withheld-c",
            ],
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let router = emulator();
        let bucket = format!("mapping-receipts-{index}");
        s3_ok(&router, case, "PUT", &format!("/{bucket}"), &[]).await;
        let (source_url, source_arn) = create_queue(
            &router,
            case,
            &format!("mapping-receipts-source-{index}"),
            &json!({}),
        )
        .await;
        let role = given_role(
            &router,
            case,
            &format!("mapping-receipts-role-{index}"),
            Some(consumer_statements(&source_arn, &bucket)),
        )
        .await;
        let function = format!("mapping-receipts-reporter-{index}");
        given_reporting_function(&router, case, &function, &role, &bucket).await;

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

        // Delivered with no pause in between: the queue hands each message out once, and that
        // is what the record says.
        for body in row.before_the_pause {
            send_message(&router, case, &source_url, body, None).await;
        }
        let delivered = awaited_receipts(&router, case, &bucket, row.before_the_pause).await;
        assert_eq!(
            first_receipts(case, &delivered, row.before_the_pause),
            all_first(row.before_the_pause),
            "case {case:?}: expected every message delivered by the polling mapping to reach the \
             handler on its first receipt, the bucket holds reports for {delivered:?}"
        );
        awaited_drain(&router, case, &source_url).await;

        // Paused: the messages sent now stay WAITING on the queue — no consumer took them, so
        // none is in flight — and nothing is reported for them.
        set_enabled(&router, case, &uuid, false).await;
        for body in row.through_the_pause {
            send_message(&router, case, &source_url, body, None).await;
        }
        let waiting =
            u32::try_from(row.through_the_pause.len()).expect("a row sends few messages");
        awaited_waiting(&router, case, &source_url, waiting).await;
        no_reports_for(&router, case, &bucket, row.through_the_pause).await;

        // Enabled again: the withheld messages are handed over, and the queue reports each of
        // them as handed out for the FIRST time — the pause cost them no receipt.
        set_enabled(&router, case, &uuid, true).await;
        let resumed = awaited_receipts(&router, case, &bucket, row.through_the_pause).await;
        assert_eq!(
            first_receipts(case, &resumed, row.through_the_pause),
            all_first(row.through_the_pause),
            "case {case:?}: expected every message that waited through the pause to reach the \
             handler on its first receipt, so the paused mapping read nothing, the bucket holds \
             reports for {resumed:?}"
        );
        // And the messages delivered before the pause are still accounted for exactly as they
        // were: the resumed mapping hands over the backlog and nothing else.
        assert_eq!(
            first_receipts(case, &resumed, row.before_the_pause),
            all_first(row.before_the_pause),
            "case {case:?}: expected the reports of the messages delivered before the pause to \
             stand, the bucket holds reports for {resumed:?}"
        );
        awaited_drain(&router, case, &source_url).await;
    }
}
