// SPDX-License-Identifier: CC0-1.0

//! `Action$firehose`, "an action that writes data to an Amazon Kinesis Firehose stream", end to
//! end over the wire through the real `MultiServiceRouter`, with the IoT data plane, Amazon Data
//! Firehose, Amazon S3 and IAM mounted on the same engine — the shape `core/router/src/lib.rs`
//! mounts them in — so the action's effect is observed where a client observes it: as the object
//! the delivery stream's own destination holds.
//!
//! The RULE asserted here: a message published to a topic an ENABLED topic rule's `FROM`-clause
//! filter covers has each of that rule's actions performed for the message its statement
//! SELECTED — for a `firehose` action, the selected message put onto the delivery stream the
//! action names, as one record per element of the array it selected where `batchMode` is true
//! ("when `batchMode` is `true` and the rule's SQL statement evaluates to an Array, each Array
//! element forms one record in the `PutRecordBatch` request") and as one record of the selected
//! message otherwise, each record carrying the `separator` the action names — and the action is
//! performed only where its `roleArn` both admits the IoT service principal and carries a grant
//! for the call `batchMode` chose on that stream. The publisher is answered 200 either way,
//! which is why every assertion below is made on the destination bucket.
//!
//! The table spans the class rather than one recorded case: its rows differ along `batchMode`
//! (true, false, the member left out), the separator (a newline, a comma, none), what the
//! statement selects (an array of several elements, an array of one, an empty array, the
//! message as published), the form of the topic filter (exact and single-level `+`), whether
//! the `WHERE` condition holds, the rule's enablement, and what the action's role grants (both
//! puts, the single-record put alone, the batched put alone, no inline policy at all).
//!
//! No assertion waits on a span. Every row publishes a BARRIER message after its own, through a
//! second rule whose `firehose` action puts one record onto the SAME stream, and reads the
//! destination until that barrier record has arrived: a stream that has taken a later record
//! has already delivered every earlier one, so a row expecting NOTHING is judged against a
//! destination that has already been written to.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_iot_awsiotservice::state::rules_engine::firehose_action::{
    delivery_stream_arn, PUT_RECORD_ACTION, PUT_RECORD_BATCH_ACTION,
};
use service_com_amazonaws_iot_awsiotservice::state::SERVICE_PRINCIPAL;
use service_com_amazonaws_iot_awsiotservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use crate::topic_rule_kinesis_action::{encode_component, form_encode, xml_text};

/// The region every call below is signed for.
const REGION: &str = "us-east-1";

/// The SQL version every rule of this suite is written against.
const SQL_VERSION: &str = "2016-03-23";

/// IAM's awsQuery API version.
const IAM_API_VERSION: &str = "2010-05-08";

/// The bucket every delivery stream of this suite writes into, each row under its own prefix.
const BUCKET: &str = "rule-firehose-archive";

/// The role Amazon Data Firehose writes the delivered object under, and the service principal
/// that assumes it.
const DELIVERY_ROLE: &str = "firehose-delivery";
const FIREHOSE_PRINCIPAL: &str = "firehose.amazonaws.com";

/// The roles a `firehose` rule action names: one granting both puts, one granting the
/// single-record put alone, one granting the batched put alone, and one carrying no inline
/// policy at all.
const WRITER_ROLE: &str = "rule-stream-writer";
const SINGLE_PUT_ROLE: &str = "rule-stream-single-put";
const BATCH_PUT_ROLE: &str = "rule-stream-batch-put";
const NO_POLICY_ROLE: &str = "rule-stream-no-policy";

/// The buffering the destination asks for: the shortest the hints admit, so a row waits for
/// this emulator's own delivery span and nothing longer.
const BUFFER_SIZE_IN_MB: i64 = 1;
const BUFFER_INTERVAL_IN_SECONDS: i64 = 0;

/// How long a row reads the destination for before it gives up on the barrier, and how long it
/// pauses between two looks. Generous: what is waited for is a CONDITION, and every hop below
/// is made in process.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);
const LOOK_AGAIN: Duration = Duration::from_millis(25);

/// The emulator: the IoT control plane, the IoT data plane, Amazon Data Firehose, Amazon S3 and
/// IAM on ONE engine.
struct Emulator {
    router: MultiServiceRouter,
}

