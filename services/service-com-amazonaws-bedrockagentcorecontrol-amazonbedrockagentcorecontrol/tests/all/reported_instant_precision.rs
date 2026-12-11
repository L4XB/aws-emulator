// SPDX-License-Identifier: CC0-1.0

//! The PRECISION every instant this service reports is serialized at.
//!
//! The rule under test: an instant this API reports carries at most MILLISECOND
//! precision — three fractional digits of a second — whichever wire form its member
//! takes. A member targeting the prelude `smithy.api#Timestamp` carries no
//! `@timestampFormat`, so `restJson1` renders it in the protocol's default form, an
//! epoch-seconds NUMBER (`smithy_query(query="shape", shape="Memory")` reports
//! `createdAt`/`updatedAt` targeting `Timestamp`); a member targeting this service's
//! `DateTimestamp` carries `@timestampFormat("date-time")`
//! (`smithy_query(query="shape", shape="DateTimestamp")`), so it renders as an RFC 3339
//! string whose seconds field carries the same fraction. Either rendering writes out
//! every fractional digit the value holds, so what is under test is the precision of
//! the value the handlers hand the encoder.
//!
//! The assertions read the RAW response bytes rather than a parsed `serde_json` number:
//! parsing a number into an `f64` loses the digits the encoder actually wrote, which are
//! exactly what the rule is about.
//!
//! The rows span what the rule generalises over: the operation (creates, reads, an
//! update and a version publish), the member (`createdAt`, `updatedAt`), where the
//! member sits in the envelope (top level, inside a nested structure, inside a list
//! element), the status the answer carries (200 and 202), and the wire form of the
//! member's target (epoch-seconds number and date-time string). The recorded case is one
//! row.

use std::sync::Arc;
use std::time::{Duration, Instant};

use aws_smithy_types::date_time::Format;
use aws_smithy_types::DateTime;
use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol as agentcore;

/// The Region the rows are signed for, which is what the handlers read the ARN Region
/// from.
const REGION: &str = "us-west-2";

/// How long a poll waits for a status the clock owes before giving up. Generous: it
/// bounds a transition the emulator makes in seconds, so a loaded host still passes.
const POLL_DEADLINE: Duration = Duration::from_secs(120);

/// How long a poll waits between looks. Never asserted on: the rows wait for the
/// CONDITION.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// A role ARN inside `RoleArn`'s pattern `^arn:aws(-[^:]+)?:iam::([0-9]{12})?:role/.+$`.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/GatewayRole";

/// The most fractional digits of a second this API ever emits.
const MAX_FRACTIONAL_DIGITS: usize = 3;

/// One answer, kept as the bytes the encoder wrote as well as parsed.
struct Answer {
    status: u16,
    /// The response body exactly as it went onto the wire.
    raw: String,
    body: Value,
}

impl Answer {
    fn text(&self, member: &str) -> String {
        self.body
            .get(member)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }
}

fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    // `default()` registers no authenticator, so the suite exercises routing and the
    // handlers rather than this process's SigV4 keys.
    let mut router = MultiServiceRouter::default();
    router.register_service(agentcore::EmulatedService::new(engine));
    router
}

/// One `restJson1` request through the router, the way the assembled emulator serves it.
async fn call(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> Answer {
    let payload = body.map_or_else(Bytes::new, |value| {
        Bytes::from(serde_json::to_vec(value).expect("the request body serializes"))
    });
    let authorization = format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20261029/{REGION}/bedrock-agentcore/\
         aws4_request, SignedHeaders=host, Signature=abc"
    );
    let mut request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", authorization)
        .header("host", "bedrock-agentcore-control.amazonaws.com");
    if body.is_some() {
        request = request.header("content-type", "application/json");
    }
    let request = request.body(payload).expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let raw = String::from_utf8_lossy(response.body()).to_string();
    let body = serde_json::from_str(&raw).unwrap_or(Value::Null);
    Answer { status, raw, body }
}

