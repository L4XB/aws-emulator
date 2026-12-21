// SPDX-License-Identifier: CC0-1.0

//! What an EVENT-MODE Glue crawl takes off its event queue when the emulator is serving
//! AUTHENTICATED traffic, over a BATCH of waiting notifications rather than a single one.
//!
//! RULE: a crawl whose `RecrawlPolicy$RecrawlBehavior` is `CRAWL_EVENT_MODE` consumes EVERY
//! message waiting on the `EventQueueArn` of each of its Amazon S3 targets — each is received and
//! deleted by the receive that read it, whether or not an object change could be read out of its
//! body, however many there are and in whatever order the readable and the unreadable ones sit —
//! and it publishes nothing to the `DlqEventQueueArn` queue beside it. So after the crawl that
//! queue holds nothing waiting and nothing in flight, the dead-letter queue is handed nothing by
//! either route (the discard, or the event queue's own `RedrivePolicy` counting a second
//! delivery), and the catalog gains exactly one partition per well-formed notification and
//! nothing for the bodies no change could be read out of.
//!
//! Sources: `S3Target$EventQueueArn` ("a valid Amazon SQS ARN"), `S3Target$DlqEventQueueArn` ("a
//! valid Amazon dead-letter SQS ARN"), `RecrawlPolicy$RecrawlBehavior` `CRAWL_EVENT_MODE`
//! ("specifies crawling only the changes identified by Amazon S3 events"), `Crawler$State`,
//! `LastCrawlInfo$Status`, `ReceiveMessageRequest$MaxNumberOfMessages` ("valid values: 1 to 10"),
//! and Amazon SQS's `RedrivePolicy` queue attribute, whose `maxReceiveCount` is "the number of
//! times a message is delivered to the source queue before being moved to the dead-letter queue".
//!
//! WHAT IT ADDS beside the suites that pin the same discard contract over the FORMS an unreadable
//! body takes (`glue_event_mode_crawl_dead_letter_queue.rs`), over the crawled layout and the
//! queue's own redrive policy (`glue_event_mode_crawl_discards_an_unreadable_event.rs`) and over
//! the CloudFormation-deployed pipeline (`cloudformation_deployed_crawler_dead_letter_queue.rs`):
//!
//! * the COUNT and ORDER of what is waiting — one body, a readable change behind an unreadable
//!   one, and more messages than one `ReceiveMessage` can serve, which is the shape that makes the
//!   crawl's drain take several receives rather than one;
//! * and the authentication the emulator really serves under: every call here, the client's and
//!   the crawl's own in-process queue calls, is SIGNED and authorized, where the suites above all
//!   turn request authentication off. A crawl whose hop to Amazon SQS were refused would drain
//!   nothing, and only a signed router shows that it is not.
//!
//! WHY the suite lives here: five crates have to agree — IAM answers for the crawl role, Amazon S3
//! holds the data the walk reads, Amazon SQS serves both queues, AWS Glue serves the crawl and the
//! catalog, and STS resolves the caller each decision is taken against.
//!
//! Nothing here sleeps for a span or asserts on the wall clock: every wait is for the CONDITION it
//! is about — the crawler's own state, the depth a queue reports — looked at again until it holds
//! or a generous deadline passes.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::glue_failed_job_run_event_target_policy::Emulator;
use crate::query_wire::element;

/// The Region the shared signed harness addresses, which a created bucket states as its location.
const REGION: &str = "us-west-2";

/// The XML namespace Amazon S3's own model declares, which a client's payload carries.
const S3_XMLNS: &str = "http://s3.amazonaws.com/doc/2006-03-01/";

/// The service principal a crawler's role has to admit for Glue to act as it, and the action a
/// trust document names for it. Written out here rather than imported from a service crate, so a
/// wrong constant in the implementation cannot make this suite pass.
const GLUE_PRINCIPAL: &str = "glue.amazonaws.com";
/// See [`GLUE_PRINCIPAL`].
const ASSUME_ROLE: &str = "sts:AssumeRole";

/// The Amazon S3 calls a crawl's walk makes, which the crawl role has to be granted.
const S3_ACTIONS: [&str; 2] = ["s3:ListBucket", "s3:GetObject"];

/// The Amazon SQS calls an event-mode crawl makes on the queues its targets name, which the crawl
/// role has to be granted for the crawler to be created at all.
const SQS_ACTIONS: [&str; 3] = [
    "sqs:ReceiveMessage",
    "sqs:GetQueueAttributes",
    "sqs:DeleteMessage",
];

