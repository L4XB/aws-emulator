// SPDX-License-Identifier: CC0-1.0

//! What a CloudFormation-DEPLOYED event-mode Glue crawler does with the two queues its Amazon S3
//! target names, when an object-change notification the crawl cannot read is waiting on the event
//! queue.
//!
//! RULE: an event-mode crawl consumes the `EventQueueArn` of each Amazon S3 target and nothing
//! else. Every message waiting there is received and DELETED by the receive that read it, whether
//! or not an object change could be read out of its body, so the event queue is left with nothing
//! waiting and nothing in flight and no message is ever delivered a second time; the
//! `DlqEventQueueArn` queue beside it is where the crawler's own machinery would park what it could
//! not handle rather than a queue the crawl publishes to, and because a message is deleted by its
//! FIRST delivery the event queue's own `RedrivePolicy` never counts a second one either, so that
//! queue is handed nothing by either route. A body no change could be read out of adds nothing to
//! the catalog and does not fail the crawl — the crawler comes back to `READY` with
//! `LastCrawl.Status` `SUCCEEDED` — and a well-formed notification is consumed the same way and
//! adds exactly the partition for the key it names.
//!
//! Sources: `S3Target$EventQueueArn` ("a valid Amazon SQS ARN"), `S3Target$DlqEventQueueArn` ("a
//! valid Amazon dead-letter SQS ARN"), `RecrawlPolicy$RecrawlBehavior` `CRAWL_EVENT_MODE`
//! ("specifies crawling only the changes identified by Amazon S3 events"), `Crawler$State`,
//! `LastCrawlInfo$Status`, and Amazon SQS's `RedrivePolicy` queue attribute, whose
//! `maxReceiveCount` is "the number of times a message is delivered to the source queue before
//! being moved to the dead-letter queue" ("valid values: an integer from 1 to 1,000").
//!
//! WHAT IT ADDS beside the two hand-wired suites that pin the same discard contract
//! (`glue_event_mode_crawl_dead_letter_queue.rs` over the FORMS an unreadable body takes, and
//! `glue_event_mode_crawl_discards_an_unreadable_event.rs` over the crawled layout and the queue's
//! own redrive policy): here the whole pipeline is DEPLOYED as one CloudFormation stack and the
//! well-formed changes are the ones the deployed bucket itself publishes, which is the axis neither
//! of those reaches. A deployment is where the two queue ARNs reach the crawler as resolved
//! references rather than as values a client typed, so this is also where a declaration that
//! carried `DlqEventQueueArn` to the live crawler is told from one that dropped it.
//!
//! WHY the suite lives here: six crates have to agree for the rule to hold — CloudFormation makes
//! every create, IAM answers for the crawl role, Amazon S3 holds the data and publishes the
//! notifications, Amazon SQS serves both queues, AWS Glue serves the crawl and the catalog, and STS
//! resolves the caller each of those decisions is taken against.
//!
//! Neither clock is waited for: the stack's due instants are pulled into the past
//! ([`crate::cloudformation_stack_clock::settle_the_stacks`]) and the crawl's is moved THROUGH THE
//! GLUE STORE
//! ([`crate::cloudformation_deployed_crawler_crawls_its_s3_target::move_the_crawl_due_instant`]).
//! What IS waited for is each queue's own depth, looked at again until it holds: a publication is
//! made after the write that produced it was answered, so nothing here sleeps for a span or asserts
//! on the wall clock.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::state::{CRAWLER_STATE_READY, LAST_CRAWL_STATUS_SUCCEEDED};
use smithy_server_runtime::MultiServiceRouter;

use crate::cloudformation_deployed_crawler_crawls_its_s3_target::move_the_crawl_due_instant;
use crate::cloudformation_provisions_glue_jobs::{cloudformation, glue, TRUST_POLICY};
use crate::cloudformation_stack_clock::settle_the_stacks;
use crate::query_wire::{opt_element, outputs_of};
use crate::s3_notification_invokes_its_lambda_target::s3;
use crate::sqs_queue_metric_series::sqs;

/// The Region every stack here is deployed in, which is the Region the helpers above address.
const REGION: &str = "us-east-1";