fn emulator() -> Emulator {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Signature verification is the front door's concern, not this suite's: the credential
    // scope is what routes a request here.
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    router.register_service(
        service_com_amazonaws_iotdataplane_iotmoonrakerservice::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_firehose_firehose_20150804::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    Emulator { router }
}

/// A SigV4 credential scope naming `signing_name` in [`REGION`] — the signal the router picks
/// the owning service by. The signature itself is never checked in this harness.
fn authorization(signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}/aws4_request, \
         SignedHeaders=host, Signature=0000"
    )
}

impl Emulator {
    /// One in-process API call through the whole router, as its status and body.
    async fn send(
        &self,
        method: &str,
        uri: &str,
        signing_name: &str,
        content_type: &str,
        headers: &[(&str, &str)],
        body: Vec<u8>,
    ) -> (u16, String) {
        let mut request = http::Request::builder()
            .method(method)
            .uri(uri)
            .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
            .header("authorization", authorization(signing_name))
            .header("content-type", content_type);
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        let response = self
            .router
            .dispatch(
                request
                    .body(bytes::Bytes::from(body))
                    .expect("a well-formed request"),
            )
            .await;
        let status = response.status().as_u16();
        let rendered = String::from_utf8_lossy(response.body()).to_string();
        (status, rendered)
    }

    /// `CreateTopicRule`: the restJson1 `POST /rules/{ruleName}` of the IoT control plane, whose
    /// body IS the `topicRulePayload` (the member is the operation's HTTP payload).
    async fn create_topic_rule(&self, case: &str, rule_name: &str, payload: &Value) {
        let (status, rendered) = self
            .send(
                "POST",
                &format!("/rules/{rule_name}"),
                "iot",
                "application/json",
                &[],
                serde_json::to_vec(payload).expect("the payload serializes"),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateTopicRule({rule_name}) answered {status} with {rendered}"
        );
    }

    /// `Publish` of the IoT data plane: `POST /topics/{topic}`, the call the rules engine runs
    /// on. An accepted publish is a 200 whatever the rules did with it.
    async fn publish(&self, case: &str, topic: &str, payload: &str) {
        let (status, rendered) = self
            .send(
                "POST",
                &format!("/topics/{}?qos=1", encode_component(topic)),
                "iotdata",
                "application/octet-stream",
                &[],
                payload.as_bytes().to_vec(),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: Publish({topic}) answered {status} with {rendered}"
        );
    }

    /// One Amazon Data Firehose call: awsJson1_1, `POST /` with the operation in `X-Amz-Target`.
    async fn firehose(&self, case: &str, operation: &str, body: &Value) -> Value {
        let (status, rendered) = self
            .send(
                "POST",
                "/",
                "firehose",
                "application/x-amz-json-1.1",
                &[("x-amz-target", &format!("Firehose_20150804.{operation}"))],
                serde_json::to_vec(body).expect("the request serializes"),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: Firehose {operation} answered {status} with {rendered}"
        );
        serde_json::from_str(&rendered).unwrap_or(Value::Null)
    }

    /// One IAM call over the awsQuery protocol, answered with its XML body.
    async fn iam(&self, case: &str, action: &str, parameters: &[(&str, &str)]) -> String {
        let mut body = format!("Action={action}&Version={IAM_API_VERSION}");
        for (name, value) in parameters {
            body.push('&');
            body.push_str(&form_encode(name));
            body.push('=');
            body.push_str(&form_encode(value));
        }
        let (status, rendered) = self
            .send(
                "POST",
                "/",
                "iam",
                "application/x-www-form-urlencoded",
                &[],
                body.into_bytes(),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: IAM {action} answered {status} with {rendered}"
        );
        rendered
    }

    /// One Amazon S3 call: the REST API this suite reads the destination through.
    async fn s3(&self, case: &str, method: &str, path: &str) -> String {
        let (status, rendered) = self
            .send(method, path, "s3", "application/xml", &[], Vec::new())
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: S3 {method} {path} answered {status} with {rendered}"
        );
        rendered
    }
}