/// Send one request and require it to have succeeded: a row says nothing about a wire
/// form the service never produced.
async fn ok(
    router: &MultiServiceRouter,
    case: &str,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> Answer {
    let answer = call(router, method, uri, body).await;
    assert!(
        (200..300).contains(&answer.status),
        "case {case:?}: {method} {uri} must succeed for this row to say anything, got {} with {}",
        answer.status,
        answer.raw
    );
    answer
}

/// A dataset `source` carrying one inline example, with the fields the evaluation
/// schemas require of one (`crate::state::required_example_fields`).
fn inline_source() -> Value {
    json!({"inlineExamples": {"examples": [
        {"scenario_id": "scenario-0", "input": "turn 0", "expected": {"score": 1}}
    ]}})
}

/// An LLM-as-a-Judge `EvaluatorConfig`, the configuration a custom evaluator carries.
fn llm_as_a_judge() -> Value {
    json!({"llmAsAJudge": {
        "instructions": "Rate the agent's answer given {context}.",
        "ratingScale": {"numerical": [
            {"definition": "the answer is wrong", "value": 1.0, "label": "poor"},
            {"definition": "the answer is right", "value": 5.0, "label": "good"}
        ]},
        "modelConfig": {"bedrockEvaluatorModelConfig": {"modelId": "anthropic.claude-3-sonnet"}}
    }})
}

/// Which wire form a member's target renders in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Form {
    /// The protocol default for a member with no `@timestampFormat`: a JSON number.
    EpochSeconds,
    /// `@timestampFormat("date-time")`: an RFC 3339 JSON string.
    DateTimeString,
}

/// One response, and the timestamp members it reports.
struct Row {
    case: &'static str,
    answer: Answer,
    members: &'static [&'static str],
    form: Form,
}

/// Every raw value this response text carries for `member`: the token that follows
/// `"<member>":`, as the encoder wrote it. Reading the bytes is the point — a parsed
/// number no longer carries the digits under test.
fn raw_values<'a>(raw: &'a str, member: &str) -> Vec<&'a str> {
    let needle = format!("\"{member}\":");
    let mut found = Vec::new();
    let mut rest = raw;
    while let Some(at) = rest.find(&needle) {
        rest = &rest[at + needle.len()..];
        let value = rest.trim_start();
        let end = if let Some(text) = value.strip_prefix('"') {
            text.find('"').map_or(value.len(), |quote| quote + 2)
        } else {
            value.find([',', '}', ']']).unwrap_or(value.len())
        };
        found.push(value[..end].trim());
    }
    found
}

/// The fractional-second digits a serialized instant carries: the digits after the
/// decimal point of an epoch-seconds number, or of the seconds field of an RFC 3339
/// date-time (whose zone designator ends them).
fn fractional_digits(token: &str) -> usize {
    token
        .split_once('.')
        .map(|(_, tail)| tail.chars().take_while(|c| c.is_ascii_digit()).count())
        .unwrap_or_default()
}

/// Assert one serialized instant: it has the JSON type its target's form calls for, it
/// names a real instant, and it carries at most millisecond precision.
fn assert_millisecond_precision(case: &str, member: &str, form: Form, token: &str) {
    match form {
        Form::EpochSeconds => {
            let seconds: f64 = token.parse().unwrap_or_else(|_| {
                panic!("case {case:?}: {member} must be an epoch-seconds number, got {token:?}")
            });
            assert!(
                seconds > 0.0,
                "case {case:?}: {member} must name a real instant, got {token:?}"
            );
        }
        Form::DateTimeString => {
            let text = token.strip_prefix('"').and_then(|rest| rest.strip_suffix('"'));
            let text = text.unwrap_or_else(|| {
                panic!("case {case:?}: {member} must be an RFC 3339 string, got {token:?}")
            });
            DateTime::from_str(text, Format::DateTime).unwrap_or_else(|error| {
                panic!("case {case:?}: {member} must parse as a date-time ({error}), got {text:?}")
            });
        }
    }
    let digits = fractional_digits(token);
    assert!(
        digits <= MAX_FRACTIONAL_DIGITS,
        "case {case:?}: {member} must carry at most {MAX_FRACTIONAL_DIGITS} fractional digits of \
         a second, got {digits} in {token:?}"
    );
}

