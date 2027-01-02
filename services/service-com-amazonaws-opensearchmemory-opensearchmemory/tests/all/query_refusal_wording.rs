// SPDX-License-Identifier: CC0-1.0

//! The sentences a search refuses a query or a sort clause with.
//!
//! Two rules are pinned here, each over the whole class it holds for, and both checked on
//! the wire because the message is the only member of the refusal that says WHICH field or
//! WHICH count was wrong in prose:
//!
//! * An actor or session field referenced from a `query` or a `sort` clause is refused
//!   with ONE sentence naming the field path as the request wrote it, quoted, and
//!   directing the caller at the top-level actor/session parameters — the same sentence
//!   whatever clause carried the field, whichever of the two fields it was, and whichever
//!   plane the search runs over.
//! * A list of values past the bound that applies to it is refused with the count the
//!   request listed and that bound, in that order, whether the bound is the general one
//!   for a `terms` or `ids` list or the tighter one a `terms` clause on the event-ID field
//!   is held to.
//!
//! Every case drives the service through the same `MultiServiceRouter` the emulator
//! mounts, so each request takes the production walk (deserialize → validate → handle →
//! serialize) over the awsJson1_0 wire. A query is validated before the store is read, so
//! no case here needs a space: the rows that are ACCEPTED are answered as the absent space
//! they name, which is what tells an accepted query from a refused one.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_opensearchmemory_opensearchmemory::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region every request below is signed for.
const REGION: &str = "us-west-2";

/// The status every modelled client refusal of this service goes on the wire as.
const CLIENT_FAULT_STATUS: u16 = 400;

/// A `spaceId` of the modelled form `^sp-[a-f0-9]{12}$`. No space is created here, so a
/// request whose query is ACCEPTED gets as far as this absent space.
const SPACE_ID: &str = "sp-00000000beef";

/// The actor every request below is scoped to.
const ACTOR: &str = "agent-a";

/// One emulator with the OpenSearch Memory service mounted on its own engine.
struct Emulator {
    router: MultiServiceRouter,
}

/// One answered request.
struct Call {
    status: u16,
    body: Value,
    error_type_header: Option<String>,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Signatures are not under test here; the request still carries a SigV4
        // credential scope, because that is what routes it and names its region.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(engine));
        Self { router }
    }

    async fn call(&self, operation: &str, body: Value) -> Call {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("content-type", "application/x-amz-json-1.0")
            .header("x-amz-target", format!("OpenSearchMemory.{operation}"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDTESTOPENSEARCHMEMORY/20261127/{REGION}/osm/aws4_request, \
                     SignedHeaders=host;x-amz-target, Signature=0000"
                ),
            )
            .body(bytes::Bytes::from(
                serde_json::to_vec(&body).expect("serialize the request body"),
            ))
            .expect("build the request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let error_type_header = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        let payload = response.body();
        let body = if payload.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(payload).unwrap_or(Value::Null)
        };
        Call {
            status,
            body,
            error_type_header,
        }
    }
}

impl Call {
    /// The wire error code, from the body's `__type` or the error-type header.
    fn code(&self) -> String {
        self.body
            .get("__type")
            .and_then(Value::as_str)
            .or(self.error_type_header.as_deref())
            .map(|wire| wire.split('#').next_back().unwrap_or(wire).to_string())
            .unwrap_or_default()
    }

    fn reason(&self) -> String {
        self.body
            .get("reason")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }

    fn message(&self) -> String {
        self.body
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }
}

/// A `SearchEvents` request carrying one query, and no sort.
fn search_events(query: Value) -> Value {
    json!({"spaceId": SPACE_ID, "actorId": ACTOR, "query": query})
}

/// A `SearchMemories` request carrying one query, and no sort.
fn search_memories(query: Value) -> Value {
    json!({"spaceId": SPACE_ID, "actorId": ACTOR, "query": query})
}

/// `n` distinct event IDs of the form this service mints.
fn event_ids(count: usize) -> Vec<String> {
    (0..count).map(|nth| format!("ev-{nth:012x}")).collect()
}

