// SPDX-License-Identifier: CC0-1.0

//! POINT-IN-TIME RECOVERY: the window a cluster's recovery period opens, the
//! deleted cluster that window keeps readable, and the cluster created FROM
//! another cluster's data at a point in time.
//!
//! RULE: a cluster holds a recovery period — the one the request named, the source
//! cluster's for a create from a source that names none, and none otherwise — and
//! that one number decides what every read reports about recovery: the window
//! reaches a period back from where it ends and never past the cluster's creation,
//! a deleted cluster is reported, and can be created FROM, until its deletion time
//! plus that period, and a cluster opted out of recovery (a period of 0) has no
//! window at all. A create that names a `source` is served when the cluster it
//! names is one this service holds — live, or deleted with its window still open —
//! and refused with `ResourceNotFoundException` (404) when it is not; the cluster
//! it creates carries the source's data, reports the source's ARN, and is left in
//! `FAILED` with the modelled reason code when the point in time it asked for is
//! outside the source's window.
//!
//! The tables span the class rather than one case: every recovery period on the
//! published bounds and past them, both spellings a point in time arrives in, both
//! forms a source cluster is named by, and every way a source can fail to resolve.
//! Everything is driven over the wire through the `Dsql` harness in
//! `tests/all/harness.rs`; the DATA of a cluster is read through the engine its own
//! endpoint serves, which is the store's own handle on it.

use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use service_com_amazonaws_dsql_dsql::state::cluster_restore::ClusterDatabase;
use service_com_amazonaws_dsql_dsql::state::{
    ComAmazonawsDsqlDsqlState, RECOVERY_DAY, STATUS_ACTIVE, STATUS_DELETED, STATUS_FAILED,
    STATUS_REASON_SOURCE_TIME_OUT_OF_RANGE,
};
use service_common::sql_wire_planes::sql_engine::EngineView;

use crate::harness::{expected_arn, Answer, Dsql};

/// The region every case of this suite is served at.
const REGION: &str = "us-east-1";

/// How long a case waits for a status the clock owes before giving up. Generous:
/// it bounds a wait for a condition, not the span the emulator settles in.
const DEADLINE: Duration = Duration::from_secs(30);

/// How often a case looks again while waiting for such a status.
const LOOK_AGAIN_AFTER: Duration = Duration::from_millis(20);

/// RULE: `recoveryDetails` reports the period the cluster holds, and the window
/// that period opens — which is no window at all for a cluster opted out of
/// point-in-time recovery.
#[tokio::test]
async fn recovery_details_report_the_window_the_period_opens() {
    let dsql = Dsql::new();

    // The published range of `recoveryPeriodInDays` (`@range(min: 0, max: 35)`,
    // `smithy_query(query="shape", shape="RecoveryPeriodInDays")`): both bounds,
    // one value between them, and the member left out, which "defaults to 0".
    let cases: [(&str, Option<i64>, i64); 5] = [
        ("the member left out", None, 0),
        ("the lower bound", Some(0), 0),
        ("one day", Some(1), 1),
        ("a week", Some(7), 7),
        ("the upper bound", Some(35), 35),
    ];
    for (case, requested, expected) in cases {
        let mut body = json!({"deletionProtectionEnabled": false});
        if let Some(days) = requested {
            body["recoveryPeriodInDays"] = json!(days);
        }
        let created = dsql.create(body).await;
        assert_eq!(
            created.status, 200,
            "case {case}: CreateCluster must be served, got {} {:?}",
            created.status, created.body
        );
        let identifier = created.str("identifier");
        let creation_time = number(&created, "creationTime");

        for (reader, answer) in [
            ("CreateCluster", &created),
            (
                "GetCluster",
                &waited_for(&dsql, &identifier, STATUS_ACTIVE).await,
            ),
        ] {
            let details = answer.get("recoveryDetails");
            assert_eq!(
                details.get("recoveryPeriodInDays").and_then(Value::as_i64),
                Some(expected),
                "case {case} through {reader}: expected a period of {expected}, got {details:?}"
            );
            let earliest = details
                .get("earliestRecoverableTime")
                .and_then(Value::as_f64);
            if expected == 0 {
                assert!(
                    earliest.is_none(),
                    "case {case} through {reader}: a cluster opted out of recovery has no \
                     earliest point, got {earliest:?}"
                );
            } else {
                // The window of a cluster created just now reaches back exactly to
                // its creation: there is no earlier point of it to recover to.
                let earliest = earliest.unwrap_or_else(|| {
                    panic!("case {case} through {reader}: expected an earliest point, got {details:?}")
                });
                assert!(
                    (earliest - creation_time).abs() < 1.0,
                    "case {case} through {reader}: expected the window to reach back to the \
                     creation at {creation_time}, got {earliest}"
                );
            }
            assert!(
                details.get("recoverableUntil").is_none(),
                "case {case} through {reader}: a live cluster's window is not closing, \
                 got {details:?}"
            );
        }

        // The members that belong to a cluster created from a source: this one was
        // created empty, so a read reports none of them.
        let read = dsql.get(&identifier).await;
        for member in ["source", "creationProgressPercent", "statusReason"] {
            assert!(
                read.get(member).is_null(),
                "case {case}: a cluster created empty reports no {member}, got {:?}",
                read.get(member)
            );
        }
    }
}

