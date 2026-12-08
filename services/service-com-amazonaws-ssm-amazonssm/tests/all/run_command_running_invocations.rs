// SPDX-License-Identifier: CC0-1.0

//! An invocation that is STILL RUNNING on its node, and the cancel that stops it — driven end
//! to end with Systems Manager, Amazon EC2 and IAM on one engine.
//!
//! RULE under test: once a node's agent has TAKEN a command, the invocation is "In Progress:
//! The command has been sent to the managed node but hasn't reached a terminal state"
//! (`CommandInvocation$StatusDetails`) for as long as the step it is running lasts — it reports
//! no exit code and nothing on either stream while it runs, and the command itself is
//! `InProgress`, because it "has been sent to at least one managed node but hasn't reached a
//! final state on all managed nodes" (`Command$StatusDetails`). A cancel reaching the
//! invocation while it is running ends it `Cancelled` — "the command was terminated before it
//! was completed" — with no step result at all, whatever the script would have gone on to do.
//!
//! Every call goes through the front door: `AmazonSSM.SendCommand`,
//! `AmazonSSM.GetCommandInvocation`, `AmazonSSM.ListCommands` and `AmazonSSM.CancelCommand`
//! over `awsJson1_1`, with the instance launched over EC2's `ec2Query` wire and its role,
//! policy and instance profile created over IAM's `awsQuery` wire. The node is never seeded: it
//! is the managed node the launched instance became (`ec2_instance_managed_nodes`).
//!
//! The rows span what the rule generalises over: how long the step the script runs lasts, and
//! whether the script had already written output before it started waiting.
//!
//! Nothing here waits a fixed time or asserts on the wall clock: the instant the agent took the
//! command is moved through the store, the way this crate's other clock-owed suites move an
//! owed instant, and the read that waits for the cancel to settle LOOKS AGAIN until the status
//! it waits for is there or a deadline far longer than the span passes.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_ssm_amazonssm::state::commands;

use super::ec2_instance_managed_nodes::{
    launched_long_enough_ago, Emulator, Grant, AL2023_NAME_PATTERN, REGION, SSM_CORE_POLICY_ARN,
};
use super::run_command_in_the_guest::{send, start_due};

/// How long a case looks for the cancel to settle, far longer than the span the clock owes that
/// move after — so the case does not depend on how fast the host runs.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// How often it looks again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// Launch an instance that becomes a managed node and answer its id.
async fn node(emulator: &Emulator, case: &str, role: &str) -> String {
    let image = emulator.image(case, AL2023_NAME_PATTERN).await;
    let profile = emulator
        .profile(case, role, &Grant::Attached(SSM_CORE_POLICY_ARN))
        .await;
    let instance = emulator.launch(case, &image, Some(&profile)).await;
    emulator.launched_ago(&instance, launched_long_enough_ago());
    let reported = emulator.nodes(case, REGION).await;
    assert!(
        reported.contains_key(&instance),
        "case {case:?}: the launched instance must become a managed node first, got {:?}",
        reported.keys().collect::<Vec<_>>()
    );
    instance
}

/// The invocation of `command_id` on `instance`, which must be served.
async fn invocation(emulator: &Emulator, case: &str, command_id: &str, instance: &str) -> Value {
    let (status, answered) = emulator
        .ssm(
            REGION,
            "GetCommandInvocation",
            &json!({"CommandId": command_id, "InstanceId": instance}),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the read must be served, got {status}: {answered}"
    );
    answered
}

/// The command `command_id` as `ListCommands` reports it — the read a client polls.
async fn listed(emulator: &Emulator, case: &str, command_id: &str) -> Value {
    let (status, answered) = emulator
        .ssm(REGION, "ListCommands", &json!({"CommandId": command_id}))
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the history read must be served, got {status}: {answered}"
    );
    answered["Commands"][0].clone()
}

/// One string member of a JSON object.
fn text(value: &Value, member: &str) -> String {
    value[member].as_str().unwrap_or_default().to_string()
}

