// SPDX-License-Identifier: CC0-1.0

//! WHO a Lambda deployment deploys to, over the wire: the IDENTITY of its one
//! deployment target, and what a stop leaves that target reporting.
//!
//! RULE (identity): a Lambda deployment target is the alias traffic is shifted
//! ON, so it is REPORTED by the function AND that alias — `ListDeploymentTargets`
//! reports it as `<functionName>:<alias>`, `GetDeploymentTarget` and
//! `BatchGetDeploymentTargets` answer that id, and the `targetArn` they report is
//! the alias-qualified function ARN. What NAMES it to a reader is the function
//! ("the target IDs are the names of Lambda functions"), so the bare function name
//! and any alias-qualified form of it resolve that one target. Its
//! `lambdaFunctionInfo` names the function, the alias and the two versions the
//! AppSpec moves between, with `targetVersionWeight` the SHARE of the production
//! traffic the target version carries — 1 once the move is complete, and the
//! increment's own share while the shift is still walking its increments.
//!
//! RULE (a stop mid-shift): stopping a deployment ends it where it stood, so a
//! target whose traffic shift the stop interrupted — some of the traffic moved,
//! the rest never moved — is counted under `deploymentOverview.Failed` rather
//! than `Skipped`, and the stopped deployment reports the `rollbackInfo` of the
//! rollback that stop decided on, empty when it created none. An accepted stop
//! answers the `StopStatus` of a stop that has taken effect and CodeDeploy's one
//! FIXED accepted-stop sentence, and a repeat of it answers the same thing and
//! leaves the deployment record exactly as it was.
//!
//! The harness is [`super::lambda_traffic_shifting`]'s — a function with
//! published versions and an alias, an AppSpec that shifts it, and a Lambda
//! deployment group under a traffic routing configuration — with Lambda mounted
//! beside CodeDeploy on one engine; only the cases here are new.

use serde_json::{json, Value};

use crate::codedeploy_lifecycle::{
    error_code, poll_deployment_until, terminal_deployment, Emulator, POLL_DEADLINE,
};
use crate::lambda_traffic_shifting::{
    appspec_revision, function_with_alias, lambda_group, traffic_routing,
    HOLDING_INTERVAL_MINUTES, SHIFT_WINDOW_DEADLINE,
};

/// The lifecycle events a Lambda deployment runs, in the order CodeDeploy runs
/// them: "for Lambda deployments, the available lifecycle hooks are
/// BeforeAllowTraffic and AfterAllowTraffic"
/// (`smithy_query(query="doc",shape="PutLifecycleEventHookExecutionStatus")`),
/// around the traffic move itself.
const LAMBDA_SEQUENCE: &[&str] = &["BeforeAllowTraffic", "AllowTraffic", "AfterAllowTraffic"];

/// The `StopStatus` an accepted stop that has taken effect answers with
/// (`smithy_query(query="shape",shape="StopStatus")`: Pending | Succeeded).
const STOP_SUCCEEDED: &str = "Succeeded";

/// CodeDeploy's accepted-stop sentence: entirely fixed text, no part of which is
/// taken from the request or from state. The model documents `statusMessage` only
/// as "An accompanying status message"
/// (`smithy_query(query="doc",shape="StopDeploymentOutput",member="statusMessage")`),
/// so the sentence itself is recorded behaviour.
const ACCEPTED_STOP_MESSAGE: &str =
    "No more commands will be scheduled for execution in the deployment instances";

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

/// The ids `ListDeploymentTargets` answers for `deployment`.
async fn listed_targets(emulator: &Emulator, deployment: &str) -> Vec<String> {
    emulator
        .ok(
            "ListDeploymentTargets",
            json!({"deploymentId": deployment}),
        )
        .await["targetIds"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|id| id.as_str().map(str::to_string))
        .collect()
}