/// Look at the dataset until it reports `status`, which the clock owes it, and answer
/// that read. Waits for the CONDITION: it polls until the status holds or
/// [`POLL_DEADLINE`] passes, so it never depends on how fast the host runs.
async fn poll_dataset_until(
    router: &MultiServiceRouter,
    case: &str,
    dataset_id: &str,
    status: &str,
) -> Answer {
    let started = Instant::now();
    loop {
        let read = ok(
            router,
            case,
            "GET",
            &format!("/datasets/{dataset_id}"),
            None,
        )
        .await;
        if read.text("status") == status {
            return read;
        }
        assert!(
            started.elapsed() < POLL_DEADLINE,
            "case {case:?}: dataset {dataset_id} never reached {status}, last read was {}",
            read.raw
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

#[tokio::test]
async fn every_reported_instant_is_serialized_at_millisecond_precision() {
    let router = router();

    // A memory: the create reports the whole resource, the listing reports a summary of
    // it, and the read reports it again.
    let created_memory = ok(
        &router,
        "CreateMemory",
        "POST",
        "/memories/create",
        Some(&json!({"name": "precisionMemory", "eventExpiryDuration": 30})),
    )
    .await;
    let memory_id = created_memory.body["memory"]["id"]
        .as_str()
        .expect("the create reports the minted memory id")
        .to_string();
    let listed_memories = ok(&router, "ListMemories", "POST", "/memories/", Some(&json!({}))).await;
    let read_memory = ok(
        &router,
        "GetMemory",
        "GET",
        &format!("/memories/{memory_id}/details"),
        None,
    )
    .await;

    // A dataset: the create, the update of its metadata and the version publish each
    // report one instant of their own.
    let created_dataset = ok(
        &router,
        "CreateDataset",
        "POST",
        "/datasets",
        Some(&json!({
            "datasetName": "precision_set",
            "schemaType": "AGENTCORE_EVALUATION_PREDEFINED_V1",
            "source": inline_source(),
        })),
    )
    .await;
    let dataset_id = created_dataset.text("datasetId");
    // An update is refused while the dataset is still CREATING, so the clock-owed
    // transition is waited out by POLLING for the status it owes.
    poll_dataset_until(&router, "UpdateDataset", &dataset_id, "ACTIVE").await;
    let updated_dataset = ok(
        &router,
        "UpdateDataset",
        "PUT",
        &format!("/datasets/{dataset_id}"),
        Some(&json!({"description": "the dataset the row reads back"})),
    )
    .await;
    let published_version = ok(
        &router,
        "CreateDatasetVersion",
        "POST",
        &format!("/datasets/{dataset_id}/versions"),
        Some(&json!({})),
    )
    .await;

    // An evaluator: the create and the read that reports both of its instants.
    let created_evaluator = ok(
        &router,
        "CreateEvaluator",
        "POST",
        "/evaluators/create",
        Some(&json!({
            "evaluatorName": "precisionJudge",
            "evaluatorConfig": llm_as_a_judge(),
            "level": "TRACE",
        })),
    )
    .await;
    let evaluator_id = created_evaluator.text("evaluatorId");
    let read_evaluator = ok(
        &router,
        "GetEvaluator",
        "GET",
        &format!("/evaluators/{evaluator_id}"),
        None,
    )
    .await;

    // A gateway: its instants target `DateTimestamp`, so the same clock reaches the wire
    // in the other form the rule covers.
    let created_gateway = ok(
        &router,
        "CreateGateway",
        "POST",
        "/gateways/",
        Some(&json!({
            "name": "precisiongateway",
            "roleArn": ROLE_ARN,
            "authorizerType": "AWS_IAM",
        })),
    )
    .await;

    let rows = [
        Row {
            case: "CreateMemory, inside the memory it reports",
            answer: created_memory,
            members: &["createdAt", "updatedAt"],
            form: Form::EpochSeconds,
        },
        Row {
            case: "ListMemories, inside each summary it reports",
            answer: listed_memories,
            members: &["createdAt", "updatedAt"],
            form: Form::EpochSeconds,
        },
        Row {
            case: "GetMemory, inside the memory it reports",
            answer: read_memory,
            members: &["createdAt", "updatedAt"],
            form: Form::EpochSeconds,
        },
        Row {
            case: "CreateDataset, at the top level",
            answer: created_dataset,
            members: &["createdAt"],
            form: Form::EpochSeconds,
        },
        Row {
            case: "UpdateDataset, at the top level",
            answer: updated_dataset,
            members: &["updatedAt"],
            form: Form::EpochSeconds,
        },
        Row {
            case: "CreateDatasetVersion, at the top level",
            answer: published_version,
            members: &["createdAt"],
            form: Form::EpochSeconds,
        },
        Row {
            case: "CreateEvaluator, at the top level",
            answer: created_evaluator,
            members: &["createdAt"],
            form: Form::EpochSeconds,
        },
        Row {
            case: "GetEvaluator, at the top level",
            answer: read_evaluator,
            members: &["createdAt", "updatedAt"],
            form: Form::EpochSeconds,
        },
        Row {
            case: "CreateGateway, a date-time member of the same clock",
            answer: created_gateway,
            members: &["createdAt", "updatedAt"],
            form: Form::DateTimeString,
        },
    ];

    for row in &rows {
        for member in row.members {
            let tokens = raw_values(&row.answer.raw, member);
            assert!(
                !tokens.is_empty(),
                "case {:?}: expected the answer to report {member}, got {}",
                row.case,
                row.answer.raw
            );
            for token in tokens {
                assert_millisecond_precision(row.case, member, row.form, token);
            }
        }
    }
}
