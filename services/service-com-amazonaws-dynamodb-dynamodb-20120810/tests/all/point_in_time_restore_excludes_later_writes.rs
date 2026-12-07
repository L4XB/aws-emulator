// SPDX-License-Identifier: CC0-1.0

//! What a point-in-time restore carries, and what it must leave behind.
//!
//! The rule pinned here:
//!
//! > a table restored to a point in time holds the source table's data as it stood AT that
//! > instant: every write the source took after it — an item added, an item overwritten, an
//! > item deleted — is absent from the restored table, and the state the restore reproduces
//! > is the one a reader of the source would have seen at that instant. "When you restore
//! > using point in time recovery, DynamoDB restores your table data to the state based on
//! > the selected date and time" (the `RestoreTableToPointInTime` doc), which is what makes
//! > the feature a recovery from a bad write rather than a copy of it.
//!
//! A restore that names no instant at all asks for the newest point the window offers
//! (`UseLatestRestorableTime`), and that one DOES carry the writes made before that point —
//! the control that shows the exclusion above is about the instant asked for and not about
//! the restore dropping writes.
//!
//! Rules are asserted over a SET of inputs: the KIND of write the source took after the
//! instant (a new item, an overwrite of an item that was already there, and a delete of one),
//! and how many of them. Every request goes over the wire through the same
//! `MultiServiceRouter` the emulator's front doors use, and every wait is a bounded poll for
//! the condition it waits on.

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{describe_when_active, emulator, ok, POLL_INTERVAL};

/// How long a poll for the restorable window to reach an instant may take before the suite
/// calls it a hang: generous, since what the bound is for is that the wait ENDS.
const WINDOW_DEADLINE: Duration = Duration::from_secs(30);

/// The epoch seconds of `at`, which is how a timestamp travels on this wire.
fn epoch_seconds(at: SystemTime) -> f64 {
    at.duration_since(UNIX_EPOCH)
        .expect("an instant after the epoch")
        .as_secs_f64()
}

/// Create a source table with point-in-time recovery enabled, and answer once both the
/// table and the setting are in force.
async fn recoverable_source(router: &MultiServiceRouter, case: &str, table: &str) {
    ok(
        router,
        "CreateTable",
        json!({
            "TableName": table,
            "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
            "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}],
            "BillingMode": "PAY_PER_REQUEST",
        }),
    )
    .await;
    describe_when_active(router, case, table).await;
    ok(
        router,
        "UpdateContinuousBackups",
        json!({
            "TableName": table,
            "PointInTimeRecoverySpecification": {"PointInTimeRecoveryEnabled": true},
        }),
    )
    .await;
}