/// The `deploymentTarget` `GetDeploymentTarget` answers for one id, and the
/// status the call came back with.
async fn read_target(emulator: &Emulator, deployment: &str, target_id: &str) -> (u16, Value) {
    let (status, body) = emulator
        .call(
            "GetDeploymentTarget",
            json!({"deploymentId": deployment, "targetId": target_id}),
        )
        .await;
    (status, body["deploymentTarget"].clone())
}

/// One row of the identity table: the function, the alias on it and the versions
/// its AppSpec moves between.
struct Identity {
    case: &'static str,
    function: &'static str,
    alias: &'static str,
    current_version: &'static str,
    target_version: &'static str,
    /// How many versions of the function are published, so the row's
    /// `TargetVersion` exists to be moved to.
    versions: usize,
}

/// RULE: a Lambda deployment's target is reported under the function and the
/// alias its AppSpec shifts traffic on — the listing hands out
/// `<functionName>:<alias>`, the single and batch readers answer that id, and the
/// target reports the alias-qualified function ARN with the whole of the traffic
/// (weight 1) on the version the completed deployment moved to — while the id that
/// NAMES it to a reader is the function the deployment deployed, in any of the
/// forms such an id takes.
///
/// Rows differ along what the rule composes the identity from: the function name,
/// the alias name (so one id is not a prefix of another), and the versions the
/// AppSpec moves between.
#[tokio::test]
async fn a_lambda_target_is_identified_by_its_function_and_the_alias_traffic_moves_on() {
    let rows: &[Identity] = &[
        Identity {
            case: "an alias whose name is not the conventional one",
            function: "target-identity-orders",
            alias: "serving",
            current_version: "1",
            target_version: "2",
            versions: 2,
        },
        Identity {
            case: "another alias of a differently named function, moving to a later version",
            function: "target-identity-payments",
            alias: "blue",
            // The fixture points the alias at version 1, and an AppSpec describes a move OFF
            // the version the alias is on, so this row moves it from there to the last
            // version the function publishes.
            current_version: "1",
            target_version: "3",
            versions: 3,
        },
        Identity {
            case: "an alias whose name repeats the function's",
            function: "target-identity-checkout",
            alias: "target-identity-checkout",
            current_version: "1",
            target_version: "2",
            versions: 2,
        },
    ];

    let emulator = Emulator::with_lambda();
    for row in rows {
        let case = row.case;
        function_with_alias(&emulator, row.function, row.versions, row.alias).await;
        let application = format!("{}-app", row.function);
        let group = lambda_group(&emulator, &application, None, &json!({})).await;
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
        let info = terminal_deployment(&emulator, &deployment, case).await;
        assert_eq!(
            info["status"].as_str(),
            Some("Succeeded"),
            "case {case:?}: expected the deployment of a function Lambda holds to succeed, got \
             {info:?}"
        );

        // The id the listing hands out: the function AND the alias traffic moved
        // on, which the bare function name does not identify.
        let expected_id = format!("{}:{}", row.function, row.alias);
        let listed = listed_targets(&emulator, &deployment).await;
        assert_eq!(
            listed,
            vec![expected_id.clone()],
            "case {case:?}: expected exactly the alias-qualified target {expected_id:?}, got \
             {listed:?}"
        );

        // And it is an id the single-target reader resolves: a client that lists
        // then describes gets the target, not a refusal.
        let (status, target) = read_target(&emulator, &deployment, &expected_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the listed id {expected_id:?} to be readable, got {status} \
             {target:?}"
        );
        let lambda_target = &target["lambdaTarget"];
        assert_eq!(
            target["deploymentTargetType"].as_str(),
            Some("LambdaTarget"),
            "case {case:?}: expected the target to be carried as a LambdaTarget, got {target:?}"
        );
        assert_eq!(
            (
                lambda_target["targetId"].as_str(),
                lambda_target["deploymentId"].as_str(),
                lambda_target["status"].as_str(),
            ),
            (
                Some(expected_id.as_str()),
                Some(deployment.as_str()),
                Some("Succeeded"),
            ),
            "case {case:?}: expected the target of the finished deployment under \
             {expected_id:?}, got {lambda_target:?}"
        );
        // The ARN of the resource the target names: the function, qualified by
        // the alias traffic was shifted on, in the emulator's own account and the
        // region the request was signed for.
        let expected_arn = format!(
            "arn:aws:lambda:{}:{}:function:{expected_id}",
            crate::codedeploy_lifecycle::DEFAULT_REGION,
            engine::emulator_account_id()
        );
        assert_eq!(
            lambda_target["targetArn"].as_str(),
            Some(expected_arn.as_str()),
            "case {case:?}: expected the alias-qualified ARN {expected_arn:?}, got \
             {lambda_target:?}"
        );
        // What it reports about the function: the move the AppSpec declared, with
        // all of the traffic (1) on the version it moved to.
        assert_eq!(
            lambda_target["lambdaFunctionInfo"],
            json!({
                "functionName": row.function,
                "functionAlias": row.alias,
                "currentVersion": row.current_version,
                "targetVersion": row.target_version,
                "targetVersionWeight": 1.0,
            }),
            "case {case:?}: expected the declared move with all of the traffic on the target \
             version, got {lambda_target:?}"
        );
        let events: Vec<(&str, &str)> = lambda_target["lifecycleEvents"]
            .as_array()
            .map(|events| {
                events
                    .iter()
                    .map(|event| {
                        (
                            event["lifecycleEventName"].as_str().unwrap_or_default(),
                            event["status"].as_str().unwrap_or_default(),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        let expected_events: Vec<(&str, &str)> = LAMBDA_SEQUENCE
            .iter()
            .map(|name| (*name, "Succeeded"))
            .collect();
        assert_eq!(
            events, expected_events,
            "case {case:?}: expected the Lambda lifecycle sequence {expected_events:?}, got \
             {events:?}"
        );
        // Every one of them RAN, so every one reports the window it occupied.
        for event in lambda_target["lifecycleEvents"]
            .as_array()
            .cloned()
            .unwrap_or_default()
        {
            let (started, ended) = (event["startTime"].as_f64(), event["endTime"].as_f64());
            assert!(
                started.is_some_and(|started| ended.is_some_and(|ended| started <= ended)),
                "case {case:?}: expected an event that ran to report when it started and \
                 ended, got {event:?}"
            );
        }

        // The batch reader answers the same document for the same id, so the two
        // readers cannot report one target differently.
        let batched = emulator
            .ok(
                "BatchGetDeploymentTargets",
                json!({"deploymentId": deployment, "targetIds": [expected_id.clone()]}),
            )
            .await;
        assert_eq!(
            batched["deploymentTargets"][0], target,
            "case {case:?}: expected the batch reader to answer the same target, got {batched:?}"
        );

        // Every id that names the FUNCTION this deployment deployed resolves its
        // one target: "for deployments that use the Lambda compute platform, the
        // target IDs are the names of Lambda functions"
        // (`smithy_query(query="doc",shape="BatchGetDeploymentTargetsInput",member="targetIds")`),
        // so the alias qualifier states which alias the deployment shifts rather
        // than selecting between targets — and the target is reported under the id
        // the deployment itself resolved whichever form was asked for.
        for named in [
            row.function.to_string(),
            format!("{}:{}", row.function, "standby"),
        ] {
            let (status, answered) = read_target(&emulator, &deployment, &named).await;
            assert_eq!(
                (status, &answered),
                (200, &target),
                "case {case:?}: expected {named:?} to name the deployment's one target, got \
                 {status} {answered:?}"
            );
        }
        // An id naming ANOTHER function names no target of this deployment.
        let other_function = format!("{}-other", row.function);
        let (status, body) = emulator
            .call(
                "GetDeploymentTarget",
                json!({"deploymentId": deployment, "targetId": other_function}),
            )
            .await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "DeploymentTargetDoesNotExistException"),
            "case {case:?}: expected another function to name no target, got {status} {body:?}"
        );
    }
}

/// One row of the stop table: what the stop asked about a rollback, and whether
/// the deployment then reports one.
struct Stopped {
    case: &'static str,
    /// `autoRollbackEnabled`, absent when `None`.
    auto_rollback: Option<bool>,
    /// Whether the reported `rollbackInfo` carries anything at all: a stop that
    /// asked for no rollback created none, so there is nothing in it.
    expect_rollback_details: bool,
}

/// RULE: a stop ends a deployment where it stood — a target whose traffic shift
/// the stop interrupted did not finish, so it is counted under
/// `deploymentOverview.Failed` and not under `Skipped` — and the stopped
/// deployment reports the `rollbackInfo` of the rollback that stop decided on,
/// which carries nothing when the stop created no rollback.
///
/// Rows differ along what the stop asked about a rollback, which is what decides
/// the content of that member and nothing about the target's own outcome.
#[tokio::test]
async fn a_stop_mid_shift_fails_the_interrupted_target_and_reports_the_rollback_decision() {
    let rows: &[Stopped] = &[
        Stopped {
            case: "a stop that says nothing about a rollback",
            auto_rollback: None,
            expect_rollback_details: false,
        },
        Stopped {
            case: "a stop that declines a rollback",
            auto_rollback: Some(false),
            expect_rollback_details: false,
        },
        Stopped {
            case: "a stop that asks for a rollback the group has no revision for",
            auto_rollback: Some(true),
            expect_rollback_details: true,
        },
    ];

    let emulator = Emulator::with_lambda();
    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let function = format!("stopped-target-fn-{index}");
        let alias = "serving";
        function_with_alias(&emulator, &function, 2, alias).await;
        let application = format!("stopped-target-app-{index}");
        // A linear shift whose first increment is due the moment the deployment
        // starts and whose second is a configured interval away: the window is
        // comfortably open while the read and the stop are made
        // ([`HOLDING_INTERVAL_MINUTES`]).
        let group = lambda_group(
            &emulator,
            &application,
            Some(traffic_routing(
                "TimeBasedLinear",
                10,
                HOLDING_INTERVAL_MINUTES,
            )),
            &json!({}),
        )
        .await;
        let deployment = deploy(
            &emulator,
            &application,
            &group,
            &appspec_revision(&function, alias, "1", "2"),
        )
        .await;
        let target_id = format!("{function}:{alias}");

        // The first increment's share, published on the target record while the
        // shift is still walking: the weight is owed by the clock, so this waits
        // for the CONDITION rather than for a span of time.
        let deadline = std::time::Instant::now() + SHIFT_WINDOW_DEADLINE;
        let weight = loop {
            let (status, target) = read_target(&emulator, &deployment, &target_id).await;
            let weight = target["lambdaTarget"]["lambdaFunctionInfo"]["targetVersionWeight"]
                .as_f64()
                .unwrap_or_default();
            if status == 200 && weight > 0.0 {
                break weight;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "case {case:?}: expected the first increment's weight on the target within \
                 {SHIFT_WINDOW_DEADLINE:?}, last read {status} {target:?}"
            );
            tokio::time::sleep(crate::codedeploy_lifecycle::POLL_INTERVAL).await;
        };
        assert!(
            (weight - 0.1).abs() < f64::EPSILON,
            "case {case:?}: expected the configured 10% increment as the share 0.1, got {weight}"
        );

        let mut request = json!({"deploymentId": deployment});
        if let Some(enabled) = row.auto_rollback {
            request["autoRollbackEnabled"] = json!(enabled);
        }
        // An ACCEPTED stop answers the `StopStatus` of a stop that has taken effect
        // and CodeDeploy's one fixed accepted-stop sentence, whatever that stop did
        // — the rollback it performed is reported on the deployment's own
        // `rollbackInfo` below, never in place of this sentence.
        let stopped = emulator.ok("StopDeployment", request).await;
        assert_eq!(
            (
                stopped["status"].as_str(),
                stopped["statusMessage"].as_str()
            ),
            (Some(STOP_SUCCEEDED), Some(ACCEPTED_STOP_MESSAGE)),
            "case {case:?}: expected the accepted stop to answer {STOP_SUCCEEDED} with \
             {ACCEPTED_STOP_MESSAGE:?}, got {stopped:?}"
        );

        let info = poll_deployment_until(&emulator, &deployment, case, POLL_DEADLINE, |info| {
            info["status"].as_str() == Some("Stopped")
        })
        .await;
        // The target the stop interrupted: its shift had moved some of the
        // traffic and will never move the rest, so it is a target the deployment
        // failed on rather than one it skipped.
        assert_eq!(
            (
                info["deploymentOverview"]["Failed"].as_i64(),
                info["deploymentOverview"]["Skipped"].as_i64(),
            ),
            (Some(1), Some(0)),
            "case {case:?}: expected the interrupted target counted as Failed, got {info:?}"
        );
        let (status, target) = read_target(&emulator, &deployment, &target_id).await;
        assert_eq!(
            (status, target["lambdaTarget"]["status"].as_str()),
            (200, Some("Failed")),
            "case {case:?}: expected the target itself to report the same outcome, got {status} \
             {target:?}"
        );
        // Its lifecycle events say WHERE the stop caught it: the step before the
        // move ran and succeeded, the move itself ran and did not complete, and
        // the step after it never ran at all — so only the two that ran report a
        // window.
        let reported = target["lambdaTarget"]["lifecycleEvents"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let events: Vec<(&str, &str, bool, bool)> = reported
            .iter()
            .map(|event| {
                (
                    event["lifecycleEventName"].as_str().unwrap_or_default(),
                    event["status"].as_str().unwrap_or_default(),
                    event["startTime"].as_f64().is_some(),
                    event["endTime"].as_f64().is_some(),
                )
            })
            .collect();
        let expected_events = vec![
            ("BeforeAllowTraffic", "Succeeded", true, true),
            ("AllowTraffic", "Failed", true, true),
            ("AfterAllowTraffic", "Skipped", false, false),
        ];
        assert_eq!(
            events, expected_events,
            "case {case:?}: expected the interrupted sequence {expected_events:?} as (event, \
             status, started, ended), got {events:?}"
        );

        // The rollback that stop decided on: a member in every case, carrying the
        // rollback only where the stop asked for one.
        let rollback = &info["rollbackInfo"];
        assert!(
            rollback.is_object(),
            "case {case:?}: expected a rollbackInfo on the stopped deployment, got {info:?}"
        );
        assert_eq!(
            rollback != &json!({}),
            row.expect_rollback_details,
            "case {case:?}: expected rollbackInfo to carry the rollback={}, got {rollback:?}",
            row.expect_rollback_details
        );
        // Whatever it carries, no rollback DEPLOYMENT was created: this group has
        // no revision to go back to.
        assert!(
            rollback["rollbackDeploymentId"].is_null(),
            "case {case:?}: expected no rollback deployment for a group with no earlier \
             revision, got {rollback:?}"
        );

        // A SECOND stop of the deployment that stop already ended answers the same
        // accepted-stop sentence — the stop it asks for has already taken effect —
        // and leaves the deployment record exactly as it was. (A stop of a
        // deployment that reached an outcome of its OWN is the refusal
        // [`super::stop_deployment_already_in_state_sentence`] spans.)
        let again = emulator
            .ok("StopDeployment", json!({"deploymentId": deployment}))
            .await;
        assert_eq!(
            (again["status"].as_str(), again["statusMessage"].as_str()),
            (Some(STOP_SUCCEEDED), Some(ACCEPTED_STOP_MESSAGE)),
            "case {case:?}: expected the repeat stop to answer {STOP_SUCCEEDED} with \
             {ACCEPTED_STOP_MESSAGE:?}, got {again:?}"
        );
        let after = emulator
            .ok("GetDeployment", json!({"deploymentId": deployment}))
            .await["deploymentInfo"]
            .clone();
        assert_eq!(
            after, info,
            "case {case:?}: expected the repeat stop to leave the deployment as it was, got \
             {after:?}"
        );
    }
}
