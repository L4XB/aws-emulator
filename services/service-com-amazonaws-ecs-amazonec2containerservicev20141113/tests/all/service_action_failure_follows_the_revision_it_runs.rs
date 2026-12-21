// SPDX-License-Identifier: CC0-1.0

//! The scheduler's configuration-failure action follows the revision a service RUNS, whatever
//! call put that revision in place — and reaches only the rule scoped to that service.
//!
//! The RULE under test: **the Amazon ECS service scheduler publishes an `ECS Service Action`
//! onto the account's default EventBridge bus whenever it cannot launch the tasks of the
//! revision a service currently runs — `eventName` `SERVICE_TASK_CONFIGURATION_FAILURE`,
//! `eventType` `ERROR`, the cluster it acted in in `clusterArn` and, as `reason`, the very
//! sentence the records hold for the launch it lost (the `Task$stoppedReason` of the stop that
//! launch earned, which is also the `Container$reason` of the container whose image could not
//! be fetched, under `Task$stopCode` `TaskFailedToStart`) — with the envelope's `resources`
//! naming ONLY that service. Which call made that revision the service's current one decides
//! none of it, and because `resources` names one service, a rule whose pattern scopes
//! `resources` to a SIBLING service receives that sibling's progress alone and never this
//! failure, however its `detail.eventName` clause is written.**
//!
//! Sources: the Amazon ECS Developer Guide's service action events for the
//! `eventName`/`eventType` pairs and the `detail` members such an envelope carries;
//! `smithy_query(query="operation", operation="UpdateService")` -> `taskDefinition` ("the
//! family and revision (family:revision) or full ARN of the task definition to run in your
//! service. If a revision is not specified, the latest ACTIVE revision is used") and the
//! returned `Service$serviceArn`; `smithy_query(query="shape",
//! shape="com.amazonaws.ecs#TaskStopCode")` -> EssentialContainerExited, InfrastructureHealth,
//! ServiceSchedulerInitiated, SpotInterruption, TaskFailedToStart, TerminationNotice,
//! UserInitiated; `Container$reason` ("additional details about a running or stopped
//! container"); `PutTargets` ("for Lambda functions, Amazon SNS topics and Amazon SQS queues,
//! EventBridge relies on resource-based policies") for the grant a queue target needs.
//!
//! What this suite adds to [`crate::service_events_on_rules_scoped_before_the_service`],
//! [`crate::service_actions_over_every_placement_network`] and
//! [`crate::service_action_failure_reason`], which drive the same action over rules written
//! before the service, over every placement network and over every answer a registry gives:
//! the rows span HOW the revision the scheduler cannot launch became the service's current one
//! — created straight onto it, and rolled onto it by `UpdateService` after a rollout that had
//! already reached its steady state — so the action is pinned to the launch the scheduler
//! loses rather than to the call that created the service, and the service rolled onto it is
//! read as carrying its own earlier progress beside the failure. The deployment circuit
//! breaker is explicitly off on every service here, so nothing takes the failing revision away
//! from the scheduler while the rules are being judged.
//!
//! Every wait is on a CONDITION, looked for again until it holds; nothing asserts on how long
//! anything took, and the queues are polled with no further Amazon ECS call in the loop.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{container_of, list, ok, string};
use crate::service_events_on_rules_scoped_before_the_service::{
    emulator, predicted_service_arn, public_placement, register,
};
use crate::task_state_change_events::{
    cluster_arn_of, drain, given_queue, given_rule, grant_delivery,
};

/// What the envelopes say about themselves, spelled out here rather than imported from the
/// crate under test, so a wrong constant in the implementation cannot make this suite pass.
const EVENT_SOURCE: &str = "aws.ecs";
const SERVICE_ACTION: &str = "ECS Service Action";
const STEADY_STATE: &str = "SERVICE_STEADY_STATE";
const TASK_CONFIGURATION_FAILURE: &str = "SERVICE_TASK_CONFIGURATION_FAILURE";
const INFO: &str = "INFO";
const ERROR: &str = "ERROR";

/// The error class a container runtime reports an image it could not fetch under, which is the
/// fixed text such a failure's `reason` begins with.
const CANNOT_PULL: &str = "CannotPullContainerError";

/// `Task$stopCode` of a task Amazon ECS never started the containers of.
const TASK_FAILED_TO_START: &str = "TaskFailedToStart";

/// `Task$lastStatus` of a task that has stopped.
const STOPPED: &str = "STOPPED";

/// The cluster every service below runs in, and the container every revision runs its image
/// as (the name [`register`] gives it).
const CLUSTER: &str = "actionrevision";
const CONTAINER: &str = "app";

