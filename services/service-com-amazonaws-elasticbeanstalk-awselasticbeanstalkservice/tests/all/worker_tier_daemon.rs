// SPDX-License-Identifier: CC0-1.0

//! The DAEMON a worker-tier environment runs, driven end to end over the
//! service's awsQuery surface with Amazon SQS and object storage mounted beside
//! it.
//!
//! RULE: a worker environment's daemon takes each task off the environment's work
//! queue, POSTS the message's body to the deployed application at the path its own
//! `aws:elasticbeanstalk:sqsd` configuration names — with the media type that
//! configuration states and the `X-Aws-Sqsd-*` headers describing the message —
//! and then decides the message's fate from what the application ANSWERED: an
//! acknowledgement (a 2xx) takes the message off the queue, and a refusal leaves
//! it on the queue to be offered again, which is what carries it to the
//! dead-letter queue the work queue's redrive policy names once it has been
//! delivered as often as `MaxRetries` allows.
//!
//! The second rule here is the one the first rests on: the queue the daemon reads
//! is the environment's own WORK queue — the one its inventory reports under the
//! `WorkerQueue` role — which is the queue the configuration NAMES
//! (`aws:elasticbeanstalk:sqsd` / `WorkerQueueURL`) where it names one, with no
//! queue generated beside it and no dead-letter queue of this service's making,
//! and the generated pair otherwise.
//!
//! Nothing here is observed from the inside: the task is SENT to the queue through
//! Amazon SQS, what the application was handed is read back off the queue the
//! application itself relays it to with the AWS SDK its own runtime supplies, and
//! whether the message was deleted or moved is read from Amazon SQS. Every wait is
//! for a CONDITION, looked for again until a generous deadline passes.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

use crate::harness::{wait_for_status, Answer, Emulator, TEST_REGION};
use crate::worker_tier_queues::{sqs, worker_solution_stack, WORKER_TIER};

/// The application every environment below is launched under, and the version it
/// deploys.
const APPLICATION: &str = "worker-daemon-app";
pub(crate) const VERSION: &str = "v1";

/// The bucket the source bundle is uploaded into, and the key under it.
const BUNDLE_BUCKET: &str = "eb-worker-bundles";
const BUNDLE_KEY: &str = "bundles/worker.zip";

/// The namespace the worker daemon's options live in, as the published option
/// reference names it.
pub(crate) const SQSD: &str = "aws:elasticbeanstalk:sqsd";

/// The path the daemon is configured to post each task to, which is not the
/// published default — so a task reaching it shows the daemon read the
/// configuration.
pub(crate) const HTTP_PATH: &str = "/work";

/// The media type the daemon is configured to declare the posted body with.
pub(crate) const MIME_TYPE: &str = "text/plain";

/// The environment properties the application reads the queue it relays to out
/// of.
pub(crate) const PROPERTY_QUEUE: &str = "RESULT_QUEUE_URL";
pub(crate) const PROPERTY_REGION: &str = "RESULT_QUEUE_REGION";

/// How long this suite looks again for a condition before giving up. Generous:
/// the application is RUN in an embedded interpreter for every task, and how long
/// that takes is the host's business.
pub(crate) const DEADLINE: Duration = Duration::from_secs(90);

/// How long one look waits before the next.
pub(crate) const LOOK_AGAIN: Duration = Duration::from_millis(100);

/// The worker application: a WSGI application that relays what the daemon posted
/// — the body and the `sqsd` headers describing it — to the queue its
/// configuration names, and then ACKNOWLEDGES a body that asks it to and REFUSES
/// one that does not.
///
/// It relays with the AWS SDK its own runtime supplies, so the relay is a call the
/// application really made.
const WORKER_APPLICATION: &[u8] = br#"
import json
import os

import boto3

RELAY_TO = os.environ.get("RESULT_QUEUE_URL", "")
RELAY_IN = os.environ.get("RESULT_QUEUE_REGION", "us-west-2")


