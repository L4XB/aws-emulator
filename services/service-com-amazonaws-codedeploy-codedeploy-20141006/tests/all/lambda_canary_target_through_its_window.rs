// SPDX-License-Identifier: CC0-1.0

//! What a Lambda deployment's OWN target reads back as while its canary window
//! holds and after that deployment is stopped, driven over the wire.
//!
//! RULE: a deployment registers the targets its revision and its deployment group
//! resolve when it is created, so every reader of one target of a RUNNING
//! deployment answers the deployment's own target under the id it was resolved
//! under — `GetDeploymentTarget` is not a reader of the deployment's OUTCOME: a
//! deployment still walking the increments its traffic routing configuration
//! describes answers that target with the detail of its compute platform, and goes
//! on answering it once the deployment has been stopped. For the Lambda compute
//! platform the target is the alias traffic is shifted on, so its id is
//! `<functionName>:<alias>`, the function the deployment deployed NAMES it ("for
//! deployments that use the Lambda compute platform, the target IDs are the names
//! of Lambda functions",
//! `smithy_query(query="doc",shape="BatchGetDeploymentTargetsInput",member="targetIds")`),
//! its `targetArn` is the alias-qualified function ARN and its
//! `lambdaFunctionInfo.targetVersionWeight` is the share of the production traffic
//! the increment carried out so far put on the version being deployed
//! (`smithy_query(query="doc",shape="LambdaFunctionInfo",member="targetVersionWeight")`).
//!
//! `tests/all/lambda_deployment_target_identity.rs` holds the identity of that
//! target for a deployment that RAN TO ITS END; this suite is about the window
//! before it — the canary hold, in which a progress poller reads the target it
//! will read for the rest of the deployment's life — and about the same read after
//! a stop.
//!
//! The rows differ along what the rule composes the answer from: the canary share
//! the first increment moves, the function and the alias the AppSpec names (so no
//! id is a prefix of another), and the versions it moves between. How LONG the
//! canary is held for is not one of those, so every row asks for the one window a
//! case that reads inside a window asks for
//! ([`super::lambda_traffic_shifting::HOLDING_INTERVAL_MINUTES`]): every read below
//! answers only while that increment holds. The harness is
//! [`super::lambda_traffic_shifting`]'s, with Lambda mounted beside CodeDeploy on
//! one engine, so every case goes through the front door a client uses.

use serde_json::{json, Value};

use crate::codedeploy_lifecycle::{
    error_code, poll_deployment_until, Emulator, DEFAULT_REGION, POLL_DEADLINE, POLL_INTERVAL,
};
use crate::lambda_traffic_shifting::{
    appspec_revision, function_with_alias, lambda_group, traffic_routing,
    HOLDING_INTERVAL_MINUTES, SHIFT_WINDOW_DEADLINE,
};

/// The `TargetStatus` a target of a deployment that is still running reports
/// (`smithy_query(query="shape",shape="TargetStatus")`: Pending | InProgress |
/// Succeeded | Failed | Skipped | Unknown | Ready).
const IN_PROGRESS: &str = "InProgress";

/// The `TargetStatus` of the target a stop caught mid-shift: the move had begun
/// and will never be completed.
const FAILED: &str = "Failed";

/// One row: the canary the deployment shifts traffic in, and the alias of the
/// function its AppSpec moves.
struct Canary {
    case: &'static str,
    function: &'static str,
    alias: &'static str,
    current_version: &'static str,
    target_version: &'static str,
    /// How many versions of the function are published, so the row's
    /// `TargetVersion` exists to be moved to.
    versions: usize,
    /// `canaryPercentage`: the share of the traffic the first of the two
    /// increments moves.
    canary_percentage: i32,
}

