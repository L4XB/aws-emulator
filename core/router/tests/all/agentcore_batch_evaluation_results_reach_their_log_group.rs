// SPDX-License-Identifier: CC0-1.0

//! A started batch evaluation EVALUATES the sessions its source log groups hold and writes one
//! result per session where its output configuration says the results go.
//!
//! The rule under test: **a batch evaluation job reads the agent sessions out of the CloudWatch
//! Logs groups its `dataSourceConfig` names — whether it names them outright or by prefix,
//! narrowed to the service and the sessions its filter admits — writes ONE result event per
//! session it evaluated into the destination its `outputConfig` resolved to (the group the
//! request named, the group this service manages for results, or the very group that session's
//! spans were read from), counts those sessions in `evaluationResults`, and settles in a
//! terminal status.** Until it does, a client that starts a job and then reads CloudWatch Logs
//! for its results finds nothing there, and one polling `GetBatchEvaluation` for completion
//! waits for a job that never finishes.
//!
//! Two crates have to agree for one row to hold, which is why this suite lives here: CloudWatch
//! Logs holds the groups, the streams and the events on both sides of the job — the agent spans
//! it reads and the results it writes — and the AgentCore data plane owns the job that reads and
//! writes them.
//!
//! The rows differ along what the rule generalises over: how the source names its groups (by
//! name and by prefix), how many groups and sessions are in play, which `ResultDestination` the
//! results go to (a group the caller named, the group the service manages when the request named
//! none, and back to the source group), and what narrows the sessions (a session filter, and a
//! span belonging to another service in the same group). Each row also asserts that a session the
//! job was NOT to evaluate has no result anywhere, so a row cannot pass by writing a result for
//! everything in the group.
//!
//! Every clock-owed move — the job settling, a result arriving in a group — is POLLED for until
//! it holds, never slept for, and the deadline is generous: a row asserts that the run HAPPENS,
//! not how fast this host runs.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request here is signed for.
const REGION: &str = "us-east-1";

/// The signing name the AgentCore data plane shares with its control plane.
const AGENTCORE: &str = "bedrock-agentcore";

/// The `X-Amz-Target` prefix the CloudWatch Logs model names an operation under.
const LOGS_TARGET_PREFIX: &str = "Logs_20140328";

/// The log group this service manages for results when a request names none: the
/// "service-managed default group" of its reserved `/aws/bedrock-agentcore/evaluations/`
/// namespace (source: smithy_query query="shape" shape="CloudWatchOutputConfig", member
/// `logGroupName`), stated here as a client derives it rather than read off the service.
const DEFAULT_RESULTS_LOG_GROUP: &str =
    "/aws/bedrock-agentcore/evaluations/batch-evaluations/results/default";

/// The statuses a batch evaluation job has finished in (source: smithy_query query="shape"
/// shape="BatchEvaluationStatus").
const TERMINAL_STATUSES: [&str; 4] = ["COMPLETED", "COMPLETED_WITH_ERRORS", "FAILED", "STOPPED"];

/// How long a run is waited for before a row gives up, and how often it looks again. Generous
/// on purpose: the deadline is here so a failure is a failure rather than a hang.
const DEADLINE: Duration = Duration::from_secs(60);
const POLL: Duration = Duration::from_millis(50);

/// The emulator with the two services this suite exercises, mounted on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them.
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(engine),
    );
    router
}

/// A SigV4 `Authorization` header whose credential scope names `service`, which is what routes
/// the request. The signature is never checked: request authentication is off.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{REGION}/{service}/\
         aws4_request, SignedHeaders=host, Signature=00000000000000000000000000000000000000\
         00000000000000000000000000"
    )
}

