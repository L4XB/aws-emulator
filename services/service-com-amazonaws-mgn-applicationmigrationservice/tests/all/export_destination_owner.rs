// SPDX-License-Identifier: CC0-1.0

//! The expected OWNER of the bucket an mgn export is written into, end to end over HTTP.
//!
//! RULE under test. The expected owner of the Amazon S3 destination an export task names is
//! RESOLVED when the export starts rather than echoed: the account the request named, or —
//! for a request naming none — the account the request is signed for. That one account is
//! stored with the task, so `s3BucketOwner` is reported by every read of it (the `StartExport`
//! answer and `ListExports` alike) as the twelve decimal digits the model's `AccountID`
//! carries (`@length` 12..12, `@pattern` `[0-9]{12,}`, from
//! `smithy_query(query="shape",shape="ExportTask")`), and that same account travels to the
//! object store as the expected bucket owner of the write — so a destination owned by another
//! account takes no export.
//!
//! The table below spans the class the rule generalises over: whether the request names an
//! owner at all, and — when it does — whether it names the account it is signed for or
//! another one. The recorded case (no `s3BucketOwner` member at all) is one row of it.
//!
//! Every assertion goes through the router's `dispatch`, so it drives the same restJson1
//! deserialize → handle → serialize path a client does, and the object store is MOUNTED beside
//! this service on one engine: whether the write landed is read back out of Amazon S3 itself.
//!
//! The harness is the one `inventory_import.rs` defines (`Imports`), this target's one
//! assembly of this service beside the object store.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::application_lifecycle::{EMULATOR_ACCOUNT, OTHER_ACCOUNT};
use crate::inventory_import::{Imports, BUCKET};

/// The `ExportStatus` values of an export that has not settled yet, from the model's
/// `ExportStatus` (`PENDING`, `STARTED`, `FAILED`, `SUCCEEDED`).
const RUNNING_STATUSES: &[&str] = &["PENDING", "STARTED"];

/// How long a settlement may take before these cases give up: generously more than the span
/// the emulator settles an export after, so a loaded host still passes.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// How long to wait between two looks at an export's status.
const POLL_INTERVAL: Duration = Duration::from_millis(100);

/// An emulator with this service and the object store mounted on one engine, the account
/// initialized and the destination bucket held.
async fn emulator() -> Imports {
    Imports::new().await
}

/// `StartExport` to `key` with `extra` merged in, asserting the modelled success status and
/// answering the task.
async fn started(emulator: &Imports, case: &str, key: &str, extra: Value) -> Value {
    let mut body = json!({"s3Bucket": BUCKET, "s3Key": key});
    if let Some(members) = extra.as_object() {
        for (name, value) in members {
            body[name] = value.clone();
        }
    }
    let (status, answer) = emulator.call("StartExport", &body).await;
    assert_eq!(
        status, 202,
        "case {case:?}: StartExport expected 202, got {status} with {answer:?}"
    );
    answer["exportTask"].clone()
}

/// The export `export_id` names, as `ListExports` reports it right now.
async fn listed(emulator: &Imports, case: &str, export_id: &str) -> Value {
    let (status, body) = emulator
        .call("ListExports", &json!({"filters": {"exportIDs": [export_id]}}))
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListExports expected 200, got {status} with {body:?}"
    );
    let items = body["items"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: ListExports answered no items: {body:?}"));
    assert_eq!(
        items.len(),
        1,
        "case {case:?}: the filtered listing reports exactly that export, got {items:?}"
    );
    items[0].clone()
}

