// SPDX-License-Identifier: CC0-1.0

//! The WAIT a worker in a node's guest asks Amazon SQS for, when its loop asks for one on every
//! pass, driven end to end with Systems Manager, Amazon EC2, IAM and Amazon SQS on one engine.
//!
//! RULE under test: THE WAITS A GUEST'S POLL LOOP ASKS ANOTHER SERVICE FOR ARE SPENT INSIDE THE
//! CALL THAT PERFORMS THE SCRIPT, so they are drawn from ONE allowance of this host's clock for
//! the whole delivery rather than waited out one after another — "if no messages are available
//! and the wait time expires, the call returns successfully with an empty list of messages"
//! (`ReceiveMessage$WaitTimeSeconds`), so every pass is still MADE and still answered with what
//! the queue holds: the message that is there, or the nothing an empty queue hands over. A
//! worker's loop therefore runs to its end and its invocation settles whatever number of passes
//! it makes and whatever wait each of them asks for, instead of holding the invocation the
//! client is reading for the SUM of those waits.
//!
//! WHY IT MATTERS: a worker is a LOOP, and the universal shape of one is a pass that asks for
//! the longest wait a receive may ask for and goes round again. An emulator that waits each of
//! those out holds the client's own read of the invocation for minutes, so nothing the worker
//! did — what it took off the queue, what it wrote, what it left behind — is observable at all
//! inside any budget a client gives the walk.
//!
//! The ALLOWANCE itself, and the arithmetic of drawing from it, is the shared rule's own and is
//! tested where it lives (`::service_common::guest_queue_polls`). What this suite owns is the
//! END of it: that a loop delivered to a real node, over a real queue, really runs every pass
//! and really takes the message the queue held — through BOTH the ways a program of a guest
//! reaches a queue, which draw from that one allowance: the AWS SDK its interpreter supplies and
//! the AWS CLI its image ships.
//!
//! Every call goes through a front door: `AmazonSSM.SendCommand` and
//! `AmazonSSM.GetCommandInvocation` over `awsJson1_1`, the instance over EC2's `ec2Query` wire,
//! its role and instance profile over IAM's `awsQuery` wire, and the queue and its messages over
//! Amazon SQS's `awsJson1_0` wire. The node is the managed node the launched instance became
//! (`tests/all/ec2_instance_managed_nodes.rs`) and the send and the read are the shared ones the
//! sibling guest suites drive (`tests/all/run_command_in_the_guest.rs`).
//!
//! The rows differ along what the rule generalises over: HOW MANY passes the loop makes — one,
//! a few, and as many as a worker that keeps asking makes — and whether the queue had work on it
//! for a pass to find.
//!
//! Nothing here sleeps for a span and nothing asserts on elapsed time: the invocation is LOOKED
//! AT AGAIN until it reaches a terminal status, and the clock is left to run rather than being
//! moved, because the CONDITION under test is that the loop settles with nothing but the clock
//! running.

use serde_json::{json, Value};

use super::ec2_instance_managed_nodes::{
    launched_long_enough_ago, Emulator, Grant, AL2023_NAME_PATTERN, SSM_CORE_POLICY_ARN,
};
use super::run_command_in_the_guest::{finished, send};

/// The wait every pass of these workers asks the service for: the longest one a receive may ask
/// for ("Valid values: 1 to 20", `ReceiveMessage$WaitTimeSeconds`), which is what a worker
/// written as a poll loop asks for and the value whose sum over a loop this rule is about.
const LONGEST_POLL: u32 = 20;

/// One row: how many passes the worker's loop makes, and what the queue held for it.
struct LoopCase {
    case: &'static str,
    passes: u32,
    /// The bodies the queue holds when the loop starts, which its first passes take.
    waiting: &'static [&'static str],
}

