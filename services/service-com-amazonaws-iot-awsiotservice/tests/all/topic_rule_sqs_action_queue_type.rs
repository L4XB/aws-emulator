// SPDX-License-Identifier: CC0-1.0

//! The QUEUE an `sqs` topic-rule action names — standard or FIFO — over the real
//! `MultiServiceRouter`, with the IoT control plane, the IoT data plane, Amazon SQS and IAM
//! mounted on the same engine, so a write is judged where a client judges it: by what the rule
//! store then reports and what the queue then holds.
//!
//! The rules asserted here:
//!
//! 1. a WRITE that would store a rule whose `sqs` action names a FIFO queue is refused 400
//!    `InvalidRequestException` with this family's fixed sentence and persists nothing —
//!    whatever form the queue URL arrives in, and whether the action is one of the rule's own or
//!    its `errorAction` — while the otherwise identical action naming a standard queue is stored
//!    and reads back as written; `ReplaceTopicRule` is held to the same gate and leaves the rule
//!    it would have replaced exactly as it was;
//! 2. the standard-queue rule delivers the published body to its queue, and the FIFO queue the
//!    refused rule named holds nothing — read after the delivery the same publish owed the
//!    control, so an empty queue is an absence and not a race.
//!
//! Every wait below is on a CONDITION (the body is on the queue) under a generous deadline,
//! never on a span.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_iot_awsiotservice::state::rule_action_target::SQS_FIFO_QUEUE_MESSAGE;
use service_com_amazonaws_iot_awsiotservice::state::rules_engine::SQS_SEND_MESSAGE_ACTION;
use service_com_amazonaws_iot_awsiotservice::state::SERVICE_PRINCIPAL;
use service_com_amazonaws_iot_awsiotservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use crate::topic_rule_kinesis_action::{encode_component, form_encode, xml_text};

/// The Region every call below is signed for.
const REGION: &str = "us-east-1";

/// IAM's awsQuery API version.
const IAM_API_VERSION: &str = "2010-05-08";

/// The SQL version every rule of this suite is written against.
const SQL_VERSION: &str = "2016-03-23";

/// The topic the suite's rules select from, and the body published to it.
const TOPIC: &str = "queues/probe";
const PROBE_BODY: &str = r#"{"probe":"queue-type"}"#;

/// The two queues every case is about: a standard one and its FIFO twin, whose name carries the
/// suffix Amazon SQS requires of a FIFO queue.
const STANDARD_QUEUE: &str = "rule-standard";
const FIFO_QUEUE: &str = "rule-ordered.fifo";

/// `InvalidRequestException` as this service names it in `x-amzn-errortype`: the shape name
/// qualified with AWS IoT's API doc namespace.
const INVALID_REQUEST: &str = "InvalidRequestException:http://iot.amazonaws.com/doc/2015-10-02/";

/// How long one observation of a delivery is given, and how long between two looks. Generous
/// beside the work being waited for — the send is made in process while the publish is being
/// served — so a loaded host cannot fail a case.
const DELIVERY_DEADLINE: Duration = Duration::from_secs(60);
/// See [`DELIVERY_DEADLINE`].
const LOOK_AGAIN: Duration = Duration::from_millis(25);

/// How many messages one read takes at most, and how long it waits for one.
const RECEIVE_BATCH: u32 = 10;
const WAIT_TIME_SECONDS: u32 = 0;

/// The emulator: the IoT control plane, the IoT data plane, Amazon SQS and IAM on ONE engine —
/// the shape `core/router/src/lib.rs` mounts them in.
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
    router.register_service(service_com_amazonaws_sqs_amazonsqs::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(engine),
    );
    Emulator { router }
}

/// One answer, reduced to what a client branches on.
struct Answer {
    status: u16,
    error_code: Option<String>,
    body: Vec<u8>,
}

impl Answer {
    fn json(&self) -> Value {
        if self.body.is_empty() {
            return Value::Null;
        }
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }

    /// The `message` an error body carries.
    fn message(&self) -> String {
        self.json()
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }
}

impl Emulator {
    /// One in-process API call through the whole router.
    async fn send(
        &self,
        method: &str,
        uri: &str,
        signing_name: &str,
        content_type: &str,
        headers: &[(&str, &str)],
        body: Vec<u8>,
    ) -> Answer {
        let mut request = http::Request::builder()
            .method(method)
            .uri(uri)
            .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 \
                     Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}/aws4_request, \
                     SignedHeaders=host, Signature=0000"
                ),
            )
            .header("content-type", content_type);
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        let response = self
            .router
            .dispatch(
                request
                    .body(bytes::Bytes::from(body))
                    .expect("the test request is well formed"),
            )
            .await;
        let status = response.status().as_u16();
        let error_code = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        Answer {
            status,
            error_code,
            body: response.into_body().to_vec(),
        }
    }

    /// `CreateTopicRule`: the restJson1 `POST /rules/{ruleName}`, whose body IS the
    /// `topicRulePayload`. Answered as it stands, since most cases below are about a refusal.
    async fn create_rule_answer(&self, rule_name: &str, payload: &Value) -> Answer {
        self.send(
            "POST",
            &format!("/rules/{rule_name}"),
            "iot",
            "application/json",
            &[],
            serde_json::to_vec(payload).expect("the payload serializes"),
        )
        .await
    }

    /// The same create, which must be accepted.
    async fn create_rule(&self, case: &str, rule_name: &str, payload: &Value) {
        let answer = self.create_rule_answer(rule_name, payload).await;
        assert_eq!(
            answer.status,
            200,
            "case {case:?}: CreateTopicRule({rule_name}) answered {} with {}",
            answer.status,
            answer.text()
        );
    }

    /// `ReplaceTopicRule` (`PATCH /rules/{ruleName}`), answered as it stands.
    async fn replace_rule_answer(&self, rule_name: &str, payload: &Value) -> Answer {
        self.send(
            "PATCH",
            &format!("/rules/{rule_name}"),
            "iot",
            "application/json",
            &[],
            serde_json::to_vec(payload).expect("the payload serializes"),
        )
        .await
    }

    /// `GetTopicRule` (`GET /rules/{ruleName}`), answered as it stands.
    async fn get_rule(&self, rule_name: &str) -> Answer {
        self.send(
            "GET",
            &format!("/rules/{rule_name}"),
            "iot",
            "application/json",
            &[],
            Vec::new(),
        )
        .await
    }

    /// Every rule name `ListTopicRules` (`GET /rules`) reports.
    async fn rule_names(&self, case: &str) -> Vec<String> {
        let answer = self
            .send("GET", "/rules", "iot", "application/json", &[], Vec::new())
            .await;
        assert_eq!(
            answer.status,
            200,
            "case {case:?}: ListTopicRules answered {} with {}",
            answer.status,
            answer.text()
        );
        answer.json()["rules"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|rule| rule["ruleName"].as_str().unwrap_or_default().to_string())
            .collect()
    }

    /// `Publish` of the IoT data plane (`POST /topics/{topic}` at QoS 1), the call the rules
    /// engine runs on. An accepted publish is a 200 whatever the rules did with it.
    async fn publish(&self, case: &str, topic: &str, payload: &[u8]) {
        let answer = self
            .send(
                "POST",
                &format!("/topics/{}?qos=1", encode_component(topic)),
                "iotdata",
                "application/octet-stream",
                &[],
                payload.to_vec(),
            )
            .await;
        assert_eq!(
            answer.status,
            200,
            "case {case:?}: Publish({topic}) answered {} with {}",
            answer.status,
            answer.text()
        );
    }

    /// One Amazon SQS call (`awsJson1_0`) that must be served, answered with its document.
    async fn sqs(&self, case: &str, operation: &str, body: &Value) -> Value {
        let answer = self
            .send(
                "POST",
                "/",
                "sqs",
                "application/x-amz-json-1.0",
                &[("x-amz-target", &format!("AmazonSQS.{operation}"))],
                serde_json::to_vec(body).expect("the request serializes"),
            )
            .await;
        assert_eq!(
            answer.status,
            200,
            "case {case:?}: SQS {operation} answered {} with {}",
            answer.status,
            answer.text()
        );
        answer.json()
    }

    /// One IAM call over the `awsQuery` protocol that must be served, answered with its XML body.
    async fn iam(&self, case: &str, action: &str, params: &[(&str, &str)]) -> String {
        let mut body = format!("Action={action}&Version={IAM_API_VERSION}");
        for (name, value) in params {
            body.push('&');
            body.push_str(&form_encode(name));
            body.push('=');
            body.push_str(&form_encode(value));
        }
        let answer = self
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
            answer.status,
            200,
            "case {case:?}: IAM {action} answered {} with {}",
            answer.status,
            answer.text()
        );
        answer.text()
    }

    /// One read of the queue at `queue_url`: the bodies it served this time.
    async fn read_once(&self, case: &str, queue_url: &str) -> Vec<String> {
        let received = self
            .sqs(
                case,
                "ReceiveMessage",
                &json!({
                    "QueueUrl": queue_url,
                    "MaxNumberOfMessages": RECEIVE_BATCH,
                    "WaitTimeSeconds": WAIT_TIME_SECONDS,
                }),
            )
            .await;
        received["Messages"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|message| message["Body"].as_str().unwrap_or_default().to_string())
            .collect()
    }

    /// The bodies on the queue at `queue_url` once `body` is among them, looked for again until
    /// a generous deadline passes.
    async fn bodies_once(&self, case: &str, queue_url: &str, body: &str) -> Vec<String> {
        let giving_up_at = Instant::now() + DELIVERY_DEADLINE;
        let mut held: Vec<String> = Vec::new();
        loop {
            held.extend(self.read_once(case, queue_url).await);
            if held.iter().any(|held| held == body) || Instant::now() >= giving_up_at {
                return held;
            }
            tokio::time::sleep(LOOK_AGAIN).await;
        }
    }

    /// What `GetQueueAttributes` reports for the message counts of the queue at `queue_url`.
    async fn message_counts(&self, case: &str, queue_url: &str) -> (String, String) {
        let attributes = self
            .sqs(
                case,
                "GetQueueAttributes",
                &json!({
                    "QueueUrl": queue_url,
                    "AttributeNames": [
                        "ApproximateNumberOfMessages",
                        "ApproximateNumberOfMessagesNotVisible",
                    ],
                }),
            )
            .await;
        let read = |name: &str| {
            attributes["Attributes"][name]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: no {name} in {attributes}"))
                .to_string()
        };
        (
            read("ApproximateNumberOfMessages"),
            read("ApproximateNumberOfMessagesNotVisible"),
        )
    }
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