/// RULE: an invocation whose agent has taken the command and whose step has not finished
/// reports `InProgress` / `In Progress` with no exit code and nothing written, and the command
/// it belongs to reports `InProgress` too.
#[tokio::test]
async fn an_invocation_whose_step_is_still_running_reports_in_progress() {
    let emulator = Emulator::new();
    let instance = node(&emulator, "the running step table", "running-role").await;

    // (case, the script) — each script's own wait is what the step spends, and the guest spends
    // none of this host's clock on it ("the sleep utility shall suspend execution for at least
    // the integral number of seconds").
    let rows: [(&str, &[&str]); 3] = [
        ("a step that waits a minute", &["sleep 60"]),
        ("a step that waits far longer", &["sleep 86400"]),
        (
            "a step that wrote output before it started waiting",
            &["echo started", "sleep 600"],
        ),
    ];

    for (case, script) in rows {
        let command_id = send(&emulator, case, &instance, script).await;
        // The move off `Pending` the clock owes a span after the agent took the command, made
        // due through the store rather than waited out.
        start_due(&emulator, &command_id);

        let reported = invocation(&emulator, case, &command_id, &instance).await;
        assert_eq!(
            (
                text(&reported, "Status"),
                text(&reported, "StatusDetails"),
                reported["ResponseCode"].as_i64(),
            ),
            (
                commands::INVOCATION_STATUS_IN_PROGRESS.to_string(),
                commands::IN_PROGRESS_STATUS_DETAILS.to_string(),
                Some(i64::from(commands::NO_RESPONSE_CODE)),
            ),
            "case {case:?}: expected a running invocation with no exit code, got {reported}"
        );
        // A step that has not finished has written nothing a client may read back: what the
        // plugin wrote is reported once the run is over.
        for member in ["StandardOutputContent", "StandardErrorContent"] {
            assert_eq!(
                reported[member].as_str(),
                Some(""),
                "case {case:?}: expected {member} empty while the step runs, got {reported}"
            );
        }

        let command = listed(&emulator, case, &command_id).await;
        assert_eq!(
            (text(&command, "Status"), text(&command, "StatusDetails")),
            (
                commands::COMMAND_STATUS_IN_PROGRESS.to_string(),
                commands::COMMAND_STATUS_IN_PROGRESS.to_string()
            ),
            "case {case:?}: expected the command sent to its node to report InProgress, got \
             {command}"
        );
        assert_eq!(
            (
                command["TargetCount"].as_i64(),
                command["CompletedCount"].as_i64(),
                command["ErrorCount"].as_i64(),
            ),
            (Some(1), Some(0), Some(0)),
            "case {case:?}: expected one target and nothing completed, got {command}"
        );
    }
}

/// RULE: a cancel that reaches a running invocation ends it `Cancelled`, with no exit code and
/// nothing written — the script it was running does not decide its outcome any more.
#[tokio::test]
async fn cancelling_a_running_invocation_ends_it_cancelled() {
    let case = "a cancelled running script";
    let emulator = Emulator::new();
    let instance = node(&emulator, case, "cancel-role").await;

    let command_id = send(&emulator, case, &instance, &["sleep 3600", "echo done"]).await;
    start_due(&emulator, &command_id);
    let running = invocation(&emulator, case, &command_id, &instance).await;
    assert_eq!(
        text(&running, "Status"),
        commands::INVOCATION_STATUS_IN_PROGRESS,
        "case {case:?}: the invocation must be running before it is cancelled, got {running}"
    );

    let (status, answered) = emulator
        .ssm(REGION, "CancelCommand", &json!({"CommandId": command_id}))
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the cancel must be served, got {status}: {answered}"
    );

    // The cancel is accepted at once and the work it stops has stopped a span later, which the
    // read LOOKS AGAIN for rather than waiting a fixed time.
    let deadline = Instant::now() + SETTLE_DEADLINE;
    let cancelled = loop {
        let reported = invocation(&emulator, case, &command_id, &instance).await;
        let held = text(&reported, "Status");
        if held == commands::STATUS_CANCELLED {
            break reported;
        }
        assert_eq!(
            held,
            commands::STATUS_CANCELLING,
            "case {case:?}: a cancelled invocation is being cancelled until the cancel settles \
             and cancelled after it, got {reported}"
        );
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the cancel to settle with nothing but the clock running, \
             still {held:?}: {reported}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    };
    assert_eq!(
        (
            text(&cancelled, "StatusDetails"),
            cancelled["ResponseCode"].as_i64(),
            cancelled["StandardOutputContent"].as_str(),
        ),
        (
            commands::STATUS_CANCELLED.to_string(),
            Some(i64::from(commands::NO_RESPONSE_CODE)),
            Some(""),
        ),
        "case {case:?}: expected a cancelled invocation with no step result, got {cancelled}"
    );

    // The command it belongs to was cancelled on every node it was requested on, so the command
    // itself reports the cancel.
    let command = listed(&emulator, case, &command_id).await;
    assert_eq!(
        (text(&command, "Status"), text(&command, "StatusDetails")),
        (
            commands::STATUS_CANCELLED.to_string(),
            commands::STATUS_CANCELLED.to_string()
        ),
        "case {case:?}: expected the command to report the cancel, got {command}"
    );
}