/// A reference the public gallery this emulator serves publishes a release of, and one into
/// the same repository naming a tag it publishes none under — spelled bare, the way a client
/// names a Docker Official Image.
const RELEASED_IMAGE: &str = "busybox:latest";
const UNRELEASED_IMAGE: &str = "busybox:no-such-release";

/// The healthy sibling every failing service is told apart from, and the family it runs.
const HEALTHY_SERVICE: &str = "healthyrevision";

/// How often a wait looks again, and how long it keeps looking: generous, since every wait is
/// on a CONDITION and stops the instant it holds.
const LOOK_INTERVAL: Duration = Duration::from_millis(50);
const LOOK_BUDGET: Duration = Duration::from_secs(90);

/// How many further looks the sibling's queue is judged silent over, once every failure that
/// was going to be published has been delivered: a rule withholds an action for as long as the
/// bus keeps delivering, so the silence is read over several passes rather than at one instant.
const SETTLE_LOOKS: usize = 5;

/// One row: a service whose current revision names an image reference no registry serves, and
/// HOW that revision became the one it runs.
struct Row {
    case: &'static str,
    /// The service's name, which is also its revision family and the name of its rule.
    service: &'static str,
    /// Whether `UpdateService` rolled the service onto that revision after a rollout that
    /// reached its steady state, rather than `CreateService` starting it there.
    rolled_onto_it: bool,
}

/// The rows span what the rule generalises over: WHICH call made the unlaunchable revision the
/// service's current one.
const ROWS: &[Row] = &[
    Row {
        case: "created straight onto the reference no registry serves",
        service: "createdonbad",
        rolled_onto_it: false,
    },
    Row {
        case: "rolled onto it after a rollout that reached its steady state",
        service: "rolledontobad",
        rolled_onto_it: true,
    },
];

/// One FARGATE service of desired count 1 in [`CLUSTER`] on `task_definition`, placed in
/// `subnet` with `group` and with the deployment circuit breaker explicitly off; answers the
/// `serviceArn` it reports.
async fn create_service(
    router: &MultiServiceRouter,
    case: &str,
    service: &str,
    task_definition: &str,
    subnet: &str,
    group: &str,
) -> String {
    let body = ok(
        router,
        "CreateService",
        json!({
            "cluster": CLUSTER,
            "serviceName": service,
            "taskDefinition": task_definition,
            "desiredCount": 1,
            "launchType": "FARGATE",
            "deploymentConfiguration": {
                "deploymentCircuitBreaker": { "enable": false, "rollback": false },
            },
            "networkConfiguration": {
                "awsvpcConfiguration": {
                    "subnets": [subnet],
                    "securityGroups": [group],
                    "assignPublicIp": "ENABLED",
                }
            },
        }),
        case,
    )
    .await;
    string(&body["service"], "serviceArn", case)
}

/// Whether `held` carries an action named `event_name`.
fn holds(held: &[Value], event_name: &str) -> bool {
    held.iter()
        .any(|envelope| envelope["detail"]["eventName"] == json!(event_name))
}

/// The first envelope of `held` naming `event_name`.
fn named<'held>(case: &str, held: &'held [Value], event_name: &str) -> &'held Value {
    held.iter()
        .find(|envelope| envelope["detail"]["eventName"] == json!(event_name))
        .unwrap_or_else(|| panic!("case {case:?}: expected the action {event_name}, got {held:?}"))
}

/// Read the queue at `url` — and ONLY the queue — again until `settled` holds of everything it
/// has delivered into `held`.
async fn collect_until(
    router: &MultiServiceRouter,
    case: &str,
    url: &str,
    held: &mut Vec<Value>,
    what: &str,
    settled: impl Fn(&[Value]) -> bool,
) {
    let deadline = Instant::now() + LOOK_BUDGET;
    loop {
        held.extend(drain(router, case, url).await);
        if settled(held) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {what}, got {held:?}"
        );
        tokio::time::sleep(LOOK_INTERVAL).await;
    }
}

/// Every STOPPED task of the service `service`, as `DescribeTasks` reports it.
async fn stopped_tasks(router: &MultiServiceRouter, case: &str, service: &str) -> Vec<Value> {
    let listed = ok(
        router,
        "ListTasks",
        json!({ "cluster": CLUSTER, "serviceName": service, "desiredStatus": STOPPED }),
        case,
    )
    .await;
    let arns: Vec<Value> = list(&listed, "taskArns", case);
    if arns.is_empty() {
        return Vec::new();
    }
    let described = ok(
        router,
        "DescribeTasks",
        json!({ "cluster": CLUSTER, "tasks": arns }),
        case,
    )
    .await;
    list(&described, "tasks", case)
}

