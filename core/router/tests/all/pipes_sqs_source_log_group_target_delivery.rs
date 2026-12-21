// SPDX-License-Identifier: CC0-1.0

//! What a RUNNING EventBridge Pipe whose SOURCE is an Amazon SQS queue and whose TARGET is a
//! CLOUDWATCH LOGS LOG GROUP writes, end to end over the wire.
//!
//! Three crates have to agree for the rule to hold — EventBridge Pipes runs the pipe, Amazon
//! SQS holds the source it polls with no client action, CloudWatch Logs holds the group the
//! events land in — so the suite lives here rather than in any one of them. Every call goes
//! through `MultiServiceRouter::dispatch`, the one path a socket-served request takes: the
//! message is sent with `SendMessage` and the delivered events are read off the stream with
//! `GetLogEvents`, with nothing in between asked to do anything.
//!
//! RULE: a RUNNING pipe whose `Target` names a CloudWatch Logs log group PUTS each event its
//! target stage was handed into that group as one log event whose `message` is the payload the
//! stage was handed — the source record envelope, or what the target's `InputTemplate`
//! rendered from it — in the log stream its `PipeTargetCloudWatchLogsParameters.LogStreamName`
//! names and at the instant that shape's `Timestamp` names, each used as configured or, where
//! the value is a JSON path into the event, resolved against that very record; an event whose
//! parameters name no instant is stamped as it is delivered. The source record then leaves the
//! queue.
//!
//! Nothing here puts anything into the group: the only data-plane call a row makes is the
//! `SendMessage` that puts one message on the source queue. Every event read back off the
//! stream got there because the pipe put it, so a pipe that reports `RUNNING` and delivers
//! nothing leaves the stream empty and the row fails.
//!
//! The rows differ along what the rule generalises over: whether the target renders an
//! `InputTemplate` instead of handing the record on, whether the stream is named literally or
//! by a path into the record, whether the instant is configured or left to the delivery, and
//! how many messages one batch covers.
//!
//! The member names are the pipes model's own
//! (`smithy_query(query="shape", shape="PipeTargetParameters,PipeTargetCloudWatchLogsParameters")`).

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every call below is signed for, which is what each handler reads its Region
/// from.
const REGION: &str = "us-west-2";

/// The role every pipe below names. Nothing in this suite turns on its policies: the engine
/// carries no IAM store, which says nothing about what the role may do.
const ROLE: &str = "arn:aws:iam::000000000000:role/pipes-sqs-to-logs";

/// The `CurrentState` a pipe that is moving records rests in.
const RUNNING: &str = "RUNNING";

/// How long work the pipe owes — settling into `RUNNING`, polling the message, writing the
/// event and draining the source — is given before a row fails. Far above the data plane's own
/// poll interval and the span a pipe takes to settle, so a row fails only when the work did
/// not happen at all and a loaded host does not make a slow pass look like a missing one.
const BUDGET: Duration = Duration::from_secs(60);

/// How often a stream, a queue or a pipe is looked at again while waiting for a condition.
const LOOK_AGAIN: Duration = Duration::from_millis(25);

/// The queue attributes that together say how many messages the source still HOLDS: the ones
/// waiting on it plus the ones a consumer has taken and not deleted.
const HELD_ATTRIBUTES: [&str; 2] = [
    "ApproximateNumberOfMessages",
    "ApproximateNumberOfMessagesNotVisible",
];

/// Pipes, Amazon SQS and CloudWatch Logs on ONE engine, exactly as `core/router/src/lib.rs`
/// mounts them. Request authentication is off, as in every other suite here.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(service_com_amazonaws_pipes_pipes::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(service_com_amazonaws_sqs_amazonsqs::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(engine),
    );
    router
}

/// A SigV4 `Authorization` header whose credential scope names `service` in [`REGION`], which
/// is what routes the request. The signature is never checked: this router runs with request
/// authentication off.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{REGION}/{service}/\
         aws4_request, SignedHeaders=host, \
         Signature=0000000000000000000000000000000000000000000000000000000000000000"
    )
}

