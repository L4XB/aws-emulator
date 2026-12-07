// SPDX-License-Identifier: CC0-1.0

//! WHICH rollouts of a service are recorded in the deployment history
//! `ListServiceDeployments` reports, driven end to end over the shared wire harness in
//! [`crate::ecs_wire`].
//!
//! The rule under test: **Amazon ECS records a service deployment for a rollout that DEPLOYS a
//! service revision.** A RELEASE — the first revision a create captures, or the new one an
//! update that changes the service definition captures — is recorded whatever the service's
//! task count, because the revision is the workload configuration being deployed. A FORCED
//! redeployment releases nothing and exists to re-roll the service's TASKS onto the
//! configuration the service already runs, so it is recorded only where the service wants
//! tasks for it to roll: a service that wants none has nothing for such a rollout to deploy,
//! and its history goes on reporting exactly the releases it had. Either way the scheduler
//! does start the rollout — the service moves onto a new `Deployment` of its own — and a call
//! that starts no rollout at all (a scale, or an update that states what the service already
//! holds) records nothing.
//!
//! The docs the rule is read off:
//!
//! * `ListServiceDeployments`: "This operation lists all the service deployments that meet the
//!   specified filter criteria. A service deployment happens when you release a software
//!   update for the service. You route traffic from the running service revisions to the new
//!   service revison."
//! * `ServiceRevision`: "A service revision contains a record of the workload configuration
//!   Amazon ECS is attempting to deploy. Whenever you create or deploy a service, Amazon ECS
//!   automatically creates and captures the configuration that you're trying to deploy in the
//!   service revision."
//! * `UpdateService$forceNewDeployment`: "Determines whether to force a new deployment of the
//!   service. By default, deployments aren't forced. You can use this option to start a new
//!   deployment with no service definition changes. For example, you can update a service's
//!   tasks to use a newer Docker image with the same image/tag combination
//!   (`my_image:latest`) or to roll Fargate tasks onto a newer platform version."
//! * `Service$desiredCount`: "The desired number of instantiations of the task definition to
//!   keep running on the service."
//! * `Service$currentServiceDeployment`: "The ARN of the current service deployment."
//!
//! The rows differ along what the rule generalises over: the task count the service wants
//! (none, and some), WHAT the update states (the force flag alone, the force flag beside a
//! count, another task-definition revision, a count alone, nothing at all), and so whether the
//! call releases a revision, starts a rollout, and is recorded.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{cluster_with_capacity, list, ok, register_definition, service, string};

/// The cluster every service of this suite is created in.
const CLUSTER: &str = "rollouthistory";

/// One row: what the `UpdateService` states, and what the call is expected to do — start a
/// rollout (a `Deployment` of its own) and, separately, be recorded as a service deployment.
struct Row {
    name: &'static str,
    patch: Value,
    releases: bool,
    starts_a_rollout: bool,
    is_recorded: bool,
}

/// One service, as `DescribeServices` reports it.
async fn describe(router: &MultiServiceRouter, name: &str, case: &str) -> Value {
    let body = ok(
        router,
        "DescribeServices",
        json!({ "cluster": CLUSTER, "services": [name] }),
        case,
    )
    .await;
    list(&body, "services", case)
        .first()
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: expected {name} to be described, got {body}"))
}

/// The id of the `PRIMARY` deployment the service reports — the rollout the scheduler is
/// making.
fn primary_deployment_id(reported: &Value, case: &str) -> String {
    let deployments = list(reported, "deployments", case);
    let primary = deployments
        .iter()
        .find(|deployment| deployment["status"] == json!("PRIMARY"))
        .unwrap_or_else(|| panic!("case {case:?}: expected a PRIMARY deployment, got {reported}"));
    string(primary, "id", case)
}

/// Every deployment the service's history reports, newest first.
async fn history(router: &MultiServiceRouter, name: &str, case: &str) -> Vec<Value> {
    let body = ok(
        router,
        "ListServiceDeployments",
        json!({ "cluster": CLUSTER, "service": name }),
        case,
    )
    .await;
    list(&body, "serviceDeployments", case)
}

/// What the service's history and its own report say about the rollout it is on.
#[derive(Debug, PartialEq, Eq)]
struct Standing {
    recorded: usize,
    newest_recorded: Option<String>,
    current_deployment: Option<String>,
    primary_deployment_id: String,
    current_revision: String,
}

/// Read both surfaces for `name`: the history `ListServiceDeployments` reports and the
/// rollout `DescribeServices` reports, so a row can assert they agree.
async fn standing(router: &MultiServiceRouter, name: &str, case: &str) -> Standing {
    let recorded = history(router, name, case).await;
    let reported = describe(router, name, case).await;
    Standing {
        recorded: recorded.len(),
        newest_recorded: recorded
            .first()
            .map(|deployment| string(deployment, "serviceDeploymentArn", case)),
        current_deployment: reported["currentServiceDeployment"]
            .as_str()
            .map(str::to_string),
        primary_deployment_id: primary_deployment_id(&reported, case),
        current_revision: string(
            list(&reported, "currentServiceRevisions", case)
                .first()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: expected a current service revision, got {reported}")
                }),
            "arn",
            case,
        ),
    }
}

/// Create a service of `family` that wants `desired` tasks, and answer its name.
async fn create_service(
    router: &MultiServiceRouter,
    name: &str,
    family: &str,
    desired: i64,
    case: &str,
) -> Value {
    let body = ok(
        router,
        "CreateService",
        json!({
            "cluster": CLUSTER,
            "serviceName": name,
            "taskDefinition": family,
            "desiredCount": desired,
            "launchType": "EC2",
        }),
        case,
    )
    .await;
    body["service"].clone()
}