/// The logical ids the template gives the resources it declares.
const EVENT_QUEUE: &str = "CrawlerEventQueue";
const DEAD_LETTER_QUEUE: &str = "CrawlerEventDeadLetterQueue";
const EVENT_QUEUE_POLICY: &str = "CrawlerEventQueuePolicy";
const DATA_BUCKET: &str = "DataBucket";
const CRAWLER_ROLE: &str = "CrawlerRole";
const CATALOG_DATABASE: &str = "CatalogDatabase";
const CRAWLER: &str = "EventModeCrawler";

/// The output keys the template publishes: the handles a client that deployed the stack holds.
const EVENT_QUEUE_URL_OUTPUT: &str = "CrawlerEventQueueUrl";
const DEAD_LETTER_URL_OUTPUT: &str = "CrawlerEventDeadLetterQueueUrl";
const EVENT_QUEUE_ARN_OUTPUT: &str = "CrawlerEventQueueArn";
const DEAD_LETTER_ARN_OUTPUT: &str = "CrawlerEventDeadLetterQueueArn";
const CRAWLER_OUTPUT: &str = "EventModeCrawlerName";
const DATABASE_OUTPUT: &str = "CatalogDatabaseName";

/// The names the stack gives the entities it creates.
const STACK: &str = "glue-crawler-dlq";
const BUCKET: &str = "glue-crawler-dlq-lake";
const EVENT_QUEUE_NAME: &str = "glue-crawler-dlq-events";
const DEAD_LETTER_QUEUE_NAME: &str = "glue-crawler-dlq-dead";
const DATABASE: &str = "glue_crawler_dlq_db";
const CRAWLER_NAME: &str = "glue-crawler-dlq";

/// The include path the crawler's one Amazon S3 target names, relative to the bucket: the folder
/// whose `dt=` children are the slices of the data.
const INCLUDE_PATH: &str = "data/";

/// The table that include path is catalogued as — its own leaf folder name — and whose `dt=`
/// folders are the partitions.
const TABLE: &str = "data";

/// The partition folders the flow writes, and the data each holds. Both carry the SAME schema, so
/// the include path stays one table whose partitions they are.
const FIRST_PARTITION: &str = "2024-01-01";
const SECOND_PARTITION: &str = "2024-01-02";
const FIRST_DATA: &str = "id,name\n1,ann\n";
const SECOND_DATA: &str = "id,name\n2,bob\n";

/// The event class the bucket notification subscribes to: `s3:ObjectCreated:*` covers every way an
/// object is created.
const OBJECT_CREATED: &str = "s3:ObjectCreated:*";

/// The principal the event queue's policy admits the publication from, and the call it admits —
/// what `PutBucketNotificationConfiguration` validates a queue destination against.
const S3_PRINCIPAL: &str = "s3.amazonaws.com";
const SEND_MESSAGE: &str = "sqs:SendMessage";

/// The Amazon SQS calls an event-mode crawl makes on the queues its targets name, which the crawl
/// role has to be granted for the crawler to be created at all. Written out here rather than
/// imported from a service crate, so a wrong constant in the implementation cannot make this suite
/// pass.
const SQS_ACTIONS: [&str; 3] = [
    "sqs:ReceiveMessage",
    "sqs:GetQueueAttributes",
    "sqs:DeleteMessage",
];

/// The queue attributes a case reads: what is WAITING on a queue and what is in flight on it.
const WAITING_ATTRIBUTE: &str = "ApproximateNumberOfMessages";
const IN_FLIGHT_ATTRIBUTE: &str = "ApproximateNumberOfMessagesNotVisible";

/// How many settling rounds a stack operation is given to reach a terminal status. Generous: each
/// round materialises one level of the declaration's dependency chain, and no round waits for the
/// wall clock.
const SETTLING_ROUNDS: usize = 300;

/// How long a crawl's owed finish is polled for, and how often. Generous on purpose: the condition
/// polled for is the crawler's own state, never an elapsed time.
const CRAWL_POLL_ROUNDS: usize = 600;
const CRAWL_POLL_INTERVAL: Duration = Duration::from_millis(50);

/// How far into the past an owed instant is pulled, so the next read finds it due however coarse
/// the host clock is.
const ALREADY_DUE: Duration = Duration::from_secs(1);

/// How long a queue's depth is looked at for, and how often. An object event's delivery is made
/// after the write that produced it was answered, so a case polls for the depth the rule says the
/// queue reaches rather than reading it once and racing the publication.
const DEPTH_POLL_ROUNDS: usize = 400;
const DEPTH_POLL_INTERVAL: Duration = Duration::from_millis(25);

