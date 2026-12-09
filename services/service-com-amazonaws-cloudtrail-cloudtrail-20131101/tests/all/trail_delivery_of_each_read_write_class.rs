// SPDX-License-Identifier: CC0-1.0

//! Which of another service's management calls a trail delivers, by the READ/WRITE class its
//! selectors name.
//!
//! RULE: `EventSelector$ReadWriteType` — "specify if you want your trail to log read-only
//! events, write-only events, or all" — states which class of the account's MANAGEMENT calls a
//! trail delivers, and it states it for the calls of EVERY service of the account: under
//! `WriteOnly` the writes are delivered into the trail's bucket and the reads are withheld,
//! under `ReadOnly` the reverse, and under `All` both. The class is the operation's own
//! semantics, which the delivered record carries as `readOnly`, so a reader of the bucket can
//! tell why a record is there.
//!
//! WHAT THIS ADDS to the delivery suites beside it (`trail_log_file_delivery`,
//! `trail_delivery_for_calls_of_every_region`, `trail_delivery_in_the_region_a_trail_is_homed_in`,
//! `one_trail_delivering_both_event_categories`): each of those leaves a trail with the selectors
//! a create gives it ("all read and write management events") or replaces them with ADVANCED
//! selectors; none narrows the basic selector's read/write class, so none states what a trail
//! configured the way a client controls audit noise and cost delivers. The rows here are that
//! narrowing — the three classes the member publishes — each judged over the SAME pair of calls
//! of another service: one that changes the account (`TagResource`) and one that only reports
//! (`ListTagsForResource`).
//!
//! The harness is the one [`crate::trail_delivery_for_calls_of_every_region`] publishes: three
//! services on one engine (CloudTrail holds the trail, Amazon Cognito Identity serves the calls,
//! and the object store is where the files land), a trail at the bucket's ROOT, and the delivered
//! files read back through Amazon S3's own API, inflated, and reduced to their records.

use serde_json::{json, Value};

use crate::trail_delivery_for_calls_of_every_region::{
    delivery_prefix, pool_arn, text, Emulator, COGNITO_EVENT_SOURCE, LEADER_REGION,
};

/// The pair of calls every row is judged over: the tagging write of an identity pool, and the
/// read of that pool's tags — one operation of each class, on one resource, in one service.
const WRITE_CALL: &str = "TagResource";
const READ_CALL: &str = "ListTagsForResource";

/// One row: the class the trail's selector names, and whether each call of the pair is delivered
/// under it.
struct Row {
    case: &'static str,
    /// The `ReadWriteType` the basic event selector states.
    read_write_type: &'static str,
    /// Whether the WRITE of the other service is delivered under it.
    write_delivered: bool,
    /// Whether the READ is.
    read_delivered: bool,
}

/// The basic event selector naming one read/write class of the account's management events, as
/// `EventSelector` carries it: the class, management events included, and no data resource.
fn management_selector(read_write_type: &str) -> Value {
    json!([{
        "ReadWriteType": read_write_type,
        "IncludeManagementEvents": true,
        "DataResources": [],
    }])
}

/// RULE: the class a trail's management selector names decides which of another service's calls
/// it delivers.
///
/// The rows are the three values `ReadWriteType` publishes, each on an emulator of its own so
/// what one row delivered is never read as another's.
#[tokio::test]
async fn the_read_write_class_a_selector_names_decides_which_calls_are_delivered() {
    let rows = [
        Row {
            case: "a selector naming the write class",
            read_write_type: "WriteOnly",
            write_delivered: true,
            read_delivered: false,
        },
        Row {
            case: "a selector naming the read class",
            read_write_type: "ReadOnly",
            write_delivered: false,
            read_delivered: true,
        },
        Row {
            case: "a selector naming both classes",
            read_write_type: "All",
            write_delivered: true,
            read_delivered: true,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let emulator = Emulator::new(LEADER_REGION);
        let bucket = format!("read-write-class-logs-{index}");
        let trail = format!("read-write-class-trail-{index}");
        emulator.log_bucket(case, &bucket).await;

        // The pool is created BEFORE the trail logs anything, so the only calls of the other
        // service the trail can deliver are the pair below.
        let pool_id = emulator
            .identity_pool(case, &format!("read-write-class-pool-{index}"))
            .await;
        emulator
            .cloudtrail(
                case,
                "CreateTrail",
                &json!({
                    "Name": &trail,
                    "S3BucketName": &bucket,
                    "IsMultiRegionTrail": false,
                    "IncludeGlobalServiceEvents": false,
                }),
            )
            .await;
        let put = emulator
            .cloudtrail(
                case,
                "PutEventSelectors",
                &json!({
                    "TrailName": &trail,
                    "EventSelectors": management_selector(row.read_write_type),
                }),
            )
            .await;
        assert_eq!(
            (
                put.pointer("/EventSelectors/0/ReadWriteType"),
                put.pointer("/EventSelectors/0/IncludeManagementEvents"),
            ),
            (Some(&json!(row.read_write_type)), Some(&json!(true))),
            "case {case:?}: PutEventSelectors must report the class it was given, got {put}"
        );
        emulator
            .cloudtrail(case, "StartLogging", &json!({"Name": &trail}))
            .await;

        // The pair, in the order a client makes them: the write, then the read of what it wrote.
        emulator
            .cognito(
                case,
                WRITE_CALL,
                &json!({
                    "ResourceArn": pool_arn(LEADER_REGION, &pool_id),
                    "Tags": {"audited": "read-write-class"},
                }),
            )
            .await;
        let read = emulator
            .cognito(
                case,
                READ_CALL,
                &json!({"ResourceArn": pool_arn(LEADER_REGION, &pool_id)}),
            )
            .await;
        assert_eq!(
            read.pointer("/Tags/audited"),
            Some(&json!("read-write-class")),
            "case {case:?}: the read must report the tag the write stored, got {read}"
        );

        let (_, records) = emulator
            .delivered(&bucket, &delivery_prefix(LEADER_REGION))
            .await;
        let names: Vec<(String, String, Option<bool>)> = records
            .iter()
            .map(|record| {
                (
                    text(record, "eventSource"),
                    text(record, "eventName"),
                    record.get("readOnly").and_then(Value::as_bool),
                )
            })
            .collect();
        for (operation, expected, read_only) in [
            (WRITE_CALL, row.write_delivered, false),
            (READ_CALL, row.read_delivered, true),
        ] {
            let delivered: Vec<&Value> = records
                .iter()
                .filter(|record| {
                    text(record, "eventName") == operation
                        && text(record, "eventSource") == COGNITO_EVENT_SOURCE
                })
                .collect();
            assert_eq!(
                !delivered.is_empty(),
                expected,
                "case {case:?}: expected {operation} delivered == {expected}, got the records \
                 {names:?}"
            );
            if let Some(record) = delivered.first() {
                assert_eq!(
                    record.get("readOnly"),
                    Some(&json!(read_only)),
                    "case {case:?}: expected {operation} recorded as readOnly == {read_only}, \
                     got {record}"
                );
            }
        }
    }
}
