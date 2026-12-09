// SPDX-License-Identifier: CC0-1.0

//! `ListRecommendations`, the recommendation plane's listing.
//!
//! RULES under test:
//!
//! * a listing reports the recommendation jobs this plane holds, each as the modelled
//!   `RecommendationSummary` of the record `StartRecommendation` persisted;
//! * a job whose agent traces are supplied INLINE (`agentTraces.sessionSpans`) is accepted
//!   and answered 202 like any other, however many spans it carries, and is then paged by a
//!   walk like any other job;
//! * the page carries at most `maxResults` summaries, a `nextToken` is present only while
//!   jobs remain after the page, and following that chain reports every held job exactly
//!   once — so a walk terminates on a page with no token whatever page size it asks for;
//! * `statusFilter` keeps the jobs whose status at that instant is the one asked for, read
//!   off the same clock a read of the job reads it off;
//! * `RecommendationSummary$createdAt` / `$updatedAt` carry `@timestampFormat("date-time")`,
//!   so both are RFC 3339 date-time STRINGS on this service's restJson1 wire, never the epoch
//!   number the protocol defaults to;
//! * a `nextToken` this listing did not issue is refused 400 `ValidationException`;
//! * listing changes nothing: the same walk repeated reports the same jobs.
//!
//! Every case drives real HTTP through the same `MultiServiceRouter` the emulator serves
//! with, so the route, the status codes and the `restJson1` body are exercised and not just
//! the handler function.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use aws_smithy_types::date_time::Format;
use aws_smithy_types::DateTime;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::harness::label;
use service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore as agentcore;

/// The emulator, with request authentication off so a test signs nothing, plus the shared
/// engine so a case can age a stored job's clock without waiting for a lifecycle span.
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(agentcore::EmulatedService::new(Arc::clone(&engine)));
    (router, engine)
}

/// Send one request and return its status and parsed JSON body (`Value::Null` for an empty
/// body). The SigV4 credential scope is what routes the request to this service.
async fn send(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body.map_or_else(bytes::Bytes::new, |v| bytes::Bytes::from(v.to_string()));
    let request = http::Request::builder()
        .method(method)
        .uri(format!(
            "https://bedrock-agentcore.us-east-1.amazonaws.com{path}"
        ))
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-east-1/bedrock-agentcore/aws4_request, \
             SignedHeaders=host, Signature=0",
        )
        .header("content-type", "application/json")
        .body(payload)
        .expect("build the request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, parsed)
}

/// Agent traces given inline, as `AgentTracesConfig`'s `sessionSpans` member carries them:
/// OpenTelemetry spans with the log records attached to them, which the model types as
/// documents.
fn session_spans(count: usize) -> Value {
    Value::Array(
        (0..count)
            .map(|index| {
                json!({
                    "name": format!("invoke_agent Support {index}"),
                    "spanId": format!("{index:016x}"),
                    "traceId": format!("{index:032x}"),
                    "startTimeUnixNano": "1700000000000000000",
                    "attributes": {"gen_ai.system": "bedrock-agentcore"},
                    "logRecords": [
                        {"eventName": "gen_ai.user.message", "body": {"content": "where is my order"}},
                        {"eventName": "gen_ai.choice", "body": {"content": "it ships tuesday"}},
                    ],
                })
            })
            .collect(),
    )
}

/// `StartRecommendation`: `POST /recommendations`, answering 202 with the id it minted.
async fn start_recommendation(router: &MultiServiceRouter, name: &str, spans: usize) -> String {
    let (status, started) = send(
        router,
        "POST",
        "/recommendations",
        Some(json!({
            "name": name,
            "type": "SYSTEM_PROMPT_RECOMMENDATION",
            "recommendationConfig": {"systemPromptRecommendationConfig": {
                "systemPrompt": {"text": "You are a careful checkout assistant."},
                "agentTraces": {"sessionSpans": session_spans(spans)},
                "evaluationConfig": {"evaluators": [
                    {"evaluatorArn": "arn:aws:bedrock-agentcore:::evaluator/Builtin.Helpfulness"}
                ]},
            }},
        })),
    )
    .await;
    assert_eq!(
        status, 202,
        "starting {name:?}: expected HTTP 202 from StartRecommendation, got {status} with \
         {started:?}"
    );
    started["recommendationId"]
        .as_str()
        .unwrap_or_else(|| panic!("StartRecommendation reported no id: {started:?}"))
        .to_string()
}