/// The state a crawler at rest reports, and the status its finished crawl reports.
const CRAWLER_READY: &str = "READY";
/// See [`CRAWLER_READY`].
const LAST_CRAWL_SUCCEEDED: &str = "SUCCEEDED";

/// How long a wait for a CONDITION may go on before the suite calls it never, and how often it
/// looks again. Generous: what is waited for is the emulator's own owed transition, and nothing
/// here is timed.
const SETTLE_DEADLINE: Duration = Duration::from_secs(180);
/// See [`SETTLE_DEADLINE`].
const LOOK_INTERVAL: Duration = Duration::from_millis(50);

/// How long the dead-letter probe LONG-POLLS for a message to appear on it, which is the shape a
/// client asserting a queue stays empty uses (`ReceiveMessage$WaitTimeSeconds`). The ABSENCE
/// itself is asserted on the queue's own reported depth beside it; the window only adds that a
/// long poll hands nothing over either, and the crawl is already at rest when it runs.
const DEAD_LETTER_POLL_SECONDS: i32 = 1;

/// How many times the event queue delivers a message before its `RedrivePolicy` moves it to the
/// dead-letter queue: the smallest value that policy takes, so a message delivered once and NOT
/// deleted would be dead-lettered by the next delivery attempt.
const MAX_RECEIVE_COUNT: &str = "1";

/// The include path every crawler here is pointed at, and the data one partition's object holds.
const INCLUDE_PATH: &str = "data/";
/// See [`INCLUDE_PATH`].
const ROWS_CSV: &str = "id,name\n1,alice\n2,bob\n";

/// The partition the first (full listing) crawl finds, before any notification is queued.
const FIRST_PARTITION: &str = "2024-01-01";

/// The queue attributes a case reads: what is WAITING on a queue and what is in flight on it.
const WAITING_ATTRIBUTE: &str = "ApproximateNumberOfMessages";
/// See [`WAITING_ATTRIBUTE`].
const IN_FLIGHT_ATTRIBUTE: &str = "ApproximateNumberOfMessagesNotVisible";

/// What one message waiting on the event queue is.
#[derive(Debug, Clone, Copy)]
enum Queued {
    /// A well-formed Amazon S3 event message structure for the object of this partition, which
    /// the crawl has to catalogue as a partition of its table.
    Change(&'static str),
    /// A JSON document that is no notification at all — the shape a recorded client flow queues.
    NotANotification,
    /// Text that is no JSON document at all.
    NotJson,
}

impl Queued {
    /// The partition this message names, for the rows that name one.
    fn partition(self) -> Option<&'static str> {
        match self {
            Self::Change(partition) => Some(partition),
            Self::NotANotification | Self::NotJson => None,
        }
    }

    /// The body this message is queued as, naming objects in `bucket`.
    fn body(self, bucket: &str) -> String {
        match self {
            // "The object key name ... is URL encoded" (Amazon S3 User Guide, *Event message
            // structure*), which is how the object store spells the key it publishes.
            Self::Change(partition) => json!({
                "Records": [{
                    "eventSource": "aws:s3",
                    "eventName": "ObjectCreated:Put",
                    "s3": {
                        "bucket": { "name": bucket },
                        "object": { "key": object_key(partition).replace("dt=", "dt%3D") },
                    },
                }],
            })
            .to_string(),
            Self::NotANotification => {
                json!({ "not_an_s3_event": true, "marker": "unreadable-probe" }).to_string()
            }
            Self::NotJson => "this is not an object change notification".to_string(),
        }
    }
}

/// One ROW: what is waiting on the event queue when the second crawl starts.
struct Row {
    case: &'static str,
    /// The suffix the row's own bucket, database, crawler and queues are named with.
    label: &'static str,
    /// The messages, in the order they are sent.
    queued: Vec<Queued>,
}

/// The rows: the counts and orders a client's event queue holds when a crawl starts.
///
/// The third row queues MORE messages than one `ReceiveMessage` serves ("valid values: 1 to 10"),
/// so the crawl's drain has to take several receives to empty it.
fn rows() -> Vec<Row> {
    let mut crowded: Vec<Queued> = Vec::new();
    for (index, partition) in CROWDED_PARTITIONS.iter().enumerate() {
        if index == 5 {
            crowded.push(Queued::NotJson);
        }
        crowded.push(Queued::Change(partition));
    }
    vec![
        Row {
            case: "one body no change can be read out of, alone on the queue",
            label: "alone",
            queued: vec![Queued::NotANotification],
        },
        Row {
            case: "a well-formed change waiting behind an unreadable body",
            label: "behind",
            queued: vec![Queued::NotANotification, Queued::Change("2024-02-01")],
        },
        Row {
            case: "more messages than one receive serves, an unreadable body among them",
            label: "crowded",
            queued: crowded,
        },
    ]
}