/// The role every action of this suite names: it trusts AWS IoT and may send to both queues, so
/// nothing a case observes is about the role.
async fn given_role(emulator: &Emulator, case: &str, queue_arns: &[String]) -> String {
    let trust = trust_policy(SERVICE_PRINCIPAL);
    let created = emulator
        .iam(
            case,
            "CreateRole",
            &[
                ("RoleName", "rule_queue_type"),
                ("AssumeRolePolicyDocument", &trust),
            ],
        )
        .await;
    let document = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Action": [SQS_SEND_MESSAGE_ACTION],
            "Resource": queue_arns,
        }],
    })
    .to_string();
    emulator
        .iam(
            case,
            "PutRolePolicy",
            &[
                ("RoleName", "rule_queue_type"),
                ("PolicyName", "rule-action"),
                ("PolicyDocument", &document),
            ],
        )
        .await;
    xml_text(&created, "Arn")
        .unwrap_or_else(|| panic!("case {case:?}: CreateRole reported no Arn: {created}"))
}

/// A queue called `name`, created with `attributes`: its url and the ARN a grant names it by.
async fn given_queue(
    emulator: &Emulator,
    case: &str,
    name: &str,
    attributes: &Value,
) -> (String, String) {
    let created = emulator
        .sqs(
            case,
            "CreateQueue",
            &json!({ "QueueName": name, "Attributes": attributes }),
        )
        .await;
    let url = created["QueueUrl"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: CreateQueue({name}) reported no QueueUrl"))
        .to_string();
    let read = emulator
        .sqs(
            case,
            "GetQueueAttributes",
            &json!({ "QueueUrl": url, "AttributeNames": ["QueueArn"] }),
        )
        .await;
    let arn = read["Attributes"]["QueueArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no QueueArn for {name} in {read}"))
        .to_string();
    (url, arn)
}