/// Poll `DescribeContinuousBackups` until the restorable window of `table` reaches `point`,
/// and answer the window it reported then.
///
/// "LatestRestorableDateTime" trails the present, so a client that wants to restore to an
/// instant waits for the window to cover it — which is the wait this suite does rather than
/// sleeping a span of its own.
async fn window_covering(
    router: &MultiServiceRouter,
    case: &str,
    table: &str,
    point: f64,
) -> Value {
    let started = Instant::now();
    let mut last = Value::Null;
    while started.elapsed() < WINDOW_DEADLINE {
        let described = ok(
            router,
            "DescribeContinuousBackups",
            json!({"TableName": table}),
        )
        .await;
        let recovery =
            described["ContinuousBackupsDescription"]["PointInTimeRecoveryDescription"].clone();
        let earliest = recovery["EarliestRestorableDateTime"]
            .as_f64()
            .unwrap_or(f64::MAX);
        let latest = recovery["LatestRestorableDateTime"].as_f64().unwrap_or(0.0);
        if earliest <= point && latest >= point {
            return recovery;
        }
        last = described;
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    panic!(
        "case {case:?}: the restorable window of {table} never covered {point} within \
         {WINDOW_DEADLINE:?}, last {last}"
    )
}

/// Read the clock, then poll until the restorable window of `table` covers that instant,
/// and answer the instant.
///
/// Two things at once, both of which a client does: it names an instant it wants to restore
/// to and waits for the window to reach it. Because the wait is for the window rather than
/// for a span of this suite's choosing, it also SEPARATES what was written before the
/// instant from what is written after it — and a restorable instant is stated to the second
/// ("DynamoDB restores your table data to the state based on the selected date and time
/// (day:hour:minute:second)"), so a row whose writes straddled one tick of the wire's own
/// precision would be asserting about a point it never fixed.
async fn covered_moment(router: &MultiServiceRouter, case: &str, table: &str) -> f64 {
    let at = epoch_seconds(SystemTime::now());
    window_covering(router, case, table, at).await;
    at
}

/// Every item a table holds, keyed by its `pk`, read through a `Scan` of it.
async fn scanned(router: &MultiServiceRouter, table: &str) -> Vec<(String, String)> {
    let answered = ok(router, "Scan", json!({"TableName": table, "ConsistentRead": true})).await;
    let mut held: Vec<(String, String)> = answered["Items"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|item| {
            (
                item["pk"]["S"].as_str().unwrap_or("<no pk>").to_string(),
                item["val"]["S"].as_str().unwrap_or("<no val>").to_string(),
            )
        })
        .collect();
    held.sort();
    held
}

/// Put one item with the value `val` at `pk`.
async fn put(router: &MultiServiceRouter, table: &str, pk: &str, val: &str) {
    ok(
        router,
        "PutItem",
        json!({
            "TableName": table,
            "Item": {"pk": {"S": pk}, "val": {"S": val}},
        }),
    )
    .await;
}

/// Which write the source takes AFTER the instant the restore names.
#[derive(Debug, Clone, Copy)]
enum After {
    /// A new item, which the restored table must not hold.
    Added,
    /// An overwrite of an item that was already there, which the restored table must hold at
    /// its earlier value.
    Overwritten,
    /// A delete of an item that was already there, which the restored table must still hold.
    Deleted,
    /// Several writes of every kind at once.
    AllOfThem,
}

#[tokio::test]
async fn a_restore_to_a_point_in_time_excludes_every_write_the_source_took_after_it() {
    for (position, after) in [
        After::Added,
        After::Overwritten,
        After::Deleted,
        After::AllOfThem,
    ]
    .into_iter()
    .enumerate()
    {
        let case = format!("a source that took {after:?} after the restore point");
        let router = emulator();
        let source = format!("PitrSource{position}");
        let target = format!("PitrRestored{position}");
        recoverable_source(&router, &case, &source).await;

        // The state the restore must reproduce.
        put(&router, &source, "item-a", "as-of-the-point").await;
        put(&router, &source, "item-kept", "as-of-the-point").await;
        // The instant the restore names, fixed clear of those writes and of the ones below
        // ([`covered_moment`]).
        covered_moment(&router, &case, &source).await;
        let as_of = covered_moment(&router, &case, &source).await;
        let expected: Vec<(String, String)> = vec![
            ("item-a".to_string(), "as-of-the-point".to_string()),
            ("item-kept".to_string(), "as-of-the-point".to_string()),
        ];

        // ...and the writes it must leave behind.
        match after {
            After::Added => put(&router, &source, "item-b", "after-the-point").await,
            After::Overwritten => put(&router, &source, "item-a", "after-the-point").await,
            After::Deleted => {
                ok(
                    &router,
                    "DeleteItem",
                    json!({"TableName": &source, "Key": {"pk": {"S": "item-kept"}}}),
                )
                .await;
            }
            After::AllOfThem => {
                put(&router, &source, "item-b", "after-the-point").await;
                put(&router, &source, "item-c", "after-the-point").await;
                put(&router, &source, "item-a", "after-the-point").await;
                ok(
                    &router,
                    "DeleteItem",
                    json!({"TableName": &source, "Key": {"pk": {"S": "item-kept"}}}),
                )
                .await;
            }
        }

        // The window has to cover the instant before it can be named, which
        // [`covered_moment`] has already waited for.
        let restored = ok(
            &router,
            "RestoreTableToPointInTime",
            json!({
                "SourceTableName": &source,
                "TargetTableName": &target,
                "RestoreDateTime": as_of,
            }),
        )
        .await;
        assert_eq!(
            restored["TableDescription"]["RestoreSummary"]["RestoreInProgress"],
            json!(true),
            "case {case}: the restore reports itself in flight, got {restored}"
        );
        describe_when_active(&router, &case, &target).await;

        let held = scanned(&router, &target).await;
        assert_eq!(
            held, expected,
            "case {case}: the restored table must hold the source's state as of the instant \
             asked for, got {held:?}"
        );

        // The SOURCE is untouched by the restore: it still holds everything it took after
        // the instant.
        let source_now = scanned(&router, &source).await;
        assert!(
            source_now.iter().all(|(_, value)| value == "as-of-the-point"
                || value == "after-the-point"),
            "case {case}: the restore must leave the source as it was, got {source_now:?}"
        );
    }
}

#[tokio::test]
async fn a_restore_to_the_latest_restorable_point_carries_the_writes_before_it() {
    // The control for the exclusions above: the same source, restored to the newest point
    // the window offers rather than to an earlier one, carries the writes that landed before
    // that point — so what the rule above is about is the instant asked for and not the
    // restore dropping data.
    let case = "a restore to the latest restorable time";
    let router = emulator();
    let source = "PitrLatestSource";
    let target = "PitrLatestRestored";
    recoverable_source(&router, case, source).await;
    put(&router, source, "item-a", "first").await;
    put(&router, source, "item-b", "second").await;

    // The newest restorable point trails the present, so the control waits for the window to
    // reach past both writes before asking for it.
    covered_moment(&router, case, source).await;
    ok(
        &router,
        "RestoreTableToPointInTime",
        json!({
            "SourceTableName": source,
            "TargetTableName": target,
            "UseLatestRestorableTime": true,
        }),
    )
    .await;
    describe_when_active(&router, case, target).await;

    let held = scanned(&router, target).await;
    assert_eq!(
        held,
        vec![
            ("item-a".to_string(), "first".to_string()),
            ("item-b".to_string(), "second".to_string()),
        ],
        "case {case}: the latest restorable point carries every write before it, got {held:?}"
    );
}
