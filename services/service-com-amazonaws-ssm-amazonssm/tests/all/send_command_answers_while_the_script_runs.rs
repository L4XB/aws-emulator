// SPDX-License-Identifier: CC0-1.0

//! A send answered over a wait that only THIS SUITE can end, driven end to end with Systems
//! Manager, Amazon EC2, IAM and Amazon SQS on one engine.
//!
//! RULE under test, the same one [`super::send_answers_over_a_script_that_waits`] drives over a
//! SPAN: a send is answered as soon as the command is recorded — "Pending: The command hasn't
//! been sent to any managed nodes" (`Command$StatusDetails`) — and what the agent in the node's
//! guest does with the script is read back through the command's own reads afterwards. Here the
//! node's guest has not come up when the send reaches it, so the run is still OWED when the send
//! answers, and the message the script takes off the queue is one this suite sends AFTER that
//! answer: a send that had waited for the script to finish could not have answered at all, and a
//! run that had happened inside it could not have been handed that message. The ordering is
//! CAUSAL rather than a span this host may be slow at — the guest's coming up is a STORED instant
//! of the service that owns it.
//!
//! The rows differ along what the rule generalises over: what the script goes on to do once it
//! has been handed its message — nothing, a line naming its own failure, a line that writes.
//!
//! Nothing here sleeps for a span or asserts on elapsed time: the hold is a stored instant, the
//! message is put on the queue by a call, and the end of the run is LOOKED FOR AGAIN until the
//! invocation reports it (`super::run_command_in_the_guest::finished`).
//!
//! Every call goes through a front door: `AmazonSSM.SendCommand` and
//! `AmazonSSM.GetCommandInvocation` over `awsJson1_1`, the instance over EC2's `ec2Query` wire,
//! its role and instance profile over IAM's `awsQuery` wire, and the queue and its message over
//! Amazon SQS's `awsJson1_0` wire. The node, the queue, the send and the read are the SHARED
//! ones of the suite above, which drives the same rule through the same doors.

use serde_json::json;

use super::ec2_instance_managed_nodes::Emulator;
use super::run_command_in_the_guest::finished;
use super::send_answers_over_a_script_that_waits::{
    empty_queue, invocation, node, sent_with_streamed_output, GUEST_COMES_UP_IN, LINUX_STEP,
    STILL_RUNNING,
};

/// The code an invocation reports while no step of it has finished: "If the plugin hasn't
/// started to run" there is no exit code of a plugin to report
/// (`service_com_amazonaws_ssm_amazonssm::state::commands::NO_RESPONSE_CODE`).
const NO_RESPONSE_CODE: i64 = -1;

/// One row: what the script runs AFTER the wait only this suite can end, and what the invocation
/// comes to once it has been ended.
struct Row {
    /// What the row is about.
    case: &'static str,
    /// The queue this row's script waits on, so each row waits on one of its own.
    queue: &'static str,
    /// The line the script runs after its receive, or `None` for a script whose receive is the
    /// whole of it.
    then: Option<&'static str>,
    /// The exit code the invocation reports once the run has ended.
    response_code: i64,
    /// The status it reaches.
    status: &'static str,
}

#[tokio::test]
async fn a_send_answers_over_a_wait_only_this_suite_can_end() {
    let emulator = Emulator::new();

    let rows = [
        Row {
            case: "a script whose wait for a message is the whole of it",
            queue: "ended-wait-only",
            then: None,
            response_code: 0,
            status: "Success",
        },
        Row {
            case: "a script that names its own failure after its wait",
            queue: "ended-wait-then-fails",
            then: Some("exit 3"),
            response_code: 3,
            status: "Failed",
        },
        Row {
            case: "a script that goes on writing after its wait",
            queue: "ended-wait-then-writes",
            then: Some("echo and-then"),
            response_code: 0,
            status: "Success",
        },
    ];

    for row in rows {
        // A node of this row's own, whose guest has not come up when the send reaches it: a guest
        // that HAS come up stays up, so each row needs its own machine to be held back.
        let instance = node(&emulator, row.case, &format!("{}-role", row.queue)).await;
        emulator.guest_not_up_for(&instance, GUEST_COMES_UP_IN);
        // The queue holds nothing when the send reaches the node, and the receive asks the
        // service to wait for a message to arrive (`ReceiveMessage$WaitTimeSeconds`) — so there is
        // nothing for the script to be handed yet even once its run happens.
        let url = empty_queue(&emulator, row.case, row.queue).await;
        let receive = format!(
            "aws sqs receive-message --queue-url {url} --wait-time-seconds 20 \
             --query Messages[0].Body --output text"
        );
        let mut commands = vec![receive.as_str()];
        commands.extend(row.then);
        let command_id = sent_with_streamed_output(&emulator, row.case, &instance, &commands).await;

        // The send has been answered while the run has not happened: the invocation reports a run
        // that has not finished, with nothing of it reported.
        let answered = invocation(&emulator, row.case, &command_id, &instance).await;
        let reached = answered["Status"].as_str().unwrap_or_default().to_string();
        assert!(
            STILL_RUNNING.contains(&reached.as_str()),
            "case {:?}: the send cannot have waited for a script no guest has run yet, got \
             {reached:?}: {answered}",
            row.case
        );
        assert_eq!(
            (
                answered["ResponseCode"].as_i64(),
                answered["StandardOutputContent"].as_str(),
            ),
            (Some(NO_RESPONSE_CODE), Some("")),
            "case {:?}: a run that has not finished reports no exit code and nothing written, \
             got {answered}",
            row.case
        );

        // The message the run is handed, put on the queue by this suite after the send was
        // answered: the run happens from there, and what the invocation reports carries the body
        // the script took off the queue.
        let body = format!("{}-job", row.queue);
        emulator
            .sqs(
                row.case,
                "SendMessage",
                &json!({"QueueUrl": url, "MessageBody": body}),
            )
            .await;
        let answered = finished(&emulator, row.case, &command_id, &instance).await;
        assert_eq!(
            (
                answered["Status"].as_str(),
                answered["ResponseCode"].as_i64(),
                answered["PluginName"].as_str(),
            ),
            (Some(row.status), Some(row.response_code), Some(LINUX_STEP)),
            "case {:?}: expected the run the send answered over to be reported, got {answered}",
            row.case
        );
        let written = answered["StandardOutputContent"].as_str().unwrap_or_default();
        assert!(
            written.contains(&body),
            "case {:?}: expected the run to report the message that ended its wait ({body:?}), \
             got {written:?}",
            row.case
        );
    }
}