/// Look again until the service `service` reports a task stopped as one that never started
/// carrying `reason`, and answer that task — the record the action was published from.
async fn lost_launch(
    router: &MultiServiceRouter,
    case: &str,
    service: &str,
    reason: &str,
) -> Value {
    let deadline = Instant::now() + LOOK_BUDGET;
    loop {
        let tasks = stopped_tasks(router, case, service).await;
        let found = tasks.iter().find(|task| {
            task["lastStatus"] == json!(STOPPED)
                && task["stopCode"] == json!(TASK_FAILED_TO_START)
                && task["stoppedReason"] == json!(reason)
        });
        if let Some(found) = found {
            return found.clone();
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected a task of {service} stopped under {TASK_FAILED_TO_START} \
             with the reason {reason:?} the action carried, got {tasks:?}"
        );
        tokio::time::sleep(LOOK_INTERVAL).await;
    }
}

/// Assert of `envelope` that it is a service action about `service_arn` alone, taken in this
/// suite's cluster.
fn assert_about_only(case: &str, envelope: &Value, service_arn: &str) {
    assert_eq!(
        envelope["source"],
        json!(EVENT_SOURCE),
        "case {case:?}: expected the source {EVENT_SOURCE}, got {envelope}"
    );
    assert_eq!(
        envelope["detail-type"],
        json!(SERVICE_ACTION),
        "case {case:?}: expected the detail-type {SERVICE_ACTION}, got {envelope}"
    );
    assert_eq!(
        envelope["resources"],
        json!([service_arn]),
        "case {case:?}: expected resources to name only {service_arn}, got {envelope}"
    );
    assert_eq!(
        envelope["detail"]["clusterArn"],
        json!(cluster_arn_of(CLUSTER)),
        "case {case:?}: expected the cluster the scheduler acted in, got {envelope}"
    );
}