/// Call one CloudWatch Logs operation, answered with its status and parsed body.
async fn logs(router: &MultiServiceRouter, operation: &str, request: &Value) -> (u16, Value) {
    let http_request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("logs.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("{LOGS_TARGET_PREFIX}.{operation}"))
        .header("authorization", authorization("logs"))
        .body(Bytes::from(request.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(http_request).await;
    let status = response.status().as_u16();
    let payload: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, payload)
}

/// Call one CloudWatch Logs operation that must succeed, and answer its payload.
async fn logs_ok(router: &MultiServiceRouter, case: &str, operation: &str, request: &Value) -> Value {
    let (status, payload) = logs(router, operation, request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from logs {operation}, got {status} with {payload}"
    );
    payload
}

/// Call one AgentCore data-plane operation over its REST surface, answered with its status and
/// parsed body.
async fn agentcore(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: Option<&Value>,
) -> (u16, Value) {
    let payload = body.map_or_else(Bytes::new, |body| Bytes::from(body.to_string()));
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://{AGENTCORE}.{REGION}.amazonaws.com{path}"))
        .header("host", format!("{AGENTCORE}.{REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header("authorization", authorization(AGENTCORE))
        .body(payload)
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, parsed)
}

/// One member of a JSON object as a string, or `""`.
fn text<'a>(body: &'a Value, name: &str) -> &'a str {
    body.get(name).and_then(Value::as_str).unwrap_or("")
}

/// One agent span as a trace record of a source log group: the service it belongs to on the
/// resource, the session it belongs to on the span's own attributes — the shape an agent's
/// traces carry those attributes in (`serviceNames` "matches the `service.name` resource
/// attribute in its traces", source: smithy_query query="shape"
/// shape="CloudWatchLogsSourceConfig").
fn span(service_name: &str, session_id: &str, name: &str) -> String {
    json!({
        "resource": {"attributes": {"service.name": service_name}},
        "name": name,
        "attributes": {"session.id": session_id},
    })
    .to_string()
}

/// Hold one log group with the spans `spans` in it, as an agent's traces would be.
async fn given_source_group(
    router: &MultiServiceRouter,
    case: &str,
    log_group: &str,
    spans: &[String],
) {
    logs_ok(
        router,
        case,
        "CreateLogGroup",
        &json!({"logGroupName": log_group}),
    )
    .await;
    logs_ok(
        router,
        case,
        "CreateLogStream",
        &json!({"logGroupName": log_group, "logStreamName": "spans"}),
    )
    .await;
    let at = i64::try_from(
        ::std::time::SystemTime::now()
            .duration_since(::std::time::SystemTime::UNIX_EPOCH)
            .expect("an instant after the epoch")
            .as_millis(),
    )
    .expect("an instant a log event can carry");
    let events: Vec<Value> = spans
        .iter()
        .map(|message| json!({"timestamp": at, "message": message}))
        .collect();
    logs_ok(
        router,
        case,
        "PutLogEvents",
        &json!({
            "logGroupName": log_group,
            "logStreamName": "spans",
            "logEvents": events,
        }),
    )
    .await;
}

/// Read `GetBatchEvaluation` until the job has finished AND its counters report the sessions
/// its run was to evaluate, or the deadline passes; answer whatever it reported then.
///
/// Both halves are polled for, never slept for: the status is the clock's and the counters are
/// the run's, so a host that takes its time over either must not make a row fail.
async fn once_settled(
    router: &MultiServiceRouter,
    case: &str,
    id: &str,
    evaluated: i64,
) -> Value {
    let giving_up_at = Instant::now() + DEADLINE;
    loop {
        let (status, read) = agentcore(
            router,
            "GET",
            &format!("/evaluations/batch-evaluate/{id}"),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetBatchEvaluation, got {status} with {read}"
        );
        let settled = TERMINAL_STATUSES.contains(&text(&read, "status"))
            && read["evaluationResults"]["totalNumberOfSessions"].as_i64() == Some(evaluated);
        if settled || Instant::now() >= giving_up_at {
            return read;
        }
        ::tokio::time::sleep(POLL).await;
    }
}

/// The events of `log_group` carrying `marker`, read the way a client reads a job's results:
/// `FilterLogEvents` with the marker as the pattern's one term. An absent group answers no
/// event, which is what a destination nothing was written to is.
async fn results_in(
    router: &MultiServiceRouter,
    log_group: &str,
    marker: &str,
) -> Vec<Value> {
    let (status, payload) = logs(
        router,
        "FilterLogEvents",
        &json!({"logGroupName": log_group, "filterPattern": format!("\"{marker}\"")}),
    )
    .await;
    if status != 200 {
        return Vec::new();
    }
    payload["events"].as_array().cloned().unwrap_or_default()
}

/// Look again until `log_group` carries `expected` events for `marker`, or the deadline passes.
async fn results_once_written(
    router: &MultiServiceRouter,
    log_group: &str,
    marker: &str,
    expected: usize,
) -> Vec<Value> {
    let giving_up_at = Instant::now() + DEADLINE;
    loop {
        let events = results_in(router, log_group, marker).await;
        if events.len() >= expected || Instant::now() >= giving_up_at {
            return events;
        }
        ::tokio::time::sleep(POLL).await;
    }
}

/// One row of the table.
struct Row<'a> {
    case: &'a str,
    /// The source log groups the row holds, each with the spans in it.
    groups: Vec<(String, Vec<String>)>,
    /// The `dataSourceConfig` the start carries.
    source: Value,
    /// The `outputConfig` the start carries, or `None` to carry none at all.
    output: Option<Value>,
    /// The results the run must leave behind: the log group each one lands in, and the session
    /// it is the result for.
    expected_results: Vec<(String, &'a str)>,
    /// Sessions in those groups the job was NOT to evaluate, which must have no result in any
    /// of the groups the row touches.
    unevaluated: Vec<&'a str>,
}

/// The service whose traces every row evaluates, and a second one whose spans share a group.
const AGENT: &str = "checkout-agent";
const OTHER_AGENT: &str = "search-agent";

fn rows() -> Vec<Row<'static>> {
    vec![
        Row {
            case: "a result group the request named, for the sessions of one source group",
            groups: vec![(
                "/acme/agents/checkout".to_string(),
                vec![
                    span(AGENT, "session-alpha", "invoke_agent"),
                    span(AGENT, "session-alpha", "invoke_tool"),
                    span(AGENT, "session-beta", "invoke_agent"),
                ],
            )],
            source: json!({"cloudWatchLogs": {
                "serviceNames": [AGENT],
                "logGroupNames": ["/acme/agents/checkout"],
            }}),
            output: Some(json!({"cloudWatchConfig": {"logGroupName": "/acme/nightly-results"}})),
            expected_results: vec![
                ("/acme/nightly-results".to_string(), "session-alpha"),
                ("/acme/nightly-results".to_string(), "session-beta"),
            ],
            unevaluated: Vec::new(),
        },
        Row {
            case: "the group this service manages, where the request named none",
            groups: vec![(
                "/acme/agents/support".to_string(),
                vec![span(AGENT, "session-gamma", "invoke_agent")],
            )],
            source: json!({"cloudWatchLogs": {
                "serviceNames": [AGENT],
                "logGroupNames": ["/acme/agents/support"],
            }}),
            output: None,
            expected_results: vec![(DEFAULT_RESULTS_LOG_GROUP.to_string(), "session-gamma")],
            unevaluated: Vec::new(),
        },
        Row {
            case: "back into the source group the spans were read from",
            groups: vec![(
                "/acme/agents/refunds".to_string(),
                vec![span(AGENT, "session-delta", "invoke_agent")],
            )],
            source: json!({"cloudWatchLogs": {
                "serviceNames": [AGENT],
                "logGroupNames": ["/acme/agents/refunds"],
            }}),
            output: Some(json!({"cloudWatchConfig": {"resultDestination": "SOURCE_LOG_GROUP"}})),
            expected_results: vec![("/acme/agents/refunds".to_string(), "session-delta")],
            unevaluated: Vec::new(),
        },
        Row {
            case: "every group a prefix matches, each session into the named result group",
            groups: vec![
                (
                    "/acme/fleet/one".to_string(),
                    vec![span(AGENT, "session-epsilon", "invoke_agent")],
                ),
                (
                    "/acme/fleet/two".to_string(),
                    vec![span(AGENT, "session-zeta", "invoke_agent")],
                ),
                (
                    "/acme/elsewhere/three".to_string(),
                    vec![span(AGENT, "session-eta", "invoke_agent")],
                ),
            ],
            source: json!({"cloudWatchLogs": {
                "serviceNames": [AGENT],
                "logGroupNamePrefixes": ["/acme/fleet/"],
            }}),
            output: Some(json!({"cloudWatchConfig": {"logGroupName": "/acme/fleet-results"}})),
            expected_results: vec![
                ("/acme/fleet-results".to_string(), "session-epsilon"),
                ("/acme/fleet-results".to_string(), "session-zeta"),
            ],
            // The group outside the prefix is no source of this job, so its session is not
            // evaluated.
            unevaluated: vec!["session-eta"],
        },
        Row {
            case: "only the sessions the filter names",
            groups: vec![(
                "/acme/agents/filtered".to_string(),
                vec![
                    span(AGENT, "session-theta", "invoke_agent"),
                    span(AGENT, "session-iota", "invoke_agent"),
                ],
            )],
            source: json!({"cloudWatchLogs": {
                "serviceNames": [AGENT],
                "logGroupNames": ["/acme/agents/filtered"],
                "filterConfig": {"sessionIds": ["session-theta"]},
            }}),
            output: Some(json!({"cloudWatchConfig": {"logGroupName": "/acme/filtered-results"}})),
            expected_results: vec![("/acme/filtered-results".to_string(), "session-theta")],
            unevaluated: vec!["session-iota"],
        },
        Row {
            case: "only the service the source names, where another writes to the same group",
            groups: vec![(
                "/acme/agents/shared".to_string(),
                vec![
                    span(AGENT, "session-kappa", "invoke_agent"),
                    span(OTHER_AGENT, "session-lambda", "invoke_agent"),
                ],
            )],
            source: json!({"cloudWatchLogs": {
                "serviceNames": [AGENT],
                "logGroupNames": ["/acme/agents/shared"],
            }}),
            output: Some(json!({"cloudWatchConfig": {"logGroupName": "/acme/shared-results"}})),
            expected_results: vec![("/acme/shared-results".to_string(), "session-kappa")],
            unevaluated: vec!["session-lambda"],
        },
    ]
}

