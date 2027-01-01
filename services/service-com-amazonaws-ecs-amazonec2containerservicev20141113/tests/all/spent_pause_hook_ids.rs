// SPDX-License-Identifier: CC0-1.0

//! A `hookId` that has already had its action taken, presented again to
//! `ContinueServiceDeployment`, driven end to end over the shared wire harness in
//! [`crate::ecs_wire`].
//!
//! The rule under test:
//!
//! > `ContinueServiceDeployment` resolves its `hookId` ONLY against the hook the named rollout
//! > is currently waiting at. The id is a one-shot capability on that one wait and the
//! > operation carries no idempotency token, so every other well-formed `hookId` — one of the
//! > rollout's own hooks whose action has already been taken, or a live id of a DIFFERENT
//! > rollout — is refused `InvalidParameterException` with the one sentence that states it, and
//! > writes nothing: the hook that IS waiting keeps its wait, the rollout keeps its status and
//! > its stage, and the live id still releases the pause afterwards.
//!
//! The docs the rule is read off:
//!
//! * `ContinueServiceDeployment`: "Continues or rolls back an Amazon ECS service deployment
//!   that is paused at a lifecycle hook. ... To find the hookId of the paused hook, call
//!   DescribeServiceDeployments and inspect the lifecycleHookDetails field."
//! * `ContinueServiceDeployment$hookId`: "The ID of the paused lifecycle hook to act on."
//! * `ContinueServiceDeployment$action`: "CONTINUE - Proceeds the deployment to the next
//!   lifecycle stage. ROLLBACK - Rolls back the deployment to the previous service revision."
//! * `DeploymentLifecycleHookDetail$status`: "Valid values include AWAITING_ACTION,
//!   IN_PROGRESS, SUCCEEDED, FAILED, and TIMED_OUT."
//! * `InvalidParameterException`: "The specified parameter isn't valid."
//!
//! The rows differ along what the rule generalises over: which PAIR of lifecycle stages the two
//! pauses sit at (so the spent id belongs to a stage the rollout has LEFT), which action is
//! presented on the spent id, and whether the id is spent or belongs to another rollout
//! altogether. Every wait is on a CONDITION, looked for again until it holds; nothing asserts
//! on how long anything took.
//!
//! The sibling suites pin the neighbouring readings: [`crate::pause_hooks_sharing_a_stage`] for
//! several hooks at ONE stage, [`crate::service_deployment_lifecycle_hooks`] for one hook per
//! stage, and [`crate::refusal_classes_and_validation_order`] for the order the refusals are
//! decided in.

use serde_json::json;

use crate::ecs_wire::{cluster_with_capacity, ok, refusal, register_definition, service, string};
use crate::pause_hooks_sharing_a_stage::{
    configuration, continue_deployment, describe_deployment, pause_hook, poll_deployment,
    waiting_hook_ids,
};

/// The cluster every service below is created in.
const CLUSTER: &str = "spenthooks";

/// The `ServiceDeploymentStatus` of a rollout that is still under way.
const IN_PROGRESS: &str = "IN_PROGRESS";

/// The modelled error a `hookId` naming no hook this call can act on earns.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// The whole sentence such a `hookId` is refused with: fixed text, nothing of the request or of
/// the state interpolated, and it names a COMPLETED hook first.
const HOOK_UNAVAILABLE: &str = "Provided hookId is either completed, unavailable, or not \
                               associated with the given Resource ARN";

/// The two actions `DeploymentLifecycleHookAction` carries, both of which are refused on an id
/// that is no longer the rollout's outstanding one.
const ACTIONS: [&str; 2] = ["CONTINUE", "ROLLBACK"];

/// `(case, the stage the first pause sits at, the stage the second sits at)`.
///
/// The stages are `PAUSE`-hook lifecycle stages of
/// `smithy_query(query="shape", shape="DeploymentLifecycleHookStage")`, paired so the second
/// one is reached only after the first has been left.
const STAGE_PAIRS: [(&str, &str, &str); 3] = [
    (
        "the scale-up pauses",
        "PRE_SCALE_UP",
        "POST_SCALE_UP",
    ),
    (
        "the test-traffic pauses",
        "POST_SCALE_UP",
        "POST_TEST_TRAFFIC_SHIFT",
    ),
    (
        "a reconcile pause and a production-traffic pause",
        "RECONCILE_SERVICE",
        "POST_PRODUCTION_TRAFFIC_SHIFT",
    ),
];

/// Create a service whose rollout pauses at `first` and then at `second`, and answer
/// `(the rollout's ARN, the hookId it is waiting at)`.
async fn rollout_paused_at_two_stages(
    router: &smithy_server_runtime::MultiServiceRouter,
    index: usize,
    first: &str,
    second: &str,
    case: &str,
) -> (String, String) {
    let family = format!("spenthook{index}");
    let definition = register_definition(router, &family, case).await;
    let name = format!("spenthook-service-{index}");
    let body = ok(
        router,
        "CreateService",
        json!({
            "cluster": CLUSTER,
            "serviceName": name,
            "taskDefinition": definition,
            "desiredCount": 1,
            "launchType": "EC2",
            "deploymentConfiguration": configuration(vec![
                pause_hook(&[first]),
                pause_hook(&[second]),
            ]),
        }),
        case,
    )
    .await;
    let arn = string(&body["service"], "currentServiceDeployment", case);
    let paused = poll_deployment(router, &arn, "the first pause to be reached", case, |held| {
        !waiting_hook_ids(held, case).is_empty()
    })
    .await;
    let waiting = waiting_hook_ids(&paused, case);
    assert_eq!(
        waiting.len(),
        1,
        "case {case:?}: expected exactly one hook waiting at the first pause, got {paused}"
    );
    (arn, waiting[0].clone())
}