/// `n` distinct metadata values, which the general list bound applies to.
fn tags(count: usize) -> Vec<String> {
    (0..count).map(|nth| format!("tag-{nth}")).collect()
}

/// The refusal a request earned: its status, code, `reason` and message.
async fn refusal(operation: &str, body: Value) -> (u16, String, String, String) {
    let answered = Emulator::new().call(operation, body).await;
    (
        answered.status,
        answered.code(),
        answered.reason(),
        answered.message(),
    )
}

/// An actor or session field named anywhere a query or a sort can name one is refused with
/// the one sentence AWS words for that placement, with the field path quoted.
///
/// The rows vary the operation (both planes), the field (actor and session), and the
/// placement: a `term`, a `terms` and an `exists` clause, a `range` clause, a clause nested
/// inside a `bool`, and `sort` written both as a bare field name and as an object.
#[tokio::test]
async fn an_actor_or_session_field_is_refused_with_one_scope_by_sentence() {
    let actor_field = "system_metadata.actor_id";
    let session_field = "system_metadata.session_id";
    let rows: Vec<(&str, &str, &str, Value)> = vec![
        (
            "events, term on the actor field",
            "SearchEvents",
            actor_field,
            search_events(json!({"term": {actor_field: ACTOR}})),
        ),
        (
            "events, term on the session field",
            "SearchEvents",
            session_field,
            search_events(json!({"term": {session_field: "session-one"}})),
        ),
        (
            "events, a bool filter on the actor field",
            "SearchEvents",
            actor_field,
            search_events(json!({"bool": {
                "must": [{"match": {"text": "refund"}}],
                "filter": [{"term": {actor_field: ACTOR}}],
            }})),
        ),
        (
            "events, a bool filter on the session field",
            "SearchEvents",
            session_field,
            search_events(json!({"bool": {
                "must": [{"match": {"text": "refund"}}],
                "filter": [{"term": {session_field: "session-one"}}],
            }})),
        ),
        (
            "events, terms on the actor field",
            "SearchEvents",
            actor_field,
            search_events(json!({"terms": {actor_field: [ACTOR]}})),
        ),
        (
            "events, exists on the session field",
            "SearchEvents",
            session_field,
            search_events(json!({"exists": {"field": session_field}})),
        ),
        (
            "events, range on the actor field",
            "SearchEvents",
            actor_field,
            search_events(json!({"range": {actor_field: {"gte": "now-30d"}}})),
        ),
        (
            "memories, term on the actor field",
            "SearchMemories",
            actor_field,
            search_memories(json!({"term": {actor_field: ACTOR}})),
        ),
        (
            "memories, exists on the session field",
            "SearchMemories",
            session_field,
            search_memories(json!({"exists": {"field": session_field}})),
        ),
        (
            "events, sort by the actor field as a name",
            "SearchEvents",
            actor_field,
            json!({
                "spaceId": SPACE_ID,
                "actorId": ACTOR,
                "query": {"match_all": {}},
                "sort": actor_field,
            }),
        ),
        (
            "events, sort by the session field as an object",
            "SearchEvents",
            session_field,
            json!({
                "spaceId": SPACE_ID,
                "actorId": ACTOR,
                "query": {"match_all": {}},
                "sort": [{session_field: {"order": "asc"}}],
            }),
        ),
        (
            "memories, sort by the actor field as a name",
            "SearchMemories",
            actor_field,
            json!({
                "spaceId": SPACE_ID,
                "actorId": ACTOR,
                "query": {"match_all": {}},
                "sort": [actor_field],
            }),
        ),
    ];

    for (case, operation, field, body) in rows {
        let expected = format!(
            "Field '{field}' cannot be referenced from within query or sort; scope by actor \
             or session with the top-level actorId / sessionIds parameters instead."
        );
        let got = refusal(operation, body).await;
        assert_eq!(
            got,
            (
                CLIENT_FAULT_STATUS,
                "ValidationException".to_string(),
                "nonFilterableField".to_string(),
                expected.clone(),
            ),
            "case {case:?}: expected ({CLIENT_FAULT_STATUS}, ValidationException, \
             nonFilterableField, {expected:?}), got {got:?}"
        );
    }
}

