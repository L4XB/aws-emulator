// SPDX-License-Identifier: CC0-1.0

//! What a client POLLING a stream's lifecycle is answered, over the wire.
//!
//! RULE: a read of a stream's own lifecycle is answered once the TERMINAL transition the
//! clock owes that stream has fallen due — never later than one transition span — so the
//! first poll a client sends after the call that armed the transition observes the SETTLED
//! stream: `ACTIVE` after a create, and gone after a delete (the read refused
//! `ResourceNotFoundException` with this service's stream-not-found sentence, and the stream
//! named no more by a listing). The status itself is still derived from the stored instants,
//! so a transition the store holds further out than one span is reported AS IT STANDS
//! (`CREATING`, `DELETING`) rather than waited out, and the state errors those statuses earn
//! a caller are untouched: a write that lands inside the creation span is still refused for
//! the stream not being `ACTIVE`.
//!
//! The reads this holds for are the three a client watches a stream's lifecycle through —
//! `DescribeStreamSummary` ("You can use DescribeStreamSummary to check the stream status,
//! which is returned in StreamStatus", `CreateStream`), `DescribeStream` and `ListStreams` —
//! and the rows vary what the rule generalises over: which of those three the poll is sent
//! to, whether it addresses the stream by `StreamName` or by `StreamARN`, the stream's
//! capacity mode and shard count, the region the request is signed for, and which transition
//! is owed (the creation a create armed, the removal a delete armed).
//!
//! Nothing here asserts on how long anything took: a probe counter and the condition itself
//! are what the cases read, so a slow or loaded host only makes a loop look again.
//!
//! Every case drives the real awsJson1_1 request path (`POST /` with `X-Amz-Target:
//! Kinesis_20131202.<Operation>` through `MultiServiceRouter::dispatch`), so the statuses,
//! bodies and modelled errors asserted here are the ones a client sees.

use serde_json::{json, Value};
use service_com_amazonaws_kinesis_kinesis_20131202::state::{
    stream_not_found_message, STREAM_ACTIVE, STREAM_CREATING, STREAM_DELETING,
    STREAM_MODE_ON_DEMAND,
};

use crate::stream_tags::{
    error_code, error_message, hold_stream_in, poll_until_active, stream_arn, Emulator, REGION,
};

/// A second region, so a row can show the rule holds wherever the request is signed for.
const OTHER_REGION: &str = "eu-west-1";

/// The most probes a no-sleep waiter is given before a case calls it a failure. Generous on
/// purpose: what the case measures is the PROBE the stream settled on, never a duration.
const PROBE_CAP: usize = 10_000;

/// One row of the lifecycle-read table: the read a client polls with, and how it addresses
/// the stream.
struct ReadRow {
    case: &'static str,
    /// The stream the row creates, which is also its name.
    name: &'static str,
    /// The `CreateStream` members beyond `StreamName`.
    create: Value,
    /// The region the row's requests are signed for.
    region: &'static str,
    /// The operation the poll is sent to.
    operation: &'static str,
    /// Whether the read addresses the stream by its ARN rather than by its name.
    by_arn: bool,
}

fn read_rows() -> Vec<ReadRow> {
    vec![
        ReadRow {
            case: "a one-shard provisioned stream, summarised by name",
            name: "polling-summary-by-name",
            create: json!({ "ShardCount": 1 }),
            region: REGION,
            operation: "DescribeStreamSummary",
            by_arn: false,
        },
        ReadRow {
            case: "a two-shard provisioned stream, summarised by ARN",
            name: "polling-summary-by-arn",
            create: json!({ "ShardCount": 2 }),
            region: REGION,
            operation: "DescribeStreamSummary",
            by_arn: true,
        },
        ReadRow {
            case: "an on-demand stream, described with its shard map",
            name: "polling-described-on-demand",
            create: json!({ "StreamModeDetails": { "StreamMode": STREAM_MODE_ON_DEMAND } }),
            region: REGION,
            operation: "DescribeStream",
            by_arn: false,
        },
        ReadRow {
            case: "a provisioned stream in another region, described by ARN",
            name: "polling-described-elsewhere",
            create: json!({ "ShardCount": 1 }),
            region: OTHER_REGION,
            operation: "DescribeStream",
            by_arn: true,
        },
    ]
}

impl ReadRow {
    /// The `CreateStream` body this row sends.
    fn create_body(&self) -> Value {
        let mut body = json!({ "StreamName": self.name });
        if let Some(members) = self.create.as_object() {
            for (member, value) in members {
                body[member] = value.clone();
            }
        }
        body
    }