/// RULE: once a `hookId`'s action has been taken, the id is spent — presented again at the
/// rollout's NEXT pause, with either action, it is refused with the one sentence that states
/// the id names no hook this call can act on, the rollout is untouched, and the id the rollout
/// IS waiting at still releases that pause.
#[tokio::test]
async fn a_spent_hook_id_is_refused_at_the_next_pause() {
    let router = service();
    cluster_with_capacity(&router, CLUSTER, "capacity").await;

    for (index, (case, first_stage, second_stage)) in STAGE_PAIRS.iter().enumerate() {
        let (arn, first) =
            rollout_paused_at_two_stages(&router, index, first_stage, second_stage, case).await;

        // The id the rollout reports is the one this call acts on: taking its action closes
        // that wait and the rollout travels on to its next hooked stage, which waits under a
        // hookId of its own.
        let answered = continue_deployment(&router, &arn, &first, "CONTINUE", case).await;
        assert_eq!(
            answered, arn,
            "case {case:?}: expected the continued rollout's own ARN, got {answered:?}"
        );
        let standing = poll_deployment(
            &router,
            &arn,
            "the rollout to come to wait at its second pause",
            case,
            |held| waiting_hook_ids(held, case).iter().any(|id| *id != first),
        )
        .await;
        let waiting = waiting_hook_ids(&standing, case);
        assert_eq!(
            waiting.len(),
            1,
            "case {case:?}: expected exactly one hook waiting at the second pause, got {standing}"
        );
        let second = waiting[0].clone();
        assert_ne!(
            second, first,
            "case {case:?}: expected the second pause to wait under an id of its own"
        );

        // The spent id names a hook this call can no longer act on, whichever action it is
        // presented with.
        for action in ACTIONS {
            let (code, message) = refusal(
                &router,
                "ContinueServiceDeployment",
                json!({
                    "serviceDeploymentArn": &arn,
                    "hookId": &first,
                    "action": action,
                }),
                case,
            )
            .await;
            assert_eq!(
                (code.as_str(), message.as_str()),
                (INVALID_PARAMETER, HOOK_UNAVAILABLE),
                "case {case:?}: expected {action} on the spent id to be refused, got {code} with \
                 {message:?}"
            );
            // Nothing moved: the outstanding hook keeps its wait and the rollout keeps the
            // status and the stage it stood in.
            let after = describe_deployment(&router, &arn, case).await;
            assert_eq!(
                (
                    waiting_hook_ids(&after, case),
                    after["status"].clone(),
                    after["lifecycleStage"].clone()
                ),
                (
                    vec![second.clone()],
                    json!(IN_PROGRESS),
                    standing["lifecycleStage"].clone()
                ),
                "case {case:?}: expected {action} on the spent id to write nothing, got {after}"
            );
        }

        // And the id the rollout IS waiting at still opens the gate, so the refusals above are
        // about the spent id and not about the call.
        let answered = continue_deployment(&router, &arn, &second, "CONTINUE", case).await;
        assert_eq!(
            answered, arn,
            "case {case:?}: expected the outstanding id to still release its pause, got \
             {answered:?}"
        );
    }
}

/// RULE, on the other half of the same sentence: a `hookId` that is live but belongs to a
/// DIFFERENT rollout is not associated with the resource the request names, so it earns the
/// same refusal and leaves both rollouts waiting exactly where they were.
#[tokio::test]
async fn a_live_hook_id_of_another_rollout_is_refused() {
    let case = "a live hookId of another rollout";
    let router = service();
    cluster_with_capacity(&router, CLUSTER, "capacity").await;

    let (one, one_hook) =
        rollout_paused_at_two_stages(&router, 10, "PRE_SCALE_UP", "POST_SCALE_UP", case).await;
    let (other, other_hook) =
        rollout_paused_at_two_stages(&router, 11, "PRE_SCALE_UP", "POST_SCALE_UP", case).await;
    assert_ne!(
        one_hook, other_hook,
        "case {case:?}: expected each rollout to mint its own hookId"
    );

    for (arn, foreign) in [(&one, &other_hook), (&other, &one_hook)] {
        for action in ACTIONS {
            let (code, message) = refusal(
                &router,
                "ContinueServiceDeployment",
                json!({
                    "serviceDeploymentArn": arn,
                    "hookId": foreign,
                    "action": action,
                }),
                case,
            )
            .await;
            assert_eq!(
                (code.as_str(), message.as_str()),
                (INVALID_PARAMETER, HOOK_UNAVAILABLE),
                "case {case:?}: expected {action} with another rollout's id to be refused, got \
                 {code} with {message:?}"
            );
        }
    }

    // Both rollouts still wait where they were, under the ids they published.
    for (arn, own) in [(&one, &one_hook), (&other, &other_hook)] {
        let held = describe_deployment(&router, arn, case).await;
        assert_eq!(
            (waiting_hook_ids(&held, case), held["status"].clone()),
            (vec![own.clone()], json!(IN_PROGRESS)),
            "case {case:?}: expected the refused calls to write nothing, got {held}"
        );
    }
}