/// RULE: `UpdateCluster` rewrites the recovery period when it names one and leaves
/// it alone when it omits it, and every read reports the window the period it holds
/// now opens.
#[tokio::test]
async fn an_update_rewrites_the_recovery_period_only_when_it_names_one() {
    let dsql = Dsql::new();
    let created = dsql
        .create(json!({"deletionProtectionEnabled": false, "recoveryPeriodInDays": 7}))
        .await;
    assert_eq!(
        created.status, 200,
        "CreateCluster must be served, got {} {:?}",
        created.status, created.body
    );
    let identifier = created.str("identifier");
    waited_for(&dsql, &identifier, STATUS_ACTIVE).await;

    // Each row is applied in order to the one cluster: what the request carries,
    // and the period the cluster holds afterwards.
    let cases: [(&str, Value, i64); 5] = [
        ("opting out of recovery", json!({"recoveryPeriodInDays": 0}), 0),
        (
            "a request that names no period",
            json!({"deletionProtectionEnabled": false}),
            0,
        ),
        ("the upper bound", json!({"recoveryPeriodInDays": 35}), 35),
        ("one day", json!({"recoveryPeriodInDays": 1}), 1),
        (
            "another request that names no period",
            json!({"deletionProtectionEnabled": false}),
            1,
        ),
    ];
    for (case, body, expected) in cases {
        let updated = dsql.update(&identifier, body.clone()).await;
        assert_eq!(
            updated.status, 200,
            "case {case}: UpdateCluster must be served, got {} {:?}",
            updated.status, updated.body
        );
        let read = waited_for(&dsql, &identifier, STATUS_ACTIVE).await;
        let details = read.get("recoveryDetails");
        assert_eq!(
            details.get("recoveryPeriodInDays").and_then(Value::as_i64),
            Some(expected),
            "case {case}: expected a period of {expected} afterwards, got {details:?}"
        );
        assert_eq!(
            details.get("earliestRecoverableTime").is_some(),
            expected > 0,
            "case {case}: the window exists exactly when the period is not 0, got {details:?}"
        );
    }
}