/// How long the dead-letter probe LONG-POLLS for a message to appear on it, which is the shape a
/// client asserting a queue stays empty uses (`ReceiveMessage$WaitTimeSeconds`, "the duration for
/// which the call waits for a message to arrive in the queue before returning").
///
/// The ABSENCE itself is asserted on that queue's own reported depth beside this probe, which is
/// state rather than timing; the window only adds that a long poll hands nothing over either.
/// Nothing in the flow publishes to that queue after the crawl, which is already at rest when the
/// probe runs, so a wider window would only cost wall clock.
const DEAD_LETTER_POLL_SECONDS: i32 = 1;

/// One FORM a body the crawl can read no object change out of takes. Each is a body a caller — or
/// the object store's own test notification — really can put on the queue, and none of them names
/// an object.
#[derive(Debug, Clone, Copy)]
enum Unreadable {
    /// Text that is no JSON document at all.
    NotJson,
    /// A JSON document that is no notification, which is the shape the recorded client flow queues.
    NotANotification,
    /// The `Records` envelope with a record whose `s3` names no bucket and no object.
    RecordWithoutObject,
}

impl Unreadable {
    /// The body this form is queued as.
    fn body(self) -> String {
        match self {
            Self::NotJson => "this is not an object change notification".to_string(),
            Self::NotANotification => {
                json!({ "not_an_s3_event": true, "marker": "cfn-dlq-probe" }).to_string()
            }
            Self::RecordWithoutObject => json!({
                "Records": [{ "eventSource": "aws:s3", "s3": { "configurationId": "one" } }],
            })
            .to_string(),
        }
    }
}

/// One row of the table: a deployment of the same pipeline whose event queue dead-letters after
/// `max_receive_count` deliveries, with `queued` waiting on it when the second crawl runs.
struct Row {
    case: &'static str,
    /// The `maxReceiveCount` the event queue's own `RedrivePolicy` states.
    max_receive_count: u32,
    /// The body queued by hand ahead of the second crawl.
    queued: Unreadable,
}

/// The rows: one per form the unreadable body takes, each over a different `maxReceiveCount` — so
/// the smallest value that policy takes (a message delivered once and not deleted would be
/// dead-lettered by the next attempt), a middling one, and its published ceiling are all covered.
const ROWS: &[Row] = &[
    Row {
        case: "a JSON document that is no notification, dead-lettered after one delivery",
        max_receive_count: 1,
        queued: Unreadable::NotANotification,
    },
    Row {
        case: "a body that is no JSON at all, dead-lettered after three deliveries",
        max_receive_count: 3,
        queued: Unreadable::NotJson,
    },
    Row {
        case: "a Records envelope naming no object, dead-lettered at the policy's ceiling",
        max_receive_count: 1_000,
        queued: Unreadable::RecordWithoutObject,
    },
];

/// The emulator as it is ASSEMBLED, on one engine: the stack's calls, the notifications the object
/// store publishes, the queues they land on and the catalog the crawl writes all land in the same
/// store the production entrypoint serves from.
fn build_router_and_engine() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = aws_emulator_router::build_router(Arc::clone(&engine));
    router.set_request_authentication(false);
    (router, engine)
}

/// The `Policies` list the crawl role carries: the two Amazon S3 calls a crawl makes over the data,
/// and the queue calls an event-mode crawl makes — granted on BOTH queues the target names, because
/// a crawler whose role the account's records do not admit them on is refused at the create, and
/// what decides which queue is consumed has to be the crawler's own target rather than a missing
/// grant.
fn crawl_policies() -> Value {
    json!([{
        "PolicyName": "crawl-the-event-driven-lake",
        "PolicyDocument": {
            "Version": "2012-10-17",
            "Statement": [
                {
                    "Effect": "Allow",
                    "Action": ["s3:ListBucket", "s3:GetObject"],
                    "Resource": ["arn:aws:s3:::*", "arn:aws:s3:::*/*"],
                },
                {
                    "Effect": "Allow",
                    "Action": SQS_ACTIONS,
                    "Resource": [
                        { "Fn::GetAtt": [EVENT_QUEUE, "Arn"] },
                        { "Fn::GetAtt": [DEAD_LETTER_QUEUE, "Arn"] },
                    ],
                },
            ],
        },
    }])
}

