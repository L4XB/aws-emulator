// SPDX-License-Identifier: CC0-1.0

//! WHICH refusal a call that asks Amazon ECS to RUN WORK in a cluster answers when the
//! `cluster` it names is not a cluster that can run it — driven end to end over the shared
//! wire harness in [`crate::ecs_wire`], the same front door a client uses, so nothing reaches
//! into the state struct.
//!
//! The rule under test:
//!
//! > A request that asks Amazon ECS to run tasks in a cluster — a launch, or the service
//! > whose scheduler runs them — has to resolve its `cluster` to one that can run them. When
//! > it resolves to none, the condition is the cluster resolution the operation models
//! > `ClusterNotFoundException` for (`CreateService`, `RunTask` and `StartTask` each bind it,
//! > httpError 400), and the cluster's own stored state picks which of that error's two fixed
//! > sentences says so: the record this account still holds as the one a delete left is
//! > reported as the referenced cluster having been inactive, and a reference resolving to no
//! > record at all as the cluster that was not found.
//!
//! The error SHAPE is what every SDK dispatches on, so a client that catches the modelled
//! cluster error to re-create a cluster and redeploy takes its branch for either state, and
//! the SENTENCE tells the two states apart: a deleted cluster is one to create again, a name
//! this account and Region never held is one to check.
//!
//! The rows span the operation (all three task-placing calls), the cluster's own state
//! (deleted-and-tombstoned, never created), the form the cluster is named in (short name and
//! full ARN) and the cluster NAME's own shape — both sentences are fixed text, so nothing from
//! the request may reach either. The last tests pin the boundaries: the same calls are SERVED
//! by a cluster that is there, and a call that administers the cluster ITSELF keeps reporting
//! the record it found in the status it cannot administer (`crate::inactive_cluster_refusals`).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    create_cluster, list, ok, refusal, register_capacity, register_definition, service, string,
    ACCOUNT, SIGNED_REGION,
};

/// The one modelled error a `cluster` a launch cannot run in is reported under.
const CLUSTER_NOT_FOUND_CODE: &str = "ClusterNotFoundException";

/// `ClusterNotFoundException$message` for the record this account still holds as the one a
/// delete left (`state`'s `CLUSTER_INACTIVE_MESSAGE`).
const CLUSTER_INACTIVE: &str = "The referenced cluster was inactive.";

/// `ClusterNotFoundException$message` for a reference that resolves to no cluster record at
/// all (`state`'s `CLUSTER_NOT_FOUND_MESSAGE`).
const CLUSTER_NOT_FOUND: &str = "Cluster not found.";

/// The family every row names, registered once: a revision belongs to the account, not to a
/// cluster.
const FAMILY: &str = "workloadclusterfamily";

/// A container instance id of the form a registration mints (a UUID, one of the two lengths
/// `state`'s `CONTAINER_INSTANCE_ID_LENGTHS` holds) that no registration here minted, so a row
/// naming it names capacity no cluster holds — the cluster is resolved before it.
const UNHELD_INSTANCE: &str = "0fedcba9-8765-4321-0fed-cba987654321";

/// One task-placing call: the operation and the request it builds around the `cluster`
/// reference the row is testing.
type Placement = (&'static str, fn(&str) -> Value);

/// Every implemented operation that asks Amazon ECS to place TASKS in the cluster the request
/// names: the service whose scheduler runs them, the launch that places them itself, and the
/// launch that places them on container instances the request names.
const PLACEMENTS: [Placement; 3] = [
    ("CreateService", |cluster| {
        json!({
            "cluster": cluster,
            "serviceName": "web",
            "taskDefinition": FAMILY,
            "desiredCount": 0,
            "launchType": "EC2",
        })
    }),
    ("RunTask", |cluster| {
        json!({ "cluster": cluster, "taskDefinition": FAMILY, "count": 1 })
    }),
    ("StartTask", |cluster| {
        json!({
            "cluster": cluster,
            "taskDefinition": FAMILY,
            "containerInstances": [UNHELD_INSTANCE],
        })
    }),
];

/// The ARN a cluster of this account and Region carries, so a row can name the cluster in the
/// other documented form ("The short name or full Amazon Resource Name (ARN) of the cluster").
fn cluster_arn(name: &str) -> String {
    format!("arn:aws:ecs:{SIGNED_REGION}:{ACCOUNT}:cluster/{name}")
}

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
    list(&body, "clusters", case)
        .first()
        .map(|cluster| string(cluster, "status", case))
}