/// RULE: a deleted cluster is reported — with its deletion time, the instant its
/// window closes and no endpoint — to a read that asks for one with
/// `include-deleted`, and only while that window is open; every other read answers
/// as it does for a cluster that was never there.
#[tokio::test]
async fn a_deleted_cluster_is_reported_while_its_recovery_window_is_open() {
    let dsql = Dsql::new();

    // (the period the cluster held, whether its window is still open once it is
    // deleted). A period of 0 opts the cluster out of recovery, so its deletion
    // closes the window at once.
    let cases: [(&str, i64, bool); 3] = [
        ("a cluster opted out of recovery", 0, false),
        ("a cluster holding one day", 1, true),
        ("a cluster holding the upper bound", 35, true),
    ];
    for (case, period, recoverable) in cases {
        let created = dsql
            .create(json!({"deletionProtectionEnabled": false, "recoveryPeriodInDays": period}))
            .await;
        let identifier = created.str("identifier");
        waited_for(&dsql, &identifier, STATUS_ACTIVE).await;
        let deleted = dsql.delete(&identifier).await;
        assert_eq!(
            deleted.status, 200,
            "case {case}: DeleteCluster must be served, got {} {:?}",
            deleted.status, deleted.body
        );
        // The clock finishes the deletion: the cluster is gone from the read that
        // asks for live clusters only, whichever way its window ended.
        waited_for_absence(&dsql, &identifier).await;

        let asked = dsql
            .call(
                "GET",
                &format!("/cluster/{identifier}?include-deleted=true"),
                None,
            )
            .await;
        if !recoverable {
            assert_eq!(
                asked.status, 404,
                "case {case}: a cluster that can no longer be recovered is not found, \
                 got {} {:?}",
                asked.status, asked.body
            );
            continue;
        }
        assert_eq!(
            asked.status, 200,
            "case {case}: a deleted cluster inside its window is reported, got {} {:?}",
            asked.status, asked.body
        );
        assert_eq!(
            asked.str("status"),
            STATUS_DELETED,
            "case {case}: expected the status {STATUS_DELETED}, got {:?}",
            asked.get("status")
        );
        assert_eq!(
            asked.str("arn"),
            expected_arn(REGION, &identifier),
            "case {case}: the deleted cluster keeps the ARN it was minted with"
        );
        let deletion_time = number(&asked, "deletionTime");
        let details = asked.get("recoveryDetails");
        let until = details
            .get("recoverableUntil")
            .and_then(Value::as_f64)
            .unwrap_or_else(|| panic!("case {case}: expected a closing window, got {details:?}"));
        let expected_until = deletion_time + (RECOVERY_DAY.as_secs_f64() * period as f64);
        assert!(
            (until - expected_until).abs() < 1.0,
            "case {case}: the window closes a period after the deletion ({expected_until}), \
             got {until}"
        );
        assert!(
            asked.get("endpoint").is_null(),
            "case {case}: a deleted cluster's listener closed with it, so no address answers \
             for it, got {:?}",
            asked.get("endpoint")
        );

        // The list reports it on exactly the same terms.
        for (query, listed) in [("?include-deleted=true", true), ("", false)] {
            let page = dsql.list(query).await;
            let holds = page
                .get("clusters")
                .as_array()
                .unwrap_or(&Vec::new())
                .iter()
                .any(|cluster| {
                    cluster.get("identifier").and_then(Value::as_str) == Some(identifier.as_str())
                });
            assert_eq!(
                holds, listed,
                "case {case}: ListClusters{query} must {} the deleted cluster, got {:?}",
                if listed { "hold" } else { "not hold" },
                page.body
            );
        }
    }
}

