// SPDX-License-Identifier: CC0-1.0

//! The QUEUE COMMANDS a command's script runs in a node's guest, driven end to end with Systems
//! Manager, Amazon EC2, IAM, Amazon SQS and Amazon S3 on one engine.
//!
//! RULE under test: AN `aws sqs` COMMAND LINE IN A GUEST IS THAT CALL MADE ON THE QUEUE IT
//! NAMES, AS THE ROLE THE INSTANCE RUNS AS — so a send really delivers, a receive really takes
//! the message (its visibility timeout starts running, so the queue hands it to nobody else
//! until it ends), a delete really removes it, a visibility change really gives it back, and a
//! role the queue's policies do not allow is refused by the service rather than answered a
//! message.
//!
//! This is the shape of every WORKER a client ships to a machine it can only reach from inside
//! the VPC: a program that takes a job off a queue, computes its result, writes it to an object
//! store and deletes the message — so the client observes the queue draining and the results
//! appearing, and a job the worker fails on coming back to the queue.
//!
//! Every call goes through a front door: `AmazonSSM.SendCommand` and
//! `AmazonSSM.GetCommandInvocation` over `awsJson1_1`, the instance over EC2's `ec2Query` wire,
//! its role and instance profile over IAM's `awsQuery` wire, the queue and its messages over
//! Amazon SQS's `awsJson1_0` wire, and the results the worker writes over Amazon S3's `restXml`
//! wire. The node is the managed node the launched instance became
//! (`tests/all/ec2_instance_managed_nodes.rs`), and the send and the read are the shared ones
//! the sibling guest suites drive (`tests/all/run_command_in_the_guest.rs`).
//!
//! The rows differ along what the rule generalises over: WHICH command of the group the line
//! writes, which members it names, whether the queue has a message waiting at all, what the
//! command's answer is asked to be printed as, and a call the role may not make.

use serde_json::{json, Value};

use super::ec2_instance_managed_nodes::{
    launched_long_enough_ago, Emulator, Grant, AL2023_NAME_PATTERN, REGION, SSM_CORE_POLICY_ARN,
};
use super::run_command_in_the_guest::{finish_due, finished, send};

/// The bucket the worker writes its results into.
const BUCKET: &str = "guest-queue-worker-bucket";

/// The prefix of every queue the role may use, which is what its one statement is scoped to —
/// so a queue named outside it is one the service refuses the role.
const ALLOWED_PREFIX: &str = "guest-queue-allowed";

/// The XML namespace a client puts on an Amazon S3 request payload.
const S3_XMLNS: &str = "http://s3.amazonaws.com/doc/2006-03-01/";

/// The status the CLI answers when the service refused the call: "254 -- … the service returned
/// an error" (AWS CLI return codes).
const SERVICE_ERROR: i64 = 254;