/// The text of every `<tag>` of an XML body, in the order it holds them.
fn xml_texts(xml: &str, tag: &str) -> Vec<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let mut rest = xml;
    let mut found = Vec::new();
    while let Some(start) = rest.find(&open) {
        let from = start + open.len();
        let Some(end) = rest[from..].find(&close) else {
            break;
        };
        found.push(rest[from..from + end].to_string());
        rest = &rest[from + end + close.len()..];
    }
    found
}

/// A trust policy admitting one service principal, written as a client sends it.
fn trust_policy(principal: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": principal },
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string()
}

/// An identity policy allowing `actions` on `resource`.
fn identity_policy(actions: &[&str], resource: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{ "Effect": "Allow", "Action": actions, "Resource": resource }],
    })
    .to_string()
}

/// A role trusting `principal`, carrying an inline policy allowing `allowed` where the caller
/// names one; answered with the ARN IAM persisted.
async fn given_role(
    emulator: &Emulator,
    name: &str,
    principal: &str,
    allowed: Option<(&[&str], &str)>,
) -> String {
    let trust = trust_policy(principal);
    let created = emulator
        .iam(
            "setup",
            "CreateRole",
            &[("RoleName", name), ("AssumeRolePolicyDocument", &trust)],
        )
        .await;
    let arn = xml_text(&created, "Arn")
        .unwrap_or_else(|| panic!("setup: CreateRole({name}) reported no Arn: {created}"));
    if let Some((actions, resource)) = allowed {
        let document = identity_policy(actions, resource);
        emulator
            .iam(
                "setup",
                "PutRolePolicy",
                &[
                    ("RoleName", name),
                    ("PolicyName", "rule-action"),
                    ("PolicyDocument", &document),
                ],
            )
            .await;
    }
    arn
}

/// One `firehose` action of a rule, as a client writes it.
fn firehose_action(
    role_arn: &str,
    stream: &str,
    batch_mode: Option<bool>,
    separator: Option<&str>,
) -> Value {
    let mut action = json!({ "roleArn": role_arn, "deliveryStreamName": stream });
    if let Some(batch_mode) = batch_mode {
        action["batchMode"] = json!(batch_mode);
    }
    if let Some(separator) = separator {
        action["separator"] = json!(separator);
    }
    json!({ "firehose": action })
}

/// One row: the rule it stores, the message it publishes, and the records the stream's
/// destination must then hold.
struct Row {
    case: &'static str,
    /// The row's own name, which names its stream, its rules, its topics and its prefix.
    slug: &'static str,
    /// The topic the message is published to.
    topic: &'static str,
    /// The rule's `sql`.
    sql: &'static str,
    /// `batchMode`, as the action names it (`None` for an action naming none).
    batch_mode: Option<bool>,
    /// `separator`, as the action names it (`None` for an action naming none).
    separator: Option<&'static str>,
    /// Whether the rule is created disabled.
    disabled: bool,
    /// The role the action names.
    role: &'static str,
    /// The message payload, as published.
    payload: &'static str,
    /// The record data the destination must hold for this row, each without its separator.
    expected: &'static [&'static str],
}