/// RULE: a create that names a point-in-time source carries the source cluster's
/// data, reports that cluster's ARN, and takes its recovery period when the request
/// names none — whichever way the source is named and whichever way the point in
/// time is spelled.
#[tokio::test]
async fn a_cluster_created_from_a_source_carries_its_data() {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let dsql = Dsql::sharing(&engine, REGION);

    let source = dsql
        .create(json!({"deletionProtectionEnabled": false, "recoveryPeriodInDays": 7}))
        .await;
    let source_identifier = source.str("identifier");
    let source_arn = source.str("arn");
    waited_for(&dsql, &source_identifier, STATUS_ACTIVE).await;

    // The data the source holds, written to the very database its own endpoint
    // serves.
    let held = database_of(&engine, &source_identifier);
    for statement in [
        "CREATE TABLE ledger (id INTEGER PRIMARY KEY, note TEXT)",
        "INSERT INTO ledger (id, note) VALUES (1, 'written to the source')",
        "INSERT INTO ledger (id, note) VALUES (2, 'written to the source as well')",
    ] {
        run(&held, statement);
    }

    // Both forms `ClusterIdentifier` admits ("the source cluster ID", "the source
    // cluster ARN") crossed with both spellings `PointInTimeTarget` admits. The
    // point in time is drawn fresh per case, inside the window the source's own
    // seven days leave open — which reaches from the instant the source was created
    // to now.
    let cases: [(&str, Value, bool); 4] = [
        ("the id, as a timestamp", json!(source_identifier), false),
        ("the ARN, as a timestamp", json!(source_arn), false),
        ("the id, as a timespec", json!(source_identifier), true),
        ("the ARN, as a timespec", json!(source_arn), true),
    ];
    for (case, named, as_a_timespec) in cases {
        let at = epoch_seconds(SystemTime::now());
        let target = if as_a_timespec {
            timespec(at)
        } else {
            json!({"timestamp": at})
        };
        let created = dsql
            .create(json!({
                "deletionProtectionEnabled": false,
                "source": {"pointInTime": {"sourceClusterIdentifier": named, "target": target}},
            }))
            .await;
        assert_eq!(
            created.status, 200,
            "case {case}: CreateCluster from a source must be served, got {} {:?}",
            created.status, created.body
        );
        let identifier = created.str("identifier");
        assert_eq!(
            created
                .get("source")
                .get("pointInTime")
                .and_then(|point| point.get("sourceClusterArn"))
                .and_then(Value::as_str),
            Some(source_arn.as_str()),
            "case {case}: the created cluster reports the source's ARN, got {:?}",
            created.get("source")
        );
        assert_eq!(
            created
                .get("recoveryDetails")
                .get("recoveryPeriodInDays")
                .and_then(Value::as_i64),
            Some(7),
            "case {case}: a create that names no period copies the source's, got {:?}",
            created.get("recoveryDetails")
        );

        // While the clock still owes the restore, the read reports how far through
        // it is; once the cluster is up it reports no progress at all.
        let while_creating = dsql.get(&identifier).await;
        let progress = while_creating.get("creationProgressPercent").as_i64();
        if while_creating.str("status") == STATUS_ACTIVE {
            assert!(
                progress.is_none(),
                "case {case}: a cluster that is up reports no progress, got {progress:?}"
            );
        } else {
            let progress = progress.unwrap_or_else(|| {
                panic!(
                    "case {case}: a cluster still restoring reports its progress, got {:?}",
                    while_creating.body
                )
            });
            assert!(
                (0..=100).contains(&progress),
                "case {case}: the progress is a percentage, got {progress}"
            );
        }

        let read = waited_for(&dsql, &identifier, STATUS_ACTIVE).await;
        assert_eq!(
            read.get("source")
                .get("pointInTime")
                .and_then(|point| point.get("sourceClusterArn"))
                .and_then(Value::as_str),
            Some(source_arn.as_str()),
            "case {case}: every read of the cluster reports the source it was made from, \
             got {:?}",
            read.get("source")
        );
        assert!(
            read.get("statusReason").is_null(),
            "case {case}: a cluster that came up reports no status reason, got {:?}",
            read.get("statusReason")
        );
        assert!(
            read.get("creationProgressPercent").is_null(),
            "case {case}: a cluster that came up reports no progress, got {:?}",
            read.get("creationProgressPercent")
        );

        // The DATA: the cluster's own endpoint serves the source's rows.
        let restored = database_of(&engine, &identifier);
        assert_eq!(
            rows(&restored, "SELECT note FROM ledger ORDER BY id"),
            rows(&held, "SELECT note FROM ledger ORDER BY id"),
            "case {case}: the created cluster must hold the source's rows"
        );

        // And the source is untouched by the create made from it.
        assert_eq!(
            rows(&held, "SELECT count(*) FROM ledger"),
            vec!["2".to_string()],
            "case {case}: creating a cluster from a source must not change the source"
        );
    }
}