/// Launch an instance that becomes a managed node, running as a role that may use the queues
/// under [`ALLOWED_PREFIX`] and write the one bucket, and answer its id.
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
                ("PolicyName", "guest-queue-commands"),
                (
                    "PolicyDocument",
                    &json!({
                        "Version": "2012-10-17",
                        "Statement": [
                            {
                                "Effect": "Allow",
                                "Action": [
                                    "sqs:SendMessage",
                                    "sqs:ReceiveMessage",
                                    "sqs:DeleteMessage",
                                    "sqs:ChangeMessageVisibility",
                                    "sqs:GetQueueUrl",
                                    "sqs:GetQueueAttributes",
                                ],
                                "Resource": format!("arn:aws:sqs:*:*:{ALLOWED_PREFIX}*"),
                            },
                            {
                                "Effect": "Allow",
                                "Action": ["s3:PutObject"],
                                "Resource": format!("arn:aws:s3:::{BUCKET}/*"),
                            },
                        ],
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

/// Create the queue `name` and answer its URL.
async fn queue(emulator: &Emulator, case: &str, name: &str) -> String {
    let created = emulator
        .sqs(case, "CreateQueue", &json!({"QueueName": name}))
        .await;
    created["QueueUrl"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: CreateQueue must answer a URL: {created}"))
        .to_string()
}

/// Create the bucket the worker writes into.
async fn bucket(emulator: &Emulator, case: &str) {
    let location = format!(
        "<CreateBucketConfiguration xmlns=\"{S3_XMLNS}\">\
         <LocationConstraint>{REGION}</LocationConstraint></CreateBucketConfiguration>"
    );
    let (status, body) = emulator
        .s3("PUT", &format!("/{BUCKET}"), &location, "application/xml")
        .await;
    assert!(
        (200..300).contains(&status),
        "case {case:?}: CreateBucket must be served, got {status}: {body}"
    );
}

/// Send one script to the node and answer what the invocation reports.
async fn ran(emulator: &Emulator, case: &str, instance: &str, commands: &[&str]) -> Value {
    let command_id = send(emulator, case, instance, commands).await;
    finish_due(emulator, &command_id);
    finished(emulator, case, &command_id, instance).await
}

/// What the invocation `answered` wrote on standard output, with its status and exit code
/// asserted to be the guest's own success.
fn printed(case: &str, answered: &Value) -> String {
    assert_eq!(
        (
            answered["Status"].as_str(),
            answered["ResponseCode"].as_i64(),
            answered["StandardErrorContent"].as_str(),
        ),
        (Some("Success"), Some(0), Some("")),
        "case {case:?}: every command of the script must be served, got {answered}"
    );
    answered["StandardOutputContent"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// One row: the queue the command addresses, the message waiting on it, the command line the
/// script runs, and what the printed answer must carry.
struct CommandCase {
    /// What the row is about.
    case: &'static str,
    /// The suffix of the queue this row uses, under [`ALLOWED_PREFIX`] unless the row is about
    /// a queue the role may not use.
    queue: String,
    /// The body the harness sends onto that queue first, for a row that needs a message
    /// waiting.
    waiting: Option<&'static str>,
    /// The command line, with `{url}` standing for the queue's URL.
    line: &'static str,
    /// The exit code the command answers.
    status: i64,
    /// A fragment the printed answer must carry, with `{url}` standing for the queue's URL.
    carries: &'static str,
}

/// RULE: each command of the queue group a guest's command line writes is that call made on the
/// queue it names, as the role the instance runs as.
#[tokio::test]
async fn the_queue_commands_a_guest_runs_are_calls_on_the_queue_it_names() {
    let case = "the queue command table";
    let emulator = Emulator::new();
    let instance = node(&emulator, case, "guest-queue-table-role").await;

    let rows = [
        CommandCase {
            case: "a send delivers the body it names",
            queue: format!("{ALLOWED_PREFIX}-send"),
            waiting: None,
            line: "aws sqs send-message --queue-url {url} --message-body first-job",
            status: 0,
            carries: "\"MessageId\"",
        },
        CommandCase {
            case: "a receive takes the message waiting on the queue",
            queue: format!("{ALLOWED_PREFIX}-receive"),
            waiting: Some("waiting-job"),
            line: "aws sqs receive-message --queue-url {url} --max-number-of-messages 10 \
                   --wait-time-seconds 0",
            status: 0,
            carries: "\"Body\": \"waiting-job\"",
        },
        CommandCase {
            case: "a receive of an empty queue prints nothing at all",
            queue: format!("{ALLOWED_PREFIX}-empty"),
            waiting: None,
            line: "aws sqs receive-message --queue-url {url} --wait-time-seconds 0",
            status: 0,
            carries: "",
        },
        CommandCase {
            case: "one member of a receive's answer, selected and printed as a word",
            queue: format!("{ALLOWED_PREFIX}-selected"),
            waiting: Some("selected-job"),
            line: "aws sqs receive-message --queue-url {url} --query Messages[0].Body \
                   --output text",
            status: 0,
            carries: "selected-job",
        },
        CommandCase {
            case: "the queue a name resolves to",
            queue: format!("{ALLOWED_PREFIX}-located"),
            waiting: None,
            line: "aws sqs get-queue-url --queue-name {name} --query QueueUrl --output text",
            status: 0,
            carries: "{url}",
        },
        CommandCase {
            case: "the attributes of the queue the line names",
            queue: format!("{ALLOWED_PREFIX}-attributes"),
            waiting: None,
            line: "aws sqs get-queue-attributes --queue-url {url} --attribute-names QueueArn \
                   --query Attributes.QueueArn --output text",
            status: 0,
            carries: "{name}",
        },
        CommandCase {
            case: "a call on a queue the role may not use is refused by the service",
            queue: "guest-queue-denied".to_string(),
            waiting: Some("unreachable-job"),
            line: "aws sqs receive-message --queue-url {url} --wait-time-seconds 0",
            status: SERVICE_ERROR,
            carries: "An error occurred",
        },
    ];

    for row in rows {
        let url = queue(&emulator, row.case, &row.queue).await;
        if let Some(body) = row.waiting {
            emulator
                .sqs(
                    row.case,
                    "SendMessage",
                    &json!({"QueueUrl": url, "MessageBody": body}),
                )
                .await;
        }
        let line = row
            .line
            .replace("{url}", &url)
            .replace("{name}", &row.queue);
        // The status of the one command is what the script answers, and what it wrote is what
        // the invocation reports: the line is the whole script.
        let answered = ran(&emulator, row.case, &instance, &[&line]).await;
        assert_eq!(
            answered["ResponseCode"].as_i64(),
            Some(row.status),
            "case {:?}: expected the command to exit {}, got {answered}",
            row.case,
            row.status
        );
        let stream = if row.status == 0 {
            answered["StandardOutputContent"].as_str().unwrap_or_default()
        } else {
            answered["StandardErrorContent"].as_str().unwrap_or_default()
        };
        let carries = row.carries.replace("{url}", &url).replace("{name}", &row.queue);
        if carries.is_empty() {
            assert_eq!(
                stream, "",
                "case {:?}: expected nothing printed, got {stream:?}",
                row.case
            );
        } else {
            assert!(
                stream.contains(&carries),
                "case {:?}: expected the answer to carry {carries:?}, got {stream:?}",
                row.case
            );
        }
    }
}

/// RULE, the half about what a receive and a delete DO to the queue: a message a guest received
/// is hidden from the next receive for the timeout it took it under, a message it deleted is
/// gone, and a message whose visibility it sets back to zero is handed over again at once.
#[tokio::test]
async fn what_a_guest_receive_delete_and_visibility_change_do_to_the_queue() {
    let case = "the queue after the guest's commands";
    let emulator = Emulator::new();
    let instance = node(&emulator, case, "guest-queue-state-role").await;
    let url = queue(&emulator, case, &format!("{ALLOWED_PREFIX}-state")).await;
    emulator
        .sqs(
            case,
            "SendMessage",
            &json!({"QueueUrl": url, "MessageBody": "the-one-job"}),
        )
        .await;

    // The guest takes the message under a timeout of its own and prints the handle it was
    // handed, which is how a worker's next command names the message it is working on.
    let taken = ran(
        &emulator,
        case,
        &instance,
        &[&format!(
            "aws sqs receive-message --queue-url {url} --visibility-timeout 120 \
             --query Messages[0].ReceiptHandle --output text"
        )],
    )
    .await;
    let handle = printed(case, &taken).trim().to_string();
    assert!(
        !handle.is_empty() && handle != "None",
        "case {case:?}: the guest's receive must hand over a receipt handle, got {handle:?}"
    );

    // While that timeout runs, the queue hands the message to nobody else — which is what makes
    // two workers on one queue take each job once.
    let again = emulator
        .sqs(
            case,
            "ReceiveMessage",
            &json!({"QueueUrl": url, "WaitTimeSeconds": 0}),
        )
        .await;
    assert!(
        again["Messages"].as_array().is_none_or(Vec::is_empty),
        "case {case:?}: a message the guest is working on is hidden, got {again}"
    );

    // The guest gives it back, and the queue hands it over again at once.
    let released = ran(
        &emulator,
        case,
        &instance,
        &[&format!(
            "aws sqs change-message-visibility --queue-url {url} --receipt-handle {handle} \
             --visibility-timeout 0"
        )],
    )
    .await;
    assert_eq!(
        printed(case, &released),
        "",
        "case {case:?}: a visibility change answers no member, so it prints nothing"
    );
    let handed = emulator
        .sqs(
            case,
            "ReceiveMessage",
            &json!({"QueueUrl": url, "WaitTimeSeconds": 0, "VisibilityTimeout": 0}),
        )
        .await;
    assert_eq!(
        handed["Messages"][0]["Body"].as_str(),
        Some("the-one-job"),
        "case {case:?}: the message the guest gave back is handed over again, got {handed}"
    );

    // ... and the guest deletes it, which empties the queue: the worker's last command of a job
    // it finished.
    let drained = ran(
        &emulator,
        case,
        &instance,
        &[
            &format!(
                "H=$(aws sqs receive-message --queue-url {url} --visibility-timeout 60 \
                 --query Messages[0].ReceiptHandle --output text)"
            ),
            &format!("aws sqs delete-message --queue-url {url} --receipt-handle $H"),
            "echo deleted",
        ],
    )
    .await;
    assert_eq!(
        printed(case, &drained),
        "deleted\n",
        "case {case:?}: the delete answers no member, so only the echo wrote a line"
    );
    let attributes = emulator
        .sqs(
            case,
            "GetQueueAttributes",
            &json!({
                "QueueUrl": url,
                "AttributeNames": ["ApproximateNumberOfMessages", "ApproximateNumberOfMessagesNotVisible"],
            }),
        )
        .await;
    assert_eq!(
        (
            attributes["Attributes"]["ApproximateNumberOfMessages"].as_str(),
            attributes["Attributes"]["ApproximateNumberOfMessagesNotVisible"].as_str(),
        ),
        (Some("0"), Some("0")),
        "case {case:?}: the deleted message is gone from the queue, got {attributes}"
    );
}

/// The worker program the job below ships: a loop that takes each job off the queue, computes
/// its answer, writes it as an object and deletes the message — the shape of every queue worker
/// a client ships to a machine.
const WORKER: &str = r#"import json, subprocess, sys

QUEUE = sys.argv[1]
BUCKET = sys.argv[2]
REGION = sys.argv[3]


def aws(*words):
    """One AWS CLI command of this machine, answered as its status and its output."""
    done = subprocess.run(["aws", *words, "--region", REGION], capture_output=True, text=True)
    return done.returncode, done.stdout, done.stderr


done = 0
while True:
    status, printed, errors = aws(
        "sqs", "receive-message", "--queue-url", QUEUE, "--wait-time-seconds", "0"
    )
    if status != 0:
        print(json.dumps({"stage": "receive", "status": status, "errors": errors}))
        break
    if not printed.strip():
        break
    message = json.loads(printed)["Messages"][0]
    job = json.loads(message["Body"])
    answer = {"job": job["id"], "answer": sum(job["numbers"])}
    with open("/tmp/answer.json", "w") as stream:
        stream.write(json.dumps(answer, sort_keys=True))
    status, printed, errors = aws(
        "s3api", "put-object", "--bucket", BUCKET,
        "--key", "results/" + job["id"], "--body", "/tmp/answer.json",
    )
    if status != 0:
        print(json.dumps({"stage": "write", "status": status, "errors": errors}))
        break
    status, printed, errors = aws(
        "sqs", "delete-message", "--queue-url", QUEUE,
        "--receipt-handle", message["ReceiptHandle"],
    )
    if status != 0:
        print(json.dumps({"stage": "delete", "status": status, "errors": errors}))
        break
    done = done + 1
print(json.dumps({"stage": "drained", "done": done}))
"#;

/// The jobs the worker drains, which differ along how many numbers each one adds up.
const JOBS: [(&str, &[i64]); 3] = [
    ("job-one", &[1, 2, 3]),
    ("job-two", &[10]),
    ("job-three", &[-4, 4, 100, 1]),
];

/// RULE, end to end: a worker a client ships to a machine drains the queue through the guest's
/// own programs — each job's result written as an object the client reads back, and each message
/// deleted — because the CLI the worker shells out to is a program of that machine.
#[tokio::test]
async fn a_shipped_worker_drains_the_queue_and_writes_every_result() {
    let case = "the shipped worker";
    let emulator = Emulator::new();
    bucket(&emulator, case).await;
    let instance = node(&emulator, case, "guest-queue-worker-role").await;
    let url = queue(&emulator, case, &format!("{ALLOWED_PREFIX}-worker")).await;
    for (id, numbers) in JOBS {
        let body = json!({"id": id, "numbers": numbers}).to_string();
        emulator
            .sqs(
                case,
                "SendMessage",
                &json!({"QueueUrl": url, "MessageBody": body}),
            )
            .await;
    }

    let script = [
        "set -uo pipefail".to_string(),
        "cat > /tmp/worker.py <<'WORKEREOF'".to_string(),
        WORKER.to_string(),
        "WORKEREOF".to_string(),
        format!("python3 /tmp/worker.py {url} {BUCKET} {REGION}"),
    ];
    let lines: Vec<&str> = script.iter().map(String::as_str).collect();
    let answered = ran(&emulator, case, &instance, &lines).await;
    let printed = printed(case, &answered);
    let reported: Value = printed
        .lines()
        .next_back()
        .and_then(|line| serde_json::from_str(line).ok())
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected the worker's own report, got {printed:?}")
        });
    assert_eq!(
        reported,
        json!({"stage": "drained", "done": JOBS.len()}),
        "case {case:?}: the worker must drain every job, got {printed:?}"
    );

    // Every job's result is an object of the bucket, holding the answer the worker computed —
    // which is the whole point of shipping it: the client reads the results, not the worker.
    for (id, numbers) in JOBS {
        let (status, body) = emulator
            .s3("GET", &format!("/{BUCKET}/results/{id}"), "", "")
            .await;
        let held: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
        assert_eq!(
            (status, &held),
            (200, &json!({"answer": numbers.iter().sum::<i64>(), "job": id})),
            "case {case:?}: expected the result the worker computed for {id}, got {body:?}"
        );
    }

    // ... and the queue it drained holds nothing: every message was deleted rather than left to
    // come back.
    let attributes = emulator
        .sqs(
            case,
            "GetQueueAttributes",
            &json!({
                "QueueUrl": url,
                "AttributeNames": ["ApproximateNumberOfMessages", "ApproximateNumberOfMessagesNotVisible"],
            }),
        )
        .await;
    assert_eq!(
        (
            attributes["Attributes"]["ApproximateNumberOfMessages"].as_str(),
            attributes["Attributes"]["ApproximateNumberOfMessagesNotVisible"].as_str(),
        ),
        (Some("0"), Some("0")),
        "case {case:?}: the drained queue holds nothing, got {attributes}"
    );
}