/// Every row of the table: the job reads its sources, writes one result per session it
/// evaluated where its output configuration says, counts them, and settles.
#[tokio::test]
async fn a_batch_evaluation_writes_one_result_per_session_where_its_output_says() {
    for (at, row) in rows().into_iter().enumerate() {
        let Row {
            case,
            groups,
            source,
            output,
            expected_results,
            unevaluated,
        } = row;
        let router = build_router();
        for (log_group, spans) in &groups {
            given_source_group(&router, case, log_group, spans).await;
        }

        let mut request = json!({
            "batchEvaluationName": format!("results_{at}"),
            "dataSourceConfig": source,
            "evaluators": [{"evaluatorId": "Builtin.Helpfulness"}],
        });
        if let Some(output) = output {
            request["outputConfig"] = output;
        }
        let (status, started) = agentcore(
            &router,
            "POST",
            "/evaluations/batch-evaluate",
            Some(&request),
        )
        .await;
        assert_eq!(
            status, 202,
            "case {case:?}: expected 202 from StartBatchEvaluation, got {status} with {started}"
        );
        let id = text(&started, "batchEvaluationId").to_string();
        let stream = format!("run-{id}");

        // The job settles, and its counters report exactly the sessions it evaluated.
        let evaluated = i64::try_from(expected_results.len()).expect("a small count");
        let settled = once_settled(&router, case, &id, evaluated).await;
        assert_eq!(
            text(&settled, "status"),
            "COMPLETED",
            "case {case:?}: expected the job to settle as COMPLETED, got {settled}"
        );
        let counted = settled["evaluationResults"].clone();
        assert_eq!(
            counted["totalNumberOfSessions"].as_i64(),
            Some(evaluated),
            "case {case:?}: expected {evaluated} session(s) to be evaluated, got {settled}"
        );
        assert_eq!(
            counted["numberOfSessionsCompleted"].as_i64(),
            Some(evaluated),
            "case {case:?}: expected every evaluated session to be counted completed, got {settled}"
        );
        assert_eq!(
            counted["numberOfSessionsFailed"].as_i64(),
            Some(0),
            "case {case:?}: expected no session to be counted failed, got {settled}"
        );

        // One result per session, in the group the output configuration resolved to, in the
        // stream of the job's own run.
        for (log_group, session) in &expected_results {
            let expected_here = expected_results
                .iter()
                .filter(|(group, _)| group == log_group)
                .count();
            let events = results_once_written(&router, log_group, &id, expected_here).await;
            let naming: Vec<&Value> = events
                .iter()
                .filter(|event| {
                    event["message"]
                        .as_str()
                        .is_some_and(|message| message.contains(session))
                })
                .collect();
            assert_eq!(
                naming.len(),
                1,
                "case {case:?}: expected exactly one result for {session} in {log_group}, got \
                 {events:?}"
            );
            let result = naming[0];
            assert_eq!(
                result["logStreamName"].as_str(),
                Some(stream.as_str()),
                "case {case:?}: expected the result for {session} in the stream of the job's own \
                 run, got {result}"
            );
            let reported: Value = serde_json::from_str(result["message"].as_str().unwrap_or(""))
                .unwrap_or(Value::Null);
            assert_eq!(
                text(&reported, "sessionId"),
                *session,
                "case {case:?}: expected the result to name the session it is for, got {result}"
            );
            assert_eq!(
                text(&reported, "batchEvaluationId"),
                id,
                "case {case:?}: expected the result to name the job that evaluated it, got \
                 {result}"
            );
        }

        // A session the job was not to evaluate has no result anywhere this row touched.
        let touched: Vec<String> = groups
            .iter()
            .map(|(log_group, _)| log_group.clone())
            .chain(expected_results.iter().map(|(group, _)| group.clone()))
            .chain([DEFAULT_RESULTS_LOG_GROUP.to_string()])
            .collect();
        for session in &unevaluated {
            for log_group in &touched {
                let events = results_in(&router, log_group, session).await;
                let results: Vec<&Value> = events
                    .iter()
                    .filter(|event| {
                        event["message"]
                            .as_str()
                            .is_some_and(|message| message.contains(&id))
                    })
                    .collect();
                assert!(
                    results.is_empty(),
                    "case {case:?}: expected no result for {session}, which this job was not to \
                     evaluate, got {results:?} in {log_group}"
                );
            }
        }
    }
}