#[tokio::test]
async fn a_launch_that_resolves_no_cluster_to_run_in_is_refused_as_the_cluster_error() {
    let router = service();
    register_definition(&router, FAMILY, "setup").await;

    // The cluster NAME's shape varies per row as well, because both sentences are fixed
    // text: a name, a name with an underscore and a long one must all come back worded
    // identically.
    for name in ["alpha-cluster", "b_2", "a-very-long-cluster-name-for-one-row"] {
        let arn = create_cluster(&router, name, "setup").await;
        ok(&router, "DeleteCluster", json!({ "cluster": name }), "setup").await;
        assert_eq!(
            described_status(&router, name, name).await.as_deref(),
            Some("INACTIVE"),
            "case {name:?}: expected the deleted cluster to still describe as the tombstone \
             this rule is about"
        );

        let absent = format!("{name}-never-created");
        assert_eq!(
            described_status(&router, &absent, &absent).await,
            None,
            "case {absent:?}: expected a cluster nothing holds to resolve to no record"
        );

        for (operation, build) in PLACEMENTS {
            // Each state is named in both documented identifier forms, so the selector is
            // shown to be the cluster that was resolved rather than how it was spelled.
            let cases = [
                ("inactive by name", name.to_string(), CLUSTER_INACTIVE),
                ("inactive by ARN", arn.clone(), CLUSTER_INACTIVE),
                ("absent by name", absent.clone(), CLUSTER_NOT_FOUND),
                ("absent by ARN", cluster_arn(&absent), CLUSTER_NOT_FOUND),
            ];
            for (state, reference, expected) in cases {
                let case = format!("{operation}, {state}, cluster {name:?}");
                let (code, message) = refusal(&router, operation, build(&reference), &case).await;
                assert_eq!(
                    code, CLUSTER_NOT_FOUND_CODE,
                    "case {case:?}: expected a {CLUSTER_NOT_FOUND_CODE}, got {code:?} with \
                     {message:?}"
                );
                assert_eq!(
                    message, expected,
                    "case {case:?}: expected {expected:?}, got {message:?}"
                );
                assert!(
                    !message.contains(name) && !message.contains(ACCOUNT),
                    "case {case:?}: both sentences are fixed text and must name nothing from \
                     the request, got {message:?}"
                );
            }
        }
    }
}

#[tokio::test]
async fn the_cluster_a_launch_does_not_name_is_the_default_one_it_resolves() {
    let router = service();
    register_definition(&router, FAMILY, "setup").await;

    // "If you do not specify a cluster, the default cluster is assumed": with no `cluster`
    // member at all, whichever sentence comes back was selected by the state of the cluster
    // the reference RESOLVED to, so nothing sent can have picked it.
    for (operation, build) in PLACEMENTS {
        let mut request = build("");
        request
            .as_object_mut()
            .expect("the row builds an object")
            .remove("cluster");

        let case = format!("{operation} before any default cluster exists");
        let (code, message) = refusal(&router, operation, request.clone(), &case).await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            (CLUSTER_NOT_FOUND_CODE, CLUSTER_NOT_FOUND),
            "case {case:?}: expected the cluster that was not found, got {code:?} with \
             {message:?}"
        );
    }

    create_cluster(&router, "default", "setup").await;
    ok(
        &router,
        "DeleteCluster",
        json!({ "cluster": "default" }),
        "setup",
    )
    .await;

    for (operation, build) in PLACEMENTS {
        let mut request = build("");
        request
            .as_object_mut()
            .expect("the row builds an object")
            .remove("cluster");

        let case = format!("{operation} once the default cluster has been deleted");
        let (code, message) = refusal(&router, operation, request, &case).await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            (CLUSTER_NOT_FOUND_CODE, CLUSTER_INACTIVE),
            "case {case:?}: expected the referenced cluster to be reported inactive, got \
             {code:?} with {message:?}"
        );
    }
}

