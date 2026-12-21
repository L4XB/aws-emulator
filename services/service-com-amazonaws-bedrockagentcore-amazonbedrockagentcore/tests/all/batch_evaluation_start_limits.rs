// SPDX-License-Identifier: CC0-1.0

//! What `StartBatchEvaluation` will not start a job for: the limits the model documents on the
//! configuration that call accepts.
//!
//! THE RULE under test: **a member of a batch evaluation's configuration that the model
//! documents a limit on — a results log group under the namespace this service reserves for
//! itself, a metrics namespace under the prefix AWS keeps for its own, a log group named beside
//! the destination it does not apply under, and the two ways one data source may name its log
//! groups — is CHECKED by the call that accepts the configuration: a request that breaks one is
//! refused 400 `ValidationException` naming that member, and no job is started for it, while a
//! request that stays inside every one of them is accepted.**
//!
//! The limits, each quoted from the model (source: smithy_query query="shape"
//! shape="CloudWatchOutputConfig,CloudWatchLogsSource"):
//!
//! * `logGroupName` — "The name can't be under the service-reserved
//!   `/aws/bedrock-agentcore/evaluations/` namespace, apart from the service-managed default
//!   group";
//! * `metricsNamespace` — "This value can't begin with `AWS/`";
//! * `resultDestination` `SOURCE_LOG_GROUP` — "If you use this value, don't specify
//!   `logGroupName`", which "doesn't apply when `resultDestination` is `SOURCE_LOG_GROUP`";
//! * `logGroupNamePrefixes` — "Specify either `logGroupNames` or `logGroupNamePrefixes`, not
//!   both. One of the two is required."
//!
//! The rows span what each limit generalises over: a name just inside and just outside the
//! reserved namespace, the one group there that is the documented exception, a namespace that
//! begins with the reserved prefix and one that merely contains it, each `ResultDestination`
//! with and without a group beside it, and a data source naming its groups each way, both ways
//! and neither. Every refused row is followed by a check that the plane holds no job for it, so
//! a refusal that still started one cannot pass.
//!
//! Every case drives real HTTP through the same `MultiServiceRouter` the emulator serves with,
//! so the status codes, the `restJson1` error bodies and the modelled error code are exercised.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore as agentcore;

/// The namespace a caller-named results log group may not be under, and the one group there
/// that is the documented exception. Spelled out here rather than read from the emulator's own
/// constants, so each case states the expectation instead of re-stating the implementation.
const RESERVED_NAMESPACE: &str = "/aws/bedrock-agentcore/evaluations/";
const DEFAULT_RESULTS_LOG_GROUP: &str =
    "/aws/bedrock-agentcore/evaluations/batch-evaluations/results/default";

/// The two values of `ResultDestination`.
const DEDICATED_LOG_GROUP: &str = "DEDICATED_LOG_GROUP";
const SOURCE_LOG_GROUP: &str = "SOURCE_LOG_GROUP";

/// The emulator, with request authentication off so a test signs nothing, plus the shared
/// engine so a case can count the jobs the plane holds.
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(agentcore::EmulatedService::new(Arc::clone(&engine)));
    (router, engine)
}

/// `StartBatchEvaluation`: `POST /evaluations/batch-evaluate`.
async fn start_batch_evaluation(router: &MultiServiceRouter, body: Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("https://bedrock-agentcore.us-east-1.amazonaws.com/evaluations/batch-evaluate")
        .header("host", "bedrock-agentcore.us-east-1.amazonaws.com")
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-east-1/bedrock-agentcore/aws4_request, \
             SignedHeaders=host, Signature=0",
        )
        .header("content-type", "application/json")
        .body(bytes::Bytes::from(body.to_string()))
        .expect("build the request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, parsed)
}

/// One member of a JSON object as a string, or `""`.
fn text<'a>(body: &'a Value, name: &str) -> &'a str {
    body.get(name).and_then(Value::as_str).unwrap_or("")
}

/// The wire error code of a refusal (`__type` on `restJson1`).
fn error_code(body: &Value) -> &str {
    body.get("__type").and_then(Value::as_str).unwrap_or("")
}