/// The partitions the crowded row's notifications name: enough that the drain cannot take them in
/// one `ReceiveMessage`.
const CROWDED_PARTITIONS: [&str; 11] = [
    "2024-03-01",
    "2024-03-02",
    "2024-03-03",
    "2024-03-04",
    "2024-03-05",
    "2024-03-06",
    "2024-03-07",
    "2024-03-08",
    "2024-03-09",
    "2024-03-10",
    "2024-03-11",
];

/// The key, relative to the bucket, of the object the partition `partition` sits in: the partition
/// folders sit directly under the include path, so the table the crawl publishes carries one
/// partition key.
fn object_key(partition: &str) -> String {
    format!("{INCLUDE_PATH}dt={partition}/data.csv")
}

/// Create `bucket` through Amazon S3's own `CreateBucket`.
async fn create_bucket(emulator: &Emulator, case: &str, bucket: &str) {
    emulator
        .s3(
            case,
            "PUT",
            &format!("/{bucket}"),
            &format!(
                "<CreateBucketConfiguration xmlns=\"{S3_XMLNS}\">\
                 <LocationConstraint>{REGION}</LocationConstraint>\
                 </CreateBucketConfiguration>"
            ),
        )
        .await;
}

/// Write the object of the partition `partition` in `bucket`.
async fn put_partition_object(emulator: &Emulator, case: &str, bucket: &str, partition: &str) {
    emulator
        .s3(
            case,
            "PUT",
            &format!("/{bucket}/{}", object_key(partition)),
            ROWS_CSV,
        )
        .await;
}

/// Give the queue at `url` the `RedrivePolicy` that moves a message to `dead_letter_arn` once it
/// has been delivered [`MAX_RECEIVE_COUNT`] times without being deleted.
async fn set_redrive_policy(emulator: &Emulator, case: &str, url: &str, dead_letter_arn: &str) {
    let policy = json!({
        "deadLetterTargetArn": dead_letter_arn,
        "maxReceiveCount": MAX_RECEIVE_COUNT,
    })
    .to_string();
    emulator
        .sqs(
            case,
            "SetQueueAttributes",
            &json!({ "QueueUrl": url, "Attributes": { "RedrivePolicy": policy } }),
        )
        .await;
}

/// Create `role_name` trusting Glue, with one inline policy granting the walk of `bucket` and the
/// queue calls on `queues`; answers the ARN IAM minted for it.
async fn create_crawl_role(
    emulator: &Emulator,
    case: &str,
    role_name: &str,
    bucket: &str,
    queues: &[&str],
) -> String {
    let trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": GLUE_PRINCIPAL },
            "Action": ASSUME_ROLE,
        }],
    })
    .to_string();
    let created = emulator
        .iam(
            case,
            "CreateRole",
            &[("RoleName", role_name), ("AssumeRolePolicyDocument", &trust)],
        )
        .await;
    let arn = element(&created.body, "Arn");
    assert!(
        !arn.is_empty(),
        "case {case:?}: CreateRole must answer the role's ARN, got {}",
        created.body
    );
    let grants = json!({
        "Version": "2012-10-17",
        "Statement": [
            {
                "Effect": "Allow",
                "Action": S3_ACTIONS,
                "Resource": [
                    format!("arn:aws:s3:::{bucket}"),
                    format!("arn:aws:s3:::{bucket}/*"),
                ],
            },
            { "Effect": "Allow", "Action": SQS_ACTIONS, "Resource": queues },
        ],
    })
    .to_string();
    emulator
        .iam(
            case,
            "PutRolePolicy",
            &[
                ("RoleName", role_name),
                ("PolicyName", "crawl-access"),
                ("PolicyDocument", &grants),
            ],
        )
        .await;
    arn
}