/// The template one row deploys: the dead-letter queue, the event queue whose own `RedrivePolicy`
/// names it, the policy that admits the object store's publication, the bucket whose notification
/// publishes to the event queue, the crawl role, the catalog database, and the event-mode crawler
/// whose one Amazon S3 target names both queues.
///
/// The bucket is declared `DependsOn` the queue policy because its notification destination is
/// validated against the policy in force, and the crawler `DependsOn` the bucket because its target
/// is data it merely references.
fn template(max_receive_count: u32) -> String {
    let trust: Value = serde_json::from_str(TRUST_POLICY).expect("the trust policy is a document");
    json!({
        "Description": "an event-mode Glue crawler with a dead-letter queue beside its event queue",
        "Resources": {
            DEAD_LETTER_QUEUE: {
                "Type": "AWS::SQS::Queue",
                "Properties": { "QueueName": DEAD_LETTER_QUEUE_NAME },
            },
            EVENT_QUEUE: {
                "Type": "AWS::SQS::Queue",
                "Properties": {
                    "QueueName": EVENT_QUEUE_NAME,
                    "RedrivePolicy": {
                        "deadLetterTargetArn": { "Fn::GetAtt": [DEAD_LETTER_QUEUE, "Arn"] },
                        "maxReceiveCount": max_receive_count,
                    },
                },
            },
            EVENT_QUEUE_POLICY: {
                "Type": "AWS::SQS::QueuePolicy",
                "Properties": {
                    "Queues": [{ "Ref": EVENT_QUEUE }],
                    "PolicyDocument": {
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Principal": { "Service": S3_PRINCIPAL },
                            "Action": SEND_MESSAGE,
                            "Resource": { "Fn::GetAtt": [EVENT_QUEUE, "Arn"] },
                        }],
                    },
                },
            },
            DATA_BUCKET: {
                "Type": "AWS::S3::Bucket",
                "DependsOn": [EVENT_QUEUE_POLICY],
                "Properties": {
                    "BucketName": BUCKET,
                    "NotificationConfiguration": {
                        "QueueConfigurations": [{
                            "Queue": { "Fn::GetAtt": [EVENT_QUEUE, "Arn"] },
                            "Event": OBJECT_CREATED,
                        }],
                    },
                },
            },
            CRAWLER_ROLE: {
                "Type": "AWS::IAM::Role",
                "Properties": {
                    "AssumeRolePolicyDocument": trust,
                    "Policies": crawl_policies(),
                },
            },
            CATALOG_DATABASE: {
                "Type": "AWS::Glue::Database",
                "Properties": { "DatabaseInput": { "Name": DATABASE } },
            },
            CRAWLER: {
                "Type": "AWS::Glue::Crawler",
                "DependsOn": [DATA_BUCKET],
                "Properties": {
                    "Name": CRAWLER_NAME,
                    "Role": { "Fn::GetAtt": [CRAWLER_ROLE, "Arn"] },
                    "DatabaseName": { "Ref": CATALOG_DATABASE },
                    "Targets": {
                        "S3Targets": [{
                            "Path": format!("s3://{BUCKET}/{INCLUDE_PATH}"),
                            "EventQueueArn": { "Fn::GetAtt": [EVENT_QUEUE, "Arn"] },
                            "DlqEventQueueArn": {
                                "Fn::GetAtt": [DEAD_LETTER_QUEUE, "Arn"]
                            },
                        }],
                    },
                    "RecrawlPolicy": { "RecrawlBehavior": "CRAWL_EVENT_MODE" },
                    "SchemaChangePolicy": {
                        "UpdateBehavior": "UPDATE_IN_DATABASE",
                        "DeleteBehavior": "LOG",
                    },
                },
            },
        },
        "Outputs": {
            EVENT_QUEUE_URL_OUTPUT: { "Value": { "Ref": EVENT_QUEUE } },
            DEAD_LETTER_URL_OUTPUT: { "Value": { "Ref": DEAD_LETTER_QUEUE } },
            EVENT_QUEUE_ARN_OUTPUT: { "Value": { "Fn::GetAtt": [EVENT_QUEUE, "Arn"] } },
            DEAD_LETTER_ARN_OUTPUT: {
                "Value": { "Fn::GetAtt": [DEAD_LETTER_QUEUE, "Arn"] }
            },
            CRAWLER_OUTPUT: { "Value": { "Ref": CRAWLER } },
            DATABASE_OUTPUT: { "Value": { "Ref": CATALOG_DATABASE } },
        },
    })
    .to_string()
}