/// The member a refusal names in the `fieldList` a client reads programmatically.
fn refused_member(body: &Value) -> &str {
    body.get("fieldList")
        .and_then(Value::as_array)
        .and_then(|fields| fields.first())
        .map(|field| text(field, "name"))
        .unwrap_or_default()
}

/// How many batch evaluation jobs this emulator holds — what a refusal must have left alone.
fn batch_evaluation_count(engine: &engine::InMemoryEngine) -> usize {
    let state = agentcore::state::service_state(engine).expect("the service state");
    let store = state.lock();
    store.batch_evaluations.len()
}

/// A `cloudWatchLogs` data source naming its groups by name, which every output-configuration
/// row carries so the only thing under test in that row is the output.
fn named_source() -> Value {
    json!({"cloudWatchLogs": {
        "serviceNames": ["checkout-agent"],
        "logGroupNames": ["/acme/agents/checkout"],
    }})
}

/// A start request carrying `source` and, when a row supplies one, `output`.
fn start_request(name: &str, source: Value, output: Option<Value>) -> Value {
    let mut body = json!({"batchEvaluationName": name, "dataSourceConfig": source});
    if let Some(output) = output {
        body["outputConfig"] = output;
    }
    body
}

/// One row: the configuration a start carries and the member it must be refused over, or
/// `None` where the configuration is one AWS starts a job for.
struct Row<'a> {
    case: &'a str,
    source: Value,
    output: Option<Value>,
    /// The member the refusal names, and the whole sentence it is refused with.
    refused: Option<(&'a str, String)>,
}

/// What a result group under the reserved namespace is refused with.
fn reserved_group_sentence() -> String {
    format!(
        "logGroupName must not be under the service-reserved namespace '{RESERVED_NAMESPACE}' \
         (except the default group '{DEFAULT_RESULTS_LOG_GROUP}')."
    )
}

/// The rows of the output-configuration table.
fn output_rows() -> Vec<Row<'static>> {
    vec![
        Row {
            case: "a result group under the reserved namespace",
            source: named_source(),
            output: Some(json!({"cloudWatchConfig": {
                "logGroupName": format!("{RESERVED_NAMESPACE}nightly-results"),
            }})),
            refused: Some(("logGroupName", reserved_group_sentence())),
        },
        Row {
            case: "a result group deeper under the reserved namespace",
            source: named_source(),
            output: Some(json!({"cloudWatchConfig": {
                "logGroupName": format!("{RESERVED_NAMESPACE}team/quality/results"),
                "resultDestination": DEDICATED_LOG_GROUP,
                "metricsNamespace": "Acme/Evaluations",
            }})),
            refused: Some(("logGroupName", reserved_group_sentence())),
        },
        Row {
            case: "the service-managed default group, the documented exception",
            source: named_source(),
            output: Some(json!({"cloudWatchConfig": {
                "logGroupName": DEFAULT_RESULTS_LOG_GROUP,
            }})),
            refused: None,
        },
        Row {
            case: "the namespace itself, which is no name under it",
            source: named_source(),
            output: Some(json!({"cloudWatchConfig": {
                "logGroupName": RESERVED_NAMESPACE.trim_end_matches('/'),
            }})),
            refused: None,
        },
        Row {
            case: "a group of the caller's own",
            source: named_source(),
            output: Some(json!({"cloudWatchConfig": {"logGroupName": "/acme/nightly-results"}})),
            refused: None,
        },
        Row {
            case: "a metrics namespace beginning with the reserved prefix",
            source: named_source(),
            output: Some(json!({"cloudWatchConfig": {"metricsNamespace": "AWS/Bedrock-AgentCore"}})),
            refused: Some((
                "metricsNamespace",
                "metricsNamespace must not use the reserved 'AWS/' prefix.".to_string(),
            )),
        },
        Row {
            case: "a metrics namespace that is exactly the reserved prefix",
            source: named_source(),
            output: Some(json!({"cloudWatchConfig": {"metricsNamespace": "AWS/"}})),
            refused: Some((
                "metricsNamespace",
                "metricsNamespace must not use the reserved 'AWS/' prefix.".to_string(),
            )),
        },
        Row {
            case: "a metrics namespace that merely carries the prefix inside it",
            source: named_source(),
            output: Some(json!({"cloudWatchConfig": {"metricsNamespace": "Acme/AWS/Evaluations"}})),
            refused: None,
        },
        Row {
            case: "a named group beside the source-log-group destination",
            source: named_source(),
            output: Some(json!({"cloudWatchConfig": {
                "resultDestination": SOURCE_LOG_GROUP,
                "logGroupName": "/acme/named-results",
            }})),
            refused: Some((
                "logGroupName",
                "logGroupName must not be specified when resultDestination is SOURCE_LOG_GROUP; \
                 results are written to each session's source log group."
                    .to_string(),
            )),
        },
        Row {
            case: "the source-log-group destination with no group beside it",
            source: named_source(),
            output: Some(json!({"cloudWatchConfig": {"resultDestination": SOURCE_LOG_GROUP}})),
            refused: None,
        },
        Row {
            case: "the source-log-group destination with an empty group, which names none",
            source: named_source(),
            output: Some(json!({"cloudWatchConfig": {
                "resultDestination": SOURCE_LOG_GROUP,
                "logGroupName": "",
            }})),
            refused: None,
        },
        Row {
            case: "a named group beside the dedicated destination",
            source: named_source(),
            output: Some(json!({"cloudWatchConfig": {
                "resultDestination": DEDICATED_LOG_GROUP,
                "logGroupName": "/acme/dedicated-results",
            }})),
            refused: None,
        },
        Row {
            case: "no output configuration at all",
            source: named_source(),
            output: None,
            refused: None,
        },
    ]
}