/// Drive one table of rows against a service that wants `desired` tasks to start with.
async fn walk(
    router: &MultiServiceRouter,
    name: &str,
    desired: i64,
    first_revision: &str,
    rows: &[Row],
) {
    let case = "the create's own release";
    let created = create_service(router, name, first_revision, desired, case).await;
    // The create released the service's first revision, so it is recorded whatever the task
    // count — including a service that wants none.
    let mut before = standing(router, name, case).await;
    assert_eq!(
        before.recorded, 1,
        "case {case:?}: expected the create's release to be recorded once, got {before:?}"
    );
    assert_eq!(
        before.current_deployment.as_deref(),
        Some(string(&created, "currentServiceDeployment", case).as_str()),
        "case {case:?}: the recorded deployment is the one the create reported, got {before:?}"
    );
    assert_eq!(
        before.current_deployment, before.newest_recorded,
        "case {case:?}: the service is on the newest recorded deployment, got {before:?}"
    );

    for row in rows {
        let case = row.name;
        let mut request = json!({ "cluster": CLUSTER, "service": name });
        for (member, value) in row.patch.as_object().expect("the patch is an object") {
            request[member] = value.clone();
        }
        let answered = ok(router, "UpdateService", request, case).await;
        let after = standing(router, name, case).await;

        let expected = before.recorded + usize::from(row.is_recorded);
        assert_eq!(
            after.recorded, expected,
            "case {case:?}: expected {expected} recorded deployment(s), got {after:?}"
        );
        assert_eq!(
            after.primary_deployment_id != before.primary_deployment_id,
            row.starts_a_rollout,
            "case {case:?}: expected starts_a_rollout={}, got {after:?} against {before:?}",
            row.starts_a_rollout
        );
        assert_eq!(
            after.current_revision != before.current_revision,
            row.releases,
            "case {case:?}: expected releases={}, got {after:?} against {before:?}",
            row.releases
        );
        if row.is_recorded {
            assert_ne!(
                after.newest_recorded, before.newest_recorded,
                "case {case:?}: a recorded rollout is recorded under a deployment of its own, \
                 got {after:?}"
            );
        } else {
            assert_eq!(
                after.newest_recorded, before.newest_recorded,
                "case {case:?}: a rollout that is not recorded leaves the history as it was, \
                 got {after:?}"
            );
        }
        // Whatever it recorded, the service is on the newest deployment its history holds —
        // the release it is running — and the update answers with the same ARN the reads do.
        assert_eq!(
            after.current_deployment, after.newest_recorded,
            "case {case:?}: the service is on the newest recorded deployment, got {after:?}"
        );
        assert_eq!(
            answered["service"]["currentServiceDeployment"]
                .as_str()
                .map(str::to_string),
            after.current_deployment,
            "case {case:?}: the update answers with the deployment the reads report, \
             got {answered}"
        );
        before = after;
    }
}

#[tokio::test]
async fn a_rollout_is_recorded_as_a_service_deployment_only_where_it_deploys_a_revision() {
    let router = service();
    let case = "setup";
    cluster_with_capacity(&router, CLUSTER, case).await;
    // Three revisions of one family, so a row can release another revision in each walk.
    let first_revision = register_definition(&router, "historyfamily", case).await;
    let second_revision = register_definition(&router, "historyfamily", case).await;
    let third_revision = register_definition(&router, "historyfamily", case).await;

    // A service that wants NO task: a forced redeployment has no task to re-roll, so it
    // starts a rollout the history does not record — until the same call also gives the
    // service tasks to run, or releases another revision.
    let idle: [Row; 5] = [
        Row {
            name: "an update that states nothing, on a service that wants no task",
            patch: json!({}),
            releases: false,
            starts_a_rollout: false,
            is_recorded: false,
        },
        Row {
            name: "forceNewDeployment alone, on a service that wants no task",
            patch: json!({ "forceNewDeployment": true }),
            releases: false,
            starts_a_rollout: true,
            is_recorded: false,
        },
        Row {
            name: "the task definition revision the service already runs, forced",
            patch: json!({ "taskDefinition": first_revision.clone(), "forceNewDeployment": true }),
            releases: false,
            starts_a_rollout: true,
            is_recorded: false,
        },
        Row {
            name: "another task definition revision, on a service that wants no task",
            patch: json!({ "taskDefinition": second_revision.clone() }),
            releases: true,
            starts_a_rollout: true,
            is_recorded: true,
        },
        Row {
            name: "forceNewDeployment beside a count the service can roll",
            patch: json!({ "forceNewDeployment": true, "desiredCount": 1 }),
            releases: false,
            starts_a_rollout: true,
            is_recorded: true,
        },
    ];
    walk(&router, "idle", 0, &first_revision, &idle).await;

    // And a service that wants tasks: there a forced redeployment re-rolls them, so it is
    // recorded like any release, while a count change alone starts no rollout at all.
    let running: [Row; 4] = [
        Row {
            name: "forceNewDeployment alone, on a service that wants tasks",
            patch: json!({ "forceNewDeployment": true }),
            releases: false,
            starts_a_rollout: true,
            is_recorded: true,
        },
        Row {
            name: "a desired count of its own",
            patch: json!({ "desiredCount": 2 }),
            releases: false,
            starts_a_rollout: false,
            is_recorded: false,
        },
        Row {
            name: "another task definition revision, on a service that wants tasks",
            patch: json!({ "taskDefinition": third_revision.clone() }),
            releases: true,
            starts_a_rollout: true,
            is_recorded: true,
        },
        Row {
            name: "the count the service already wants, re-stated",
            patch: json!({ "desiredCount": 2 }),
            releases: false,
            starts_a_rollout: false,
            is_recorded: false,
        },
    ];
    walk(&router, "running", 1, &first_revision, &running).await;
}