/// Deploy `body` as the stack and answer the `DescribeStacks` XML of it once it has reached a
/// terminal status — which it reaches on its own clock, pulled into the past rather than waited for.
async fn deploy(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    case: &str,
    body: &str,
) -> String {
    let (status, answer) = cloudformation(
        router,
        REGION,
        "CreateStack",
        &[
            ("StackName", STACK),
            ("TemplateBody", body),
            ("Capabilities.member.1", "CAPABILITY_IAM"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack, got {status} with {answer}"
    );
    for _ in 0..SETTLING_ROUNDS {
        settle_the_stacks(router, engine, case).await;
        let (_, described) =
            cloudformation(router, REGION, "DescribeStacks", &[("StackName", STACK)]).await;
        let reported = opt_element(&described, "StackStatus").unwrap_or_default();
        if reported.ends_with("_COMPLETE") || reported.ends_with("_FAILED") {
            return described;
        }
    }
    panic!("case {case:?}: the stack never reached a terminal status");
}

/// The value of one published output, which is the handle a client that deployed the stack holds.
fn output(case: &str, described: &str, key: &str) -> String {
    outputs_of(described)
        .get(key)
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: the stack must publish {key}, got {described}"))
}

/// The `Crawler` structure `GetCrawler` reports for `name`.
async fn crawler_of(router: &MultiServiceRouter, case: &str, name: &str) -> Value {
    let (status, body) = glue(router, REGION, "GetCrawler", &json!({ "Name": name })).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from GetCrawler({name:?}), got {status} with {body}"
    );
    body.get("Crawler")
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: GetCrawler must report a Crawler, got {body}"))
}

/// Start the crawl of `name` and answer the crawler once the finish the clock owed it has been
/// materialised: polled for the CONDITION — its run state — rather than for any elapsed time.
async fn crawl(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    case: &str,
    name: &str,
) -> Value {
    let (status, answer) = glue(router, REGION, "StartCrawler", &json!({ "Name": name })).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from StartCrawler({name:?}), got {status} with {answer}"
    );
    for _ in 0..CRAWL_POLL_ROUNDS {
        move_the_crawl_due_instant(engine, SystemTime::now() - ALREADY_DUE);
        let crawler = crawler_of(router, case, name).await;
        if crawler.get("State").and_then(Value::as_str) == Some(CRAWLER_STATE_READY) {
            assert_eq!(
                crawler.pointer("/LastCrawl/Status").and_then(Value::as_str),
                Some(LAST_CRAWL_STATUS_SUCCEEDED),
                "case {case:?}: expected the finished crawl to report \
                 {LAST_CRAWL_STATUS_SUCCEEDED}, got {crawler}"
            );
            return crawler;
        }
        tokio::time::sleep(CRAWL_POLL_INTERVAL).await;
    }
    panic!("case {case:?}: the crawl of {name:?} never came to rest");
}

/// What the queue at `url` reports for `attribute`, as that service answers it.
async fn reported_depth(
    router: &MultiServiceRouter,
    case: &str,
    url: &str,
    attribute: &str,
) -> String {
    let reported = sqs(
        router,
        case,
        "GetQueueAttributes",
        &json!({ "QueueUrl": url, "AttributeNames": [attribute] }),
    )
    .await;
    reported["Attributes"][attribute]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case:?}: the queue {url} must report {attribute}, got {reported}")
        })
        .to_string()
}

/// Look at the queue at `url` until it reports `expected` messages waiting.
///
/// The CONDITION is what is waited for, never a span: a publication is made after the write that
/// produced it was answered, so a case that read the depth once would be racing the delivery.
async fn await_waiting(
    router: &MultiServiceRouter,
    case: &str,
    stage: &str,
    url: &str,
    expected: &str,
) {
    let mut actual = String::new();
    for round in 0..DEPTH_POLL_ROUNDS {
        actual = reported_depth(router, case, url, WAITING_ATTRIBUTE).await;
        if actual == expected {
            return;
        }
        if round + 1 < DEPTH_POLL_ROUNDS {
            tokio::time::sleep(DEPTH_POLL_INTERVAL).await;
        }
    }
    panic!(
        "case {case:?}: {stage}: expected the queue {url} to report {expected} waiting, got \
         {actual:?}"
    );
}