/// Where in a rule's payload the `sqs` action under test sits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Position {
    /// One of the rule's own actions.
    Action,
    /// The rule's `errorAction`, which is an action of the rule like any other.
    ErrorAction,
}

/// A payload whose `sqs` action at `position` sends to the queue at `queue_url`.
fn payload(topic: &str, position: Position, queue_url: &str, role_arn: &str) -> Value {
    let sqs = json!({
        "sqs": { "roleArn": role_arn, "queueUrl": queue_url, "useBase64": false },
    });
    let mut payload = json!({
        "sql": format!("SELECT * FROM '{topic}'"),
        "awsIotSqlVersion": SQL_VERSION,
        "ruleDisabled": false,
        "actions": [sqs.clone()],
    });
    if position == Position::ErrorAction {
        // The rule's own action is one that names no queue, so the queue under test is reached
        // through the `errorAction` alone.
        payload["actions"] = json!([{
            "republish": { "roleArn": role_arn, "topic": "queues/elsewhere" },
        }]);
        payload["errorAction"] = sqs;
    }
    payload
}

/// One row of the queue-type table: the form the FIFO queue's URL arrives in, and where in the
/// payload the action carrying it sits.
struct Row {
    case: &'static str,
    /// The rule name the refused write and its accepted standard twin use.
    rule: &'static str,
    position: Position,
    /// The FIFO queue URL this row submits, built from the one `CreateQueue` handed back.
    url: fn(&str) -> String,
}