    /// The body the row's READ sends: the listing asks for the whole region, and the two
    /// describes address the stream by the identifier the row names.
    fn read_body(&self) -> Value {
        match (self.operation, self.by_arn) {
            ("ListStreams", _) => json!({}),
            (_, true) => json!({ "StreamARN": stream_arn(self.region, self.name) }),
            (_, false) => json!({ "StreamName": self.name }),
        }
    }
}

/// The `StreamStatus` `response` reports for `name`, whichever of the three reads answered
/// it, and `<not reported>` when it names the stream nowhere.
fn reported_status(operation: &str, name: &str, response: &Value) -> String {
    let status = match operation {
        "DescribeStreamSummary" => response["StreamDescriptionSummary"]["StreamStatus"].as_str(),
        "DescribeStream" => response["StreamDescription"]["StreamStatus"].as_str(),
        _ => response["StreamSummaries"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|summary| summary["StreamName"].as_str() == Some(name))
            .and_then(|summary| summary["StreamStatus"].as_str()),
    };
    status.unwrap_or("<not reported>").to_string()
}

/// RULE, the creation half: the FIRST read a client polls a new stream with — sent with no
/// wait before it — reports the stream settled, whichever read it is, however the read
/// addresses the stream and whatever the stream's capacity mode and region.
#[tokio::test]
async fn the_first_read_after_a_create_reports_the_settled_stream() {
    for row in read_rows() {
        let emulator = Emulator::new();
        emulator
            .ok_in(row.case, row.region, "CreateStream", &row.create_body())
            .await;

        let answered = emulator
            .ok_in(row.case, row.region, row.operation, &row.read_body())
            .await;
        let status = reported_status(row.operation, row.name, &answered);
        assert_eq!(
            status, STREAM_ACTIVE,
            "case {:?}: the first {} after the create must report {STREAM_ACTIVE}, got \
             {status:?} in {answered}",
            row.case, row.operation
        );

        // The read reports the transition; it does not undo or re-arm it, so a later read
        // agrees with the first.
        let again = emulator
            .ok_in(row.case, row.region, row.operation, &row.read_body())
            .await;
        let status_again = reported_status(row.operation, row.name, &again);
        assert_eq!(
            status_again, STREAM_ACTIVE,
            "case {:?}: a later {} must agree with the first, got {status_again:?} in {again}",
            row.case, row.operation
        );
    }
}