/// A list of values longer than the bound that applies to it is refused with the count the
/// request listed and that bound.
///
/// The rows vary the clause (`terms` and `ids`), the field (the event-ID field, which has
/// its own tighter bound, and a metadata field, which is held to the general one), the
/// plane (the tighter bound is the event plane's alone) and the count, including one just
/// past each bound and one far past it. The bounds themselves come from `SearchQuery`'s
/// doc ("`terms` and `ids` take at most 100 values") and from `SearchEventsInput.query`
/// ("A `terms` clause on `event_ids` can list up to 10 event IDs"), read with
/// `smithy_query(query="doc", shape="SearchEventsInput", member="query")`.
#[tokio::test]
async fn a_value_list_past_its_bound_is_refused_with_the_count_and_the_bound() {
    let rows: Vec<(&str, &str, Value, &str)> = vec![
        (
            "eleven event IDs in a terms clause",
            "SearchEvents",
            search_events(json!({"terms": {"event_ids": event_ids(11)}})),
            "terms list has 11 values; at most 10 are allowed.",
        ),
        (
            "eleven event IDs filtered inside a bool",
            "SearchEvents",
            search_events(json!({"bool": {
                "must": [{"match": {"text": "refund"}}],
                "filter": [{"terms": {"event_ids": event_ids(11)}}],
            }})),
            "terms list has 11 values; at most 10 are allowed.",
        ),
        (
            "forty event IDs in a terms clause",
            "SearchEvents",
            search_events(json!({"terms": {"event_ids": event_ids(40)}})),
            "terms list has 40 values; at most 10 are allowed.",
        ),
        (
            "eleven event IDs in an ids clause",
            "SearchEvents",
            search_events(json!({"ids": {"values": event_ids(11)}})),
            "terms list has 11 values; at most 10 are allowed.",
        ),
        (
            "101 metadata values in a terms clause",
            "SearchEvents",
            search_events(json!({"terms": {"metadata.topic": tags(101)}})),
            "terms list has 101 values; at most 100 are allowed.",
        ),
        (
            "101 memory IDs in an ids clause",
            "SearchMemories",
            search_memories(json!({"ids": {"values": tags(101)}})),
            "terms list has 101 values; at most 100 are allowed.",
        ),
        (
            "150 metadata values on the memory plane",
            "SearchMemories",
            search_memories(json!({"terms": {"metadata.topic": tags(150)}})),
            "terms list has 150 values; at most 100 are allowed.",
        ),
    ];

    for (case, operation, body, expected) in rows {
        let got = refusal(operation, body).await;
        assert_eq!(
            got,
            (
                CLIENT_FAULT_STATUS,
                "ValidationException".to_string(),
                "queryBodyTooLarge".to_string(),
                expected.to_string(),
            ),
            "case {case:?}: expected ({CLIENT_FAULT_STATUS}, ValidationException, \
             queryBodyTooLarge, {expected:?}), got {got:?}"
        );
    }
}

/// A list AT its bound is accepted, so the sentences above are the refusal of a list past
/// the bound and not of the bound itself: each row gets as far as the absent space it
/// names, which only an accepted query reaches.
#[tokio::test]
async fn a_value_list_at_its_bound_is_accepted() {
    let rows: Vec<(&str, &str, Value)> = vec![
        (
            "ten event IDs in a terms clause",
            "SearchEvents",
            search_events(json!({"terms": {"event_ids": event_ids(10)}})),
        ),
        (
            "100 metadata values in a terms clause",
            "SearchEvents",
            search_events(json!({"terms": {"metadata.topic": tags(100)}})),
        ),
        (
            "eleven memory IDs in an ids clause, which no tighter bound holds",
            "SearchMemories",
            search_memories(json!({"ids": {"values": tags(11)}})),
        ),
    ];

    for (case, operation, body) in rows {
        let got = refusal(operation, body).await;
        assert_eq!(
            got.1,
            "ResourceNotFoundException",
            "case {case:?}: expected the accepted query to reach the absent space, got {got:?}"
        );
    }
}