/// RULE: a `source` that names no cluster this service holds is refused with
/// `ResourceNotFoundException` (404), and one that names no cluster of this
/// endpoint at all is refused as a bad request (400) — either way nothing is
/// created.
#[tokio::test]
async fn a_source_that_names_no_cluster_of_this_service_is_refused() {
    let dsql = Dsql::new();
    let before = listed_identifiers(&dsql).await;

    let absent = "0123456789abcdefghjkmnpqrs".to_string();
    let cases: [(&str, Value, u16, &str); 6] = [
        (
            "an id no cluster was minted with",
            json!(absent),
            404,
            "ResourceNotFoundException",
        ),
        (
            "an ARN no cluster was minted with",
            json!(expected_arn(REGION, &absent)),
            404,
            "ResourceNotFoundException",
        ),
        (
            "a value that is no identifier of this service",
            json!("not an identifier"),
            400,
            "ValidationException",
        ),
        (
            "an ARN of another Region",
            json!(expected_arn("eu-west-1", &absent)),
            400,
            "ValidationException",
        ),
        (
            "an ARN of another service",
            json!(format!("arn:aws:rds:{REGION}:000000000000:cluster/{absent}")),
            400,
            "ValidationException",
        ),
        (
            "an ARN of another resource type of this service",
            json!(format!(
                "arn:aws:dsql:{REGION}:000000000000:stream/{absent}"
            )),
            400,
            "ValidationException",
        ),
    ];
    for (case, named, status, code) in cases {
        let refused = dsql
            .create(json!({
                "deletionProtectionEnabled": false,
                "source": {"pointInTime": {
                    "sourceClusterIdentifier": named,
                    "target": {"timestamp": epoch_seconds(SystemTime::now())},
                }},
            }))
            .await;
        assert_eq!(
            refused.status, status,
            "case {case}: expected {status}, got {} {:?}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error.as_deref(),
            Some(code),
            "case {case}: expected {code}, got {:?}",
            refused.error
        );
        assert!(
            !refused.message().is_empty(),
            "case {case}: the refusal must say what was wrong, got {:?}",
            refused.body
        );
    }
    assert_eq!(
        listed_identifiers(&dsql).await,
        before,
        "a refused create must mint no cluster"
    );
}

/// RULE: a point in time outside the source cluster's recovery window is not a
/// refusal — the cluster is created, and the clock leaves it `FAILED` carrying the
/// reason code for exactly that case. Such a cluster can be deleted.
#[tokio::test]
async fn a_point_in_time_outside_the_sources_window_fails_the_cluster() {
    let dsql = Dsql::new();

    let recovering = dsql
        .create(json!({"deletionProtectionEnabled": false, "recoveryPeriodInDays": 1}))
        .await;
    let recovering_identifier = recovering.str("identifier");
    waited_for(&dsql, &recovering_identifier, STATUS_ACTIVE).await;
    let opted_out = dsql
        .create(json!({"deletionProtectionEnabled": false, "recoveryPeriodInDays": 0}))
        .await;
    let opted_out_identifier = opted_out.str("identifier");
    waited_for(&dsql, &opted_out_identifier, STATUS_ACTIVE).await;

    let now = SystemTime::now();
    let cases: [(&str, &str, Value); 4] = [
        (
            "a point before the window opens",
            &recovering_identifier,
            json!({"timestamp": epoch_seconds(now - RECOVERY_DAY * 10)}),
        ),
        (
            "a point in the future",
            &recovering_identifier,
            json!({"timestamp": epoch_seconds(now + Duration::from_secs(3_600))}),
        ),
        (
            "a point of a cluster opted out of recovery",
            &opted_out_identifier,
            json!({"timestamp": epoch_seconds(now)}),
        ),
        (
            "the epoch itself, spelled as a timespec",
            &recovering_identifier,
            json!({"timespec": {"seconds": 0, "nanoseconds": 0}}),
        ),
    ];
    for (case, source, target) in cases {
        let created = dsql
            .create(json!({
                "deletionProtectionEnabled": false,
                "source": {"pointInTime": {
                    "sourceClusterIdentifier": source,
                    "target": target,
                }},
            }))
            .await;
        assert_eq!(
            created.status, 200,
            "case {case}: the create is served and the cluster it creates is what fails, \
             got {} {:?}",
            created.status, created.body
        );
        let identifier = created.str("identifier");
        let failed = waited_for(&dsql, &identifier, STATUS_FAILED).await;
        assert_eq!(
            failed
                .get("statusReason")
                .get("error")
                .and_then(Value::as_str),
            Some(STATUS_REASON_SOURCE_TIME_OUT_OF_RANGE),
            "case {case}: expected the reason code for a point outside the window, got {:?}",
            failed.get("statusReason")
        );

        // A failed cluster is terminal, so the one call it still takes is the
        // delete that removes it.
        let deleted = dsql.delete(&identifier).await;
        assert_eq!(
            deleted.status, 200,
            "case {case}: a failed cluster must be deletable, got {} {:?}",
            deleted.status, deleted.body
        );
    }
}