/// The rows, each on its own stream and prefix so one row's delivery is never another's.
const ROWS: &[Row] = &[
    Row {
        case: "a batched array, one newline-separated record per element",
        slug: "batched",
        topic: "telemetry/batched",
        sql: "SELECT VALUE readings FROM 'telemetry/batched' WHERE route = 'archive'",
        batch_mode: Some(true),
        separator: Some("\n"),
        disabled: false,
        role: WRITER_ROLE,
        payload: r#"{"route":"archive","readings":[{"seq":0},{"seq":1},{"seq":2}]}"#,
        expected: &[r#"{"seq":0}"#, r#"{"seq":1}"#, r#"{"seq":2}"#],
    },
    Row {
        case: "a batched array separated by commas",
        slug: "comma",
        topic: "telemetry/comma",
        sql: "SELECT VALUE readings FROM 'telemetry/comma' WHERE route = 'archive'",
        batch_mode: Some(true),
        separator: Some(","),
        disabled: false,
        role: WRITER_ROLE,
        payload: r#"{"route":"archive","readings":[{"seq":7},{"seq":8}]}"#,
        expected: &[r#"{"seq":7}"#, r#"{"seq":8}"#],
    },
    Row {
        case: "a batched array of one element and an action naming no separator",
        slug: "nosep",
        topic: "telemetry/nosep",
        sql: "SELECT VALUE readings FROM 'telemetry/nosep' WHERE route = 'archive'",
        batch_mode: Some(true),
        separator: None,
        disabled: false,
        role: WRITER_ROLE,
        payload: r#"{"route":"archive","readings":[{"seq":9}]}"#,
        expected: &[r#"{"seq":9}"#],
    },
    Row {
        case: "an unbatched action, which puts the selected array as one record",
        slug: "unbatched",
        topic: "telemetry/unbatched",
        sql: "SELECT VALUE readings FROM 'telemetry/unbatched' WHERE route = 'archive'",
        batch_mode: Some(false),
        separator: Some("\n"),
        disabled: false,
        role: WRITER_ROLE,
        payload: r#"{"route":"archive","readings":[{"seq":3},{"seq":4}]}"#,
        expected: &[r#"[{"seq":3},{"seq":4}]"#],
    },
    Row {
        case: "an action naming no batchMode over the message as published",
        slug: "wholemessage",
        topic: "telemetry/wholemessage",
        sql: "SELECT * FROM 'telemetry/wholemessage' WHERE route = 'archive'",
        batch_mode: None,
        separator: Some("\n"),
        disabled: false,
        role: WRITER_ROLE,
        payload: r#"{"route":"archive","readings":[{"seq":5}]}"#,
        expected: &[r#"{"route":"archive","readings":[{"seq":5}]}"#],
    },
    Row {
        case: "a single-level wildcard filter, which covers the topic",
        slug: "wildcard",
        topic: "wild/wildcard/data",
        sql: "SELECT VALUE readings FROM 'wild/+/data' WHERE route = 'archive'",
        batch_mode: Some(true),
        separator: Some("\n"),
        disabled: false,
        role: WRITER_ROLE,
        payload: r#"{"route":"archive","readings":[{"seq":11},{"seq":12}]}"#,
        expected: &[r#"{"seq":11}"#, r#"{"seq":12}"#],
    },
    Row {
        case: "a message the WHERE clause does not accept, which delivers no element",
        slug: "unmatched",
        topic: "telemetry/unmatched",
        sql: "SELECT VALUE readings FROM 'telemetry/unmatched' WHERE route = 'archive'",
        batch_mode: Some(true),
        separator: Some("\n"),
        disabled: false,
        role: WRITER_ROLE,
        payload: r#"{"route":"discard","readings":[{"seq":13},{"seq":14}]}"#,
        expected: &[],
    },
    Row {
        case: "a batched empty array, which is no record to put",
        slug: "emptyarray",
        topic: "telemetry/emptyarray",
        sql: "SELECT VALUE readings FROM 'telemetry/emptyarray' WHERE route = 'archive'",
        batch_mode: Some(true),
        separator: Some("\n"),
        disabled: false,
        role: WRITER_ROLE,
        payload: r#"{"route":"archive","readings":[]}"#,
        expected: &[],
    },
    Row {
        case: "a disabled rule, which does nothing with the message",
        slug: "disabled",
        topic: "telemetry/disabled",
        sql: "SELECT VALUE readings FROM 'telemetry/disabled' WHERE route = 'archive'",
        batch_mode: Some(true),
        separator: Some("\n"),
        disabled: true,
        role: WRITER_ROLE,
        payload: r#"{"route":"archive","readings":[{"seq":15}]}"#,
        expected: &[],
    },
    Row {
        case: "a batched action whose role grants the single-record put alone",
        slug: "singleput",
        topic: "telemetry/singleput",
        sql: "SELECT VALUE readings FROM 'telemetry/singleput' WHERE route = 'archive'",
        batch_mode: Some(true),
        separator: Some("\n"),
        disabled: false,
        role: SINGLE_PUT_ROLE,
        payload: r#"{"route":"archive","readings":[{"seq":16}]}"#,
        expected: &[],
    },
    Row {
        case: "an unbatched action whose role grants the batched put alone",
        slug: "batchput",
        topic: "telemetry/batchput",
        sql: "SELECT VALUE readings FROM 'telemetry/batchput' WHERE route = 'archive'",
        batch_mode: Some(false),
        separator: Some("\n"),
        disabled: false,
        role: BATCH_PUT_ROLE,
        payload: r#"{"route":"archive","readings":[{"seq":17}]}"#,
        expected: &[],
    },
    Row {
        case: "an action whose role carries no inline policy at all",
        slug: "nopolicy",
        topic: "telemetry/nopolicy",
        sql: "SELECT VALUE readings FROM 'telemetry/nopolicy' WHERE route = 'archive'",
        batch_mode: Some(true),
        separator: Some("\n"),
        disabled: false,
        role: NO_POLICY_ROLE,
        payload: r#"{"route":"archive","readings":[{"seq":18}]}"#,
        expected: &[],
    },
];

impl Row {
    /// The delivery stream this row's actions put onto.
    fn stream(&self) -> String {
        format!("{}-stream", self.slug)
    }

    /// The prefix this row's stream writes its objects under, which is how one row's delivery
    /// is told from another's.
    fn prefix(&self) -> String {
        format!("{}/", self.slug)
    }

    /// The topic this row's BARRIER message is published to, which a second rule puts one
    /// record onto the same stream for.
    fn barrier_topic(&self) -> String {
        format!("barrier/{}", self.slug)
    }

    /// The barrier message, whose record is what says the stream has delivered everything put
    /// before it.
    fn barrier_payload(&self) -> String {
        json!({ "barrier": self.slug }).to_string()
    }

    /// The whole of what this row's destination must hold besides the barrier: each expected
    /// record followed by the separator the action names.
    fn expected_text(&self) -> String {
        let separator = self.separator.unwrap_or_default();
        self.expected
            .iter()
            .map(|record| format!("{record}{separator}"))
            .collect()
    }
}

/// The text of every object the bucket holds under `prefix`, in key order: a delivered object
/// is the records of one buffer concatenated, so what a destination holds is read as one text.
async fn delivered_text(emulator: &Emulator, case: &str, prefix: &str) -> String {
    let listed = emulator
        .s3(
            case,
            "GET",
            &format!("/{BUCKET}?list-type=2&prefix={prefix}"),
        )
        .await;
    let mut keys = xml_texts(&listed, "Key");
    keys.sort();
    let mut text = String::new();
    for key in keys {
        text.push_str(&emulator.s3(case, "GET", &format!("/{BUCKET}/{key}")).await);
    }
    text
}

/// What the destination holds for `row` once its barrier record is there, with that record
/// taken back out — or a failure naming the case once [`SETTLE_DEADLINE`] has passed.
async fn delivered_without_barrier(emulator: &Emulator, row: &Row) -> String {
    // The barrier rule names no `batchMode`, so its record is the message it selected followed
    // by its own newline separator.
    let barrier_record = format!("{}\n", row.barrier_payload());
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let text = delivered_text(emulator, row.case, &row.prefix()).await;
        if text.contains(&barrier_record) {
            return text.replacen(&barrier_record, "", 1);
        }
        assert!(
            Instant::now() < deadline,
            "case {:?}: the barrier record {barrier_record:?} must reach s3://{BUCKET}/{}, got \
             {text:?}",
            row.case,
            row.prefix()
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// Wait until the stream `name` reports `ACTIVE`, the state a stream takes records in.
async fn given_active_stream(emulator: &Emulator, case: &str, name: &str) -> String {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let described = emulator
            .firehose(
                case,
                "DescribeDeliveryStream",
                &json!({ "DeliveryStreamName": name }),
            )
            .await;
        let description = &described["DeliveryStreamDescription"];
        if description["DeliveryStreamStatus"] == json!("ACTIVE") {
            return description["DeliveryStreamARN"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: no DeliveryStreamARN for {name}: {described}")
                })
                .to_string();
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the stream {name} must become ACTIVE before a rule puts to it, got \
             {described}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

#[tokio::test]
async fn a_firehose_rule_action_puts_the_selected_message_onto_its_delivery_stream() {
    let emulator = emulator();
    emulator.s3("setup", "PUT", &format!("/{BUCKET}")).await;

    // The role the STREAM delivers under, and the roles a rule's action is performed under:
    // every put the rows make is on a stream of this account, so the grants name the delivery
    // streams of this Region.
    let object_write = format!("arn:aws:s3:::{BUCKET}/*");
    let delivery_role = given_role(
        &emulator,
        DELIVERY_ROLE,
        FIREHOSE_PRINCIPAL,
        Some((&["s3:PutObject"], &object_write)),
    )
    .await;
    let every_stream = delivery_stream_arn(REGION, "*");
    let writer_role = given_role(
        &emulator,
        WRITER_ROLE,
        SERVICE_PRINCIPAL,
        Some((&[PUT_RECORD_ACTION, PUT_RECORD_BATCH_ACTION], &every_stream)),
    )
    .await;
    let single_put_role = given_role(
        &emulator,
        SINGLE_PUT_ROLE,
        SERVICE_PRINCIPAL,
        Some((&[PUT_RECORD_ACTION], &every_stream)),
    )
    .await;
    let batch_put_role = given_role(
        &emulator,
        BATCH_PUT_ROLE,
        SERVICE_PRINCIPAL,
        Some((&[PUT_RECORD_BATCH_ACTION], &every_stream)),
    )
    .await;
    let no_policy_role = given_role(&emulator, NO_POLICY_ROLE, SERVICE_PRINCIPAL, None).await;
    let role_arn = |name: &str| match name {
        WRITER_ROLE => writer_role.clone(),
        SINGLE_PUT_ROLE => single_put_role.clone(),
        BATCH_PUT_ROLE => batch_put_role.clone(),
        _ => no_policy_role.clone(),
    };

    // Every row's stream, created together so one wait covers the span the creates armed.
    for row in ROWS {
        emulator
            .firehose(
                row.case,
                "CreateDeliveryStream",
                &json!({
                    "DeliveryStreamName": row.stream(),
                    "DeliveryStreamType": "DirectPut",
                    "ExtendedS3DestinationConfiguration": {
                        "RoleARN": delivery_role,
                        "BucketARN": format!("arn:aws:s3:::{BUCKET}"),
                        "Prefix": row.prefix(),
                        "CompressionFormat": "UNCOMPRESSED",
                        "BufferingHints": {
                            "SizeInMBs": BUFFER_SIZE_IN_MB,
                            "IntervalInSeconds": BUFFER_INTERVAL_IN_SECONDS,
                        },
                    },
                }),
            )
            .await;
    }
    for row in ROWS {
        let stream_arn = given_active_stream(&emulator, row.case, &row.stream()).await;
        assert_eq!(
            stream_arn,
            delivery_stream_arn(REGION, &row.stream()),
            "case {:?}: the stream's own ARN is the resource a grant for the put names",
            row.case
        );
    }

    // Every row's rule, and the barrier rule that puts one record onto the same stream.
    for row in ROWS {
        emulator
            .create_topic_rule(
                row.case,
                &format!("rule_{}", row.slug),
                &json!({
                    "sql": row.sql,
                    "awsIotSqlVersion": SQL_VERSION,
                    "ruleDisabled": row.disabled,
                    "actions": [firehose_action(
                        &role_arn(row.role),
                        &row.stream(),
                        row.batch_mode,
                        row.separator,
                    )],
                }),
            )
            .await;
        emulator
            .create_topic_rule(
                row.case,
                &format!("barrier_{}", row.slug),
                &json!({
                    "sql": format!("SELECT * FROM '{}'", row.barrier_topic()),
                    "awsIotSqlVersion": SQL_VERSION,
                    "ruleDisabled": false,
                    "actions": [firehose_action(&writer_role, &row.stream(), None, Some("\n"))],
                }),
            )
            .await;
    }

    // The publishes: each row's own message, then its barrier.
    for row in ROWS {
        emulator.publish(row.case, row.topic, row.payload).await;
        emulator
            .publish(row.case, &row.barrier_topic(), &row.barrier_payload())
            .await;
    }

    for row in ROWS {
        let delivered = delivered_without_barrier(&emulator, row).await;
        let expected = row.expected_text();
        assert_eq!(
            delivered, expected,
            "case {:?}: expected s3://{BUCKET}/{} to hold {expected:?}, got {delivered:?}",
            row.case,
            row.prefix()
        );
    }
}
