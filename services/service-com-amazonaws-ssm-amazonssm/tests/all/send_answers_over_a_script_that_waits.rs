// SPDX-License-Identifier: CC0-1.0

//! WHEN a send answers, for a script that WAITS inside the guest it was delivered to — driven
//! end to end with Systems Manager, Amazon EC2, IAM, Amazon SQS and CloudWatch Logs on one
//! engine.
//!
//! RULE under test: A SEND ANSWERS WITHOUT WAITING FOR THE SCRIPT IT DELIVERED TO FINISH.
//! "Pending: The command hasn't been sent to the managed node"
//! (`CommandInvocation$StatusDetails`) is the status a send answers with, and a client learns
//! what the script came to by reading the invocation afterwards — so a script that waits for
//! something (a queue with no message on it, a peer node) is one the send answers OVER: the
//! invocation reports the step as running, nothing of the run is reported or streamed yet, and
//! what the run came to lands on the invocation — and in the command's CloudWatch Logs streams
//! — when the run ends.
//!
//! WHY IT MATTERS: the script runs inside this process, so a send that waited for it to finish
//! would hold the request open for as long as the script waits, and a client whose own read
//! timeout is shorter never sees that request answered at all.
//!
//! The rows differ along what the rule generalises over: whether the SEND had a guest to deliver
//! the script to at all — a script delivered to a guest that has not come up yet is reported by
//! the run that happens behind the send, while one the send really did deliver and that waits for
//! nothing is still reported by the send itself. Both halves assert the same three facts, read
//! the same way.
//!
//! Nothing here asserts on elapsed time or sleeps for a span: what holds a run back is a STORED
//! instant of the service that owns the guest (`Emulator::guest_not_up_for`), not a wait of this
//! host's clock, so which of the two halves a row is decided by does not depend on how fast the
//! host runs. What the send answered OVER is read off the command's own CloudWatch Logs stream,
//! which carries the plugin's output only once the run that wrote it has happened, and every
//! later condition is LOOKED FOR AGAIN until it holds or a generous deadline passes.
//!
//! Every call goes through a front door: `AmazonSSM.SendCommand` and
//! `AmazonSSM.GetCommandInvocation` over `awsJson1_1`, the instance over EC2's `ec2Query` wire,
//! its role and instance profile over IAM's `awsQuery` wire, the queue over Amazon SQS's
//! `awsJson1_0` wire and the streamed output over CloudWatch Logs' `awsJson1_1` wire.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::ec2_instance_managed_nodes::{
    launched_long_enough_ago, Emulator, Grant, AL2023_NAME_PATTERN, REGION, SSM_CORE_POLICY_ARN,
};
use super::run_command_cloud_watch_output::{events, stream_name, DEFAULT_GROUP};
use super::run_command_in_the_guest::finished;

/// The step of the published shell document a Linux node runs, which is what
/// `GetCommandInvocation`'s `PluginName` reports.
///
/// `pub(crate)`, like the harness below it: the suite about a wait only the test can END drives
/// the same rule through the same front doors ([`crate::send_command_answers_while_the_script_runs`]),
/// so it reads this one rather than keeping a second copy.
pub(crate) const LINUX_STEP: &str = "aws:runShellScript";

/// The statuses an invocation whose run has NOT finished reports, from the modelled enum
/// (`smithy_query(query="shape",shape="CommandInvocationStatus")`): the one a send answers with,
/// and the one an invocation whose agent has taken the script reports while it performs it.
pub(crate) const STILL_RUNNING: &[&str] = &["Pending", "InProgress"];

/// The last line of every script here, so what the invocation reports is the script's OWN
/// writing rather than an absence that any outcome would satisfy.
const LAST_LINE: &str = "echo drained";

/// What that line writes on standard output, as the plugin wrote it.
const DRAINED: &str = "drained\n";

/// The terminal `CommandInvocationStatus` of an invocation whose run ended well, and the one
/// an invocation reports for a run whose end never arrived at all
/// (`smithy_query(query="shape",shape="CommandInvocationStatus")`) — which a run that IS still
/// going must never be reported as.
const SUCCESS: &str = "Success";
const TIMED_OUT: &str = "TimedOut";

/// How long a case looks for the invocation to report the end of a run. Generous on purpose:
/// nothing asserts on elapsed time, and all this bound is for is that a run that never reports
/// fails the case instead of hanging it.
const DEADLINE: Duration = Duration::from_secs(120);

/// How often it looks again. Not a bound on anything.
const POLL_INTERVAL: Duration = Duration::from_millis(100);