/// Start the crawl of `crawler`, wait for THIS crawl to come to rest and assert it SUCCEEDED.
///
/// The condition is that this crawl has come to rest, not that some crawl has: the record the
/// crawler carried before the start is read first, and the wait is for a `LastCrawl` whose own
/// start instant differs from it.
async fn crawl_succeeds(emulator: &Emulator, case: &str, stage: &str, crawler: &str) {
    let before = emulator
        .glue(case, "GetCrawler", &json!({ "Name": crawler }))
        .await
        .pointer("/Crawler/LastCrawl/StartTime")
        .cloned();
    emulator
        .glue(case, "StartCrawler", &json!({ "Name": crawler }))
        .await;
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let reported = emulator
            .glue(case, "GetCrawler", &json!({ "Name": crawler }))
            .await;
        let record = reported["Crawler"].clone();
        let started = record.pointer("/LastCrawl/StartTime").cloned();
        if record["State"].as_str() == Some(CRAWLER_READY) && started.is_some() && started != before
        {
            assert_eq!(
                record.pointer("/LastCrawl/Status").and_then(Value::as_str),
                Some(LAST_CRAWL_SUCCEEDED),
                "case {case:?}: expected the crawl {stage} to come to rest \
                 {LAST_CRAWL_SUCCEEDED}, got {record}"
            );
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the crawl {stage} of {crawler:?} never came to rest; the crawler \
             reports {record}"
        );
        tokio::time::sleep(LOOK_INTERVAL).await;
    }
}

/// What the queue at `url` reports about `attribute`.
async fn reported_depth(emulator: &Emulator, case: &str, url: &str, attribute: &str) -> String {
    let reported = emulator
        .sqs(
            case,
            "GetQueueAttributes",
            &json!({ "QueueUrl": url, "AttributeNames": [attribute] }),
        )
        .await;
    reported["Attributes"][attribute]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// Wait until the queue at `url` reports `expected` messages waiting, looking again until it does
/// or the deadline passes.
async fn depth_reaches(emulator: &Emulator, case: &str, url: &str, expected: &str) {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let actual = reported_depth(emulator, case, url, WAITING_ATTRIBUTE).await;
        if actual == expected {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the queue {url} to report {expected} waiting, it reports \
             {actual}"
        );
        tokio::time::sleep(LOOK_INTERVAL).await;
    }
}

/// Assert the dead-letter queue at `url` was handed nothing: it reports nothing waiting, nothing in
/// flight, and a long poll of it hands no message over.
async fn assert_dead_letter_empty(emulator: &Emulator, case: &str, stage: &str, url: &str) {
    for attribute in [WAITING_ATTRIBUTE, IN_FLIGHT_ATTRIBUTE] {
        let reported = reported_depth(emulator, case, url, attribute).await;
        assert_eq!(
            reported, "0",
            "case {case:?}: {stage}: expected the dead-letter queue to report 0 {attribute}, got \
             {reported}"
        );
    }
    let received = emulator
        .sqs(
            case,
            "ReceiveMessage",
            &json!({
                "QueueUrl": url,
                "MaxNumberOfMessages": 1,
                "WaitTimeSeconds": DEAD_LETTER_POLL_SECONDS,
            }),
        )
        .await;
    let served: Vec<String> = received["Messages"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|message| message["Body"].as_str().map(str::to_string))
        .collect();
    assert!(
        served.is_empty(),
        "case {case:?}: {stage}: expected the dead-letter queue to serve nothing, it served \
         {served:?}"
    );
}

/// The partition values the one table `database` holds, sorted — the table the crawl published for
/// the include path, whose partition folders sit directly under it.
async fn partition_values(
    emulator: &Emulator,
    case: &str,
    database: &str,
    table: &str,
) -> Vec<String> {
    let reported = emulator
        .glue(
            case,
            "GetPartitions",
            &json!({ "DatabaseName": database, "TableName": table }),
        )
        .await;
    let mut values: Vec<String> = reported["Partitions"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|partition| {
            partition["Values"]
                .as_array()
                .and_then(|values| values.first().cloned())
                .and_then(|value| value.as_str().map(str::to_string))
        })
        .collect();
    values.sort();
    values
}

/// The one table the crawl published into `database`.
async fn published_table(emulator: &Emulator, case: &str, database: &str) -> String {
    let reported = emulator
        .glue(case, "GetTables", &json!({ "DatabaseName": database }))
        .await;
    let names: Vec<String> = reported["TableList"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|table| table["Name"].as_str().map(str::to_string))
        .collect();
    assert_eq!(
        names.len(),
        1,
        "case {case:?}: expected the full crawl to publish one table of the include path, got \
         {names:?}"
    );
    names[0].clone()
}

/// RULE: an event-mode crawl drains EVERY message waiting on its target's event queue, however
/// many there are and whichever of them no change can be read out of, adds exactly one partition
/// per well-formed notification, and hands the dead-letter queue beside it nothing — over a router
/// serving authenticated traffic, which is what the crawl's own queue calls are authorized as.
#[test]
fn an_event_mode_crawl_drains_every_waiting_message_as_signed_traffic() {
    std::thread::Builder::new()
        .name("xsvc-crawl-drain-signed".to_string())
        .stack_size(64 * 1024 * 1024)
        .spawn(|| {
            let runtime = tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .worker_threads(2)
                .build()
                .expect("a multi-thread runtime");
            runtime.block_on(drive());
        })
        .expect("spawn the sized thread")
        .join()
        .expect("the suite thread runs to completion");
}

