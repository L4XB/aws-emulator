// SPDX-License-Identifier: CC0-1.0

//! A command's own ERROR BUDGET, driven end to end with Systems Manager, Amazon EC2 and IAM on
//! one engine.
//!
//! RULE under test: `MaxErrors` is how many failed invocations a command may have before
//! DELIVERY STOPS — "when the command fails one more time beyond the value of MaxErrors, the
//! systems stops sending the command to additional targets"
//! (`SendCommandRequest$MaxErrors`) — so the targets the command had not been sent to by then
//! report "Terminated: The parent command exceeded its MaxErrors limit and subsequent command
//! invocations were canceled by the system" (`CommandInvocation$StatusDetails`) with no step,
//! no exit code and no output, while the targets it did reach report what their own run came
//! to. A withheld target is not an error of the command's own either: the budget counts the
//! invocations that FAILED.
//!
//! Every call goes through the front door a client uses — `AmazonSSM.SendCommand`,
//! `AmazonSSM.ListCommandInvocations` and `AmazonSSM.GetCommandInvocation` over `awsJson1_1`,
//! with the instances launched over EC2's `ec2Query` wire and their role, policy and instance
//! profile created over IAM's `awsQuery` wire. The nodes are never seeded: they are the managed
//! nodes the launched instances became (`ec2_instance_managed_nodes`).
//!
//! The rows span what the rule generalises over: the budget an absolute number names, the
//! budget a PERCENTAGE of the target set names, how many targets the command resolved, and
//! whether what ran on them failed at all.
//!
//! Nothing here waits a fixed time or asserts on the wall clock: the instant the clock owes
//! each invocation its move off `Pending` is moved through the store, the way this crate's
//! other clock-owed suites move one, and every read LOOKS AGAIN until the status it waits for
//! is there or a deadline far longer than the span passes.

use serde_json::{json, Value};
use service_com_amazonaws_ssm_amazonssm::state::commands;

use super::ec2_instance_managed_nodes::{
    launched_long_enough_ago, Emulator, Grant, AL2023_NAME_PATTERN, REGION, SSM_CORE_POLICY_ARN,
};
use super::run_command_in_the_guest::finish_due;

/// The published document that runs a shell script on a Linux node.
const RUN_SHELL_SCRIPT: &str = "AWS-RunShellScript";

/// A script every node this suite sends it to FAILS on: the shell ends on the exit code the
/// script named, which is what makes the invocation one that counts against the budget.
const FAILS: &str = "exit 3";

/// The exit code [`FAILS`] ends on, which a reached target reports and a withheld one cannot.
const FAILURE_CODE: i64 = 3;

/// A script every node runs to its end, for the rows where nothing spends the budget.
const SUCCEEDS: &str = "echo done";

/// Launch `count` instances that become managed nodes and answer their ids IN THE ORDER every
/// read of their invocations reports them in (by node id), so a row states what each target
/// came to in that one order.
async fn nodes(emulator: &Emulator, case: &str, count: usize) -> Vec<String> {
    let image = emulator.image(case, AL2023_NAME_PATTERN).await;
    let profile = emulator
        .profile(case, "error-budget-role", &Grant::Attached(SSM_CORE_POLICY_ARN))
        .await;
    let mut launched: Vec<String> = Vec::new();
    for _ in 0..count {
        let instance = emulator.launch(case, &image, Some(&profile)).await;
        emulator.launched_ago(&instance, launched_long_enough_ago());
        launched.push(instance);
    }
    let reported = emulator.nodes(case, REGION).await;
    for instance in &launched {
        assert!(
            reported.contains_key(instance),
            "case {case:?}: every launched instance must become a managed node first, got {:?}",
            reported.keys().collect::<Vec<_>>()
        );
    }
    launched.sort();
    launched
}