/// RULE: a deleted cluster whose recovery window has not closed is a cluster a
/// create can be made FROM, and the cluster it creates carries that cluster's data.
#[tokio::test]
async fn a_deleted_source_inside_its_window_is_restored() {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let dsql = Dsql::sharing(&engine, REGION);

    let source = dsql
        .create(json!({"deletionProtectionEnabled": false, "recoveryPeriodInDays": 7}))
        .await;
    let source_identifier = source.str("identifier");
    let source_arn = source.str("arn");
    waited_for(&dsql, &source_identifier, STATUS_ACTIVE).await;
    let held = database_of(&engine, &source_identifier);
    for statement in [
        "CREATE TABLE kept (note TEXT)",
        "INSERT INTO kept (note) VALUES ('written before the deletion')",
    ] {
        run(&held, statement);
    }

    assert_eq!(
        dsql.delete(&source_identifier).await.status,
        200,
        "DeleteCluster must be served"
    );
    waited_for_absence(&dsql, &source_identifier).await;
    let deleted = dsql
        .call(
            "GET",
            &format!("/cluster/{source_identifier}?include-deleted=true"),
            None,
        )
        .await;
    assert_eq!(
        deleted.status, 200,
        "the deleted cluster must still be readable inside its window, got {} {:?}",
        deleted.status, deleted.body
    );

    let created = dsql
        .create(json!({
            "deletionProtectionEnabled": false,
            "source": {"pointInTime": {
                "sourceClusterIdentifier": source_identifier,
                // A point in the window of the deleted cluster, which ends where
                // its deletion did — just inside it, the instant being carried to
                // the precision a timestamp member has.
                "target": {"timestamp": number(&deleted, "deletionTime") - 0.1},
            }},
        }))
        .await;
    assert_eq!(
        created.status, 200,
        "a create from a deleted cluster inside its window must be served, got {} {:?}",
        created.status, created.body
    );
    let identifier = created.str("identifier");
    assert_eq!(
        created
            .get("source")
            .get("pointInTime")
            .and_then(|point| point.get("sourceClusterArn"))
            .and_then(Value::as_str),
        Some(source_arn.as_str()),
        "the created cluster reports the deleted cluster it was made from, got {:?}",
        created.get("source")
    );
    let read = waited_for(&dsql, &identifier, STATUS_ACTIVE).await;
    assert!(
        read.get("statusReason").is_null(),
        "the restore of a deleted cluster inside its window must not fail, got {:?}",
        read.body
    );
    let restored = database_of(&engine, &identifier);
    assert_eq!(
        rows(&restored, "SELECT note FROM kept"),
        vec!["written before the deletion".to_string()],
        "the created cluster must hold the rows the deleted cluster held"
    );
}