/// Launch an instance that becomes a managed node, running as a role that may work the queues of
/// this suite, and answer its id.
async fn node(emulator: &Emulator, case: &str, role: &str) -> String {
    let profile = emulator
        .profile(case, role, &Grant::Attached(SSM_CORE_POLICY_ARN))
        .await;
    emulator
        .iam(
            case,
            "PutRolePolicy",
            &[
                ("RoleName", role),
                ("PolicyName", "guest-queue-poll-allowance"),
                (
                    "PolicyDocument",
                    &json!({
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Action": ["sqs:ReceiveMessage", "sqs:DeleteMessage"],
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
    instance
}

/// Create the queue `name`, put `bodies` on it, and answer its URL.
async fn queue(emulator: &Emulator, case: &str, name: &str, bodies: &[&str]) -> String {
    let created = emulator
        .sqs(case, "CreateQueue", &json!({"QueueName": name}))
        .await;
    let url = created["QueueUrl"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: CreateQueue must answer a URL: {created}"))
        .to_string();
    for body in bodies {
        emulator
            .sqs(
                case,
                "SendMessage",
                &json!({"QueueUrl": url, "MessageBody": body}),
            )
            .await;
    }
    url
}

/// The WORKER the script ships to the guest: an inline program whose loop makes `passes` passes
/// over the queue, each asking the service for the longest wait a receive may ask for, taking and
/// deleting every message a pass hands it, and printing one line of its own for the client.
fn worker_script(url: &str, passes: u32) -> Vec<String> {
    let mut lines = vec!["set -e".to_string(), "python3 - <<'PY'".to_string()];
    lines.extend([
        "import json".to_string(),
        "import boto3".to_string(),
        format!("QUEUE = {url:?}"),
        format!("PASSES = {passes}"),
        format!("WAIT = {LONGEST_POLL}"),
        "client = boto3.client('sqs')".to_string(),
        "made = 0".to_string(),
        "taken = []".to_string(),
        "while made < PASSES:".to_string(),
        "    made += 1".to_string(),
        "    answered = client.receive_message(".to_string(),
        "        QueueUrl=QUEUE, WaitTimeSeconds=WAIT, MaxNumberOfMessages=1)".to_string(),
        "    for message in answered.get('Messages', []):".to_string(),
        "        taken.append(message['Body'])".to_string(),
        "        client.delete_message(".to_string(),
        "            QueueUrl=QUEUE, ReceiptHandle=message['ReceiptHandle'])".to_string(),
        "print(json.dumps({'made': made, 'taken': taken}))".to_string(),
    ]);
    lines.push("PY".to_string());
    lines
}

/// The same worker written with the AWS CLI the machine's image ships: `passes` passes of
/// `aws sqs receive-message`, each asking for the same wait, with a line of the shell's own after
/// each so the client can count the passes that were made.
fn command_line_script(url: &str, passes: u32) -> Vec<String> {
    let mut lines = vec!["set -e".to_string()];
    for pass in 1..=passes {
        lines.push(format!(
            "aws sqs receive-message --queue-url {url} --wait-time-seconds {LONGEST_POLL} \
             --max-number-of-messages 1 > /dev/null"
        ));
        lines.push(format!("echo pass-{pass}"));
    }
    lines
}

/// Send `script` to the node, look at the invocation until it reaches a terminal status with
/// NOTHING BUT THE CLOCK RUNNING, and answer it — asserting first that the guest reported its own
/// success rather than a program this emulator stopped part way through the loop.
async fn ran(emulator: &Emulator, case: &str, instance: &str, script: &[String]) -> Value {
    let commands: Vec<&str> = script.iter().map(String::as_str).collect();
    let command_id = send(emulator, case, instance, &commands).await;
    let answered = finished(emulator, case, &command_id, instance).await;
    assert_eq!(
        (
            answered["Status"].as_str(),
            answered["ResponseCode"].as_i64(),
            answered["StandardErrorContent"].as_str(),
        ),
        (Some("Success"), Some(0), Some("")),
        "case {case:?}: expected the loop to have run to its end, got {answered}"
    );
    answered
}

/// The last non-empty line the guest wrote, parsed as the document the worker printed.
fn reported(case: &str, answered: &Value) -> Value {
    let written = answered["StandardOutputContent"]
        .as_str()
        .unwrap_or_default();
    let line = written
        .lines()
        .rfind(|line| !line.trim().is_empty())
        .unwrap_or_default();
    serde_json::from_str(line).unwrap_or_else(|error| {
        panic!("case {case:?}: expected the worker's own JSON line, got {written:?}: {error}")
    })
}

/// RULE: however many passes the loop makes, and whatever wait each pass asks the service for,
/// the invocation settles with nothing but the clock running — every pass is made, and a pass
/// that found work took it.
#[tokio::test]
async fn a_poll_loop_settles_whatever_its_passes_ask_for() {
    let emulator = Emulator::new();
    let instance = node(&emulator, "the poll-loop table", "guest-poll-allowance-role").await;

    let rows = [
        LoopCase {
            case: "one pass over an empty queue",
            passes: 1,
            waiting: &[],
        },
        LoopCase {
            case: "a few passes over an empty queue",
            passes: 3,
            waiting: &[],
        },
        LoopCase {
            case: "as many passes as a worker that keeps asking makes",
            passes: 9,
            waiting: &[],
        },
        LoopCase {
            case: "a loop whose first passes find work waiting",
            passes: 4,
            waiting: &["{\"job\":\"the-first-job\"}", "{\"job\":\"the-second-job\"}"],
        },
    ];
    for (index, row) in rows.iter().enumerate() {
        let url = queue(
            &emulator,
            row.case,
            &format!("guest-poll-allowance-queue-{index}"),
            row.waiting,
        )
        .await;
        let answered = ran(
            &emulator,
            row.case,
            &instance,
            &worker_script(&url, row.passes),
        )
        .await;
        let report = reported(row.case, &answered);
        assert_eq!(
            report["made"].as_u64(),
            Some(u64::from(row.passes)),
            "case {:?}: expected every pass of the loop to have been made, got {report}",
            row.case
        );
        assert_eq!(
            report["taken"]
                .as_array()
                .map(|taken| taken.iter().map(Value::as_str).collect::<Vec<_>>()),
            Some(row.waiting.iter().map(|body| Some(*body)).collect()),
            "case {:?}: expected the loop to have taken exactly the work the queue held, got \
             {report}",
            row.case
        );
    }
}

/// RULE: the same holds for the OTHER way a program of a guest reaches a queue — the AWS CLI the
/// machine's image ships — so a worker written as a shell loop runs to its end too, and what it
/// did not take is still on the queue for the next consumer.
#[tokio::test]
async fn a_command_line_poll_loop_settles_the_same_way() {
    let case = "a shell loop of passes over a queue holding one message";
    let emulator = Emulator::new();
    let instance = node(&emulator, case, "guest-poll-allowance-cli-role").await;
    let body = "{\"job\":\"the-only-job\"}";
    let url = queue(
        &emulator,
        case,
        "guest-poll-allowance-cli-queue",
        &[body],
    )
    .await;

    let passes = 5;
    let answered = ran(&emulator, case, &instance, &command_line_script(&url, passes)).await;
    let written = answered["StandardOutputContent"]
        .as_str()
        .unwrap_or_default();
    let made: Vec<&str> = written
        .lines()
        .filter(|line| line.starts_with("pass-"))
        .collect();
    assert_eq!(
        made,
        (1..=passes)
            .map(|pass| format!("pass-{pass}"))
            .collect::<Vec<_>>(),
        "case {case:?}: expected every pass of the shell loop to have been made, got {written:?}"
    );

    // ... and a pass that took nothing left the message where it was: a receive the loop made is
    // a real receive, so the message it saw is invisible for its visibility timeout and visible
    // again after it, which is what a later consumer of the same queue is handed.
    let deadline = ::std::time::Instant::now() + ::std::time::Duration::from_secs(300);
    loop {
        let answered = emulator
            .sqs(
                case,
                "ReceiveMessage",
                &json!({"QueueUrl": url, "MaxNumberOfMessages": 10}),
            )
            .await;
        let bodies: Vec<String> = answered["Messages"]
            .as_array()
            .map(|messages| {
                messages
                    .iter()
                    .map(|message| message["Body"].as_str().unwrap_or_default().to_string())
                    .collect()
            })
            .unwrap_or_default();
        if bodies == vec![body.to_string()] {
            break;
        }
        assert!(
            ::std::time::Instant::now() < deadline,
            "case {case:?}: expected the message the loop did not delete to come back to the \
             queue, got {bodies:?}"
        );
        tokio::time::sleep(::std::time::Duration::from_millis(50)).await;
    }
}