/// Every row, end to end over the assembled, signed router.
async fn drive() {
    let emulator = Emulator::start();
    for row in rows() {
        let case = row.case;
        let label = row.label;
        let bucket = format!("glue-signed-events-{label}");
        let database = format!("glue_signed_events_{label}_db");
        let crawler = format!("glue-signed-events-{label}");

        create_bucket(&emulator, case, &bucket).await;
        put_partition_object(&emulator, case, &bucket, FIRST_PARTITION).await;
        let (queue_url, queue_arn) = emulator
            .given_queue(case, &format!("glue-signed-events-{label}"))
            .await;
        let (dead_letter_url, dead_letter_arn) = emulator
            .given_queue(case, &format!("glue-signed-dead-{label}"))
            .await;
        set_redrive_policy(&emulator, case, &queue_url, &dead_letter_arn).await;
        let role = create_crawl_role(
            &emulator,
            case,
            &format!("glue-signed-events-{label}-role"),
            &bucket,
            &[&queue_arn, &dead_letter_arn],
        )
        .await;
        emulator
            .glue(
                case,
                "CreateDatabase",
                &json!({ "DatabaseInput": { "Name": &database } }),
            )
            .await;
        emulator
            .glue(
                case,
                "CreateCrawler",
                &json!({
                    "Name": &crawler,
                    "Role": role,
                    "DatabaseName": &database,
                    "Targets": { "S3Targets": [{
                        "Path": format!("s3://{bucket}/{INCLUDE_PATH}"),
                        "EventQueueArn": &queue_arn,
                        "DlqEventQueueArn": &dead_letter_arn,
                    }] },
                    "RecrawlPolicy": { "RecrawlBehavior": "CRAWL_EVENT_MODE" },
                    "SchemaChangePolicy": {
                        "UpdateBehavior": "UPDATE_IN_DATABASE",
                        "DeleteBehavior": "LOG",
                    },
                }),
            )
            .await;

        // The first crawl of an event-mode crawler lists its target in full, and drains whatever
        // the queue already held.
        crawl_succeeds(&emulator, case, "that listed the target in full", &crawler).await;
        let table = published_table(&emulator, case, &database).await;
        let found = partition_values(&emulator, case, &database, &table).await;
        assert_eq!(
            found,
            vec![FIRST_PARTITION.to_string()],
            "case {case:?}: expected the full crawl to publish the one partition the data holds, \
             got {found:?}"
        );

        // What the row queues, with the objects the well-formed ones name written first: a
        // notification is published after the write it is about.
        for queued in &row.queued {
            if let Some(partition) = queued.partition() {
                put_partition_object(&emulator, case, &bucket, partition).await;
            }
            emulator
                .sqs(
                    case,
                    "SendMessage",
                    &json!({ "QueueUrl": &queue_url, "MessageBody": queued.body(&bucket) }),
                )
                .await;
        }
        depth_reaches(&emulator, case, &queue_url, &row.queued.len().to_string()).await;

        crawl_succeeds(
            &emulator,
            case,
            "that was told about the queued changes",
            &crawler,
        )
        .await;

        // Every message was taken off the queue by the receive that read it: nothing waits on it
        // and nothing is in flight on it.
        depth_reaches(&emulator, case, &queue_url, "0").await;
        let in_flight = reported_depth(&emulator, case, &queue_url, IN_FLIGHT_ATTRIBUTE).await;
        assert_eq!(
            in_flight, "0",
            "case {case:?}: expected no message of the event queue to be in flight after the \
             crawl, got {in_flight}"
        );
        assert_dead_letter_empty(&emulator, case, "after the crawl", &dead_letter_url).await;

        // Exactly one partition per well-formed notification, and none for the bodies no change
        // could be read out of.
        let mut expected: Vec<String> = row
            .queued
            .iter()
            .filter_map(|queued| queued.partition().map(str::to_string))
            .collect();
        expected.push(FIRST_PARTITION.to_string());
        expected.sort();
        let after = partition_values(&emulator, case, &database, &table).await;
        assert_eq!(
            after, expected,
            "case {case:?}: expected the table to hold a partition per well-formed notification \
             ({expected:?}), got {after:?}"
        );
    }
}