/// How long the cases about a node whose guest is still coming up hold that guest down for: a
/// STORED instant of the service that owns the guest, not a wait. Past the instant the clock owes
/// the delivery at (`state::commands::INVOCATION_COMPLETES_AFTER`), so the delivery is still owed
/// when the guest comes up and the READ that finds it owed is the one that performs the run —
/// which is the path under test.
///
/// `pub(crate)` for the same reason the harness below it is: the suite about a run handed a
/// message only the test can provide holds its guests down the same way
/// ([`crate::send_command_answers_while_the_script_runs`]).
pub(crate) const GUEST_COMES_UP_IN: Duration = Duration::from_secs(6);

/// Launch an instance that becomes a managed node, running as a role that may receive from the
/// queues of this suite, and answer its id.
pub(crate) async fn node(emulator: &Emulator, case: &str, role: &str) -> String {
    let profile = emulator
        .profile(case, role, &Grant::Attached(SSM_CORE_POLICY_ARN))
        .await;
    emulator
        .iam(
            case,
            "PutRolePolicy",
            &[
                ("RoleName", role),
                ("PolicyName", "send-answers-over-a-waiting-script"),
                (
                    "PolicyDocument",
                    &json!({
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Action": ["sqs:ReceiveMessage"],
                            "Resource": "arn:aws:sqs:*:*:*",
                        }],
                    })
                    .to_string(),
                ),
            ],
        )
        .await;
    let image = emulator.image(case, AL2023_NAME_PATTERN).await;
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

