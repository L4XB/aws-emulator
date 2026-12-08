// SPDX-License-Identifier: CC0-1.0

//! WHICH refusal a `cluster` an operation cannot act in earns, driven end to end over HTTP.
//!
//! The rule under test: a cluster-scoped operation that ADMINISTERS the cluster resolves the
//! `cluster` it names to a record it may act IN, and the cluster's own stored state decides
//! which of two different errors it is refused with. A record this account still holds,
//! deleted and so left `INACTIVE` (`Cluster$status`: "The cluster has been deleted. Clusters
//! with an INACTIVE status may remain discoverable in your account for a period of time"), is
//! refused as a CLIENT error stating the cluster was not ACTIVE — it was found, and it is not
//! usable; a reference that resolves to no record at all is refused as the cluster that was
//! not found. Both sentences are fixed text with no variable part, so the same request earns a
//! different answer only because the cluster behind it is in a different state — and the error
//! SHAPE is what a client branches on for telling "you deleted this, re-create it or wait"
//! from "you named a cluster this account and Region never held".
//!
//! A call that asks for work to be RUN in the cluster is NOT one of these: it could not
//! resolve a cluster to run that work in, which is the condition it models
//! `ClusterNotFoundException` for, so it reports the tombstone under that error with the
//! sentence saying the referenced cluster was inactive
//! (`crate::workload_cluster_resolution` owns that half of the rule).
//!
//! Every case goes through the shared wire harness in [`crate::ecs_wire`], the same front
//! door a client uses, so nothing reaches into the state struct and a response that is not
//! computed from persisted state cannot pass.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    create_cluster, list, ok, refusal, register_definition, service, string, ACCOUNT,
    SIGNED_REGION,
};

/// The error and the sentence the refusal carries for a cluster record that is still there,
/// in the status a delete leaves it in.
const NOT_ACTIVE_CODE: &str = "ClientException";
const NOT_ACTIVE: &str = "Cluster was not ACTIVE.";

/// The error and the sentence the refusal carries for a reference that resolves to no
/// cluster record at all.
const NOT_FOUND_CODE: &str = "ClusterNotFoundException";
const NOT_FOUND: &str = "Cluster not found.";

/// The family every row that has to name a task definition runs. Registered once: a
/// revision belongs to the account, not to a cluster.
const FAMILY: &str = "inactiveclusterfamily";