/// Look at `GetCluster` until the cluster reports `status`, or the deadline passes.
///
/// The emulator never sleeps for a transition it owes — it stores the instant it
/// falls due — so a case that wants the settled state waits for the CONDITION.
async fn waited_for(dsql: &Dsql, identifier: &str, status: &str) -> Answer {
    let giving_up_at = SystemTime::now() + DEADLINE;
    loop {
        let read = dsql.get(identifier).await;
        if read.status == 200 && read.str("status") == status {
            return read;
        }
        assert!(
            SystemTime::now() < giving_up_at,
            "the cluster {identifier} must reach {status}, got {} {:?}",
            read.status,
            read.body
        );
        ::tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
}

/// Look at `GetCluster` until the cluster is no longer among the live ones, or the
/// deadline passes.
async fn waited_for_absence(dsql: &Dsql, identifier: &str) {
    let giving_up_at = SystemTime::now() + DEADLINE;
    loop {
        let read = dsql.get(identifier).await;
        if read.status == 404 {
            return;
        }
        assert!(
            SystemTime::now() < giving_up_at,
            "the cluster {identifier} must leave the live clusters, got {} {:?}",
            read.status,
            read.body
        );
        ::tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
}

/// The identifiers `ListClusters` reports now.
async fn listed_identifiers(dsql: &Dsql) -> Vec<String> {
    let page = dsql.list("").await;
    page.get("clusters")
        .as_array()
        .unwrap_or(&Vec::new())
        .iter()
        .filter_map(|cluster| cluster.get("identifier").and_then(Value::as_str))
        .map(str::to_string)
        .collect()
}

/// The database the cluster `identifier` serves at its endpoint, as the store holds
/// it — live or deleted inside its recovery window.
fn database_of(engine: &Arc<engine::InMemoryEngine>, identifier: &str) -> ClusterDatabase {
    let state = engine.state::<ComAmazonawsDsqlDsqlState>();
    let held = state.lock();
    held.clusters
        .get(identifier)
        .or_else(|| held.retired_clusters.get(identifier))
        .and_then(|cluster| cluster.database.clone())
        .unwrap_or_else(|| panic!("the cluster {identifier} must hold a database"))
}

/// Run one statement on a cluster's database, panicking with what the engine
/// answered.
fn run(database: &ClusterDatabase, statement: &str) {
    let mut view = EngineView::default();
    database
        .execute_as(&mut view, statement)
        .unwrap_or_else(|error| panic!("case {statement}: the engine refused it: {}", error.message));
}

/// The single-column rows one statement answers on a cluster's database, as text.
fn rows(database: &ClusterDatabase, statement: &str) -> Vec<String> {
    let mut view = EngineView::default();
    database
        .execute_as(&mut view, statement)
        .unwrap_or_else(|error| panic!("case {statement}: the engine refused it: {}", error.message))
        .rows
        .iter()
        .map(|row| match row.first() {
            Some(::service_common::sql_wire_planes::sql_engine::Cell::Text(text)) => text.clone(),
            Some(::service_common::sql_wire_planes::sql_engine::Cell::Integer(number)) => {
                number.to_string()
            }
            other => format!("{other:?}"),
        })
        .collect()
}

/// One timestamp member of an answer, which restJson1 carries as epoch seconds.
fn number(answer: &Answer, member: &str) -> f64 {
    answer
        .get(member)
        .as_f64()
        .unwrap_or_else(|| panic!("the answer must carry {member}, got {:?}", answer.body))
}

/// An instant as the epoch seconds a timestamp member carries it in.
fn epoch_seconds(at: SystemTime) -> f64 {
    at.duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64()
}

/// The same instant spelled as a `PointInTimeTarget`'s `Timespec`: "the number of
/// whole seconds since the Unix epoch" plus "the number of nanoseconds after
/// `seconds`".
fn timespec(at: f64) -> Value {
    json!({"timespec": {
        "seconds": at.trunc() as i64,
        "nanoseconds": (at.fract() * 1e9).trunc().clamp(0.0, 999_999_999.0) as i64,
    }})
}