def application(environ, start_response):
    length = int(environ.get("CONTENT_LENGTH") or 0)
    body = environ["wsgi.input"].read(length).decode("utf-8")
    relayed = {
        "body": body,
        "path": environ.get("PATH_INFO", ""),
        "method": environ.get("REQUEST_METHOD", ""),
        "contentType": environ.get("CONTENT_TYPE", ""),
        "userAgent": environ.get("HTTP_USER_AGENT", ""),
        "queue": environ.get("HTTP_X_AWS_SQSD_QUEUE", ""),
        "messageId": environ.get("HTTP_X_AWS_SQSD_MSGID", ""),
        "receiveCount": environ.get("HTTP_X_AWS_SQSD_RECEIVE_COUNT", ""),
    }
    if RELAY_TO:
        boto3.client("sqs", region_name=RELAY_IN).send_message(
            QueueUrl=RELAY_TO, MessageBody=json.dumps(relayed)
        )
    if body.startswith("carry out"):
        start_response("200 OK", [("Content-Type", "text/plain")])
        return [b"carried out"]
    start_response("500 Internal Server Error", [("Content-Type", "text/plain")])
    return [b"refused"]
"#;

/// Call `action`, failing the named case unless Elastic Beanstalk answered 200.
async fn ok(emulator: &Emulator, case: &str, action: &str, params: &[(&str, &str)]) -> Answer {
    let answered = emulator.call(action, params).await;
    assert_eq!(
        answered.status, 200,
        "case {case:?}: expected 200 from {action}, got {} and body {}",
        answered.status, answered.body
    );
    answered
}