/// Assert the event queue was left with nothing waiting and nothing in flight: a message the crawl
/// received is one it deleted, so neither count is above zero once the crawl is at rest.
async fn assert_event_queue_drained(
    router: &MultiServiceRouter,
    case: &str,
    stage: &str,
    url: &str,
) {
    await_waiting(router, case, stage, url, "0").await;
    let in_flight = reported_depth(router, case, url, IN_FLIGHT_ATTRIBUTE).await;
    assert_eq!(
        in_flight, "0",
        "case {case:?}: {stage}: expected the event queue to hold nothing in flight, it reports \
         {in_flight}"
    );
}

/// Assert the dead-letter queue the target names was handed nothing: it reports nothing waiting,
/// nothing in flight, and a long poll of it hands no message over.
async fn assert_dead_letter_empty(
    router: &MultiServiceRouter,
    case: &str,
    stage: &str,
    url: &str,
) {
    for attribute in [WAITING_ATTRIBUTE, IN_FLIGHT_ATTRIBUTE] {
        let reported = reported_depth(router, case, url, attribute).await;
        assert_eq!(
            reported, "0",
            "case {case:?}: {stage}: expected the dead-letter queue to report 0 {attribute}, got \
             {reported}"
        );
    }
    let answered = sqs(
        router,
        case,
        "ReceiveMessage",
        &json!({
            "QueueUrl": url,
            "MaxNumberOfMessages": 10,
            "WaitTimeSeconds": DEAD_LETTER_POLL_SECONDS,
        }),
    )
    .await;
    let served: Vec<String> = answered["Messages"]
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

/// Put one object under a `dt=` folder of the include path, which is what the deployed bucket
/// publishes an object-created notification for.
async fn put_object(router: &MultiServiceRouter, case: &str, partition: &str, body: &str) {
    let key = format!("{INCLUDE_PATH}dt={partition}/data.csv");
    let answer = s3(router, "PUT", &format!("/{BUCKET}/{key}"), body).await;
    assert!(
        (200..300).contains(&answer.status),
        "case {case:?}: PutObject({key:?}) must succeed, got {} with {}",
        answer.status,
        answer.body
    );
}

/// The partition values `GetPartitions` serves for the crawled table, each as its `dt` value.
async fn partitions_of(router: &MultiServiceRouter, case: &str, database: &str) -> Vec<Vec<String>> {
    let (status, body) = glue(
        router,
        REGION,
        "GetPartitions",
        &json!({ "DatabaseName": database, "TableName": TABLE }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from GetPartitions({TABLE:?}), got {status} with {body}"
    );
    body.get("Partitions")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: GetPartitions must report a list, got {body}"))
        .iter()
        .map(|partition| {
            partition
                .get("Values")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default()
                .iter()
                .map(|value| value.as_str().unwrap_or_default().to_string())
                .collect()
        })
        .collect()
}

/// Assert the crawled table holds exactly the partitions `expected` addresses.
async fn assert_partitions(
    router: &MultiServiceRouter,
    case: &str,
    stage: &str,
    database: &str,
    expected: &[&str],
) {
    let actual = partitions_of(router, case, database).await;
    let wanted: Vec<Vec<String>> = expected
        .iter()
        .map(|value| vec![(*value).to_string()])
        .collect();
    assert_eq!(
        actual, wanted,
        "case {case:?}: {stage}: expected {TABLE} to hold the partitions {wanted:?}, got {actual:?}"
    );
}

/// RULE: a CloudFormation-deployed event-mode crawler consumes the event queue its Amazon S3 target
/// names — receiving and DELETING every message waiting there, whether or not an object change can
/// be read out of it — publishes nothing to the dead-letter queue that target names beside it,
/// leaves that queue empty by the source queue's own `RedrivePolicy` too, comes to rest
/// `SUCCEEDED`, gains nothing in the catalog from a body it could read no change out of, and
/// catalogues a well-formed notification as exactly the partition for the key it names.
#[tokio::test]
async fn a_deployed_event_mode_crawler_drains_its_queue_and_dead_letters_nothing() {
    for row in ROWS {
        let case = row.case;
        // One emulator per row: each row deploys its own stack, so no row can see another's wiring.
        let (router, engine) = build_router_and_engine();

        let created = deploy(&router, &engine, case, &template(row.max_receive_count)).await;
        assert_eq!(
            opt_element(&created, "StackStatus").as_deref(),
            Some("CREATE_COMPLETE"),
            "case {case:?}: expected the stack to reach CREATE_COMPLETE, got {created}"
        );
        let event_queue_url = output(case, &created, EVENT_QUEUE_URL_OUTPUT);
        let dead_letter_url = output(case, &created, DEAD_LETTER_URL_OUTPUT);
        let event_queue_arn = output(case, &created, EVENT_QUEUE_ARN_OUTPUT);
        let dead_letter_arn = output(case, &created, DEAD_LETTER_ARN_OUTPUT);
        let crawler_name = output(case, &created, CRAWLER_OUTPUT);
        let database = output(case, &created, DATABASE_OUTPUT);

        // What the deployment carried to the LIVE crawler: both queue ARNs the declaration
        // resolved, read back through AWS Glue's own reader.
        let crawler = crawler_of(&router, case, &crawler_name).await;
        assert_eq!(
            crawler
                .pointer("/Targets/S3Targets/0/EventQueueArn")
                .and_then(Value::as_str),
            Some(event_queue_arn.as_str()),
            "case {case:?}: expected the deployed crawler to name the event queue \
             {event_queue_arn}, got {crawler}"
        );
        assert_eq!(
            crawler
                .pointer("/Targets/S3Targets/0/DlqEventQueueArn")
                .and_then(Value::as_str),
            Some(dead_letter_arn.as_str()),
            "case {case:?}: expected the deployed crawler to name the dead-letter queue \
             {dead_letter_arn}, got {crawler}"
        );

        // The first object's change is published to the event queue, beside the test notification
        // the install of that configuration left there, and the FIRST crawl of an event-mode
        // crawler lists its whole target while draining the queue all the same.
        put_object(&router, case, FIRST_PARTITION, FIRST_DATA).await;
        await_waiting(
            &router,
            case,
            "the first object's event",
            &event_queue_url,
            "2",
        )
        .await;
        crawl(&router, &engine, case, &crawler_name).await;
        assert_partitions(
            &router,
            case,
            "after the full crawl",
            &database,
            &[FIRST_PARTITION],
        )
        .await;
        assert_event_queue_drained(&router, case, "after the full crawl", &event_queue_url).await;
        assert_dead_letter_empty(&router, case, "after the full crawl", &dead_letter_url).await;

        // The row's own body, which no object change can be read out of.
        let queued = row.queued.body();
        sqs(
            &router,
            case,
            "SendMessage",
            &json!({ "QueueUrl": &event_queue_url, "MessageBody": &queued }),
        )
        .await;
        await_waiting(
            &router,
            case,
            "the unreadable body queued",
            &event_queue_url,
            "1",
        )
        .await;

        // The crawl that met it: it drains the queue, adds nothing to the catalog, leaves the
        // dead-letter queue empty and still comes to rest.
        crawl(&router, &engine, case, &crawler_name).await;
        assert_event_queue_drained(
            &router,
            case,
            "after the crawl that met the unreadable body",
            &event_queue_url,
        )
        .await;
        assert_dead_letter_empty(
            &router,
            case,
            "after the crawl that met the unreadable body",
            &dead_letter_url,
        )
        .await;
        assert_partitions(
            &router,
            case,
            "after the crawl that met the unreadable body",
            &database,
            &[FIRST_PARTITION],
        )
        .await;

        // And the crawl AFTER it still catalogues a well-formed change the deployed bucket
        // published: the unreadable body is gone rather than read again.
        put_object(&router, case, SECOND_PARTITION, SECOND_DATA).await;
        await_waiting(
            &router,
            case,
            "the second object's event",
            &event_queue_url,
            "1",
        )
        .await;
        crawl(&router, &engine, case, &crawler_name).await;
        assert_partitions(
            &router,
            case,
            "after the incremental crawl",
            &database,
            &[FIRST_PARTITION, SECOND_PARTITION],
        )
        .await;
        assert_event_queue_drained(
            &router,
            case,
            "after the incremental crawl",
            &event_queue_url,
        )
        .await;
        assert_dead_letter_empty(&router, case, "after the incremental crawl", &dead_letter_url)
            .await;
    }
}