#[tokio::test]
async fn a_failure_action_follows_the_revision_a_service_runs_and_reaches_only_its_own_rule() {
    let case = "two services rolled onto an unpullable revision beside a healthy sibling";
    let router = emulator();
    let (subnet, group) = public_placement(&router, case, "10.83.0.0", "ecs-action-revision").await;

    // The rules are written BEFORE any service exists, each against the ARN a client predicts
    // for the service it is about: the two failing services' own rules, and the sibling's rule,
    // which asks for the failure BY NAME beside the steady state and must still never receive a
    // failure that is not its service's.
    let healthy_arn = predicted_service_arn(CLUSTER, HEALTHY_SERVICE);
    let mut failing_queues: Vec<String> = Vec::new();
    for row in ROWS {
        let (url, queue_arn) = given_queue(&router, row.case, row.service).await;
        given_rule(
            &router,
            row.case,
            row.service,
            json!({
                "source": [EVENT_SOURCE],
                "detail-type": [SERVICE_ACTION],
                "resources": [predicted_service_arn(CLUSTER, row.service)],
            }),
            &queue_arn,
        )
        .await;
        grant_delivery(&router, row.case, &url, &queue_arn).await;
        failing_queues.push(url);
    }
    let (healthy_queue, healthy_queue_arn) = given_queue(&router, case, HEALTHY_SERVICE).await;
    given_rule(
        &router,
        case,
        HEALTHY_SERVICE,
        json!({
            "source": [EVENT_SOURCE],
            "detail-type": [SERVICE_ACTION],
            "resources": [&healthy_arn],
            "detail": { "eventName": [TASK_CONFIGURATION_FAILURE, STEADY_STATE] },
        }),
        &healthy_queue_arn,
    )
    .await;
    grant_delivery(&router, case, &healthy_queue, &healthy_queue_arn).await;

    ok(
        &router,
        "CreateCluster",
        json!({ "clusterName": CLUSTER }),
        case,
    )
    .await;

    // Two revisions of each failing service's family — the released reference and the one no
    // registry serves — and the sibling, which runs the released reference and nothing else.
    let mut unreleased_revisions: Vec<String> = Vec::new();
    let mut failing_arns: Vec<String> = Vec::new();
    for row in ROWS {
        let released = register(&router, row.service, RELEASED_IMAGE, row.case).await;
        let unreleased = register(&router, row.service, UNRELEASED_IMAGE, row.case).await;
        let started_on = if row.rolled_onto_it {
            &released
        } else {
            &unreleased
        };
        failing_arns.push(
            create_service(&router, row.case, row.service, started_on, &subnet, &group).await,
        );
        unreleased_revisions.push(unreleased);
    }
    let healthy_released = register(&router, HEALTHY_SERVICE, RELEASED_IMAGE, case).await;
    let healthy_created = create_service(
        &router,
        case,
        HEALTHY_SERVICE,
        &healthy_released,
        &subnet,
        &group,
    )
    .await;
    assert_eq!(
        healthy_created, healthy_arn,
        "case {case:?}: expected the sibling's minted ARN to be the one its rule was scoped to"
    );

    // What each failing service's own queue has received so far, kept per row: the row rolled
    // onto the bad revision earns its earlier progress here before the update is made at all.
    let mut held: Vec<Vec<Value>> = ROWS.iter().map(|_| Vec::new()).collect();
    for (index, row) in ROWS.iter().enumerate() {
        assert_eq!(
            failing_arns[index],
            predicted_service_arn(CLUSTER, row.service),
            "case {:?}: expected the minted ARN to be the one the rule was scoped to",
            row.case
        );
        if !row.rolled_onto_it {
            continue;
        }
        // The rollout that CAN be launched settles first, which is the progress this row's own
        // queue carries beside the failure that follows it.
        collect_until(
            &router,
            row.case,
            &failing_queues[index],
            &mut held[index],
            "the steady state of the rollout that could be launched",
            |held| holds(held, STEADY_STATE),
        )
        .await;
        let settled = named(row.case, &held[index], STEADY_STATE);
        assert_about_only(row.case, settled, &failing_arns[index]);
        assert_eq!(
            settled["detail"]["eventType"],
            json!(INFO),
            "case {:?}: expected eventType {INFO} on a steady state, got {settled}",
            row.case
        );
        ok(
            &router,
            "UpdateService",
            json!({
                "cluster": CLUSTER,
                "service": row.service,
                "taskDefinition": &unreleased_revisions[index],
            }),
            row.case,
        )
        .await;
    }

    // Each failing service's own rule receives the scheduler's failure on the revision that
    // service now runs, whichever call put it there — with the reason the records hold for the
    // launch it lost.
    for (index, row) in ROWS.iter().enumerate() {
        collect_until(
            &router,
            row.case,
            &failing_queues[index],
            &mut held[index],
            "the configuration failure of the revision the service runs",
            |held| holds(held, TASK_CONFIGURATION_FAILURE),
        )
        .await;
        let envelope = named(row.case, &held[index], TASK_CONFIGURATION_FAILURE);
        assert_about_only(row.case, envelope, &failing_arns[index]);
        assert_eq!(
            envelope["detail"]["eventType"],
            json!(ERROR),
            "case {:?}: expected eventType {ERROR}, got {envelope}",
            row.case
        );
        let reason = envelope["detail"]["reason"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert!(
            reason.starts_with(CANNOT_PULL),
            "case {:?}: expected detail.reason to begin {CANNOT_PULL:?}, got {reason:?}",
            row.case
        );
        assert!(
            reason.contains(UNRELEASED_IMAGE),
            "case {:?}: expected detail.reason to name the reference {UNRELEASED_IMAGE:?} the \
             revision asks for, got {reason:?}",
            row.case
        );

        // And the record the action was published FROM says the same: the stop a launch that
        // was never made earns, on the container whose image could not be fetched.
        let lost = lost_launch(&router, row.case, row.service, &reason).await;
        assert_eq!(
            lost["taskDefinitionArn"],
            json!(&unreleased_revisions[index]),
            "case {:?}: expected the lost launch to belong to the revision the service runs, \
             got {lost}",
            row.case
        );
        let container = container_of(&lost, CONTAINER, row.case);
        assert_eq!(
            container["reason"],
            json!(&reason),
            "case {:?}: expected the container's reason to be the one the action carried \
             ({reason:?}), got {container}",
            row.case
        );
    }

    // The sibling's rule: its own steady state, and never a failure of either service beside
    // it — not even though its pattern asks for that failure by name, on a bus that is
    // demonstrably publishing both.
    let mut sibling: Vec<Value> = Vec::new();
    collect_until(
        &router,
        case,
        &healthy_queue,
        &mut sibling,
        "the sibling's own steady state",
        |held| holds(held, STEADY_STATE),
    )
    .await;
    let settled = named(case, &sibling, STEADY_STATE);
    assert_about_only(case, settled, &healthy_arn);
    assert_eq!(
        settled["detail"]["eventType"],
        json!(INFO),
        "case {case:?}: expected eventType {INFO} on a steady state, got {settled}"
    );
    for _ in 0..SETTLE_LOOKS {
        sibling.extend(drain(&router, case, &healthy_queue).await);
        assert!(
            !holds(&sibling, TASK_CONFIGURATION_FAILURE),
            "case {case:?}: expected no failure of another service on a queue scoped to the \
             sibling, got {sibling:?}"
        );
        tokio::time::sleep(LOOK_INTERVAL).await;
    }
}