#[tokio::test]
async fn the_same_launches_are_served_by_a_cluster_that_can_run_them() {
    let router = service();
    register_definition(&router, FAMILY, "setup").await;
    // A cluster with one container instance registered into it, so an EC2 launch has
    // capacity to run on, and the instance a `StartTask` names is one the cluster holds.
    create_cluster(&router, "live", "setup").await;
    let instance = register_capacity(&router, "live", "setup").await;

    // The refusals above are about the CLUSTER: the very same calls, against a cluster that
    // is there, are served — and each one's effect reads back through its own reader, so the
    // control is persisted state rather than one response.
    let case = "a service created in a cluster that is there";
    let created = ok(
        &router,
        "CreateService",
        json!({
            "cluster": "live",
            "serviceName": "web",
            "taskDefinition": FAMILY,
            "desiredCount": 0,
            "launchType": "EC2",
        }),
        case,
    )
    .await;
    assert_eq!(
        string(&created["service"], "serviceName", case),
        "web",
        "case {case:?}: expected the service the create asked for, got {created}"
    );
    let described = ok(
        &router,
        "DescribeServices",
        json!({ "cluster": "live", "services": ["web"] }),
        case,
    )
    .await;
    assert_eq!(
        list(&described, "services", case).len(),
        1,
        "case {case:?}: expected the created service to describe, got {described}"
    );

    let case = "a task run in a cluster that is there";
    let ran = ok(
        &router,
        "RunTask",
        json!({ "cluster": "live", "taskDefinition": FAMILY, "count": 1 }),
        case,
    )
    .await;
    let ran_arn = string(
        list(&ran, "tasks", case)
            .first()
            .unwrap_or_else(|| panic!("case {case:?}: expected one task placed, got {ran}")),
        "taskArn",
        case,
    );

    let case = "a task started on an instance the cluster holds";
    let started = ok(
        &router,
        "StartTask",
        json!({
            "cluster": "live",
            "taskDefinition": FAMILY,
            "containerInstances": [instance],
        }),
        case,
    )
    .await;
    let started_arn = string(
        list(&started, "tasks", case)
            .first()
            .unwrap_or_else(|| panic!("case {case:?}: expected one task started, got {started}")),
        "taskArn",
        case,
    );

    let read = ok(
        &router,
        "DescribeTasks",
        json!({ "cluster": "live", "tasks": [ran_arn, started_arn] }),
        case,
    )
    .await;
    assert_eq!(
        list(&read, "tasks", case).len(),
        2,
        "case {case:?}: expected both placed tasks to describe, got {read}"
    );
}

#[tokio::test]
async fn a_call_that_administers_the_cluster_itself_still_reports_the_record_it_found() {
    let router = service();
    create_cluster(&router, "administered", "setup").await;
    ok(
        &router,
        "DeleteCluster",
        json!({ "cluster": "administered" }),
        "setup",
    )
    .await;

    // The boundary of the rule: these calls are not asking for work to be RUN in the
    // cluster — they write the cluster's own configuration, its capacity providers, or the
    // registration of a container instance into it — so the tombstone is reported as the
    // record that was found in a status they cannot act on, which is the condition their own
    // refusal states (`crate::inactive_cluster_refusals`).
    for (operation, request) in [
        (
            "UpdateCluster",
            json!({
                "cluster": "administered",
                "configuration": { "executeCommandConfiguration": { "logging": "NONE" } },
            }),
        ),
        (
            "PutClusterCapacityProviders",
            json!({
                "cluster": "administered",
                "capacityProviders": ["FARGATE"],
                "defaultCapacityProviderStrategy": [],
            }),
        ),
        (
            "DeregisterContainerInstance",
            json!({ "cluster": "administered", "containerInstance": UNHELD_INSTANCE }),
        ),
    ] {
        let case = format!("{operation} against the tombstone");
        let (code, message) = refusal(&router, operation, request, &case).await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            ("ClientException", "Cluster was not ACTIVE."),
            "case {case:?}: expected the cluster that was found and is not ACTIVE, got \
             {code:?} with {message:?}"
        );
    }
}
