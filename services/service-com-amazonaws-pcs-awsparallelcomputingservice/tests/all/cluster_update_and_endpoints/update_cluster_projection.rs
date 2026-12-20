// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHICH members the answer to an `UpdateCluster` reports, driven over
//! the awsJson1_0 wire through the same router the emulator serves from, on the harness
//! [`crate::cluster_lifecycle`] builds.
//!
//! RULE under test: the answer to a cluster update reports the cluster as the service holds
//! it — its name, id, ARN, status, scheduler, size, networking, Slurm options and endpoints —
//! and reports NO creation or modification instant for it; those two are reported by the
//! answers that READ a cluster (the create, `GetCluster` and `ListClusters`), which is where
//! a client reads when the resource was made and when it last changed. The member set is a
//! property of that one ANSWER rather than of the `Cluster` shape, so this suite reads the
//! same record back through the readers and asserts they report both instants, and that the
//! update reports every other member exactly as they do
//! (`service::cluster_update_projection`).
//!
//! The rows differ along what the rule generalises over: which members the update carries
//! (the scheduler release, a Slurm option, both, and an update that asks for no change at
//! all), the form the request addresses the cluster by (the generated id and the name, the
//! two forms `ClusterIdentifier` allows), and whether the answer is a fresh update or the
//! replay a retried `clientToken` is owed.
//!
//! Nothing here sleeps for a span or asserts on elapsed time: where a case needs the change
//! an update recorded to have fallen due, it waits for the CONDITION a later caller reads
//! (`crate::cluster_lifecycle::settled_cluster`).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::cluster_lifecycle::{call, create_cluster, emulator, settled_cluster};

/// The cluster members an update's answer does not report (`Cluster$createdAt`,
/// `Cluster$modifiedAt`).
const UNREPORTED_INSTANTS: [&str; 2] = ["createdAt", "modifiedAt"];

/// The members a transition the clock owes MOVES, so they are left out of a comparison
/// between an answer that reported the cluster mid-change and a later read of it: the status
/// itself, and the endpoints a settled cluster publishes.
const MOVED_BY_THE_TRANSITION: [&str; 2] = ["status", "endpoints"];

/// The release every cluster here is created on, and a newer one an update moves it to: "You
/// can only update to a newer version" (`UpdateSchedulerRequest$version`).
const CREATED_ON: &str = "24.11";
const UPDATED_TO: &str = "25.05";

/// `resource` without `members`, so two answers can be compared on the members both of them
/// report.
fn without_members(resource: &Value, members: &[&str]) -> Value {
    let mut stripped = resource.clone();
    if let Some(object) = stripped.as_object_mut() {
        for member in members {
            object.remove(*member);
        }
    }
    stripped
}

/// Create a cluster on [`CREATED_ON`] and settle it, handing back its generated id.
async fn settled_new_cluster(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    let mut body = create_cluster(name, "SMALL");
    body["scheduler"] = json!({"type": "SLURM", "version": CREATED_ON});
    let (status, created) = call(router, "CreateCluster", &body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateCluster must succeed, got {status} with {created}"
    );
    let id = created["cluster"]["id"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    settled_cluster(router, &id).await;
    id
}

/// Assert that `reported` — a cluster an update answered — carries neither instant, and hand
/// back what it did report.
fn assert_no_instants(case: &str, body: &Value) -> Value {
    let reported = body["cluster"].clone();
    assert!(
        reported.is_object(),
        "case {case:?}: expected a cluster in the answer, got {body}"
    );
    for member in UNREPORTED_INSTANTS {
        assert_eq!(
            reported.get(member),
            None,
            "case {case:?}: expected the update to report no {member}, got {body}"
        );
    }
    reported
}

/// Assert that `reported` — a cluster a READ answered — carries both instants as date-time
/// text.
fn assert_both_instants(case: &str, reported: &Value) {
    for member in UNREPORTED_INSTANTS {
        assert!(
            reported.get(member).is_some_and(Value::is_string),
            "case {case:?}: expected the read to report {member} as a date-time string, got \
             {reported}"
        );
    }
}

#[tokio::test]
async fn an_accepted_update_reports_the_cluster_without_its_lifecycle_instants() {
    // The rows: which members the update carries, and the form it addresses the cluster by.
    let rows: [(&str, Value, bool); 5] = [
        (
            "a newer scheduler release, addressed by id",
            json!({"scheduler": {"version": UPDATED_TO}}),
            false,
        ),
        (
            "a Slurm option, addressed by id",
            json!({"slurmConfiguration": {"scaleDownIdleTimeInSeconds": 600}}),
            false,
        ),
        (
            "a newer release and a Slurm option, addressed by name",
            json!({
                "scheduler": {"version": UPDATED_TO},
                "slurmConfiguration": {"scaleDownIdleTimeInSeconds": 900},
            }),
            true,
        ),
        ("no change at all, addressed by id", json!({}), false),
        ("no change at all, addressed by name", json!({}), true),
    ];
    for (case, members, by_name) in rows {
        let router = emulator();
        let name = "update-projection-cluster";
        let id = settled_new_cluster(&router, case, name).await;

        let mut body = members.clone();
        body["clusterIdentifier"] = json!(if by_name { name } else { id.as_str() });
        let (status, updated) = call(&router, "UpdateCluster", &body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the update must be served, got {status} with {updated}"
        );
        let reported = assert_no_instants(case, &updated);

        // The same record, read back: the reader reports both instants, and reports every
        // other member exactly as the update reported it — so the update leaves out those
        // two and nothing else.
        let (status, read) = call(&router, "GetCluster", &json!({"clusterIdentifier": &id})).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the read must be served, got {status} with {read}"
        );
        let stored = read["cluster"].clone();
        assert_both_instants(case, &stored);
        assert_eq!(
            without_members(&reported, &MOVED_BY_THE_TRANSITION),
            without_members(
                &without_members(&stored, &UNREPORTED_INSTANTS),
                &MOVED_BY_THE_TRANSITION
            ),
            "case {case:?}: expected the update to report the stored cluster's other members, \
             got {updated} against {read}"
        );
    }
}