/// RULE, the line the creation half stops at: a LISTING names a new stream straight away and
/// reports the status the clock holds for it, because which streams the listing names does not
/// change when a creation falls due — only a removal changes that, which is the half
/// [`the_first_read_after_a_delete_reports_the_stream_gone`] pins.
#[tokio::test]
async fn a_listing_names_a_new_stream_at_once_with_the_status_the_clock_holds() {
    let emulator = Emulator::new();
    let case = "a listing taken while the stream is still being created";
    let name = "polling-listed";
    emulator
        .ok(
            case,
            "CreateStream",
            &json!({ "StreamName": name, "ShardCount": 1 }),
        )
        .await;
    // The creation is held a century out, so what the listing reports is the status the clock
    // holds rather than one a settled transition left behind.
    hold_stream_in(&emulator, case, name, STREAM_CREATING);

    let listed = emulator.ok(case, "ListStreams", &json!({})).await;
    let names: Vec<&str> = listed["StreamNames"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    assert_eq!(
        names,
        vec![name],
        "case {case:?}: the listing names the stream the create stored, got {listed}"
    );
    let status = reported_status("ListStreams", name, &listed);
    assert_eq!(
        status, STREAM_CREATING,
        "case {case:?}: the listing reports the status the clock holds for the stream, got \
         {status:?} in {listed}"
    );
}

/// RULE, as the loop a client actually runs: a waiter that polls as fast as it can, with no
/// wait between probes, converges — and on its FIRST probe.
#[tokio::test]
async fn a_waiter_that_never_sleeps_converges_on_its_first_probe() {
    let emulator = Emulator::new();
    let case = "a no-sleep waiter for a new stream";
    let name = "polling-no-sleep-waiter";
    emulator
        .ok(
            case,
            "CreateStream",
            &json!({ "StreamName": name, "ShardCount": 1 }),
        )
        .await;

    let mut probes = 0usize;
    let mut last = Value::Null;
    while probes < PROBE_CAP {
        probes += 1;
        last = emulator
            .ok(
                case,
                "DescribeStreamSummary",
                &json!({ "StreamName": name }),
            )
            .await;
        if reported_status("DescribeStreamSummary", name, &last) == STREAM_ACTIVE {
            break;
        }
    }
    assert_eq!(
        probes, 1,
        "case {case:?}: the waiter must settle on its first probe, took {probes} with {last}"
    );
}

/// RULE, the removal half: the FIRST read a client polls a deleted stream with reports it
/// GONE — refused `ResourceNotFoundException` with this service's stream-not-found sentence —
/// and the region's listing names it no more while still naming every other stream.
#[tokio::test]
async fn the_first_read_after_a_delete_reports_the_stream_gone() {
    // (case, how the delete addresses the stream, the read the client then polls with)
    let rows: &[(&str, bool, &str)] = &[
        ("deleted by name, summarised", false, "DescribeStreamSummary"),
        ("deleted by ARN, summarised", true, "DescribeStreamSummary"),
        ("deleted by name, described", false, "DescribeStream"),
        ("deleted by ARN, listed", true, "ListStreams"),
    ];

    for (case, by_arn, operation) in rows {
        let emulator = Emulator::new();
        let name = "polling-deleted";
        let kept = "polling-kept";
        for stream in [name, kept] {
            emulator
                .ok(
                    case,
                    "CreateStream",
                    &json!({ "StreamName": stream, "ShardCount": 1 }),
                )
                .await;
        }
        // A delete is accepted for a stream this account holds; the ACTIVE it is waited for
        // here is a CONDITION, so the case looks for it rather than waiting a span out.
        poll_until_active(&emulator, case, name).await;

        let arn = stream_arn(REGION, name);
        let delete_body = if *by_arn {
            json!({ "StreamARN": arn })
        } else {
            json!({ "StreamName": name })
        };
        emulator.ok(case, "DeleteStream", &delete_body).await;

        if *operation == "ListStreams" {
            let listed = emulator.ok(case, "ListStreams", &json!({})).await;
            let names: Vec<&str> = listed["StreamNames"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .collect();
            assert_eq!(
                names,
                vec![kept],
                "case {case:?}: the first listing after the delete must name the removed \
                 stream no more and every other stream still, got {listed}"
            );
            continue;
        }

        let body = if *by_arn {
            json!({ "StreamARN": arn })
        } else {
            json!({ "StreamName": name })
        };
        let (status, response) = emulator.call(operation, &body).await;
        assert_eq!(
            (status, error_code(&response).as_str()),
            (400, "ResourceNotFoundException"),
            "case {case:?}: the first {operation} after the delete must refuse the stream as \
             one this account does not hold, got {status} with body {response}"
        );
        assert_eq!(
            error_message(&response),
            stream_not_found_message(if *by_arn { arn.as_str() } else { name }),
            "case {case:?}: expected the stream-not-found sentence this service states, got \
             {response}"
        );
    }
}

/// RULE, the half that keeps the status the clock's: a transition the store holds further out
/// than one span is reported AS IT STANDS rather than waited out, and the state errors that
/// status earns a caller are untouched.
#[tokio::test]
async fn a_transition_owed_beyond_one_span_is_reported_as_it_stands() {
    // (case, the status the stream is held in, the sentence the refused write names)
    let rows: &[(&str, &str)] = &[
        ("held inside its creation", STREAM_CREATING),
        ("held inside its removal", STREAM_DELETING),
    ];

    for (case, status) in rows {
        let emulator = Emulator::new();
        let name = "polling-held";
        emulator
            .ok(
                case,
                "CreateStream",
                &json!({ "StreamName": name, "ShardCount": 1 }),
            )
            .await;
        if *status == STREAM_DELETING {
            poll_until_active(&emulator, case, name).await;
            emulator
                .ok(case, "DeleteStream", &json!({ "StreamName": name }))
                .await;
        }
        hold_stream_in(&emulator, case, name, status);

        for operation in ["DescribeStreamSummary", "DescribeStream"] {
            let answered = emulator
                .ok(case, operation, &json!({ "StreamName": name }))
                .await;
            let reported = reported_status(operation, name, &answered);
            assert_eq!(
                &reported, status,
                "case {case:?}: {operation} must report the status the clock holds, got \
                 {reported:?} in {answered}"
            );
        }

        // The transient status still gates the caller: a write to the stream is refused for
        // it, naming the very status the reads above reported.
        let (http_status, response) = emulator
            .call(
                "PutRecord",
                &json!({ "StreamName": name, "PartitionKey": "pk", "Data": "aGVsbG8=" }),
            )
            .await;
        assert_eq!(
            http_status, 400,
            "case {case:?}: a write to a stream in {status} is refused, got {http_status} \
             with body {response}"
        );
        assert!(
            error_message(&response).contains(status),
            "case {case:?}: the refusal names the status the stream is in, got {response}"
        );
    }
}