/// The export `export_id` names once it has SETTLED, looked at again until its status is no
/// longer a running one or a generous deadline passes.
async fn settled(emulator: &Imports, case: &str, export_id: &str) -> Value {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let task = listed(emulator, case, export_id).await;
        let status = task["status"].as_str().unwrap_or_default().to_string();
        if !RUNNING_STATUSES.contains(&status.as_str()) {
            return task;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the export never settled, last seen {task:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// `@length` 12..12 and `@pattern` `[0-9]{12,}` — the model's `AccountID`, which
/// `ExportTask.s3BucketOwner` targets.
fn is_account_id(value: &str) -> bool {
    value.len() == 12 && value.bytes().all(|byte| byte.is_ascii_digit())
}

/// One row of the class: what the request names as the destination's expected owner, which
/// account the task must then report, and whether the object store takes the write.
struct Destination {
    /// The members merged into the `StartExport` request.
    request: Value,
    /// The account the task must report as `s3BucketOwner`.
    owner: &'static str,
    /// Whether the export's sheet reaches the destination: the write carries the resolved
    /// owner, and the store takes it only for the account that owns the bucket.
    stored: bool,
    /// The key this row exports to, so each row's object is its own.
    key: &'static str,
}

/// Whether the request names an owner at all, and — when it does — whether it names the
/// account it is signed for or another one.
fn destinations() -> Vec<(&'static str, Destination)> {
    vec![
        (
            "a request naming no owner at all",
            Destination {
                request: json!({}),
                owner: EMULATOR_ACCOUNT,
                stored: true,
                key: "exports/unnamed-owner.csv",
            },
        ),
        (
            "a request naming the account it is signed for",
            Destination {
                request: json!({"s3BucketOwner": EMULATOR_ACCOUNT}),
                owner: EMULATOR_ACCOUNT,
                stored: true,
                key: "exports/own-owner.csv",
            },
        ),
        (
            "a request naming another account",
            Destination {
                request: json!({"s3BucketOwner": OTHER_ACCOUNT}),
                owner: OTHER_ACCOUNT,
                stored: false,
                key: "exports/foreign-owner.csv",
            },
        ),
    ]
}

/// Every read of an export task reports the owner the export resolved, and the write carries
/// that same account to the object store.
#[tokio::test]
async fn an_export_reports_and_writes_under_the_owner_it_resolved() {
    let emulator = emulator().await;

    for (case, expected) in destinations() {
        let task = started(&emulator, case, expected.key, expected.request.clone()).await;
        let export_id = task["exportID"].as_str().unwrap_or_default().to_string();
        let reported = task["s3BucketOwner"].as_str().unwrap_or_else(|| {
            panic!("case {case:?}: the task must report an s3BucketOwner, got {task:?}")
        });
        assert!(
            is_account_id(reported),
            "case {case:?}: expected a 12-digit AccountID, got {reported:?} in {task:?}"
        );
        assert_eq!(
            reported, expected.owner,
            "case {case:?}: expected the owner {:?}, got {reported:?} in {task:?}",
            expected.owner
        );

        // The listing reads the same stored record, so it reports the same owner.
        let from_listing = listed(&emulator, case, &export_id).await;
        assert_eq!(
            from_listing["s3BucketOwner"].as_str(),
            Some(expected.owner),
            "case {case:?}: the listed task reports the same owner, got {from_listing:?}"
        );

        // And the owner it resolved is what the write was made under: the store takes the
        // sheet only for the account that owns the bucket.
        let settled_task = settled(&emulator, case, &export_id).await;
        let status = settled_task["status"].as_str().unwrap_or_default();
        assert_eq!(
            status,
            if expected.stored { "SUCCEEDED" } else { "FAILED" },
            "case {case:?}: expected the export to settle {}, got {settled_task:?}",
            if expected.stored { "SUCCEEDED" } else { "FAILED" }
        );
        assert_eq!(
            settled_task["s3BucketOwner"].as_str(),
            Some(expected.owner),
            "case {case:?}: a settled export still reports the owner it resolved, got \
             {settled_task:?}"
        );
        let (served, body) = emulator.object(expected.key).await;
        assert_eq!(
            served,
            if expected.stored { 200 } else { 404 },
            "case {case:?}: expected the destination object {}, got {served} with {body:?}",
            if expected.stored {
                "to be served"
            } else {
                "to be absent"
            }
        );
    }
}

/// The stored record carries the resolved owner, so what the reads report is state rather
/// than a value one of them computed.
#[tokio::test]
async fn the_stored_export_carries_the_resolved_owner() {
    let emulator = emulator().await;

    for (case, expected) in destinations() {
        let task = started(&emulator, case, expected.key, expected.request.clone()).await;
        let export_id = task["exportID"].as_str().unwrap_or_default().to_string();
        let state = emulator.store();
        let store = state.lock();
        let stored = store
            .export_of(EMULATOR_ACCOUNT, &export_id)
            .unwrap_or_else(|| panic!("case {case:?}: {export_id} must be a stored export"));
        assert_eq!(
            stored.s3_bucket_owner, expected.owner,
            "case {case:?}: expected the stored owner {:?}, got {:?}",
            expected.owner, stored.s3_bucket_owner
        );
    }
}
