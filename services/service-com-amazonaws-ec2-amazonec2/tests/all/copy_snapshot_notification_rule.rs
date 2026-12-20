// SPDX-License-Identifier: CC0-1.0

//! What reaches a rule NARROWED to the action a snapshot's outcome belongs to.
//!
//! THE RULE: the outcome Amazon EBS publishes for a snapshot names, in the event `detail`'s
//! `event` member, the ACTION that snapshot came from — so a rule whose pattern narrows on that
//! member is delivered every outcome of that action, whichever outcome it is, and no outcome of
//! another action. A copy therefore reaches a rule written for `copySnapshot` both when it holds
//! its source's data (`succeeded`, with no cause) and when its source could not be resolved at
//! all (`failed`, with the reason) — EC2 accepts that call and settles it afterwards — while the
//! outcomes of the creates that made those sources, carrying their own action's token, do not.
//! So a client that drives a replication or backup pipeline off a narrowly filtered rule learns
//! asynchronously whether a copy succeeded or failed instead of polling `DescribeSnapshots`.
//!
//! The rows span what the rule generalises over: what became of the SOURCE a copy was asked for
//! (a snapshot the account still holds, and one it created and deleted) and therefore the
//! outcome the copy reaches (`completed`/`succeeded` with an empty cause, and `error`/`failed`
//! with the sentence naming the missing source). Every event is read off the queue a real rule
//! on the real default bus delivered it to, and every copy is read back through
//! `DescribeSnapshots`, so the event and the API are held to the same answer.
//!
//! The wiring — Amazon EC2, EventBridge and Amazon SQS on one engine, the queue and its policy,
//! the drain and the poll for a snapshot settling — is the one the snapshot outcomes beside this
//! are watched through ([`super::snapshot_notifications`]); only the rule's PATTERN differs,
//! which is what this suite is about.
//!
//! The deleted source is held to being gone for GOOD before it is copied from: this account
//! holds no Recycle Bin retention rule, and an account holding none retains nothing, so the
//! delete is permanent — the bin reports nothing and the restore has nothing to give back. That
//! is what makes the failing row a copy of a source that is really not there rather than one
//! waiting in a bin.

use std::time::Instant;

use serde_json::{json, Value};

use super::ec2_query::{call, element, elements, error_code};
use super::snapshot_notifications::{
    DELIVERY_BUDGET, POLL_INTERVAL, REGION, create_volume, drain, ec2_ok, emulator, events_ok,
    names_snapshot, p, queue, settled_state, snapshot_arn,
};

/// The `source`, `detail-type` and `detail.event` the outcome of a COPY is published under,
/// spelled out here rather than imported, so a wrong constant in the implementation cannot make
/// a test pass.
const EC2_EVENT_SOURCE: &str = "aws.ec2";
const SNAPSHOT_NOTIFICATION: &str = "EBS Snapshot Notification";
const COPY_SNAPSHOT_EVENT: &str = "copySnapshot";

/// The `state` each outcome settles in and the `result` it reports, spelled out for the same
/// reason.
const COMPLETED: &str = "completed";
const ERROR: &str = "error";
const SUCCEEDED: &str = "succeeded";
const FAILED: &str = "failed";

/// The sentence a copy whose source could not be resolved reports as the `cause` of its failure,
/// in AWS's own words: it names neither the id nor the Region.
const MISSING_SOURCE_CAUSE: &str = "Source snapshot is not found";

/// The refusal `DescribeSnapshots` answers for a snapshot the account no longer holds, which is
/// what proves a deleted source really is gone before a copy of it is asked for.
const SNAPSHOT_NOT_FOUND_CODE: &str = "InvalidSnapshot.NotFound";

/// The refusal `RestoreSnapshotFromRecycleBin` answers for a snapshot the bin holds no entry
/// for: an account holding NO Recycle Bin retention rule retains nothing, so a delete under
/// one is permanent and there is nothing to give back.
const SNAPSHOT_ID_MALFORMED_CODE: &str = "InvalidSnapshotID.Malformed";

/// The name the rule and the queue of this suite carry.
const WATCHER: &str = "ebs-copy-snapshot-events";