/// One `awsJson` RPC call against the service whose signing name is `signing_name`.
async fn rpc(
    router: &MultiServiceRouter,
    signing_name: &str,
    target_prefix: &str,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("{target_prefix}.{operation}"))
        .header("authorization", authorization(signing_name))
        .body(Bytes::from(body.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let parsed = if payload.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice::<Value>(&payload).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// One Amazon SQS call that must answer 200.
async fn sqs(router: &MultiServiceRouter, case: &str, operation: &str, body: &Value) -> Value {
    let (status, answered) = rpc(router, "sqs", "AmazonSQS", operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: Amazon SQS {operation} answered {status} {answered}"
    );
    answered
}

/// One CloudWatch Logs call that must answer 200.
async fn logs(router: &MultiServiceRouter, case: &str, operation: &str, body: &Value) -> Value {
    let (status, answered) = rpc(router, "logs", "Logs_20140328", operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CloudWatch Logs {operation} answered {status} {answered}"
    );
    answered
}

/// One EventBridge Pipes call over its `restJson1` wire, on the URI the operation's `@http`
/// binding declares (`POST /v1/pipes/{Name}`, `GET /v1/pipes/{Name}`).
async fn pipes(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body
        .map(|body| Bytes::from(body.to_string()))
        .unwrap_or_default();
    let request = http::Request::builder()
        .method(method)
        .uri(path)
        .header("host", format!("pipes.{REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header("authorization", authorization("pipes"))
        .body(payload)
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, parsed)
}

/// A queue called `name`; answers its url and the ARN a pipe names it by.
async fn given_queue(router: &MultiServiceRouter, case: &str, name: &str) -> (String, String) {
    let created = sqs(router, case, "CreateQueue", &json!({ "QueueName": name })).await;
    let url = created["QueueUrl"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no QueueUrl in {created}"))
        .to_string();
    let attributes = sqs(
        router,
        case,
        "GetQueueAttributes",
        &json!({ "QueueUrl": url, "AttributeNames": ["QueueArn"] }),
    )
    .await;
    let arn = attributes["Attributes"]["QueueArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no QueueArn in {attributes}"))
        .to_string();
    (url, arn)
}

/// A log group called `group` holding one stream per entry of `streams`; answers the ARN a
/// pipe names the group by, read off `DescribeLogGroups` the way a client that is about to
/// point a service at a group reads it, with any trailing `:*` stripped.
async fn given_log_group(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
    streams: &[&str],
) -> String {
    logs(router, case, "CreateLogGroup", &json!({ "logGroupName": group })).await;
    for stream in streams {
        logs(
            router,
            case,
            "CreateLogStream",
            &json!({ "logGroupName": group, "logStreamName": stream }),
        )
        .await;
    }
    let described = logs(
        router,
        case,
        "DescribeLogGroups",
        &json!({ "logGroupNamePrefix": group }),
    )
    .await;
    let arn = described["logGroups"]
        .as_array()
        .and_then(|groups| groups.first())
        .and_then(|held| held["arn"].as_str())
        .unwrap_or_else(|| panic!("case {case:?}: no log group arn in {described}"))
        .to_string();
    arn.strip_suffix(":*").unwrap_or(&arn).to_string()
}

/// Wait until the pipe `name` reports it RUNS, which is the state it moves records in.
async fn wait_until_running(router: &MultiServiceRouter, case: &str, name: &str) {
    let deadline = Instant::now() + BUDGET;
    loop {
        let (status, described) = pipes(router, "GET", &format!("/v1/pipes/{name}"), None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribePipe answered {status} {described}"
        );
        if described["CurrentState"].as_str() == Some(RUNNING) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the pipe to reach {RUNNING}, got {described}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// One log event the target stream holds: the instant it carries and its message.
#[derive(Debug, Clone)]
struct Written {
    at: i64,
    message: String,
}

/// Every event the stream `stream` of `group` holds, oldest first — the read a client makes to
/// see what a pipe landed in its log group.
async fn events_in(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
    stream: &str,
) -> Vec<Written> {
    let answered = logs(
        router,
        case,
        "GetLogEvents",
        &json!({
            "logGroupName": group,
            "logStreamName": stream,
            "startFromHead": true,
        }),
    )
    .await;
    answered["events"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|event| Written {
            at: event["timestamp"].as_i64().unwrap_or_default(),
            message: event["message"].as_str().unwrap_or_default().to_string(),
        })
        .collect()
}

/// The events the stream holds once there are at least `want` of them, or everything it holds
/// when the budget lapses — a LOOK AGAIN until the condition holds, never a fixed pause.
async fn waited_for_events(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
    stream: &str,
    want: usize,
) -> Vec<Written> {
    let deadline = Instant::now() + BUDGET;
    loop {
        let held = events_in(router, case, group, stream).await;
        if held.len() >= want || Instant::now() >= deadline {
            return held;
        }
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// How many messages the queue at `url` still holds: the visible ones plus the ones a consumer
/// has taken and not deleted.
async fn held_by(router: &MultiServiceRouter, case: &str, url: &str) -> i64 {
    let answered = sqs(
        router,
        case,
        "GetQueueAttributes",
        &json!({ "QueueUrl": url, "AttributeNames": HELD_ATTRIBUTES }),
    )
    .await;
    HELD_ATTRIBUTES
        .iter()
        .map(|attribute| {
            answered["Attributes"][*attribute]
                .as_str()
                .and_then(|count| count.parse::<i64>().ok())
                .unwrap_or_default()
        })
        .sum()
}

/// Wait until the queue at `url` holds nothing, and answer what the last read said.
async fn waited_until_drained(router: &MultiServiceRouter, case: &str, url: &str) -> i64 {
    let deadline = Instant::now() + BUDGET;
    loop {
        let held = held_by(router, case, url).await;
        if held == 0 || Instant::now() >= deadline {
            return held;
        }
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// NOW in the units a log event is stamped in: milliseconds after the epoch, which is what
/// `Timestamp` names ("the number of milliseconds after Jan 1, 1970 00:00:00 UTC").
fn epoch_millis() -> i64 {
    i64::try_from(
        SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .expect("the clock is at or after the epoch")
            .as_millis(),
    )
    .expect("the instant fits the units a log event is stamped in")
}

/// What the message of one delivered event must be.
enum Message {
    /// The source record envelope, asserted member by member.
    Record,
    /// Exactly this text: what the target's `InputTemplate` rendered.
    Rendered(&'static str),
}

/// One message a row sends and the event the stream must hold for it.
struct Record {
    /// The `MessageBody` the row sends to the source queue.
    body: String,
    /// A text that occurs in the payload the target must receive for THIS message and in no
    /// other of the row, which is what tells the row's deliveries apart.
    marker: &'static str,
    message: Message,
    /// The instant the event must carry, for a row whose `Timestamp` names one. `None` is an
    /// event stamped as it was delivered, asserted to be at or after the send.
    at: Option<i64>,
}

/// One row of the table: the target parameters the pipe writes under, the streams its group
/// holds, the stream the events are read from, and the messages it moves.
struct Row {
    case: &'static str,
    /// `TargetParameters` as the pipe carries them.
    parameters: Value,
    /// Every log stream the row's group is created with.
    streams: &'static [&'static str],
    /// The stream the delivered events must be read from.
    read: &'static str,
    /// `BatchSize`: how many messages one poll takes.
    batch_size: usize,
    records: Vec<Record>,
}

/// RULE: a RUNNING pipe whose `Target` names a CloudWatch Logs log group puts each event its
/// target stage was handed into that group as one log event whose `message` is that payload,
/// in the stream `LogStreamName` names and at the instant `Timestamp` names — each used as
/// configured, or resolved against the record where the value is a JSON path into the event —
/// and the source message then leaves the queue.
///
/// The rows differ along what the rule generalises over: whether the payload is the record
/// envelope or a template's render, whether the stream is named literally or by a path into
/// the record, whether the instant is configured or left to the delivery, and how many messages
/// one batch covers.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_sqs_sourced_pipe_writes_each_message_into_its_log_group_target() {
    // An instant inside CloudWatch Logs' own ingestion window ("within 14 days in the past to
    // 2 hours in future"), so the row about a configured `Timestamp` asserts the instant the
    // event carries rather than an event the window would have dropped.
    let occurred_at = epoch_millis() - 60_000;
    let rows: Vec<Row> = vec![
        Row {
            case: "a-record-written-as-the-message",
            parameters: json!({
                "CloudWatchLogsParameters": { "LogStreamName": "pipe-events" },
            }),
            streams: &["pipe-events"],
            read: "pipe-events",
            batch_size: 10,
            records: vec![
                Record {
                    body: json!({ "tenant": "tenant-amber", "run": "record" }).to_string(),
                    marker: "tenant-amber",
                    message: Message::Record,
                    at: None,
                },
                Record {
                    body: json!({ "tenant": "tenant-birch", "run": "record" }).to_string(),
                    marker: "tenant-birch",
                    message: Message::Record,
                    at: None,
                },
            ],
        },
        Row {
            case: "a-payload-rendered-by-the-targets-input-template",
            parameters: json!({
                "InputTemplate": r#"{"tenant": "<$.body.tenant>"}"#,
                "CloudWatchLogsParameters": { "LogStreamName": "pipe-events" },
            }),
            streams: &["pipe-events"],
            read: "pipe-events",
            batch_size: 10,
            records: vec![Record {
                body: json!({ "tenant": "tenant-cedar", "run": "rendered" }).to_string(),
                marker: "tenant-cedar",
                message: Message::Rendered(r#"{"tenant": "tenant-cedar"}"#),
                at: None,
            }],
        },
        Row {
            case: "a-stream-named-by-each-record",
            parameters: json!({
                "CloudWatchLogsParameters": { "LogStreamName": "$.body.stream" },
            }),
            streams: &["pipe-events", "tenant-dawn"],
            read: "tenant-dawn",
            batch_size: 1,
            records: vec![Record {
                body: json!({ "tenant": "tenant-dawn", "stream": "tenant-dawn" }).to_string(),
                marker: "tenant-dawn",
                message: Message::Record,
                at: None,
            }],
        },
        Row {
            case: "an-instant-read-from-each-record",
            parameters: json!({
                "CloudWatchLogsParameters": {
                    "LogStreamName": "pipe-events",
                    "Timestamp": "$.body.at",
                },
            }),
            streams: &["pipe-events"],
            read: "pipe-events",
            batch_size: 10,
            records: vec![Record {
                body: json!({ "tenant": "tenant-elm", "at": occurred_at }).to_string(),
                marker: "tenant-elm",
                message: Message::Record,
                at: Some(occurred_at),
            }],
        },
    ];

    for row in &rows {
        let case = row.case;
        let router = emulator();
        let (source_url, source_arn) = given_queue(&router, case, &format!("{case}-src")).await;
        let group = format!("/aws/vendedlogs/pipes/{case}");
        let group_arn = given_log_group(&router, case, &group, row.streams).await;

        let (status, created) = pipes(
            &router,
            "POST",
            &format!("/v1/pipes/{case}"),
            Some(json!({
                "Source": source_arn,
                "Target": group_arn,
                "RoleArn": ROLE,
                "DesiredState": RUNNING,
                "SourceParameters": {
                    "SqsQueueParameters": { "BatchSize": row.batch_size },
                },
                "TargetParameters": row.parameters.clone(),
            })),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreatePipe must succeed, got {status} {created}"
        );
        wait_until_running(&router, case, case).await;

        // Read before the one data-plane call of the row: an event the pipe stamps itself
        // carries the instant it was delivered, which is at or after this.
        let sent_at = epoch_millis();
        let mut sent_ids: Vec<String> = Vec::new();
        for record in &row.records {
            let answered = sqs(
                &router,
                case,
                "SendMessage",
                &json!({ "QueueUrl": source_url, "MessageBody": record.body }),
            )
            .await;
            sent_ids.push(
                answered["MessageId"]
                    .as_str()
                    .unwrap_or_else(|| panic!("case {case:?}: no MessageId in {answered}"))
                    .to_string(),
            );
        }

        let written =
            waited_for_events(&router, case, &group, row.read, row.records.len()).await;
        assert_eq!(
            written.len(),
            row.records.len(),
            "case {case:?}: expected one log event per message in {:?}, got {written:?}",
            row.read
        );

        for (record, sent_id) in row.records.iter().zip(&sent_ids) {
            let event = written
                .iter()
                .find(|event| event.message.contains(record.marker))
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: no log event carrying {:?} reached the stream, got \
                         {written:?}",
                        record.marker
                    )
                });
            match record.at {
                Some(at) => assert_eq!(
                    event.at, at,
                    "case {case:?}: expected the configured instant {at}, got {event:?}"
                ),
                None => assert!(
                    event.at >= sent_at,
                    "case {case:?}: expected an event stamped at or after the send \
                     ({sent_at}), got {event:?}"
                ),
            }
            match record.message {
                Message::Rendered(rendered) => assert_eq!(
                    canonical(&event.message),
                    canonical(rendered),
                    "case {case:?}: expected the template's render as the log event's \
                     message, got {event:?}"
                ),
                Message::Record => {
                    let envelope: Value =
                        serde_json::from_str(&event.message).unwrap_or_else(|error| {
                            panic!("case {case:?}: a message is not JSON ({error}): {event:?}")
                        });
                    assert_eq!(
                        envelope["body"].as_str(),
                        Some(record.body.as_str()),
                        "case {case:?}: expected the message's body as sent, got {envelope}"
                    );
                    assert_eq!(
                        envelope["messageId"].as_str(),
                        Some(sent_id.as_str()),
                        "case {case:?}: expected the message's own id in the envelope, got \
                         {envelope}"
                    );
                    assert_eq!(
                        envelope["eventSource"].as_str(),
                        Some("aws:sqs"),
                        "case {case:?}: expected the envelope of an Amazon SQS record, got \
                         {envelope}"
                    );
                    assert_eq!(
                        envelope["eventSourceARN"].as_str(),
                        Some(source_arn.as_str()),
                        "case {case:?}: expected the source the message came off, got \
                         {envelope}"
                    );
                }
            }
        }

        let left = waited_until_drained(&router, case, &source_url).await;
        assert_eq!(
            left, 0,
            "case {case:?}: expected every delivered message to leave the source, it holds \
             {left}"
        );
    }
}

/// One payload in a form two of them can be compared by: the JSON it spells with every
/// object's members in name order, or the text it is when it spells no JSON. A render is
/// asserted on the VALUE it carries and not on the byte order a serializer chose for it.
fn canonical(payload: &str) -> String {
    match serde_json::from_str::<Value>(payload) {
        Ok(value) => ordered(&value).to_string(),
        Err(_) => payload.to_string(),
    }
}

/// `value` with the members of every object it holds in name order.
fn ordered(value: &Value) -> Value {
    match value {
        Value::Object(members) => {
            let mut names: Vec<&String> = members.keys().collect();
            names.sort();
            let mut rebuilt = serde_json::Map::new();
            for name in names {
                rebuilt.insert(
                    name.clone(),
                    ordered(members.get(name).unwrap_or(&Value::Null)),
                );
            }
            Value::Object(rebuilt)
        }
        Value::Array(items) => Value::Array(items.iter().map(ordered).collect()),
        other => other.clone(),
    }
}
