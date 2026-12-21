// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the BOUNDS and PRECONDITIONS of the AgentCore memory WRITE surface —
//! `CreateEvent` and `IngestData`, the two calls that hand a memory container content — driven
//! over HTTP through the same router the emulator serves with.
//!
//! The rules under test, each holding for every request of the surface rather than for one
//! shape of request:
//!
//! 1. a request whose BODY passes what the endpoint reads is answered with the status alone
//!    (HTTP 413) and nothing that names an error shape, and the write never happens;
//! 2. the DATA a write carries is bounded in bytes: a json payload entry reaching 100 KiB, and
//!    several entries reaching it together, are refused with the modelled
//!    `ValidationException` and nothing is written, while a conversational entry is bounded by
//!    the character length its own member declares instead;
//! 3. content SUBMITTED for long-term extraction goes to a memory that has a memory strategy:
//!    a container with none is refused until it gains one, and the same call is then served.
//!
//! The rows of each span what that rule generalises over: which of the two calls carries the
//! payload, which KIND of payload entry carries the size, whether one entry or several reach
//! the bound, and whether the container has a strategy when the call is made.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore as agentcore;
use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol as control;

use super::harness::{create_memory, label, FIXTURE_STRATEGY};

/// The container every case writes into, and the actor and session it writes for.
const MEMORY: &str = "bounds-memory-0123456789";
/// The container that holds NO memory strategy, which rule 3 is about.
const BARE_MEMORY: &str = "bare-memory-0123456789";
/// See [`MEMORY`].
const ACTOR: &str = "actor-1";

/// The emulator with this service on one shared engine, request authentication off so a test
/// signs nothing.
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(agentcore::EmulatedService::new(Arc::clone(&engine)));
    create_memory(&engine, MEMORY);
    (router, engine)
}

/// Send one request and return its status, its parsed JSON body (`Value::Null` for an empty
/// body) and how many bytes of body the response carried.
async fn send(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> (u16, Value, usize) {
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
    let answered = response.body().len();
    let parsed = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, parsed, answered)
}

/// `CreateEvent`: `POST /memories/{memoryId}/events` carrying `payload`.
async fn create_event(
    router: &MultiServiceRouter,
    memory: &str,
    session: &str,
    payload: Value,
) -> (u16, Value, usize) {
    send(
        router,
        "POST",
        &format!("/memories/{}/events", label(memory)),
        Some(json!({
            "actorId": ACTOR,
            "sessionId": session,
            "eventTimestamp": 1_700_000_000,
            "payload": payload,
        })),
    )
    .await
}

/// `IngestData`: `POST /memories/{memoryId}/ingest` carrying `payload`.
async fn ingest_data(
    router: &MultiServiceRouter,
    memory: &str,
    session: &str,
    payload: Value,
) -> (u16, Value, usize) {
    send(
        router,
        "POST",
        &format!("/memories/{}/ingest", label(memory)),
        Some(json!({
            "actorId": ACTOR,
            "sessionId": session,
            "contentTimestamp": 1_700_000_000,
            "source": {"inline": {"payload": payload}},
        })),
    )
    .await
}

/// How many events the container holds for a session, read back through `ListEvents`.
async fn events_in(router: &MultiServiceRouter, memory: &str, session: &str) -> usize {
    let (status, page, _) = send(
        router,
        "POST",
        &format!(
            "/memories/{}/actor/{}/sessions/{}",
            label(memory),
            label(ACTOR),
            label(session)
        ),
        Some(json!({})),
    )
    .await;
    assert_eq!(
        status, 200,
        "expected HTTP 200 from ListEvents, got {status} with {page:?}"
    );
    page["events"].as_array().map_or(0, Vec::len)
}

/// One `json` payload entry whose content is a string of `characters` characters.
fn json_entry(characters: usize) -> Value {
    json!({"json": {"content": "x".repeat(characters)}})
}

/// One conversational entry of `characters` characters.
fn turn(characters: usize) -> Value {
    json!({"conversational": {"content": {"text": "a".repeat(characters)}, "role": "USER"}})
}

/// RULE 1: a request whose body passes what the endpoint reads is answered with the status
/// alone, and nothing is written.
#[tokio::test]
async fn a_request_past_the_endpoint_cap_is_answered_with_the_status_alone() {
    let (router, _engine) = emulator();

    // Ten mebibytes and a little, carried as one json entry: past what the endpoint reads.
    let (status, body, answered) =
        create_event(&router, MEMORY, "past-the-cap", json!([json_entry(10 * 1024 * 1024)])).await;
    assert_eq!(
        status, 413,
        "case a body past the endpoint's cap: expected HTTP 413, got {status} with {body:?}"
    );
    assert_eq!(
        answered, 0,
        "case a body past the endpoint's cap: expected no body at all, got {answered} bytes"
    );
    assert_eq!(
        events_in(&router, MEMORY, "past-the-cap").await,
        0,
        "case a body past the endpoint's cap: expected no event to be stored"
    );
}