/// The rows of the data-source table: the two ways one source may name its log groups.
fn source_rows() -> Vec<Row<'static>> {
    let both_ways = (
        "logGroupNamePrefixes",
        "cloudWatchLogs must have exactly one of logGroupNames or logGroupNamePrefixes, not both"
            .to_string(),
    );
    let neither = (
        "logGroupNames",
        "cloudWatchLogs must have exactly one of logGroupNames or logGroupNamePrefixes".to_string(),
    );
    vec![
        Row {
            case: "names only",
            source: named_source(),
            output: None,
            refused: None,
        },
        Row {
            case: "prefixes only",
            source: json!({"cloudWatchLogs": {
                "serviceNames": ["checkout-agent"],
                "logGroupNamePrefixes": ["/acme/agents/"],
            }}),
            output: None,
            refused: None,
        },
        Row {
            case: "names beside prefixes",
            source: json!({"cloudWatchLogs": {
                "serviceNames": ["checkout-agent"],
                "logGroupNames": ["/acme/agents/checkout"],
                "logGroupNamePrefixes": ["/acme/agents/"],
            }}),
            output: None,
            refused: Some(both_ways.clone()),
        },
        Row {
            case: "the modelled maximum of each, together",
            source: json!({"cloudWatchLogs": {
                "serviceNames": ["checkout-agent"],
                "logGroupNames": [
                    "/acme/1", "/acme/2", "/acme/3", "/acme/4", "/acme/5",
                    "/acme/6", "/acme/7", "/acme/8", "/acme/9", "/acme/10",
                ],
                "logGroupNamePrefixes": ["/a/", "/b/", "/c/", "/d/", "/e/"],
            }}),
            output: None,
            refused: Some(both_ways),
        },
        Row {
            case: "neither",
            source: json!({"cloudWatchLogs": {"serviceNames": ["checkout-agent"]}}),
            output: None,
            refused: Some(neither.clone()),
        },
        Row {
            case: "an empty name list, which names no group",
            source: json!({"cloudWatchLogs": {
                "serviceNames": ["checkout-agent"],
                "logGroupNames": [],
            }}),
            output: None,
            refused: Some(neither),
        },
        Row {
            case: "an online evaluation configuration, which names no log group at all",
            source: json!({"onlineEvaluationConfigSource": {
                "onlineEvaluationConfigArn":
                    "arn:aws:bedrock-agentcore:us-east-1:123456789012:online-evaluation-config/quality-0a1b2c3d4e",
            }}),
            output: None,
            refused: None,
        },
    ]
}