/// One snapshot of `volume_id`, waited out until it has settled, answering its id: a source is a
/// snapshot that finished being one, whether the copy below finds it or not.
async fn settled_snapshot(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    volume_id: &str,
) -> String {
    let body = ec2_ok(
        router,
        case,
        "CreateSnapshot",
        &vec![p("VolumeId", volume_id.to_string())],
    )
    .await;
    let snapshot_id = element(&body, "snapshotId")
        .unwrap_or_else(|| panic!("case {case:?}: CreateSnapshot reports its snapshot, got {body}"));
    let state = settled_state(router, case, &snapshot_id).await;
    assert_eq!(
        state, COMPLETED,
        "case {case:?}: a snapshot of a volume of the account completes, got {state:?}"
    );
    snapshot_id
}

/// THE RULE over the outcomes a copy can reach, read off a rule narrowed to `copySnapshot`.
#[tokio::test]
async fn a_rule_narrowed_to_the_copy_action_is_delivered_every_copy_outcome() {
    let case = "a rule narrowed to the copy action";
    let router = emulator();

    // The rule under test: the same source and detail-type every snapshot notification carries,
    // narrowed to the ONE action this suite is about.
    let (url, queue_arn) = queue(&router, case, WATCHER).await;
    events_ok(
        &router,
        case,
        "PutRule",
        json!({
            "Name": WATCHER,
            "State": "ENABLED",
            "EventPattern": json!({
                "source": [EC2_EVENT_SOURCE],
                "detail-type": [SNAPSHOT_NOTIFICATION],
                "detail": { "event": [COPY_SNAPSHOT_EVENT] },
            })
            .to_string(),
        }),
    )
    .await;
    events_ok(
        &router,
        case,
        "PutTargets",
        json!({ "Rule": WATCHER, "Targets": [{ "Id": "t1", "Arn": queue_arn }] }),
    )
    .await;

    // The two sources: one the account still holds, and one it created and deleted — each a
    // snapshot that settled, so what the copies below meet is what the store says they meet.
    let (volume_id, _) = create_volume(&router, case, 4).await;
    let held = settled_snapshot(&router, "a copy of a source the account holds", &volume_id).await;
    let deleted =
        settled_snapshot(&router, "a copy of a source the account deleted", &volume_id).await;
    ec2_ok(
        &router,
        case,
        "DeleteSnapshot",
        &vec![p("SnapshotId", deleted.clone())],
    )
    .await;
    let (status, body) = call(
        &router,
        REGION,
        "DescribeSnapshots",
        &[p("SnapshotId.1", deleted.clone())],
    )
    .await;
    assert_eq!(
        status, 400,
        "case {case:?}: the deleted source no longer resolves, got {status} with {body}"
    );
    let code = error_code(&body);
    assert_eq!(
        code, SNAPSHOT_NOT_FOUND_CODE,
        "case {case:?}: expected {SNAPSHOT_NOT_FOUND_CODE}, got {code:?} with {body}"
    );

    // And it is gone for good rather than retained: this account holds no Recycle Bin
    // retention rule, so the bin holds nothing and the restore has nothing to give back —
    // which is what makes the copy below a copy of a source that is really not there.
    let listed = ec2_ok(&router, case, "ListSnapshotsInRecycleBin", &vec![]).await;
    let binned = elements(&listed, "snapshotId");
    assert!(
        binned.is_empty(),
        "case {case:?}: an account holding no retention rule retains nothing, got {binned:?} in \
         {listed}"
    );
    let (status, body) = call(
        &router,
        REGION,
        "RestoreSnapshotFromRecycleBin",
        &[p("SnapshotId", deleted.clone())],
    )
    .await;
    assert_eq!(
        status, 400,
        "case {case:?}: a permanently deleted snapshot is unrestorable, got {status} with {body}"
    );
    let code = error_code(&body);
    assert_eq!(
        code, SNAPSHOT_ID_MALFORMED_CODE,
        "case {case:?}: expected {SNAPSHOT_ID_MALFORMED_CODE}, got {code:?} with {body}"
    );

    // Both copies are ACCEPTED — the one whose source is gone as much as the one whose source is
    // there — and each is expected to publish the outcome the store settles it in.
    struct Row {
        case: &'static str,
        copy_id: String,
        source_arn: String,
        state: &'static str,
        result: &'static str,
        cause: &'static str,
    }
    let mut rows: Vec<Row> = Vec::new();
    for (row_case, source_id, state, result, cause) in [
        (
            "a copy of a source the account holds",
            held.clone(),
            COMPLETED,
            SUCCEEDED,
            "",
        ),
        (
            "a copy of a source the account deleted",
            deleted.clone(),
            ERROR,
            FAILED,
            MISSING_SOURCE_CAUSE,
        ),
    ] {
        let body = ec2_ok(
            &router,
            row_case,
            "CopySnapshot",
            &vec![
                p("SourceSnapshotId", source_id.clone()),
                p("SourceRegion", REGION),
            ],
        )
        .await;
        let copy_id = element(&body, "snapshotId").unwrap_or_else(|| {
            panic!("case {row_case:?}: CopySnapshot is accepted and reports its copy, got {body}")
        });
        rows.push(Row {
            case: row_case,
            copy_id,
            source_arn: snapshot_arn(REGION, &source_id),
            state,
            result,
            cause,
        });
    }

    // Every event the rule delivers, looked for until both copies' outcomes are among them
    // rather than waited out, so the answer is the one the service published however fast the
    // host runs.
    let deadline = Instant::now() + DELIVERY_BUDGET;
    let mut delivered: Vec<Value> = Vec::new();
    loop {
        delivered.extend(drain(&router, case, &url).await);
        let all_arrived = rows.iter().all(|row| {
            delivered
                .iter()
                .any(|event| names_snapshot(event, &snapshot_arn(REGION, &row.copy_id)))
        });
        if all_arrived {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: an outcome must be delivered for every copy, got {delivered:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }

    for row in &rows {
        let row_case = row.case;
        let arn = snapshot_arn(REGION, &row.copy_id);
        let mine: Vec<&Value> = delivered
            .iter()
            .filter(|event| names_snapshot(event, &arn))
            .collect();
        assert_eq!(
            mine.len(),
            1,
            "case {row_case:?}: exactly one outcome is published for {arn}, got {mine:?}"
        );
        let event = mine[0];
        assert_eq!(
            event["source"].as_str(),
            Some(EC2_EVENT_SOURCE),
            "case {row_case:?}: expected the source {EC2_EVENT_SOURCE}, got {event}"
        );
        assert_eq!(
            event["detail-type"].as_str(),
            Some(SNAPSHOT_NOTIFICATION),
            "case {row_case:?}: expected the detail-type {SNAPSHOT_NOTIFICATION}, got {event}"
        );
        let detail = &event["detail"];
        for (member, expected) in [
            ("event", COPY_SNAPSHOT_EVENT),
            ("state", row.state),
            ("result", row.result),
            ("cause", row.cause),
            ("snapshot_id", arn.as_str()),
            ("source", row.source_arn.as_str()),
        ] {
            let actual = detail[member].as_str();
            assert_eq!(
                actual,
                Some(expected),
                "case {row_case:?}: expected the detail {member} {expected:?}, got {actual:?} in \
                 {event}"
            );
        }

        // The event and the API agree: the state the outcome reported is the state a later read
        // of the copy reports, so nothing is published that the service does not stand by.
        let read_back = settled_state(&router, row_case, &row.copy_id).await;
        assert_eq!(
            read_back, row.state,
            "case {row_case:?}: DescribeSnapshots must report {:?} for {}, got {read_back:?}",
            row.state, row.copy_id
        );
    }

    // And nothing else: the creates that made the two sources settled before either copy was
    // asked for, so their own outcomes were published first — and carry their own action's
    // token, which this rule does not name, so the narrowed rule holds them back.
    for event in &delivered {
        let published_event = event["detail"]["event"].as_str();
        assert_eq!(
            published_event,
            Some(COPY_SNAPSHOT_EVENT),
            "case {case:?}: a rule narrowed to {COPY_SNAPSHOT_EVENT} is delivered no other \
             action's outcome, got {published_event:?} in {event}"
        );
    }
    assert_eq!(
        delivered.len(),
        rows.len(),
        "case {case:?}: one outcome per copy reaches the rule and nothing else does, got \
         {delivered:?}"
    );
}