/// Create a deployment of `revision`, answering the id CodeDeploy minted.
async fn deploy(emulator: &Emulator, application: &str, group: &str, revision: &Value) -> String {
    emulator
        .ok(
            "CreateDeployment",
            json!({
                "applicationName": application,
                "deploymentGroupName": group,
                "revision": revision,
            }),
        )
        .await["deploymentId"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// Read one target of `deployment`, answering the HTTP status and the
/// `deploymentTarget` the call carried.
async fn read_target(emulator: &Emulator, deployment: &str, target_id: &str) -> (u16, Value) {
    let (status, body) = emulator
        .call(
            "GetDeploymentTarget",
            json!({"deploymentId": deployment, "targetId": target_id}),
        )
        .await;
    (status, body["deploymentTarget"].clone())
}

/// The `lambdaTarget` of `deployment` under `target_id` once the canary's own
/// share of the traffic is on the target version, which is what the clock owes the
/// deployment at the instant it starts.
///
/// Waits for the CONDITION — the weight the first increment puts there — rather
/// than for a span of time: the increment is carried out whether or not anybody
/// polls. A share PAST the canary's is not a condition still to come: the
/// deployment has carried out a later increment of its shift, so the window this
/// read is taken in has closed and no later read brings the canary's share back —
/// the case says exactly that, at once, rather than waiting out a budget it can no
/// longer be satisfied inside.
async fn target_once_canary_holds(
    emulator: &Emulator,
    deployment: &str,
    target_id: &str,
    weight: f64,
    case: &str,
) -> Value {
    let deadline = std::time::Instant::now() + SHIFT_WINDOW_DEADLINE;
    loop {
        let (status, target) = read_target(emulator, deployment, target_id).await;
        let reported = target["lambdaTarget"]["lambdaFunctionInfo"]["targetVersionWeight"].as_f64();
        if status == 200 && reported == Some(weight) {
            return target;
        }
        assert!(
            status != 200 || reported.is_none_or(|reported| reported <= weight),
            "case {case:?}: expected the canary's share {weight} of the traffic on the target, \
             but the deployment has already carried out a later increment of its shift, so the \
             window this read is taken in has closed, last read {status} {target:?}"
        );
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: expected the canary's share {weight} of the traffic on the target \
             within {SHIFT_WINDOW_DEADLINE:?}, last read {status} {target:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// RULE: a Lambda deployment's own target is registered when the deployment is
/// created, so while the deployment is still holding its canary every reader
/// answers it — under the alias-qualified id the deployment resolved, with the
/// alias-qualified function ARN and the canary's share of the traffic on the
/// version being deployed — and the id that names it to a reader is the function
/// the deployment deployed, in any form such an id takes. Stopping the deployment
/// does not take that target away: the same read answers the same target, now
/// reporting the outcome the stop left it with.
#[tokio::test]
async fn a_lambda_target_reads_back_while_its_canary_holds_and_after_a_stop() {
    let rows: &[Canary] = &[
        Canary {
            case: "the conventional ten-percent canary",
            function: "canary-window-orders",
            alias: "serving",
            current_version: "1",
            target_version: "2",
            versions: 2,
            canary_percentage: 10,
        },
        Canary {
            case: "a quarter of the traffic, on another alias of a differently named function",
            function: "canary-window-payments",
            alias: "blue",
            // The fixture points the alias at version 1, and an AppSpec describes a
            // move OFF the version the alias is on — a `CurrentVersion` the alias
            // has already moved past is a shift CodeDeploy does not carry out — so
            // this row moves it from there to the last version the function
            // publishes, as `tests/all/lambda_deployment_target_identity.rs` does.
            current_version: "1",
            target_version: "3",
            versions: 3,
            canary_percentage: 25,
        },
        Canary {
            case: "half the traffic, on an alias whose name repeats the function's",
            function: "canary-window-checkout",
            alias: "canary-window-checkout",
            current_version: "1",
            target_version: "2",
            versions: 2,
            canary_percentage: 50,
        },
    ];

    let emulator = Emulator::with_lambda();
    for row in rows {
        let case = row.case;
        function_with_alias(&emulator, row.function, row.versions, row.alias).await;
        // This row's AppSpec moves the alias off `current_version`, so the alias has
        // to BE on that version when the deployment is created: the harness points a
        // new alias at version 1, and CodeDeploy fails a deployment whose AppSpec
        // names a `CurrentVersion` the alias is no longer on.
        if row.current_version != "1" {
            emulator
                .lambda_ok(
                    case,
                    "PUT",
                    &format!(
                        "/2015-03-31/functions/{}/aliases/{}",
                        row.function, row.alias
                    ),
                    json!({"FunctionVersion": row.current_version}),
                    200,
                )
                .await;
        }
        let application = format!("{}-app", row.function);
        let group = lambda_group(
            &emulator,
            &application,
            Some(traffic_routing(
                "TimeBasedCanary",
                i64::from(row.canary_percentage),
                HOLDING_INTERVAL_MINUTES,
            )),
            &json!({}),
        )
        .await;
        let deployment = deploy(
            &emulator,
            &application,
            &group,
            &appspec_revision(
                row.function,
                row.alias,
                row.current_version,
                row.target_version,
            ),
        )
        .await;

        // The id the deployment resolved its one target under, and the ARN of the
        // resource that target names: the function, qualified by the alias the
        // traffic moves on, in the emulator's own account and the region the
        // request was signed for.
        let target_id = format!("{}:{}", row.function, row.alias);
        let expected_arn = format!(
            "arn:aws:lambda:{DEFAULT_REGION}:{}:function:{target_id}",
            engine::emulator_account_id()
        );
        let weight = f64::from(row.canary_percentage) / 100.0;

        // The target of the deployment while it is still holding its canary: the
        // read a progress poller makes, answered rather than refused.
        let target =
            target_once_canary_holds(&emulator, &deployment, &target_id, weight, case).await;
        assert_eq!(
            target["deploymentTargetType"].as_str(),
            Some("LambdaTarget"),
            "case {case:?}: expected the target carried as a LambdaTarget, got {target:?}"
        );
        let lambda_target = &target["lambdaTarget"];
        assert_eq!(
            (
                lambda_target["targetId"].as_str(),
                lambda_target["deploymentId"].as_str(),
                lambda_target["targetArn"].as_str(),
                lambda_target["status"].as_str(),
            ),
            (
                Some(target_id.as_str()),
                Some(deployment.as_str()),
                Some(expected_arn.as_str()),
                Some(IN_PROGRESS),
            ),
            "case {case:?}: expected the running deployment's own target under {target_id:?} \
             with the ARN {expected_arn:?}, got {lambda_target:?}"
        );
        // What it reports about the function: the move the AppSpec declared, with
        // the canary's share of the production traffic on the version being
        // deployed.
        assert_eq!(
            lambda_target["lambdaFunctionInfo"],
            json!({
                "functionName": row.function,
                "functionAlias": row.alias,
                "currentVersion": row.current_version,
                "targetVersion": row.target_version,
                "targetVersionWeight": weight,
            }),
            "case {case:?}: expected the declared move with the canary's share {weight} on the \
             target version, got {lambda_target:?}"
        );
        // The deployment really is still in flight: the window the canary holds
        // open is the window these reads were taken in.
        let info = emulator
            .ok("GetDeployment", json!({"deploymentId": deployment}))
            .await["deploymentInfo"]
            .clone();
        assert_eq!(
            info["status"].as_str(),
            Some(IN_PROGRESS),
            "case {case:?}: expected the deployment to be in flight while its canary holds, got \
             {info:?}"
        );

        // The listing of the running deployment's targets hands out that same id,
        // so a client that lists and then describes reads the target it listed.
        let listed = emulator
            .ok("ListDeploymentTargets", json!({"deploymentId": deployment}))
            .await["targetIds"]
            .clone();
        assert_eq!(
            listed,
            json!([target_id]),
            "case {case:?}: expected the running deployment to list exactly {target_id:?}, got \
             {listed:?}"
        );
        // And the batch reader answers the same document for it, so the two
        // readers cannot report one target differently mid-window.
        let batched = emulator
            .ok(
                "BatchGetDeploymentTargets",
                json!({"deploymentId": deployment, "targetIds": [target_id.clone()]}),
            )
            .await;
        assert_eq!(
            batched["deploymentTargets"][0], target,
            "case {case:?}: expected the batch reader to answer the same target, got {batched:?}"
        );
        // Every id naming the FUNCTION this deployment deployed names its one
        // target, in the bare and in the alias-qualified form, and an id naming
        // another function names no target of it.
        for named in [
            row.function.to_string(),
            format!("{}:{}", row.function, "standby"),
        ] {
            let (status, answered) = read_target(&emulator, &deployment, &named).await;
            assert_eq!(
                (status, answered["lambdaTarget"]["targetId"].as_str()),
                (200, Some(target_id.as_str())),
                "case {case:?}: expected {named:?} to name the deployment's one target, got \
                 {status} {answered:?}"
            );
        }
        let (status, body) = emulator
            .call(
                "GetDeploymentTarget",
                json!({
                    "deploymentId": deployment,
                    "targetId": format!("{}-other", row.function),
                }),
            )
            .await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "DeploymentTargetDoesNotExistException"),
            "case {case:?}: expected another function to name no target of this deployment, got \
             {status} {body:?}"
        );

        // Stopping the deployment ends it where it stood; the target it deployed
        // to stays readable, under the same id and with the same identity, now
        // reporting the outcome the interrupted shift left it with.
        emulator
            .ok("StopDeployment", json!({"deploymentId": deployment}))
            .await;
        let stopped = poll_deployment_until(&emulator, &deployment, case, POLL_DEADLINE, |info| {
            info["status"].as_str() == Some("Stopped")
        })
        .await;
        assert_eq!(
            stopped["status"].as_str(),
            Some("Stopped"),
            "case {case:?}: expected the stop to end the deployment, got {stopped:?}"
        );
        let (status, after) = read_target(&emulator, &deployment, &target_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the stopped deployment's target to stay readable, got \
             {status} {after:?}"
        );
        let after_target = &after["lambdaTarget"];
        assert_eq!(
            (
                after_target["targetId"].as_str(),
                after_target["deploymentId"].as_str(),
                after_target["targetArn"].as_str(),
                after_target["status"].as_str(),
            ),
            (
                Some(target_id.as_str()),
                Some(deployment.as_str()),
                Some(expected_arn.as_str()),
                Some(FAILED),
            ),
            "case {case:?}: expected the same target after the stop, reporting the interrupted \
             shift, got {after_target:?}"
        );
        // The canary moved its share of the traffic and the stop moved no more, so
        // the target still reports that share on the version being deployed.
        assert_eq!(
            after_target["lambdaFunctionInfo"],
            lambda_target["lambdaFunctionInfo"],
            "case {case:?}: expected the stop to leave the function info the canary reported, \
             got {after_target:?}"
        );
    }
}