/// Drive one table: each row is started, and either refused over the member it names with no
/// job left behind, or accepted as a job the plane holds.
async fn drive(rows: Vec<Row<'_>>) {
    for (at, row) in rows.into_iter().enumerate() {
        let Row {
            case,
            source,
            output,
            refused,
        } = row;
        let (router, engine) = emulator();
        let (status, answered) =
            start_batch_evaluation(&router, start_request(&format!("limits_{at}"), source, output))
                .await;
        match refused {
            Some((member, sentence)) => {
                assert_eq!(
                    status, 400,
                    "case {case:?}: expected HTTP 400 for a configuration AWS starts no job for, got {status} with {answered:?}"
                );
                assert_eq!(
                    error_code(&answered),
                    "ValidationException",
                    "case {case:?}: expected the modelled ValidationException, got {answered:?}"
                );
                assert_eq!(
                    text(&answered, "message"),
                    sentence,
                    "case {case:?}: expected the sentence stating the limit, got {answered:?}"
                );
                assert_eq!(
                    refused_member(&answered),
                    member,
                    "case {case:?}: expected the refusal to name {member} in its fieldList, got {answered:?}"
                );
                assert_eq!(
                    batch_evaluation_count(&engine),
                    0,
                    "case {case:?}: expected a refused start to have started no job, got {answered:?}"
                );
            }
            None => {
                assert_eq!(
                    status, 202,
                    "case {case:?}: expected HTTP 202 for a configuration inside every limit, got {status} with {answered:?}"
                );
                assert_eq!(
                    batch_evaluation_count(&engine),
                    1,
                    "case {case:?}: expected the accepted start to have started one job, got {answered:?}"
                );
            }
        }
    }
}

/// How many evaluators a job may run: "Maximum of 10 evaluators" (source: smithy_query
/// query="operation" operation="StartBatchEvaluation", member `evaluators`), which
/// `EvaluatorList` carries as its `@length(max: 10)` — so the request boundary refuses a longer
/// list before the handler runs, and the RUN multiplies by a list that can never be longer than
/// that. This pins both halves: the bound is in force, and a list up to it is accepted.
#[tokio::test]
async fn a_job_runs_at_most_the_documented_maximum_of_evaluators() {
    // `EvaluatorId`'s built-in alternative, which is the form every row here spells.
    let evaluator = |at: usize| json!({"evaluatorId": format!("Builtin.Evaluator{at}")});
    // (case, how many evaluators the start asks for, whether it is refused)
    let rows: &[(&str, usize, bool)] = &[
        ("none at all", 0, false),
        ("one", 1, false),
        ("the documented maximum", 10, false),
        ("one past the maximum", 11, true),
        ("far past the maximum", 64, true),
    ];
    for (at, (case, asked_for, refused)) in rows.iter().enumerate() {
        let (router, engine) = emulator();
        let mut body = start_request(&format!("evaluators_{at}"), named_source(), None);
        body["evaluators"] = Value::Array((0..*asked_for).map(evaluator).collect());
        let (status, answered) = start_batch_evaluation(&router, body).await;
        if *refused {
            assert_eq!(
                status, 400,
                "case {case:?}: expected HTTP 400 for {asked_for} evaluators, got {status} with {answered:?}"
            );
            assert_eq!(
                error_code(&answered),
                "ValidationException",
                "case {case:?}: expected the modelled ValidationException, got {answered:?}"
            );
            assert!(
                text(&answered, "message").contains("'evaluators'")
                    && text(&answered, "message").contains("length less than or equal to 10"),
                "case {case:?}: expected the refusal to state the bound on evaluators, got {answered:?}"
            );
            assert_eq!(
                batch_evaluation_count(&engine),
                0,
                "case {case:?}: expected a refused start to have started no job"
            );
        } else {
            assert_eq!(
                status, 202,
                "case {case:?}: expected HTTP 202 for {asked_for} evaluators, got {status} with {answered:?}"
            );
            assert_eq!(
                batch_evaluation_count(&engine),
                1,
                "case {case:?}: expected the accepted start to have started one job"
            );
        }
    }
}

/// Where a job's results may be written: the three limits the model documents on
/// `outputConfig`.
#[tokio::test]
async fn an_output_configuration_outside_the_documented_limits_starts_no_job() {
    drive(output_rows()).await;
}

/// How a data source may name its log groups: either way, not both, and one of the two.
#[tokio::test]
async fn a_data_source_names_its_log_groups_one_of_the_two_ways() {
    drive(source_rows()).await;
}