/// One row of the operation table: the operation, and the request it builds around the
/// `cluster` reference the row is testing.
type Row = (&'static str, fn(&str) -> Value);

/// The implemented operations that resolve a `cluster` to ADMINISTER — an update and a delete
/// of what the cluster holds, a cluster-level write and the listing of the container instances
/// registered INTO the cluster: the rule belongs to the cluster-resolution step, so it is the
/// same answer whichever of them asked. A read that answers ABOUT the record is NOT one of
/// them: a describe answers the names it cannot resolve in its `failures` channel, and the
/// listings of the cluster's own tasks and services answer with the records there are left to
/// list, so those resolve the tombstone instead of refusing it (`crate::cluster_tombstone`).
/// A call that asks for work to be RUN in the cluster is not one of them either
/// (`crate::workload_cluster_resolution`).
const ROWS: [Row; 4] = [
    ("UpdateService", |cluster| {
        json!({ "cluster": cluster, "service": "web", "desiredCount": 1 })
    }),
    ("DeleteService", |cluster| {
        json!({ "cluster": cluster, "service": "web" })
    }),
    ("PutClusterCapacityProviders", |cluster| {
        json!({
            "cluster": cluster,
            "capacityProviders": ["FARGATE"],
            "defaultCapacityProviderStrategy": [],
        })
    }),
    ("ListContainerInstances", |cluster| {
        json!({ "cluster": cluster })
    }),
];

/// The `status` `DescribeClusters` reports for `reference`, or `None` when it answers a
/// `MISSING` failure instead of a cluster — the observable state the rule reads.
async fn described_status(
    router: &MultiServiceRouter,
    reference: &str,
    case: &str,
) -> Option<String> {
    let body = ok(
        router,
        "DescribeClusters",
        json!({ "clusters": [reference] }),
        case,
    )
    .await;
    let clusters = list(&body, "clusters", case);
    match clusters.first() {
        Some(cluster) => Some(string(cluster, "status", case)),
        None => {
            assert_eq!(
                list(&body, "failures", case).len(),
                1,
                "case {case:?}: expected a MISSING failure for a cluster nothing holds, \
                 got {body}"
            );
            None
        }
    }
}

/// An ARN of a cluster that was never created, so a row can name an absent cluster in
/// the OTHER documented form ("The short name or full Amazon Resource Name (ARN) of the
/// cluster").
fn cluster_arn(name: &str) -> String {
    format!("arn:aws:ecs:{SIGNED_REGION}:{ACCOUNT}:cluster/{name}")
}

#[tokio::test]
async fn the_cluster_refusal_is_selected_by_the_clusters_stored_state() {
    let router = service();
    register_definition(&router, FAMILY, "setup").await;

    // Rows differ along the cluster NAME's shape as well as the operation and the
    // identifier form, because both sentences are fixed text: nothing from the request
    // may reach either of them.
    let names = ["alpha-cluster", "b_2", "a-very-long-cluster-name-for-one-row"];
    for name in names {
        let arn = create_cluster(&router, name, "setup").await;
        ok(
            &router,
            "DeleteCluster",
            json!({ "cluster": name }),
            "setup",
        )
        .await;
        assert_eq!(
            described_status(&router, name, name).await.as_deref(),
            Some("INACTIVE"),
            "case {name:?}: expected the deleted cluster to still describe as INACTIVE"
        );

        let absent = format!("{name}-never-created");
        assert_eq!(
            described_status(&router, &absent, &absent).await,
            None,
            "case {absent:?}: expected a cluster nothing holds to describe as missing"
        );

        for (operation, build) in ROWS {
            // Each state is named in both documented identifier forms, so the selector
            // is shown to be the resolved cluster rather than the spelling.
            let cases = [
                (
                    "inactive by name",
                    name.to_string(),
                    NOT_ACTIVE_CODE,
                    NOT_ACTIVE,
                ),
                (
                    "inactive by ARN",
                    arn.clone(),
                    NOT_ACTIVE_CODE,
                    NOT_ACTIVE,
                ),
                (
                    "absent by name",
                    absent.clone(),
                    NOT_FOUND_CODE,
                    NOT_FOUND,
                ),
                (
                    "absent by ARN",
                    cluster_arn(&absent),
                    NOT_FOUND_CODE,
                    NOT_FOUND,
                ),
            ];
            for (state, reference, expected_code, expected) in cases {
                let case = format!("{operation}, {state}, cluster {name:?}");
                let (code, message) = refusal(&router, operation, build(&reference), &case).await;
                assert_eq!(
                    code, expected_code,
                    "case {case:?}: expected a {expected_code}, got {code:?} with \
                     {message:?}"
                );
                assert_eq!(
                    message, expected,
                    "case {case:?}: expected {expected:?}, got {message:?}"
                );
                assert!(
                    !message.contains(name),
                    "case {case:?}: the sentence is fixed text and must name no cluster, \
                     got {message:?}"
                );
            }
        }
    }
}

#[tokio::test]
async fn a_request_that_names_no_cluster_is_answered_for_the_default_cluster_it_resolves() {
    let router = service();
    register_definition(&router, FAMILY, "setup").await;

    // "If you do not specify a cluster, the default cluster is assumed": the request
    // carries no `cluster` member at all, so whichever sentence comes back was selected
    // by the state of the cluster the reference RESOLVED to, not by anything sent.
    let request = json!({ "service": "web", "desiredCount": 1 });

    let case = "no default cluster has ever been created";
    let (code, message) = refusal(&router, "UpdateService", request.clone(), case).await;
    assert_eq!(
        code, NOT_FOUND_CODE,
        "case {case:?}: expected a {NOT_FOUND_CODE}, got {code:?} with {message:?}"
    );
    assert_eq!(
        message, NOT_FOUND,
        "case {case:?}: expected {NOT_FOUND:?}, got {message:?}"
    );

    create_cluster(&router, "default", "setup").await;
    ok(
        &router,
        "DeleteCluster",
        json!({ "cluster": "default" }),
        "setup",
    )
    .await;

    let case = "the default cluster was created and then deleted";
    let (code, message) = refusal(&router, "UpdateService", request, case).await;
    assert_eq!(
        code, NOT_ACTIVE_CODE,
        "case {case:?}: expected a {NOT_ACTIVE_CODE}, got {code:?} with {message:?}"
    );
    assert_eq!(
        message, NOT_ACTIVE,
        "case {case:?}: expected {NOT_ACTIVE:?}, got {message:?}"
    );
}

#[tokio::test]
async fn a_cluster_created_over_a_tombstone_is_a_cluster_an_operation_can_work_in_again() {
    let router = service();
    register_definition(&router, FAMILY, "setup").await;
    create_cluster(&router, "revived", "setup").await;
    ok(
        &router,
        "DeleteCluster",
        json!({ "cluster": "revived" }),
        "setup",
    )
    .await;

    let case = "while the tombstone stands";
    let (code, message) = refusal(
        &router,
        "CreateService",
        json!({
            "cluster": "revived",
            "serviceName": "web",
            "taskDefinition": FAMILY,
            "desiredCount": 0,
            "launchType": "EC2",
        }),
        case,
    )
    .await;
    // A create asks for work to be RUN in the cluster, so the tombstone is reported as the
    // cluster it could not resolve to run that work in
    // (`crate::workload_cluster_resolution`).
    assert_eq!(
        (code.as_str(), message.as_str()),
        (NOT_FOUND_CODE, "The referenced cluster was inactive."),
        "case {case:?}: expected the referenced cluster to be reported inactive, got {code:?} \
         with {message:?}"
    );

    // Creating the cluster again over the tombstone makes it a cluster to act in: the
    // sentence was read off the stored record, so a new record is a new answer.
    let case = "after the cluster is created again";
    let created = ok(
        &router,
        "CreateCluster",
        json!({ "clusterName": "revived" }),
        case,
    )
    .await;
    assert_eq!(
        string(&created["cluster"], "status", case),
        "ACTIVE",
        "case {case:?}: expected the re-created cluster to be ACTIVE, got {created}"
    );

    let service_body = ok(
        &router,
        "CreateService",
        json!({
            "cluster": "revived",
            "serviceName": "web",
            "taskDefinition": FAMILY,
            "desiredCount": 0,
            "launchType": "EC2",
        }),
        case,
    )
    .await;
    assert_eq!(
        string(&service_body["service"], "serviceName", case),
        "web",
        "case {case:?}: expected the service to be created, got {service_body}"
    );

    // And the created service reads back through its own describe, so the success is
    // persisted state rather than one response.
    let read = ok(
        &router,
        "DescribeServices",
        json!({ "cluster": "revived", "services": ["web"] }),
        case,
    )
    .await;
    let services = list(&read, "services", case);
    assert_eq!(
        services.len(),
        1,
        "case {case:?}: expected the service to be described, got {read}"
    );
    assert_eq!(
        string(&services[0], "clusterArn", case),
        string(&created["cluster"], "clusterArn", case),
        "case {case:?}: expected the service to sit in the re-created cluster, got {read}"
    );
}