/// Create a queue called `name` in the Amazon SQS mounted beside this service and
/// answer the URL it reports for it.
pub(crate) async fn created_queue(emulator: &Emulator, case: &str, name: &str) -> String {
    let created = sqs(emulator, "CreateQueue", &json!({"QueueName": name}), case).await;
    created["QueueUrl"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a queue URL, got {created:?}"))
        .to_string()
}

/// The bodies the queue `queue_url` holds right now, taken OFF it, as the
/// consumer of a queue reads them.
pub(crate) async fn taken(emulator: &Emulator, case: &str, queue_url: &str) -> Vec<String> {
    let received = sqs(
        emulator,
        "ReceiveMessage",
        &json!({"QueueUrl": queue_url, "MaxNumberOfMessages": 10}),
        case,
    )
    .await;
    let messages = received["Messages"].as_array().cloned().unwrap_or_default();
    let mut bodies = Vec::new();
    for message in messages {
        if let Some(receipt) = message["ReceiptHandle"].as_str() {
            sqs(
                emulator,
                "DeleteMessage",
                &json!({"QueueUrl": queue_url, "ReceiptHandle": receipt}),
                case,
            )
            .await;
        }
        if let Some(body) = message["Body"].as_str() {
            bodies.push(body.to_string());
        }
    }
    bodies
}

/// Look again until the queue `queue_url` holds a message, and answer the first
/// one taken off it; `None` once the deadline has passed with none.
///
/// The CONDITION is waited for, never a span: how long the application takes to
/// run and relay is the host's business.
pub(crate) async fn relayed(emulator: &Emulator, case: &str, queue_url: &str) -> Option<Value> {
    let deadline = Instant::now() + DEADLINE;
    while Instant::now() < deadline {
        for body in taken(emulator, case, queue_url).await {
            if let Ok(document) = serde_json::from_str::<Value>(&body) {
                return Some(document);
            }
        }
        ::tokio::time::sleep(LOOK_AGAIN).await;
    }
    None
}

/// Every message the queue `queue_url` counts, as Amazon SQS reports the three
/// series: the ones a consumer may be handed, the ones still inside the delay
/// their send asked for, and the ones a consumer is holding now.
pub(crate) async fn approximate_counts(
    emulator: &Emulator,
    case: &str,
    queue_url: &str,
) -> (String, String, String) {
    let attributes = sqs(
        emulator,
        "GetQueueAttributes",
        &json!({
            "QueueUrl": queue_url,
            "AttributeNames": [
                "ApproximateNumberOfMessages",
                "ApproximateNumberOfMessagesDelayed",
                "ApproximateNumberOfMessagesNotVisible",
            ],
        }),
        case,
    )
    .await;
    let read = |name: &str| {
        attributes["Attributes"][name]
            .as_str()
            .unwrap_or_default()
            .to_string()
    };
    (
        read("ApproximateNumberOfMessages"),
        read("ApproximateNumberOfMessagesDelayed"),
        read("ApproximateNumberOfMessagesNotVisible"),
    )
}

/// How many messages the queue `queue_url` holds: the ones a consumer may be
/// handed, and the ones a consumer is holding now.
async fn queue_depth(emulator: &Emulator, case: &str, queue_url: &str) -> (String, String) {
    let (visible, _delayed, held) = approximate_counts(emulator, case, queue_url).await;
    (visible, held)
}

/// Look again until the queue `queue_url` holds no message at all — neither one a
/// consumer may be handed nor one a consumer is holding — and answer whether it
/// reached that state before the deadline.
async fn drained(emulator: &Emulator, case: &str, queue_url: &str) -> bool {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let (visible, held) = queue_depth(emulator, case, queue_url).await;
        if visible == "0" && held == "0" {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        ::tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// The queues the environment `environment` reports, by the ROLE each entry is
/// named under.
pub(crate) async fn reported_queues(
    emulator: &Emulator,
    environment: &str,
    case: &str,
) -> BTreeMap<String, String> {
    let answered = ok(
        emulator,
        case,
        "DescribeEnvironmentResources",
        &[("EnvironmentName", environment)],
    )
    .await;
    answered
        .elements_at("EnvironmentResources/Queues/member")
        .iter()
        .map(|queue| {
            (
                queue.value("Name").unwrap_or_default().to_string(),
                queue.value("URL").unwrap_or_default().to_string(),
            )
        })
        .collect()
}

/// Upload the worker application and create the application and the version that
/// carries it.
pub(crate) async fn deployed_worker(emulator: &Emulator, case: &str) {
    emulator
        .put_object(
            BUNDLE_BUCKET,
            BUNDLE_KEY,
            &crate::application_version_processing::zip_of(&[(
                "application.py",
                WORKER_APPLICATION,
            )]),
        )
        .await;
    ok(
        emulator,
        case,
        "CreateApplication",
        &[("ApplicationName", APPLICATION)],
    )
    .await;
    ok(
        emulator,
        case,
        "CreateApplicationVersion",
        &[
            ("ApplicationName", APPLICATION),
            ("VersionLabel", VERSION),
            ("SourceBundle.S3Bucket", BUNDLE_BUCKET),
            ("SourceBundle.S3Key", BUNDLE_KEY),
        ],
    )
    .await;
}

/// The `CreateEnvironment` parameters that launch `environment` as a worker
/// environment, deploying `version` where one is named, with `options` set — one
/// `OptionSettings` member per entry of `(namespace, option, value)`.
fn worker_launch(
    environment: &str,
    solution_stack: &str,
    version: Option<&str>,
    options: &[(&str, &str, &str)],
) -> Vec<(String, String)> {
    let mut params: Vec<(String, String)> = vec![
        ("ApplicationName".to_string(), APPLICATION.to_string()),
        ("EnvironmentName".to_string(), environment.to_string()),
        ("SolutionStackName".to_string(), solution_stack.to_string()),
    ];
    if let Some(version) = version {
        params.push(("VersionLabel".to_string(), version.to_string()));
    }
    params.extend(
        WORKER_TIER
            .iter()
            .map(|(name, value)| ((*name).to_string(), (*value).to_string())),
    );
    for (index, (namespace, option, value)) in options.iter().enumerate() {
        let member = index + 1;
        params.push((
            format!("OptionSettings.member.{member}.Namespace"),
            (*namespace).to_string(),
        ));
        params.push((
            format!("OptionSettings.member.{member}.OptionName"),
            (*option).to_string(),
        ));
        params.push((
            format!("OptionSettings.member.{member}.Value"),
            (*value).to_string(),
        ));
    }
    params
}

/// Launch `environment` with `options`, deploying `version` where one is named,
/// and answer what `CreateEnvironment` answered.
pub(crate) async fn launch(
    emulator: &Emulator,
    solution_stack: &str,
    environment: &str,
    version: Option<&str>,
    options: &[(&str, &str, &str)],
) -> Answer {
    let params = worker_launch(environment, solution_stack, version, options);
    let params: Vec<(&str, &str)> = params
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    emulator.call("CreateEnvironment", &params).await
}

/// RULE: the daemon posts each task to the application and acts on what the
/// application answered — the acknowledged task leaves the queue, and the refused
/// one is offered again until the work queue's own redrive policy carries it to
/// the dead-letter queue.
#[tokio::test]
async fn the_daemon_hands_each_task_to_the_application_and_acts_on_its_answer() {
    let case = "a worker environment with an autogenerated queue";
    let emulator = Emulator::with_object_storage_and_queues();
    deployed_worker(&emulator, case).await;
    let solution_stack = worker_solution_stack(&emulator);
    // The queue the application relays what it was handed to, which is how this
    // suite reads the request the daemon made without looking inside the service.
    let relay = created_queue(&emulator, case, "worker-daemon-relay").await;

    let launched = launch(
        &emulator,
        &solution_stack,
        "daemon-env",
        Some(VERSION),
        &[
            (SQSD, "HttpPath", HTTP_PATH),
            (SQSD, "MimeType", MIME_TYPE),
            // One delivery is all this task gets: the refused message below then
            // goes to the dead-letter queue the work queue's redrive policy
            // names.
            (SQSD, "MaxRetries", "1"),
            (SQSD, "ErrorVisibilityTimeout", "0"),
            // A documented option of the namespace that the catalog must accept
            // and read back, set here because a launch that states it must be
            // taken.
            (SQSD, "ConnectTimeout", "7"),
            (
                eb::state::NAMESPACE_APPLICATION_ENVIRONMENT,
                PROPERTY_QUEUE,
                &relay,
            ),
            (
                eb::state::NAMESPACE_APPLICATION_ENVIRONMENT,
                PROPERTY_REGION,
                TEST_REGION,
            ),
        ],
    )
    .await;
    assert_eq!(
        launched.status, 200,
        "case {case:?}: expected 200 from CreateEnvironment, got {} and body {}",
        launched.status, launched.body
    );
    // Every sqsd option the launch stated is read back with the value it set,
    // the documented one among them.
    let settings = ok(
        &emulator,
        case,
        "DescribeConfigurationSettings",
        &[
            ("ApplicationName", APPLICATION),
            ("EnvironmentName", "daemon-env"),
        ],
    )
    .await;
    let stated: BTreeMap<String, String> = settings
        .elements_at("ConfigurationSettings/member/OptionSettings/member")
        .iter()
        .filter(|setting| setting.value("Namespace") == Some(SQSD))
        .map(|setting| {
            (
                setting.value("OptionName").unwrap_or_default().to_string(),
                setting.value("Value").unwrap_or_default().to_string(),
            )
        })
        .collect();
    for (option, value) in [
        ("HttpPath", HTTP_PATH),
        ("MimeType", MIME_TYPE),
        ("MaxRetries", "1"),
        ("ConnectTimeout", "7"),
    ] {
        let actual = stated.get(option).map(String::as_str);
        assert_eq!(
            actual,
            Some(value),
            "case {option:?}: expected the configuration to read back {value:?}, got {actual:?} \
             in {stated:?}"
        );
    }

    // The daemon runs on the instances the launch provisioned, so the
    // environment is waited into the status its launch settles in.
    wait_for_status(&emulator, case, "daemon-env", eb::state::STATUS_READY).await;
    let queues = reported_queues(&emulator, "daemon-env", case).await;
    let work_queue = queues
        .get(eb::state::QUEUE_ROLE_WORKER)
        .unwrap_or_else(|| panic!("case {case:?}: expected a WorkerQueue, got {queues:?}"))
        .clone();
    let dead_letter = queues
        .get(eb::state::QUEUE_ROLE_WORKER_DEAD_LETTER)
        .unwrap_or_else(|| panic!("case {case:?}: expected a WorkerDeadLetterQueue, got {queues:?}"))
        .clone();

    // (the case, the body sent to the work queue, whether the application
    // acknowledges it)
    let rows: &[(&str, &str, bool)] = &[
        ("a task the application carries out", "carry out: one", true),
        ("a task the application refuses", "refuse: two", false),
    ];
    for (row, body, acknowledged) in rows {
        sqs(
            &emulator,
            "SendMessage",
            &json!({"QueueUrl": work_queue, "MessageBody": body}),
            row,
        )
        .await;
        let posted = relayed(&emulator, row, &relay)
            .await
            .unwrap_or_else(|| panic!("case {row:?}: the daemon must post the task to the application"));
        // What the daemon posted: the message's own body, at the configured
        // path, with the media type that configuration states and the headers
        // that describe the message.
        let expected: &[(&str, &str)] = &[
            ("body", body),
            ("path", HTTP_PATH),
            ("method", "POST"),
            ("contentType", MIME_TYPE),
            ("userAgent", eb::state::SQSD_USER_AGENT),
            ("receiveCount", "1"),
        ];
        for (member, value) in expected {
            let actual = posted[*member].as_str();
            assert_eq!(
                actual,
                Some(*value),
                "case {row:?}: expected {member} {value:?} in what the daemon posted, got \
                 {posted:?}"
            );
        }
        assert!(
            posted["messageId"].as_str().is_some_and(|id| !id.is_empty()),
            "case {row:?}: the daemon must name the message it posted, got {posted:?}"
        );
        assert!(
            work_queue.ends_with(posted["queue"].as_str().unwrap_or_default()),
            "case {row:?}: the daemon must name the queue it took the task from, got {posted:?}"
        );

        if *acknowledged {
            // The application carried the task out, so the task is OFF the work
            // queue: looked for as the CONDITION that the queue holds no message
            // at all, neither visible nor held by a consumer.
            let drained = drained(&emulator, row, &work_queue).await;
            assert!(
                drained,
                "case {row:?}: an acknowledged task must be deleted from the work queue, the \
                 queue still holds {:?}",
                queue_depth(&emulator, row, &work_queue).await
            );
            // And nothing of it reached the dead-letter queue, which is where a
            // task the application never carried out ends up.
            let left = taken(&emulator, row, &dead_letter).await;
            assert!(
                left.is_empty(),
                "case {row:?}: an acknowledged task must not reach the dead-letter queue, got \
                 {left:?}"
            );
            continue;
        }
        // The application refused the task, so it goes back to the queue and is
        // offered again — and the work queue's redrive policy carries it to the
        // dead-letter queue once it has had every delivery `MaxRetries` allows.
        let deadline = Instant::now() + DEADLINE;
        let mut dead_lettered = taken(&emulator, row, &dead_letter).await;
        while Instant::now() < deadline && dead_lettered.is_empty() {
            ::tokio::time::sleep(LOOK_AGAIN).await;
            dead_lettered = taken(&emulator, row, &dead_letter).await;
        }
        assert_eq!(
            dead_lettered,
            vec![(*body).to_string()],
            "case {row:?}: the refused task must reach the dead-letter queue, got \
             {dead_lettered:?}"
        );
    }
}

/// RULE: a launch REFUSED for a configuration option value leaves this service
/// able to settle the launches that follow it — the next environment reaches the
/// status its own launch settles in.
#[tokio::test]
async fn a_refused_launch_leaves_the_next_one_able_to_settle() {
    let case = "a refused launch and the neighbour that follows it";
    let emulator = Emulator::with_object_storage_and_queues();
    ok(
        &emulator,
        case,
        "CreateApplication",
        &[("ApplicationName", APPLICATION)],
    )
    .await;
    let solution_stack = worker_solution_stack(&emulator);

    // The published maximum of the daemon's retry bound, read off the option's
    // own description so this row cannot disagree with what the service
    // publishes.
    let maximum = eb::state::WORKER_TIER_CONFIGURATION_OPTIONS
        .iter()
        .find(|option| option.key() == (SQSD, "MaxRetries"))
        .and_then(|option| option.max_value)
        .expect("MaxRetries publishes a maximum");
    let refused = launch(
        &emulator,
        &solution_stack,
        "over-limit-env",
        None,
        &[(SQSD, "MaxRetries", &(maximum + 1).to_string())],
    )
    .await;
    assert_eq!(
        refused.error_code(),
        "ConfigurationValidationException",
        "case {case:?}: expected the over-limit launch to be refused, got {}",
        refused.body
    );

    let launched = launch(
        &emulator,
        &solution_stack,
        "neighbour-env",
        None,
        &[(SQSD, "MaxRetries", &maximum.to_string())],
    )
    .await;
    assert_eq!(
        launched.status, 200,
        "case {case:?}: expected 200 from the neighbour's CreateEnvironment, got {} and body {}",
        launched.status, launched.body
    );
    wait_for_status(&emulator, case, "neighbour-env", eb::state::STATUS_READY).await;
}

/// RULE: a worker-tier launch SETTLES however much of an environment it
/// provisions — with every service a launch reaches answering beside this one,
/// with its own instance profile, its enhanced health reporting, its single
/// instance and its instance logs streamed, the environment reaches the status
/// its launch settles in and records the event that completion owes.
#[tokio::test]
async fn a_fully_configured_worker_launch_settles() {
    let case = "a worker launch with every service answering";
    let emulator = Emulator::with_every_service();
    deployed_worker(&emulator, case).await;
    let solution_stack = worker_solution_stack(&emulator);

    let launched = launch(
        &emulator,
        &solution_stack,
        "settling-env",
        Some(VERSION),
        &[
            (SQSD, "HttpPath", HTTP_PATH),
            (
                "aws:autoscaling:launchconfiguration",
                "IamInstanceProfile",
                "aws-elasticbeanstalk-ec2-role",
            ),
            (
                "aws:elasticbeanstalk:environment",
                "EnvironmentType",
                "SingleInstance",
            ),
            (
                "aws:elasticbeanstalk:environment",
                "ServiceRole",
                "aws-elasticbeanstalk-service-role",
            ),
            (
                "aws:elasticbeanstalk:healthreporting:system",
                "SystemType",
                "enhanced",
            ),
            (
                "aws:elasticbeanstalk:cloudwatch:logs",
                "StreamLogs",
                "true",
            ),
        ],
    )
    .await;
    assert_eq!(
        launched.status, 200,
        "case {case:?}: expected 200 from CreateEnvironment, got {} and body {}",
        launched.status, launched.body
    );
    wait_for_status(&emulator, case, "settling-env", eb::state::STATUS_READY).await;
    // The completion the clock owed is recorded where a client reads the progress
    // of a launch.
    let events = ok(
        &emulator,
        case,
        "DescribeEvents",
        &[("EnvironmentName", "settling-env")],
    )
    .await;
    let messages = events.values_at("Events/member/Message");
    assert!(
        messages
            .iter()
            .any(|message| message.starts_with("Successfully launched environment")),
        "case {case:?}: expected the launch's completion among the events, got {messages:?}"
    );
}

/// RULE: the move a launch settles in is owed by the CLOCK — it falls due at its
/// own instant whether or not anybody reads the environment — so an environment
/// nobody has called this service about since its launch is one that has reached
/// the status that launch settles in.
///
/// Observed off the STORE rather than through a read of this service, because a
/// read would itself materialise what the clock owes: what is under test is that
/// nothing had to.
#[tokio::test]
async fn the_clock_settles_a_launch_with_no_caller_reading_it() {
    let case = "an environment nobody reads after its launch";
    let emulator = Emulator::with_object_storage_and_queues();
    ok(
        &emulator,
        case,
        "CreateApplication",
        &[("ApplicationName", APPLICATION)],
    )
    .await;
    let solution_stack = worker_solution_stack(&emulator);
    let launched = launch(&emulator, &solution_stack, "unread-env", None, &[]).await;
    assert_eq!(
        launched.status, 200,
        "case {case:?}: expected 200 from CreateEnvironment, got {} and body {}",
        launched.status, launched.body
    );
    let environment_id = launched
        .value("EnvironmentId")
        .unwrap_or_default()
        .to_string();
    assert!(
        !environment_id.is_empty(),
        "case {case:?}: the launch answers the id it minted, got {}",
        launched.body
    );

    // No call of this service is made from here on. The CONDITION is waited for,
    // never a span: how soon the clock's own pass runs is this emulator's
    // business.
    let deadline = Instant::now() + DEADLINE;
    let mut status = String::new();
    while Instant::now() < deadline {
        status = emulator
            .store()
            .lock()
            .environments
            .get(&environment_id)
            .map(|environment| environment.status.clone())
            .unwrap_or_default();
        if status == eb::state::STATUS_READY {
            break;
        }
        ::tokio::time::sleep(LOOK_AGAIN).await;
    }
    assert_eq!(
        status,
        eb::state::STATUS_READY,
        "case {case:?}: the clock must settle the launch with nobody reading the environment, \
         it is still {status:?}"
    );
}

/// RULE: the work queue of a worker environment is the queue its configuration
/// NAMES where it names one — reported under the `WorkerQueue` role, with no
/// queue generated beside it and no dead-letter queue of this service's making —
/// and the generated pair where it names none.
#[tokio::test]
async fn the_work_queue_is_the_one_the_configuration_names() {
    let case = "an environment given an existing queue";
    // No application is deployed here: what this rule is about is WHICH queue the
    // environment reads, which its own inventory reports.
    let emulator = Emulator::with_object_storage_and_queues();
    ok(
        &emulator,
        case,
        "CreateApplication",
        &[("ApplicationName", APPLICATION)],
    )
    .await;
    let solution_stack = worker_solution_stack(&emulator);
    let callers_queue = created_queue(&emulator, case, "the-callers-own-queue").await;

    // (the case, the environment, the WorkerQueueURL the configuration states,
    // whether a dead-letter queue is reported beside the work queue)
    let rows: &[(&str, &str, Option<&str>, bool)] = &[
        (
            "a configuration naming the caller's queue",
            "adopted-env",
            Some(callers_queue.as_str()),
            false,
        ),
        (
            "a configuration naming none",
            "generated-env",
            None,
            true,
        ),
    ];
    for (row, environment, stated, has_dead_letter) in rows {
        let mut options: Vec<(&str, &str, &str)> = Vec::new();
        if let Some(stated) = stated {
            options.push((SQSD, "WorkerQueueURL", stated));
        }
        let launched = launch(&emulator, &solution_stack, environment, None, &options).await;
        assert_eq!(
            launched.status, 200,
            "case {row:?}: expected 200 from CreateEnvironment, got {} and body {}",
            launched.status, launched.body
        );
        let queues = reported_queues(&emulator, environment, row).await;
        let work_queue = queues
            .get(eb::state::QUEUE_ROLE_WORKER)
            .unwrap_or_else(|| panic!("case {row:?}: expected a WorkerQueue, got {queues:?}"))
            .clone();
        match stated {
            Some(stated) => assert_eq!(
                work_queue, *stated,
                "case {row:?}: the work queue must be the queue the configuration names, got \
                 {queues:?}"
            ),
            None => assert!(
                work_queue.contains(eb::state::STACK_RESOURCE_WORKER_QUEUE),
                "case {row:?}: a configuration naming none is given a queue of its own, got \
                 {queues:?}"
            ),
        }
        let dead_letter = queues.get(eb::state::QUEUE_ROLE_WORKER_DEAD_LETTER);
        assert_eq!(
            dead_letter.is_some(),
            *has_dead_letter,
            "case {row:?}: expected a dead-letter queue to be reported: {has_dead_letter}, got \
             {queues:?}"
        );
        // The queue the environment reports is the only queue of that role, so a
        // client that reads it by role finds exactly one.
        assert_eq!(
            queues
                .keys()
                .filter(|role| *role == eb::state::QUEUE_ROLE_WORKER)
                .count(),
            1,
            "case {row:?}: one work queue per environment, got {queues:?}"
        );
    }

    // The queue the caller named carries no redrive policy of this service's
    // making: a policy on a queue the caller owns is the caller's to set.
    let attributes = sqs(
        &emulator,
        "GetQueueAttributes",
        &json!({"QueueUrl": callers_queue, "AttributeNames": ["All"]}),
        case,
    )
    .await;
    assert!(
        attributes["Attributes"]["RedrivePolicy"].is_null(),
        "case {case:?}: the caller's own queue must keep its own attributes, got {attributes:?}"
    );
}