/// Create the queue `name` and answer its URL. Nothing is ever sent onto it: a receive on an
/// empty queue is what makes a script WAIT, for as long as the call asked the service to wait
/// for a message to arrive (`ReceiveMessage$WaitTimeSeconds`).
pub(crate) async fn empty_queue(emulator: &Emulator, case: &str, name: &str) -> String {
    let created = emulator
        .sqs(case, "CreateQueue", &json!({"QueueName": name}))
        .await;
    created["QueueUrl"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: CreateQueue must answer a URL: {created}"))
        .to_string()
}

/// Send `commands` to `instance` with CloudWatch output enabled, and answer the command id.
pub(crate) async fn sent_with_streamed_output(
    emulator: &Emulator,
    case: &str,
    instance: &str,
    commands: &[&str],
) -> String {
    let (status, answered) = emulator
        .ssm(
            REGION,
            "SendCommand",
            &json!({
                "DocumentName": "AWS-RunShellScript",
                "InstanceIds": [instance],
                "Parameters": {"commands": commands},
                "CloudWatchOutputConfig": {"CloudWatchOutputEnabled": true},
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the send must be served, got {status}: {answered}"
    );
    assert_eq!(
        answered["Command"]["Status"].as_str(),
        Some("Pending"),
        "case {case:?}: a send answers Pending, got {answered}"
    );
    answered["Command"]["CommandId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the send must mint a command id: {answered}"))
        .to_string()
}

/// One `GetCommandInvocation` — the read a client makes to learn what the script came to.
pub(crate) async fn invocation(emulator: &Emulator, case: &str, command_id: &str, instance: &str) -> Value {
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

/// Assert that the finished invocation `answered` reports the run of the script this suite
/// sends: its step, its exit code and the line it wrote.
fn reports_the_run(case: &str, answered: &Value) {
    assert_eq!(
        (
            answered["Status"].as_str(),
            answered["ResponseCode"].as_i64(),
            answered["PluginName"].as_str(),
            answered["StandardOutputContent"].as_str(),
            answered["StandardErrorContent"].as_str(),
        ),
        (
            Some("Success"),
            Some(0),
            Some(LINUX_STEP),
            Some(DRAINED),
            Some("")
        ),
        "case {case:?}: expected the invocation to report the run of the script, got {answered}"
    );
}

#[tokio::test]
async fn a_send_answers_over_a_script_that_is_still_waiting() {
    let case = "a script the send had no running guest to deliver to yet";
    let emulator = Emulator::new();
    let instance = node(&emulator, case, "send-over-waiting-script-role").await;
    let url = empty_queue(&emulator, case, "send-over-waiting-script-queue").await;
    // The node's guest has not come up when the send reaches it, so the send has nothing to
    // deliver the script to and the run it leaves owed happens behind it. The hold is a stored
    // instant of the service that owns the guest rather than a span of this host's clock, so the
    // send answers over a run that has not happened however fast the host runs.
    emulator.guest_not_up_for(&instance, GUEST_COMES_UP_IN);
    // The script polls a queue with nothing on it, which is what a worker shipped to a machine
    // does, and writes its own last line once its passes are over.
    let receive = format!("aws sqs receive-message --queue-url {url} --wait-time-seconds 20");
    let commands = vec![receive.as_str(), receive.as_str(), receive.as_str(), LAST_LINE];

    let command_id = sent_with_streamed_output(&emulator, case, &instance, &commands).await;

    // The send has answered and the script has NOT run: nothing the plugin would write has
    // reached the command's log stream, because the run that writes it has not happened.
    let stdout = stream_name(&command_id, &instance, "stdout");
    let streamed = events(&emulator, DEFAULT_GROUP, &stdout).await;
    assert!(
        streamed.is_empty(),
        "case {case:?}: the send must answer before the script it delivered has run, so nothing \
         it writes can be streamed yet, got {streamed:?}"
    );
    // ... and the invocation reports the step as one that has not finished either, with nothing
    // of the run on it.
    let answered = invocation(&emulator, case, &command_id, &instance).await;
    let reached = answered["Status"].as_str().unwrap_or_default().to_string();
    assert!(
        STILL_RUNNING.contains(&reached.as_str()),
        "case {case:?}: expected the invocation to report a run that has not finished, got \
         {reached:?}: {answered}"
    );
    assert_eq!(
        answered["StandardOutputContent"].as_str().unwrap_or(""),
        "",
        "case {case:?}: a run that has not finished reports nothing on standard output, got \
         {answered}"
    );

    // ... and the run goes on behind the send: what it came to lands on the invocation, and in
    // the command's stream, when it ends.
    let answered = finished(&emulator, case, &command_id, &instance).await;
    reports_the_run(case, &answered);
    let streamed = events(&emulator, DEFAULT_GROUP, &stdout).await;
    assert_eq!(
        streamed,
        vec![DRAINED.trim_end_matches('\n').to_string()],
        "case {case:?}: the ended run's output must reach the command's stream, got {streamed:?}"
    );
}

#[tokio::test]
async fn a_send_reports_a_script_that_waits_for_nothing_itself() {
    let case = "a script that only computes";
    let emulator = Emulator::new();
    let instance = node(&emulator, case, "send-over-fast-script-role").await;
    let commands = vec![LAST_LINE];

    let command_id = sent_with_streamed_output(&emulator, case, &instance, &commands).await;

    // The other half of the rule: a script that waits for nothing has already run when the send
    // answers, so what it wrote is in the command's stream by then — the span the send waits for
    // its deliveries in is a bound on waiting, not a delay.
    let stdout = stream_name(&command_id, &instance, "stdout");
    let streamed = events(&emulator, DEFAULT_GROUP, &stdout).await;
    assert_eq!(
        streamed,
        vec![DRAINED.trim_end_matches('\n').to_string()],
        "case {case:?}: a script that waits for nothing is streamed by the send itself, got \
         {streamed:?}"
    );
    let answered = finished(&emulator, case, &command_id, &instance).await;
    reports_the_run(case, &answered);
}

#[tokio::test]
async fn a_read_that_performs_an_owed_delivery_reports_the_run_it_left_going() {
    let case = "a script delivered to a guest that was still coming up";
    let emulator = Emulator::new();
    let instance = node(&emulator, case, "settle-over-waiting-script-role").await;
    let url = empty_queue(&emulator, case, "settle-over-waiting-script-queue").await;
    // The guest is not up when the send reaches the node, so the send delivers nothing and the
    // delivery stays OWED: the run is performed later, by whoever gets to it — and a READ that
    // performs one is held to the same span a send is, so this is the other half of the rule,
    // over the operations that report a command.
    emulator.guest_not_up_for(&instance, GUEST_COMES_UP_IN);
    let receive = format!("aws sqs receive-message --queue-url {url} --wait-time-seconds 20");
    let commands = vec![receive.as_str(), receive.as_str(), receive.as_str(), LAST_LINE];

    let command_id = sent_with_streamed_output(&emulator, case, &instance, &commands).await;

    // Every read until the run ends reports a run that has not finished — never the end of one
    // nothing has reached, which is what an invocation reports only once it stops waiting for a
    // run at the command's own timeout.
    let deadline = Instant::now() + DEADLINE;
    loop {
        let answered = invocation(&emulator, case, &command_id, &instance).await;
        let reached = answered["Status"].as_str().unwrap_or_default().to_string();
        assert_ne!(
            reached, TIMED_OUT,
            "case {case:?}: a run that is still going must never be reported as one whose end \
             never arrived, got {answered}"
        );
        if reached == SUCCESS {
            reports_the_run(case, &answered);
            break;
        }
        assert!(
            STILL_RUNNING.contains(&reached.as_str()),
            "case {case:?}: expected a run that has not finished, got {reached:?}: {answered}"
        );
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the owed delivery's run to be reported with nothing but \
             the clock running, still {reached:?}: {answered}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    // ... and what that run wrote reaches the command's stream, once it has ended.
    let stdout = stream_name(&command_id, &instance, "stdout");
    let streamed = events(&emulator, DEFAULT_GROUP, &stdout).await;
    assert_eq!(
        streamed,
        vec![DRAINED.trim_end_matches('\n').to_string()],
        "case {case:?}: the ended run's output must reach the command's stream, got {streamed:?}"
    );
}