/// RULE 1: a write that would store a rule whose `sqs` action names a FIFO queue is refused 400
/// `InvalidRequestException` with the family's fixed sentence and persists nothing, whatever
/// form the queue URL takes and wherever in the payload the action sits — while the same action
/// naming a standard queue is stored and reads back as written, and a replace is held to the
/// same gate.
#[tokio::test]
async fn an_sqs_action_naming_a_fifo_queue_is_refused_and_stores_no_rule() {
    let case = "a FIFO queue as an sqs action's target";
    let emulator = emulator();
    let (standard_url, standard_arn) =
        given_queue(&emulator, case, STANDARD_QUEUE, &json!({})).await;
    let (fifo_url, fifo_arn) = given_queue(
        &emulator,
        case,
        FIFO_QUEUE,
        &json!({ "FifoQueue": "true", "ContentBasedDeduplication": "true" }),
    )
    .await;
    let role_arn = given_role(&emulator, case, &[standard_arn, fifo_arn]).await;

    // The rows differ along the form the URL arrives in — the absolute form `CreateQueue` hands
    // a client, the same with a trailing slash, the same with a query string, and the origin
    // form an SDK would send against a custom endpoint — and along where the action sits.
    let rows: &[Row] = &[
        Row {
            case: "the url CreateQueue handed back",
            rule: "fifo_plain",
            position: Position::Action,
            url: |url| url.to_string(),
        },
        Row {
            case: "the same url with a trailing slash",
            rule: "fifo_slash",
            position: Position::Action,
            url: |url| format!("{url}/"),
        },
        Row {
            case: "the same url with a query string",
            rule: "fifo_query",
            position: Position::Action,
            url: |url| format!("{url}?x=1"),
        },
        Row {
            case: "the origin form of the same url",
            rule: "fifo_origin",
            position: Position::Action,
            url: |url| {
                let path = url.split_once("://").map_or(url, |(_, rest)| rest);
                let path = path.split_once('/').map_or("/", |(_, path)| path);
                format!("/{path}")
            },
        },
        Row {
            case: "the rule's errorAction",
            rule: "fifo_error",
            position: Position::ErrorAction,
            url: |url| url.to_string(),
        },
    ];

    for row in rows {
        let submitted = (row.url)(&fifo_url);
        let refused = emulator
            .create_rule_answer(
                row.rule,
                &payload(TOPIC, row.position, &submitted, &role_arn),
            )
            .await;
        assert_eq!(
            (
                refused.status,
                refused.error_code.as_deref(),
                refused.message()
            ),
            (
                400,
                Some(INVALID_REQUEST),
                SQS_FIFO_QUEUE_MESSAGE.to_string()
            ),
            "case {:?}: expected the create to be refused with the FIFO sentence, got {} {:?} \
             with {}",
            row.case,
            refused.status,
            refused.error_code,
            refused.text()
        );
        // Nothing was persisted: the rule is neither listed nor readable.
        let listed = emulator.rule_names(row.case).await;
        assert!(
            !listed.contains(&row.rule.to_string()),
            "case {:?}: the refused rule must not be listed, got {listed:?}",
            row.case
        );
        let read = emulator.get_rule(row.rule).await;
        assert_ne!(
            read.status, 200,
            "case {:?}: the refused rule must not be readable, GetTopicRule answered {} with {}",
            row.case,
            read.status,
            read.text()
        );

        // The standard twin of the very same write is stored and reads back as written, so the
        // refusal is about the queue's TYPE and not about the action or the role.
        let twin = format!("{}_standard", row.rule);
        let accepted = payload(TOPIC, row.position, &standard_url, &role_arn);
        emulator.create_rule(row.case, &twin, &accepted).await;
        let read = emulator.get_rule(&twin).await;
        assert_eq!(
            read.status,
            200,
            "case {:?}: the standard twin must be readable, got {} with {}",
            row.case,
            read.status,
            read.text()
        );
        let stored = read.json();
        let stored_action = match row.position {
            Position::Action => stored["rule"]["actions"][0]["sqs"].clone(),
            Position::ErrorAction => stored["rule"]["errorAction"]["sqs"].clone(),
        };
        assert_eq!(
            stored_action["queueUrl"].as_str(),
            Some(standard_url.as_str()),
            "case {:?}: the stored action must name the queue it was written with, got {stored}",
            row.case
        );

        // A replace is held to the same gate, and the rule it would have replaced is left
        // exactly as it was.
        let replaced = emulator
            .replace_rule_answer(&twin, &payload(TOPIC, row.position, &submitted, &role_arn))
            .await;
        assert_eq!(
            (replaced.status, replaced.message()),
            (400, SQS_FIFO_QUEUE_MESSAGE.to_string()),
            "case {:?}: ReplaceTopicRule is held to the same gate, got {} with {}",
            row.case,
            replaced.status,
            replaced.text()
        );
        let after = emulator.get_rule(&twin).await.json();
        assert_eq!(
            after["rule"], stored["rule"],
            "case {:?}: the refused replace must leave the rule as it was, got {after}",
            row.case
        );
    }
}