/// Send `script` to `targets` with `max_errors` as the budget, and answer the command id.
async fn sent(
    emulator: &Emulator,
    case: &str,
    targets: &[String],
    script: &str,
    max_errors: &str,
) -> String {
    let (status, answered) = emulator
        .ssm(
            REGION,
            "SendCommand",
            &json!({
                "DocumentName": RUN_SHELL_SCRIPT,
                "InstanceIds": targets,
                "MaxErrors": max_errors,
                "Parameters": {"commands": [script]},
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the send must be served, got {status}: {answered}"
    );
    assert_eq!(
        answered["Command"]["MaxErrors"].as_str(),
        Some(max_errors),
        "case {case:?}: a command reports the budget it was sent with, got {answered}"
    );
    answered["Command"]["CommandId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the send must mint a command id: {answered}"))
        .to_string()
}

/// Every invocation of `command_id` as the listing reports it, once each has reached a terminal
/// status: `(InstanceId, Status, StatusDetails)` in the order the listing serves them.
async fn settled(emulator: &Emulator, case: &str, command_id: &str) -> Vec<(String, String, String)> {
    // The move each invocation is owed is made due through the store rather than waited out,
    // the way this crate's other clock-owed suites make one due.
    finish_due(emulator, command_id);
    let (status, answered) = emulator
        .ssm(
            REGION,
            "ListCommandInvocations",
            &json!({"CommandId": command_id}),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the listing must be served, got {status}: {answered}"
    );
    let reported = answered["CommandInvocations"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: the listing must carry invocations: {answered}"))
        .clone();
    reported
        .iter()
        .map(|invocation| {
            (
                text(invocation, "InstanceId"),
                text(invocation, "Status"),
                text(invocation, "StatusDetails"),
            )
        })
        .collect()
}

/// One string member of a JSON object.
fn text(value: &Value, member: &str) -> String {
    value[member].as_str().unwrap_or_default().to_string()
}

/// RULE: delivery stops once the command has failed one more time than its `MaxErrors` allows,
/// and every target it had not been sent to by then reports `Terminated`.
#[tokio::test]
async fn the_error_budget_withholds_the_targets_delivery_never_reached() {
    let emulator = Emulator::new();
    let launched = nodes(&emulator, "the error budget table", 3).await;

    /// One row: the case, how many of the nodes the send targets, the script, the `MaxErrors`
    /// it is sent with, and the `StatusDetails` each target reports — in the order the listing
    /// reports them in, which is the order delivery reached them in.
    type Row = (&'static str, usize, &'static str, &'static str, Vec<&'static str>);

    let rows: Vec<Row> = vec![
        (
            // "The default value is 0" — and 0 "stops sending the command after the first
            // error result", so the second target is never reached.
            "two targets, no error allowed",
            2,
            FAILS,
            "0",
            vec!["Failed", "Terminated"],
        ),
        (
            // One failure is within the budget, so delivery carries on and the second target
            // runs — and fails on its own account.
            "two targets, one error allowed",
            2,
            FAILS,
            "1",
            vec!["Failed", "Failed"],
        ),
        (
            // "Or a percentage of the target set": 50% of two targets is one, which is the
            // same budget the row above states as a number.
            "two targets, half of them allowed to err",
            2,
            FAILS,
            "50%",
            vec!["Failed", "Failed"],
        ),
        (
            "three targets, no error allowed",
            3,
            FAILS,
            "0",
            vec!["Failed", "Terminated", "Terminated"],
        ),
        (
            "three targets, one error allowed",
            3,
            FAILS,
            "1",
            vec!["Failed", "Failed", "Terminated"],
        ),
        (
            // A budget as large as the target set is never spent, so every target is reached.
            "three targets, every one allowed to err",
            3,
            FAILS,
            "3",
            vec!["Failed", "Failed", "Failed"],
        ),
        (
            // Nothing failed, so nothing was withheld however small the budget.
            "three targets whose script runs to its end",
            3,
            SUCCEEDS,
            "0",
            vec!["Success", "Success", "Success"],
        ),
    ];

    for (case, targets, script, max_errors, expected) in rows {
        let addressed = &launched[..targets];
        let command_id = sent(&emulator, case, addressed, script, max_errors).await;
        let reported = settled(&emulator, case, &command_id).await;

        let instances: Vec<String> = reported
            .iter()
            .map(|(instance, _, _)| instance.clone())
            .collect();
        assert_eq!(
            instances, addressed,
            "case {case:?}: expected one invocation per target, got {instances:?}"
        );
        let details: Vec<String> = reported
            .iter()
            .map(|(_, _, detailed)| detailed.clone())
            .collect();
        assert_eq!(
            details, expected,
            "case {case:?}: expected {expected:?}, got {details:?}"
        );
        // The `Status` beside each detailed status is the modelled one: a withheld invocation
        // was cancelled by the system, which is the terminal status the enum carries for it,
        // and nothing else of the enum is reported for one.
        for (instance, status, detailed) in &reported {
            let expected_status = match detailed.as_str() {
                commands::STATUS_DETAILS_TERMINATED => commands::STATUS_CANCELLED,
                other => other,
            };
            assert_eq!(
                status.as_str(),
                expected_status,
                "case {case:?}: node {instance}: expected Status {expected_status:?} beside \
                 StatusDetails {detailed:?}, got {status:?}"
            );
        }
    }
}

/// RULE: a withheld target ran NOTHING — no step, no exit code and no output — while a target
/// delivery reached reports what its own run came to; and the command counts the invocations
/// that failed, not the ones it withheld.
#[tokio::test]
async fn a_withheld_target_reports_no_run_and_counts_as_no_error() {
    let case = "the withheld target";
    let emulator = Emulator::new();
    let launched = nodes(&emulator, case, 2).await;
    let command_id = sent(&emulator, case, &launched, FAILS, "0").await;
    let reported = settled(&emulator, case, &command_id).await;
    assert_eq!(
        reported
            .iter()
            .map(|(_, _, detailed)| detailed.as_str())
            .collect::<Vec<_>>(),
        vec!["Failed", commands::STATUS_DETAILS_TERMINATED],
        "case {case:?}: expected the first target reached and the second withheld, got \
         {reported:?}"
    );

    // (case, the node, the exit code it reports, what it wrote on standard output, the step it
    // names) — the target delivery reached against the one it never did.
    let rows: Vec<(&str, &str, i64, &str, bool)> = vec![
        (
            "the target delivery reached",
            launched[0].as_str(),
            FAILURE_CODE,
            "",
            true,
        ),
        (
            // A response code is a step's own exit code, and a step nothing ran has none.
            "the target the system withheld",
            launched[1].as_str(),
            -1,
            "",
            false,
        ),
    ];
    for (row, instance, response_code, output, names_a_step) in rows {
        let (status, answered) = emulator
            .ssm(
                REGION,
                "GetCommandInvocation",
                &json!({"CommandId": command_id, "InstanceId": instance}),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {row:?}: the read must be served, got {status}: {answered}"
        );
        assert_eq!(
            answered["ResponseCode"].as_i64(),
            Some(response_code),
            "case {row:?}: expected ResponseCode {response_code}, got {answered}"
        );
        assert_eq!(
            answered["StandardOutputContent"].as_str(),
            Some(output),
            "case {row:?}: expected {output:?} on standard output, got {answered}"
        );
        assert_eq!(
            !text(&answered, "PluginName").is_empty(),
            names_a_step,
            "case {row:?}: expected a step to be named: {names_a_step}, got {answered}"
        );
    }

    // What the COMMAND counts: every target completed, the one that failed counted as the
    // error, and the withheld one counted as neither an error nor a delivery timeout. The
    // command itself failed, because the value of `MaxErrors` or more of its invocations show a
    // status of Failed.
    let (status, answered) = emulator
        .ssm(
            REGION,
            "ListCommands",
            &json!({"CommandId": command_id}),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the history read must be served, got {status}: {answered}"
    );
    let command = &answered["Commands"][0];
    let counted = (
        command["TargetCount"].as_i64(),
        command["CompletedCount"].as_i64(),
        command["ErrorCount"].as_i64(),
        command["DeliveryTimedOutCount"].as_i64(),
        text(command, "Status"),
    );
    assert_eq!(
        counted,
        (
            Some(2),
            Some(2),
            Some(1),
            Some(0),
            commands::INVOCATION_STATUS_FAILED.to_string()
        ),
        "case {case:?}: expected two targets, both completed, one error, no delivery timeout \
         and a failed command, got {answered}"
    );
}