/// RULE 2: the data a write carries is bounded in bytes, and a refused write stores nothing.
#[tokio::test]
async fn the_data_one_write_carries_is_bounded_and_a_refused_write_stores_nothing() {
    let (router, _engine) = emulator();

    // `[{"json":{"content":"…"}}]` is what one json entry costs beyond its own characters, so
    // a content of this length puts the payload exactly at the bound.
    let wrapper = json!([json_entry(0)]).to_string().len();
    let at_the_bound = 102_400 - wrapper;

    // (case, the session, the payload, whether the write is served)
    let rows: [(&str, &str, Value, bool); 5] = [
        (
            "a json entry just below the bound",
            "below",
            json!([json_entry(at_the_bound - 1)]),
            true,
        ),
        (
            "a json entry at the bound",
            "at",
            json!([json_entry(at_the_bound)]),
            false,
        ),
        (
            "two json entries reaching it together",
            "together",
            json!([
                json_entry(at_the_bound / 2),
                json_entry(at_the_bound / 2 + 1)
            ]),
            false,
        ),
        (
            "a conversational entry at its own character maximum, which is not data",
            "text-at",
            json!([turn(100_000)]),
            true,
        ),
        (
            "a conversational entry one character past that maximum",
            "text-past",
            json!([turn(100_001)]),
            false,
        ),
    ];

    for (case, session, payload, served) in rows {
        let (status, body, _) = create_event(&router, MEMORY, session, payload.clone()).await;
        let expected = if served { 201 } else { 400 };
        assert_eq!(
            status, expected,
            "case {case:?}: expected HTTP {expected} from CreateEvent, got {status} with \
             {body:?}"
        );
        assert_eq!(
            events_in(&router, MEMORY, session).await,
            usize::from(served),
            "case {case:?}: expected the event to be stored={served}"
        );
        if !served {
            assert_eq!(
                body["__type"].as_str(),
                Some("ValidationException"),
                "case {case:?}: expected the modelled error, got {body:?}"
            );
        }
    }

    // The same bound on the submission surface, whose payload is carried under its own
    // member: a submission reaching it is refused and ingests nothing.
    let (status, body, _) = ingest_data(
        &router,
        MEMORY,
        "ingest-at",
        json!([json_entry(at_the_bound)]),
    )
    .await;
    assert_eq!(
        status, 400,
        "case a submission at the bound: expected HTTP 400 from IngestData, got {status} with \
         {body:?}"
    );
    assert_eq!(
        body["__type"].as_str(),
        Some("ValidationException"),
        "case a submission at the bound: expected the modelled error, got {body:?}"
    );
    let (status, body, _) = ingest_data(
        &router,
        MEMORY,
        "ingest-below",
        json!([json_entry(at_the_bound / 4)]),
    )
    .await;
    assert_eq!(
        status, 202,
        "case a submission well below the bound: expected HTTP 202 from IngestData, got \
         {status} with {body:?}"
    );
}

/// RULE 3: content submitted for long-term extraction goes to a container that HAS a memory
/// strategy — one with none is refused until it gains one, and the same call is then served.
#[tokio::test]
async fn a_submission_is_refused_until_the_memory_has_a_strategy() {
    let (router, engine) = emulator();
    // A container the account holds whose own record carries NO strategy: there is nowhere
    // for extracted content to go.
    super::harness::create_memory_with_strategies(&engine, BARE_MEMORY, &[]);

    let payload = json!([turn(16)]);
    let (status, refused, _) = ingest_data(&router, BARE_MEMORY, "s1", payload.clone()).await;
    assert_eq!(
        status, 400,
        "case a container with no strategy: expected HTTP 400 from IngestData, got {status} \
         with {refused:?}"
    );
    assert_eq!(
        refused["__type"].as_str(),
        Some("ValidationException"),
        "case a container with no strategy: expected the modelled error, got {refused:?}"
    );
    assert!(
        refused["message"]
            .as_str()
            .unwrap_or_default()
            .contains(BARE_MEMORY),
        "case a container with no strategy: expected the refusal to name the container, got \
         {refused:?}"
    );

    // The container gains a strategy the way the control plane's `UpdateMemory` gives it one,
    // and the SAME call is served.
    let state = control::state::service_state(&*engine).expect("the control plane state");
    {
        let mut store = state.lock();
        let memory = store
            .memories
            .get_mut(BARE_MEMORY)
            .expect("the fixture container");
        memory.strategies.push(control::ops::types::MemoryStrategy {
            strategy_id: FIXTURE_STRATEGY.to_string(),
            name: FIXTURE_STRATEGY.to_string(),
            status: Some(control::state::MEMORY_STRATEGY_STATUS_ACTIVE.to_string()),
            ..Default::default()
        });
    }
    let (status, served, _) = ingest_data(&router, BARE_MEMORY, "s1", payload).await;
    assert_eq!(
        status, 202,
        "case the same call once the container has a strategy: expected HTTP 202, got {status} \
         with {served:?}"
    );
}