/// RULE 2: the standard-queue rule delivers the published body to its queue, and the FIFO queue
/// a refused rule named holds nothing — read once the control's delivery is in hand, so the
/// empty queue is an absence and not a race.
#[tokio::test]
async fn a_standard_queue_rule_delivers_while_the_refused_fifo_queue_stays_empty() {
    let case = "a standard queue beside the refused FIFO one";
    let emulator = emulator();
    let (standard_url, standard_arn) =
        given_queue(&emulator, case, STANDARD_QUEUE, &json!({})).await;
    let (fifo_url, fifo_arn) = given_queue(
        &emulator,
        case,
        FIFO_QUEUE,
        &json!({ "FifoQueue": "true", "ContentBasedDeduplication": "true" }),
    )
    .await;
    let role_arn = given_role(&emulator, case, &[standard_arn, fifo_arn]).await;

    emulator
        .create_rule(
            case,
            "queue_type_control",
            &payload(TOPIC, Position::Action, &standard_url, &role_arn),
        )
        .await;
    let refused = emulator
        .create_rule_answer(
            "queue_type_refused",
            &payload(TOPIC, Position::Action, &fifo_url, &role_arn),
        )
        .await;
    assert_eq!(
        (refused.status, refused.message()),
        (400, SQS_FIFO_QUEUE_MESSAGE.to_string()),
        "case {case:?}: the FIFO rule must be refused, got {} with {}",
        refused.status,
        refused.text()
    );
    let listed = emulator.rule_names(case).await;
    assert_eq!(
        listed,
        vec!["queue_type_control".to_string()],
        "case {case:?}: only the standard-queue rule is stored, got {listed:?}"
    );

    emulator.publish(case, TOPIC, PROBE_BODY.as_bytes()).await;
    let delivered = emulator.bodies_once(case, &standard_url, PROBE_BODY).await;
    assert_eq!(
        delivered,
        vec![PROBE_BODY.to_string()],
        "case {case:?}: expected the published body on the control queue, got {delivered:?}"
    );

    // The control's delivery is what the same publish owed the refused rule's queue too, so the
    // FIFO queue being empty now is the absence the refusal promised.
    let counts = emulator.message_counts(case, &fifo_url).await;
    assert_eq!(
        counts,
        ("0".to_string(), "0".to_string()),
        "case {case:?}: the FIFO queue must hold nothing, got {counts:?}"
    );
    let held = emulator.read_once(case, &fifo_url).await;
    assert!(
        held.is_empty(),
        "case {case:?}: the FIFO queue must serve nothing, got {held:?}"
    );
}

/// A successful Publish alone cannot show whether a predicate selected the message.
/// Observe the same input on a second queue under a rule without the type guard.
#[tokio::test]
async fn a_numeric_guard_excludes_numeric_text_from_the_sqs_action() {
    let case = "numeric temperature filter";
    let emulator = emulator();
    let (typed, typed_arn) = given_queue(&emulator, case, "readings", &json!({})).await;
    let (all, all_arn) = given_queue(&emulator, case, "unfiltered", &json!({})).await;
    let role = given_role(&emulator, case, &[typed_arn, all_arn]).await;
    let filter = "sensors/+/temp";
    let mut rule = payload(filter, Position::Action, &typed, &role);
    rule["sql"] = json!(
        "SELECT topic(2) AS station, temperature FROM 'sensors/+/temp' \
        WHERE kind = 'sample' AND temperature = CAST(temperature AS DECIMAL) AND temperature >= 20"
    );
    emulator.create_rule(case, "readings", &rule).await;
    emulator
        .create_rule(
            case,
            "receipts",
            &payload(filter, Position::Action, &all, &role),
        )
        .await;

    for (station, kind, value, accepted) in [
        ("open", "sample", json!(20), true),
        ("cold", "sample", json!(19.5), false),
        ("text", "sample", json!("20"), false),
        ("other", "heartbeat", json!(25), false),
        ("close", "sample", json!(20.25), true),
    ] {
        let topic = format!("sensors/{station}/temp");
        let body = json!({"kind": kind, "temperature": value, "marker": station}).to_string();
        emulator.publish(case, &topic, body.as_bytes()).await;
        assert_eq!(emulator.bodies_once(case, &all, &body).await, vec![body]);
        let messages = emulator.read_once(case, &typed).await;
        let documents: Vec<Value> = messages
            .iter()
            .map(|s| serde_json::from_str(s).unwrap_or(Value::Null))
            .collect();
        let expected = if accepted {
            vec![json!({"station": station, "temperature": value})]
        } else {
            Vec::new()
        };
        assert_eq!(documents, expected, "{station}");
    }
}