#[tokio::test]
async fn a_replayed_update_reports_the_same_member_set() {
    // The rows: the length of the `clientToken` a retry presents, at both of the bounds
    // `SBClientToken` publishes (`@length(min: 8, max: 100)`), and which members the replayed
    // call carried.
    let rows: [(&str, Value, String); 2] = [
        (
            "a retry of an update carrying the scheduler release",
            json!({"scheduler": {"version": UPDATED_TO}}),
            "upd-0001".to_string(),
        ),
        (
            "a retry of an update carrying a Slurm option",
            json!({"slurmConfiguration": {"scaleDownIdleTimeInSeconds": 600}}),
            format!("{:A<100}", "upd-"),
        ),
    ];
    for (case, members, token) in rows {
        let router = emulator();
        let id = settled_new_cluster(&router, case, "replayed-projection-cluster").await;

        let mut body = members.clone();
        body["clusterIdentifier"] = json!(&id);
        body["clientToken"] = json!(&token);
        let (status, first) = call(&router, "UpdateCluster", &body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the first update must be served, got {status} with {first}"
        );
        assert_no_instants(case, &first);

        // Once the change that call recorded has fallen due, the retry is answered the stored
        // cluster — through the same projection, so the replay and the call it replays report
        // one member set.
        let settled = settled_cluster(&router, &id).await;
        assert_both_instants(case, &settled);
        let (status, replayed) = call(&router, "UpdateCluster", &body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the retry must be answered the first call's result, got {status} \
             with {replayed}"
        );
        let reported = assert_no_instants(case, &replayed);
        assert_eq!(
            reported,
            without_members(&settled, &UNREPORTED_INSTANTS),
            "case {case:?}: expected the replay to report the stored cluster's other members, \
             got {replayed}"
        );
    }
}

#[tokio::test]
async fn every_answer_that_reads_a_cluster_reports_both_instants() {
    // The member set is keyed on the ANSWER, so the answers that read a cluster are unchanged:
    // the create, the detail reader and the list summary all report both instants for the
    // same record the update reported neither for.
    let case = "the readers of an updated cluster";
    let router = emulator();
    let name = "reader-projection-cluster";

    let mut body = create_cluster(name, "SMALL");
    body["scheduler"] = json!({"type": "SLURM", "version": CREATED_ON});
    let (status, created) = call(&router, "CreateCluster", &body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateCluster must succeed, got {status} with {created}"
    );
    assert_both_instants("CreateCluster", &created["cluster"]);
    let id = created["cluster"]["id"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    settled_cluster(&router, &id).await;

    let (status, updated) = call(
        &router,
        "UpdateCluster",
        &json!({"clusterIdentifier": &id, "scheduler": {"version": UPDATED_TO}}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the update must be served, got {status} with {updated}"
    );
    assert_no_instants(case, &updated);

    let (status, read) = call(&router, "GetCluster", &json!({"clusterIdentifier": &id})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetCluster must be served, got {status} with {read}"
    );
    assert_both_instants("GetCluster", &read["cluster"]);

    let (status, listed) = call(&router, "ListClusters", &json!({})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListClusters must be served, got {status} with {listed}"
    );
    let summary = listed["clusters"]
        .as_array()
        .and_then(|entries| {
            entries
                .iter()
                .find(|entry| entry["id"] == json!(id))
                .cloned()
        })
        .unwrap_or_else(|| panic!("case {case:?}: expected {id} to be listed in {listed}"));
    assert_both_instants("ListClusters", &summary);
}