/// `ListRecommendations`: `GET /recommendations`, with the query members a row asks for.
async fn list_recommendations(
    router: &MultiServiceRouter,
    max_results: Option<usize>,
    next_token: Option<&str>,
    status_filter: Option<&str>,
) -> (u16, Value) {
    let mut query: Vec<String> = Vec::new();
    if let Some(max_results) = max_results {
        query.push(format!("maxResults={max_results}"));
    }
    if let Some(token) = next_token {
        // Escaped the way an AWS SDK escapes a query value, so a base64 token's `+`, `/`
        // and `=` reach the server as part of the value rather than as URI syntax.
        query.push(format!("nextToken={}", label(token)));
    }
    if let Some(status) = status_filter {
        query.push(format!("status={status}"));
    }
    let path = if query.is_empty() {
        "/recommendations".to_string()
    } else {
        format!("/recommendations?{}", query.join("&"))
    };
    send(router, "GET", &path, None).await
}

/// The summaries a page carries.
fn summaries(body: &Value) -> Vec<Value> {
    body["recommendationSummaries"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// The `nextToken` a page carries, or `None` on the last page.
fn next_token(body: &Value) -> Option<String> {
    body.get("nextToken")
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// Walk the whole listing at `max_results`, with `status_filter` when a row asks for one, and
/// return the pages it answered. The walk follows the token chain and refuses to run away: a
/// chain that does not terminate is a failure of the rule under test, not a reason to loop.
async fn walk(
    case: &str,
    router: &MultiServiceRouter,
    max_results: Option<usize>,
    status_filter: Option<&str>,
) -> Vec<Vec<Value>> {
    let mut pages: Vec<Vec<Value>> = Vec::new();
    let mut token: Option<String> = None;
    loop {
        let (status, body) =
            list_recommendations(router, max_results, token.as_deref(), status_filter).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from ListRecommendations on page {}, got {status} \
             with {body:?}",
            pages.len() + 1
        );
        let page = summaries(&body);
        if let Some(limit) = max_results {
            assert!(
                page.len() <= limit,
                "case {case:?}: expected at most {limit} summaries on page {}, got {}",
                pages.len() + 1,
                page.len()
            );
        }
        token = next_token(&body);
        pages.push(page);
        match &token {
            None => return pages,
            Some(_) => assert!(
                pages.len() < 64,
                "case {case:?}: expected the nextToken chain to terminate, still had one after \
                 {} pages",
                pages.len()
            ),
        }
    }
}

/// The ids a walk reported, in the order the pages reported them.
fn walked_ids(pages: &[Vec<Value>]) -> Vec<String> {
    pages
        .iter()
        .flatten()
        .map(|summary| {
            summary["recommendationId"]
                .as_str()
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

/// Move a stored job's lifecycle clock `by` further into the past — the instant it was
/// started — so a case reaches the far side of a lifecycle span without waiting for it.
/// This is the test reaching into the store the handlers share, not an emulator behaviour.
fn age_recommendation(engine: &engine::InMemoryEngine, id: &str, by: Duration) {
    let state = agentcore::state::service_state(engine).expect("the service state");
    let mut store = state.lock();
    let job = store
        .recommendations
        .get_mut(id)
        .expect("the recommendation that was just started");
    job.created_at -= by;
}

/// A walk at every page size reports each started job exactly once and ends on a page with
/// no `nextToken`.
///
/// Rows differ along the page size the walk asks for — `maxResults` is `@range(1..100)`
/// (source: `smithy_query(query="operation", operation="ListRecommendations")`), so both
/// bounds, a size that divides the list, one that does not and a request naming no size at
/// all are walked over the same state.
#[tokio::test]
async fn a_walk_at_any_page_size_reports_each_started_job_exactly_once() {
    let (router, _engine) = emulator();

    // Six jobs, started one after another, each carrying a different number of inline spans.
    let mut started: Vec<String> = Vec::new();
    for index in 0..6 {
        started.push(start_recommendation(&router, &format!("job_{index}"), index).await);
    }
    let all: BTreeSet<String> = started.iter().cloned().collect();
    assert_eq!(
        all.len(),
        started.len(),
        "the fixture must start six distinct jobs, got {started:?}"
    );

    // (case, the page size walked at, how many pages that size cuts six jobs into)
    let cases: [(&str, Option<usize>, usize); 5] = [
        ("one job per page", Some(1), 6),
        ("the size the recorded walk uses", Some(2), 3),
        ("a size that does not divide the list", Some(4), 2),
        ("the whole list in one page", Some(100), 1),
        ("no page size asked for", None, 1),
    ];

    for (case, max_results, expected_pages) in cases {
        let pages = walk(case, &router, max_results, None).await;
        assert_eq!(
            pages.len(),
            expected_pages,
            "case {case:?}: expected {expected_pages} pages for six jobs, got {} ({:?})",
            pages.len(),
            pages.iter().map(Vec::len).collect::<Vec<_>>()
        );
        let ids = walked_ids(&pages);
        let distinct: BTreeSet<String> = ids.iter().cloned().collect();
        assert_eq!(
            distinct.len(),
            ids.len(),
            "case {case:?}: expected no recommendationId on two pages, got {ids:?}"
        );
        assert_eq!(
            distinct, all,
            "case {case:?}: expected the walk to report every started job, got {ids:?}"
        );
        // Newest first: the last job started is the first the walk reports.
        assert_eq!(
            ids.first().map(String::as_str),
            started.last().map(String::as_str),
            "case {case:?}: expected the newest job first, got {ids:?}"
        );
    }
}

/// Every member of a summary is the stored job's own, and a listed job is the one
/// `GetRecommendation` reports.
#[tokio::test]
async fn a_summary_reports_the_job_that_was_started() {
    let (router, engine) = emulator();
    let id = start_recommendation(&router, "reported_job", 2).await;

    let (status, page) = list_recommendations(&router, None, None, None).await;
    assert_eq!(
        status, 200,
        "expected HTTP 200 from ListRecommendations, got {status} with {page:?}"
    );
    let listed = summaries(&page);
    assert_eq!(
        listed.len(),
        1,
        "expected the one started job to be listed, got {page:?}"
    );
    let summary = &listed[0];

    // Both timestamp members carry `@timestampFormat("date-time")`, so each is an RFC 3339
    // string a client can read — not the epoch number restJson1 would otherwise default to.
    for name in ["createdAt", "updatedAt"] {
        let reported = &summary[name];
        let rendered = reported.as_str().unwrap_or_else(|| {
            panic!("member {name:?}: expected an RFC 3339 date-time string, got {reported:?}")
        });
        assert!(
            DateTime::from_str(rendered, Format::DateTime).is_ok(),
            "member {name:?}: expected a value parsing as a date-time, got {rendered:?}"
        );
    }

    let (status, read) = send(&router, "GET", &format!("/recommendations/{id}"), None).await;
    assert_eq!(
        status, 200,
        "expected HTTP 200 from GetRecommendation, got {status} with {read:?}"
    );
    // The members `RecommendationSummary` shares with a read of the job agree with it
    // (source: smithy_query query="shape" shape="RecommendationSummary").
    for member in [
        "recommendationId",
        "recommendationArn",
        "name",
        "type",
        "status",
        "createdAt",
        "updatedAt",
    ] {
        assert_eq!(
            summary.get(member),
            read.get(member),
            "member {member:?}: expected the summary to report what the read reports, got \
             {summary:?} against {read:?}"
        );
    }
    // A summary carries the job's identity and lifecycle, not the configuration it was
    // started with.
    assert_eq!(
        summary.get("recommendationConfig"),
        None,
        "expected no recommendationConfig on a summary, got {summary:?}"
    );

    // Listing is a read: the job is still reported the same way afterwards.
    let (status, again) = list_recommendations(&router, None, None, None).await;
    assert_eq!(
        status, 200,
        "expected HTTP 200 from the second listing, got {status} with {again:?}"
    );
    assert_eq!(
        summaries(&again),
        listed,
        "expected the second listing to report the same page, got {again:?}"
    );

    // The status a summary reports follows the clock, exactly as a read of the job does:
    // the job is aged past both lifecycle spans and listed again.
    age_recommendation(&engine, &id, Duration::from_secs(600));
    let (status, aged) = list_recommendations(&router, None, None, None).await;
    assert_eq!(
        status, 200,
        "expected HTTP 200 after the job's lifecycle came due, got {status} with {aged:?}"
    );
    assert_eq!(
        summaries(&aged)[0]["status"].as_str(),
        Some("COMPLETED"),
        "expected the summary to report the transition the clock made due, got {aged:?}"
    );
}

/// `statusFilter` reports only the jobs of that status, and the chain it pages still
/// terminates.
///
/// Rows span the values `RecommendationStatus` declares (PENDING | IN_PROGRESS | COMPLETED |
/// FAILED | DELETING, source: `smithy_query(query="shape", shape="RecommendationStatus")`):
/// three jobs are aged to one point of the lifecycle each, so every status this plane can
/// report has a row, and the two it reports for no job are rows that report nothing.
#[tokio::test]
async fn a_status_filter_reports_only_the_jobs_of_that_status() {
    let (router, engine) = emulator();

    // (the job, how far past its start it is aged) — 0 s is still PENDING, one span in it is
    // IN_PROGRESS, two spans in it has run to its end.
    let pending = start_recommendation(&router, "pending_job", 1).await;
    let running = start_recommendation(&router, "running_job", 1).await;
    let finished = start_recommendation(&router, "finished_job", 1).await;
    age_recommendation(&engine, &running, Duration::from_secs(4));
    age_recommendation(&engine, &finished, Duration::from_secs(60));

    // (case, the status filtered on, the jobs it reports)
    let cases: Vec<(&str, &str, Vec<&str>)> = vec![
        ("PENDING", "PENDING", vec![pending.as_str()]),
        ("IN_PROGRESS", "IN_PROGRESS", vec![running.as_str()]),
        ("COMPLETED", "COMPLETED", vec![finished.as_str()]),
        ("FAILED", "FAILED", vec![]),
        ("DELETING", "DELETING", vec![]),
    ];

    for (case, status_filter, expected) in cases {
        // Paged at one job per page, so the filter and the paging are exercised together.
        let pages = walk(case, &router, Some(1), Some(status_filter)).await;
        let ids = walked_ids(&pages);
        let reported: Vec<&str> = ids.iter().map(String::as_str).collect();
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the jobs of that status, got {ids:?}"
        );
        // One job per page and at most one job of each status, so each filtered walk is a
        // single page carrying no token at all.
        assert_eq!(
            pages.len(),
            1,
            "case {case:?}: expected the filtered walk to end on its first page, got {pages:?}"
        );
    }

    // With no filter, all three are reported.
    let pages = walk("no filter", &router, Some(2), None).await;
    assert_eq!(
        walked_ids(&pages).len(),
        3,
        "case \"no filter\": expected every job to be reported, got {pages:?}"
    );
}

/// A `nextToken` this listing did not issue is refused 400 `ValidationException`, and a token
/// one page issued still resumes the walk.
///
/// Rows differ along how the token is wrong: it is not base64 at all, it is base64 of
/// something else, or it belongs to ANOTHER listing of this service.
#[tokio::test]
async fn a_next_token_this_listing_did_not_issue_is_refused() {
    let (router, _engine) = emulator();
    for index in 0..3 {
        start_recommendation(&router, &format!("token_job_{index}"), 1).await;
    }

    let (status, page) = list_recommendations(&router, Some(2), None, None).await;
    assert_eq!(
        status, 200,
        "expected HTTP 200 from the first page, got {status} with {page:?}"
    );
    let issued = next_token(&page).expect("the first page of three jobs resumes");

    // (case, the token sent)
    let cases: Vec<(&str, String)> = vec![
        ("not base64", "not-a-token".to_string()),
        (
            "base64 of something else",
            aws_smithy_types::base64::encode("1"),
        ),
        (
            "a token of another listing",
            aws_smithy_types::base64::encode("batch-evaluations:1"),
        ),
    ];

    for (case, token) in cases {
        let (status, refused) = list_recommendations(&router, Some(2), Some(&token), None).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400 for {token:?}, got {status} with {refused:?}"
        );
        assert_eq!(
            refused["__type"].as_str(),
            Some("ValidationException"),
            "case {case:?}: expected ValidationException, got {refused:?}"
        );
    }

    // The token the page itself issued resumes it, and that page ends the walk.
    let (status, resumed) = list_recommendations(&router, Some(2), Some(&issued), None).await;
    assert_eq!(
        status, 200,
        "resuming: expected HTTP 200, got {status} with {resumed:?}"
    );
    assert_eq!(
        summaries(&resumed).len(),
        1,
        "resuming: expected the one job left, got {resumed:?}"
    );
    assert_eq!(
        next_token(&resumed),
        None,
        "resuming: expected no token on the last page, got {resumed:?}"
    );
}

/// The recorded sequence itself: three jobs started with their agent traces supplied INLINE,
/// then one walk at `maxResults=2`.
///
/// Each start is answered 202 with an id of the modelled form — nothing of the request is
/// ingested, analysed or waited for, so the call that starts a job is as prompt as any other
/// write of this plane — and the walk then pages the three jobs: at least two pages, at most
/// two summaries each, every id on exactly one page, and no `nextToken` on the last page.
///
/// Rows differ along how much the inline traces carry: `AgentTracesConfig$sessionSpans`
/// targets `Spans`, `@length(1..20000)` of `Span` documents (source:
/// `smithy_query(query="shape", shape="AgentTracesConfig")`), so the three jobs are started
/// with one span, a handful, and a count well past what a recorded trace carries.
#[tokio::test]
async fn jobs_started_with_inline_traces_are_paged_by_a_walk() {
    let (router, _engine) = emulator();

    // (the job's name, how many inline spans its traces carry)
    let fixtures: [(&str, usize); 3] = [
        ("inline_one", 1),
        ("inline_handful", 5),
        ("inline_many", 500),
    ];
    let mut started: Vec<String> = Vec::new();
    for (name, spans) in fixtures {
        started.push(start_recommendation(&router, name, spans).await);
    }
    let all: BTreeSet<String> = started.iter().cloned().collect();
    assert_eq!(
        all.len(),
        started.len(),
        "expected three distinct jobs, got {started:?}"
    );

    let pages = walk("the recorded walk", &router, Some(2), None).await;
    assert!(
        pages.len() >= 2,
        "expected at least two pages for three jobs at two per page, got {:?}",
        pages.iter().map(Vec::len).collect::<Vec<_>>()
    );
    for (at, page) in pages.iter().enumerate() {
        assert!(
            page.len() <= 2,
            "page {}: expected at most two summaries, got {}",
            at + 1,
            page.len()
        );
    }
    let ids = walked_ids(&pages);
    let distinct: BTreeSet<String> = ids.iter().cloned().collect();
    assert_eq!(
        distinct.len(),
        ids.len(),
        "expected no recommendationId on two pages, got {ids:?}"
    );
    assert_eq!(
        distinct, all,
        "expected every started job on exactly one page, got {ids:?}"
    );
}

/// A plane holding no job at all answers an empty page with no token — the listing reports
/// state, so there is nothing to report before anything is started.
#[tokio::test]
async fn an_empty_plane_answers_an_empty_page() {
    let (router, _engine) = emulator();
    let (status, page) = list_recommendations(&router, Some(2), None, None).await;
    assert_eq!(
        status, 200,
        "expected HTTP 200 from an empty listing, got {status} with {page:?}"
    );
    assert!(
        summaries(&page).is_empty(),
        "expected no summaries before any job is started, got {page:?}"
    );
    assert_eq!(
        next_token(&page),
        None,
        "expected no nextToken from an empty listing, got {page:?}"
    );
}
