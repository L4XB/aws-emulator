// SPDX-License-Identifier: CC0-1.0

//! `SearchMemories`: what a search of a space's memories answers, and what it refuses.
//!
//! Every case drives the service through the same `MultiServiceRouter` the emulator mounts,
//! so each request takes the production walk (deserialize → validate → handle → serialize)
//! over the awsJson1_0 wire. Nothing here waits on the clock: the moves the store owes
//! (`CREATING` -> `ACTIVE`, and the indexing that makes a memory searchable) are brought
//! due — or pushed out of reach — through the store itself, which is exactly what the clock
//! reaching or not reaching the stored due instant does.
//!
//! The rule under test: a search answers, from the space it names, the memories of that
//! ACTOR that the space still serves — narrowed to the strategies its selectors pick — that
//! the request's validated query matches, each rendered from the stored record, ranked as
//! `sort` asks or by relevance when it asks for nothing, and paged by `maxResults` and the
//! cursor it hands back. Each table row below is one input the rule covers.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_opensearchmemory_opensearchmemory::state as osm_state;
use service_com_amazonaws_opensearchmemory_opensearchmemory::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region every request below is signed for.
const REGION: &str = "us-west-2";

/// The actor whose memories the searches below read.
const ACTOR: &str = "agent-a";

/// Another actor in the same space, whose memories no search for [`ACTOR`] may return.
const OTHER_ACTOR: &str = "agent-b";

/// `2026-01-01T00:00:00Z` as epoch seconds. The seeded memories are stamped one minute
/// apart from here, so a case about ORDER reads distinct instants rather than whatever the
/// host clock happened to hand several creates in the same millisecond.
const BASE_EPOCH_SECONDS: i64 = 1_767_225_600;

/// One emulator with the OpenSearch Memory service mounted on a shared engine.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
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
        // Signatures are not under test here; the request still carries a SigV4 credential
        // scope, because that is what routes it and names its region.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        Self { router, engine }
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

    /// Bring the space status move the clock owes due, the way the passage of time would:
    /// the due instant lives on the record, so moving it into the past is exactly what the
    /// clock reaching it does.
    fn bring_pending_due(&self) {
        let state = osm_state::service_state(&*self.engine).expect("the service state");
        let mut store = state.lock();
        for space in store.spaces.values_mut() {
            if let Some(pending) = space.pending.as_mut() {
                pending.due = SystemTime::UNIX_EPOCH;
            }
        }
    }

    /// Bring the indexing of every memory of every space due, without waiting for it.
    fn bring_indexing_due(&self) {
        let state = osm_state::service_state(&*self.engine).expect("the service state");
        let mut store = state.lock();
        for space in store.spaces.values_mut() {
            for memory in space.memories.values_mut() {
                memory.pending_index = None;
            }
        }
    }

    /// Push one memory's indexing out of reach, so a search that must not see a memory
    /// still being indexed is observed without depending on how fast the host runs.
    fn defer_indexing(&self, space_id: &str, memory_id: &str) {
        self.with_memory(space_id, memory_id, |memory| {
            memory.pending_index = Some(SystemTime::now() + Duration::from_secs(3600));
        });
    }

    /// Bring one memory's expiry into the past, the way the passage of time would.
    fn expire_memory(&self, space_id: &str, memory_id: &str) {
        self.with_memory(space_id, memory_id, |memory| {
            memory.expires_at_millis = Some(0);
        });
    }

    /// Stamp one memory's instants, so a case about order reads instants it chose.
    fn stamp(&self, space_id: &str, memory_id: &str, created_seconds: i64, updated_seconds: i64) {
        self.with_memory(space_id, memory_id, |memory| {
            memory.created_at_millis = created_seconds * 1000;
            memory.updated_at_millis = updated_seconds * 1000;
        });
    }

    fn with_memory(
        &self,
        space_id: &str,
        memory_id: &str,
        change: impl FnOnce(&mut osm_state::memories::StoredMemory),
    ) {
        let state = osm_state::service_state(&*self.engine).expect("the service state");
        let mut store = state.lock();
        if let Some(memory) = store
            .spaces
            .get_mut(space_id)
            .and_then(|space| space.memories.get_mut(memory_id))
        {
            change(memory);
        }
    }

    /// Put the space into `status` without waiting, so a search of a space that no longer
    /// serves its memories can be observed.
    fn force_status(&self, space_id: &str, status: osm_state::SpaceStatus) {
        let state = osm_state::service_state(&*self.engine).expect("the service state");
        let mut store = state.lock();
        if let Some(space) = store.spaces.get_mut(space_id) {
            space.status = status;
            space.pending = None;
        }
    }

    /// A fresh `ACTIVE` space declaring `strategies`.
    async fn active_space(&self, case: &str, strategies: Value) -> String {
        let created = self
            .call(
                "CreateSpace",
                json!({"name": "agent memory", "memoryStrategies": strategies}),
            )
            .await;
        let space_id = created.ok(case)["spaceId"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        self.bring_pending_due();
        space_id
    }

    /// One stored memory, answered with the `memoryId` the service minted for it.
    async fn create_memory(&self, case: &str, request: Value) -> String {
        let created = self.call("CreateMemory", request).await;
        created.ok(case)["memory"]["memoryId"]
            .as_str()
            .unwrap_or_default()
            .to_string()
    }

    async fn search(&self, request: Value) -> Call {
        self.call("SearchMemories", request).await
    }
}

impl Call {
    fn ok(&self, case: &str) -> &Value {
        assert_eq!(
            self.status, 200,
            "case {case:?}: expected HTTP 200, got {} with body {}",
            self.status, self.body
        );
        &self.body
    }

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

    /// The names a `ValidationException` blames, from its `fieldList`.
    fn blamed_fields(&self) -> Vec<String> {
        self.body
            .get("fieldList")
            .and_then(Value::as_array)
            .map(|fields| {
                fields
                    .iter()
                    .filter_map(|field| field.get("name").and_then(Value::as_str))
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default()
    }

    fn results(&self, case: &str) -> &Vec<Value> {
        self.ok(case)["memories"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: memories must be a list, got {}", self.body))
    }

    /// The `memoryId` of every result, in the order the response lists them.
    fn hit_ids(&self, case: &str) -> Vec<String> {
        self.results(case)
            .iter()
            .map(|hit| hit["memoryId"].as_str().unwrap_or_default().to_string())
            .collect()
    }

    /// The same ids, sorted, for a case that is about WHICH memories match rather than
    /// about their order.
    fn matched(&self, case: &str) -> Vec<String> {
        let mut ids = self.hit_ids(case);
        ids.sort();
        ids
    }

    fn next_token(&self) -> Option<String> {
        self.body
            .get("nextToken")
            .and_then(Value::as_str)
            .map(str::to_string)
    }
}

/// The strategies every seeded space declares: two of one type, so a selector that names
/// the type alone and one that names a strategy of it answer differently.
fn strategies() -> Value {
    json!([
        {"type": "SEMANTIC", "name": "user-facts"},
        {"type": "SEMANTIC", "name": "trip-facts"},
        {"type": "SUMMARY", "name": "session-summary"},
    ])
}

/// The store every table below reads: one space holding five memories, one of them another
/// actor's.
struct Seeded {
    emulator: Emulator,
    space_id: String,
    /// `memoryId` by the short name the cases use.
    memories: BTreeMap<&'static str, String>,
}

impl Seeded {
    async fn new(case: &str) -> Self {
        let emulator = Emulator::new();
        let space_id = emulator.active_space(case, strategies()).await;
        let mut memories = BTreeMap::new();

        for (name, strategy, actor, content, metadata) in [
            (
                "name",
                "user-facts",
                ACTOR,
                "the customer's name is Dana",
                json!({"topic": "profile"}),
            ),
            (
                "refund",
                "user-facts",
                ACTOR,
                "the customer asked to refund the order on the credit card",
                json!({"topic": "billing"}),
            ),
            (
                "trip",
                "trip-facts",
                ACTOR,
                "the customer flies to Berlin in March",
                json!({"topic": "travel"}),
            ),
            (
                "summary",
                "session-summary",
                ACTOR,
                "the session covered a refund and a password reset",
                json!({"topic": "billing"}),
            ),
            (
                "other-actor",
                "user-facts",
                OTHER_ACTOR,
                "the customer asked to refund the order on the credit card",
                json!({"topic": "billing"}),
            ),
        ] {
            let memory_id = emulator
                .create_memory(
                    case,
                    json!({
                        "spaceId": space_id,
                        "name": strategy,
                        "actorId": actor,
                        "sessionId": "session-one",
                        "content": content,
                        "metadata": metadata,
                    }),
                )
                .await;
            // Distinct instants, one minute apart in the order the memories were seeded,
            // which is also the order the service minted their ids in.
            let at = BASE_EPOCH_SECONDS + 60 * memories.len() as i64;
            emulator.stamp(&space_id, &memory_id, at, at);
            memories.insert(name, memory_id);
        }

        // "The operation returns before the memory is searchable": every seeded memory is
        // indexed before the cases read it, except where a case defers one again.
        emulator.bring_indexing_due();

        Self {
            emulator,
            space_id,
            memories,
        }
    }

    fn id(&self, name: &str) -> String {
        self.memories
            .get(name)
            .unwrap_or_else(|| panic!("the seeded memory {name}"))
            .clone()
    }

    /// The ids the cases expect, sorted the way [`Call::matched`] sorts them.
    fn expect(&self, names: &[&str]) -> Vec<String> {
        let mut ids: Vec<String> = names.iter().map(|name| self.id(name)).collect();
        ids.sort();
        ids
    }

    async fn search(&self, query: Value) -> Call {
        self.emulator
            .search(json!({
                "spaceId": self.space_id,
                "actorId": ACTOR,
                "query": query,
                "maxResults": 100,
            }))
            .await
    }
}

/// `2026-01-01T00:00:00Z`-style text for an epoch second, without pulling in a date
/// library: the cases only need the instants this file itself stamps.
fn iso(epoch_seconds: i64) -> String {
    ::aws_smithy_types::DateTime::from_secs(epoch_seconds)
        .fmt(::aws_smithy_types::date_time::Format::DateTime)
        .expect("render the instant")
}

/// Each supported query type, over the same store, matches the memories it names and no
/// others.
///
/// The query types are the ones `SearchQuery`'s own doc lists as supported
/// (`smithy_query(query="doc",shape="SearchQuery")`); the rows differ in form (a bare
/// string, an object with a boost), in what they read (memory text, a metadata tag, a
/// memory ID, an instant) and in how they compose (`bool`, `hybrid`, `function_score`).
#[tokio::test]
async fn each_supported_query_type_matches_the_memories_it_names() {
    let case = "query types";
    let seeded = Seeded::new(case).await;
    let name_id = seeded.id("name");
    let trip_id = seeded.id("trip");

    let rows: Vec<(&str, Value, Vec<&str>)> = vec![
        (
            "match_all",
            json!({"match_all": {}}),
            vec!["name", "refund", "trip", "summary"],
        ),
        (
            "match on memory_text",
            json!({"match": {"memory_text": "refund"}}),
            vec!["refund", "summary"],
        ),
        (
            "match with a boost",
            json!({"match": {"memory_text": {"query": "Berlin", "boost": 3}}}),
            vec!["trip"],
        ),
        (
            "match_phrase",
            json!({"match_phrase": {"memory_text": "credit card"}}),
            vec!["refund"],
        ),
        (
            "match_phrase no memory carries contiguously",
            json!({"match_phrase": {"memory_text": "card credit"}}),
            vec![],
        ),
        (
            "term on a metadata tag",
            json!({"term": {"metadata.topic": "billing"}}),
            vec!["refund", "summary"],
        ),
        (
            "term on memory text",
            json!({"term": {"memory_text": "berlin"}}),
            vec!["trip"],
        ),
        (
            "ids",
            json!({"ids": {"values": [name_id, trip_id]}}),
            vec!["name", "trip"],
        ),
        (
            "exists on a metadata tag",
            json!({"exists": {"field": "metadata.topic"}}),
            vec!["name", "refund", "trip", "summary"],
        ),
        (
            "exists on a metadata tag nothing carries",
            json!({"exists": {"field": "metadata.absent"}}),
            vec![],
        ),
        (
            "range on created_at, as an ISO 8601 instant",
            json!({"range": {"system_metadata.created_at": {"gte": iso(BASE_EPOCH_SECONDS + 120)}}}),
            vec!["trip", "summary"],
        ),
        (
            "range on updated_at, as epoch milliseconds",
            json!({"range": {"system_metadata.updated_at": {
                "lt": (BASE_EPOCH_SECONDS + 60) * 1000,
            }}}),
            vec!["name"],
        ),
        (
            "bool must with must_not",
            json!({"bool": {
                "must": [{"match": {"memory_text": "refund"}}],
                "must_not": [{"term": {"metadata.topic": "billing"}}],
            }}),
            vec![],
        ),
        (
            "bool must with filter",
            json!({"bool": {
                "must": [{"match": {"memory_text": "customer"}}],
                "filter": [{"term": {"metadata.topic": "travel"}}],
            }}),
            vec!["trip"],
        ),
        (
            "bool should",
            json!({"bool": {"should": [
                {"match": {"memory_text": "Dana"}},
                {"term": {"metadata.topic": "travel"}},
            ]}}),
            vec!["name", "trip"],
        ),
        (
            "constant_score",
            json!({"constant_score": {
                "filter": {"term": {"metadata.topic": "profile"}},
                "boost": 3,
            }}),
            vec!["name"],
        ),
        (
            "boosting",
            json!({"boosting": {
                "positive": {"match": {"memory_text": "refund"}},
                "negative": {"term": {"metadata.topic": "profile"}},
                "negative_boost": 0.2,
            }}),
            vec!["refund", "summary"],
        ),
        (
            "function_score with a decay on created_at",
            json!({"function_score": {
                "query": {"match": {"memory_text": "refund"}},
                "functions": [{"gauss": {"system_metadata.created_at": {"scale": "30d"}}}],
            }}),
            vec!["refund", "summary"],
        ),
        (
            "neural on memory_vector",
            json!({"neural": {"memory_vector": {"query_text": "Berlin", "k": 5}}}),
            vec!["trip"],
        ),
        (
            "hybrid",
            json!({"hybrid": {"queries": [
                {"match": {"memory_text": "Dana"}},
                {"match": {"memory_text": "Berlin"}},
            ]}}),
            vec!["name", "trip"],
        ),
    ];

    for (row, query, expected) in rows {
        let answered = seeded.search(query.clone()).await;
        assert_eq!(
            answered.matched(row),
            seeded.expect(&expected),
            "case {case:?}/{row:?}: the query {query} matched the wrong memories; the answer \
             was {}",
            answered.body
        );
        // No search for this actor ever reaches another actor's memory, whatever it asks.
        assert!(
            !answered.hit_ids(row).contains(&seeded.id("other-actor")),
            "case {case:?}/{row:?}: a search for {ACTOR} returned {OTHER_ACTOR}'s memory"
        );
    }
}

/// A field a search of memories cannot read is refused rather than evaluated, with the
/// `reason` the model declares for it — and a field it CAN read is accepted.
///
/// The names are `SearchQuery`'s own: "In `SearchMemories`, query memory text as
/// `memory_text` and embeddings as `memory_vector`. In `SearchEvents`, use `text` and
/// `vector`", and `SearchMemories`'s `query` doc, "You can't use the actor and session
/// fields `system_metadata.actor_id` and `system_metadata.session_id` here."
#[tokio::test]
async fn a_field_a_search_of_memories_cannot_read_is_refused() {
    let case = "fields";
    let seeded = Seeded::new(case).await;

    let rows: [(&str, &str, Option<&str>); 8] = [
        ("memory text", "memory_text", None),
        ("memory embeddings", "memory_vector", None),
        ("a metadata tag", "metadata.topic", None),
        ("creation instant", "system_metadata.created_at", None),
        // The event plane's own field names, which name nothing on this one.
        ("the event text field", "text", Some("unknownField")),
        ("the event id field", "event_ids", Some("unknownField")),
        (
            "the actor field",
            "system_metadata.actor_id",
            Some("nonFilterableField"),
        ),
        (
            "the session field",
            "system_metadata.session_id",
            Some("nonFilterableField"),
        ),
    ];

    for (row, field, refused) in rows {
        let answered = seeded.search(json!({"term": {field: "x"}})).await;
        match refused {
            None => {
                answered.ok(&format!("{case}/{row}"));
            }
            Some(reason) => {
                assert_eq!(
                    (answered.status, answered.code().as_str(), answered.reason()),
                    (400, "ValidationException", reason.to_string()),
                    "case {case:?}/{row:?}: expected HTTP 400 ValidationException ({reason}) \
                     for {field}, got {} with body {}",
                    answered.status,
                    answered.body
                );
                assert_eq!(
                    answered.blamed_fields(),
                    vec!["query".to_string()],
                    "case {case:?}/{row:?}: expected the query member blamed, got {}",
                    answered.body
                );
            }
        }
    }
}

/// One row of the selector table: the selectors a request carries, and either the memories
/// the search must answer or the `reason` the selectors earn.
struct SelectorRow {
    row: &'static str,
    selectors: Option<Value>,
    expected: Vec<&'static str>,
    refused: bool,
}

/// `memoryStrategies` narrows a search to the strategies its selectors pick, and a name
/// that is not a declared strategy OF THAT TYPE is refused.
#[tokio::test]
async fn a_selector_narrows_the_search_to_the_strategies_it_picks() {
    let case = "selectors";
    let seeded = Seeded::new(case).await;

    let rows = [
        SelectorRow {
            row: "no selectors searches every strategy",
            selectors: None,
            expected: vec!["name", "refund", "trip", "summary"],
            refused: false,
        },
        SelectorRow {
            row: "a type alone searches every strategy of it",
            selectors: Some(json!([{"memoryType": "SEMANTIC"}])),
            expected: vec!["name", "refund", "trip"],
            refused: false,
        },
        SelectorRow {
            row: "one named strategy of a type",
            selectors: Some(json!([{
                "memoryType": "SEMANTIC",
                "memoryStrategyNames": ["trip-facts"],
            }])),
            expected: vec!["trip"],
            refused: false,
        },
        SelectorRow {
            row: "two selectors of different types",
            selectors: Some(json!([
                {"memoryType": "SEMANTIC", "memoryStrategyNames": ["user-facts"]},
                {"memoryType": "SUMMARY"},
            ])),
            expected: vec!["name", "refund", "summary"],
            refused: false,
        },
        SelectorRow {
            row: "a type the space declares no strategy of",
            selectors: Some(json!([{"memoryType": "CUSTOM"}])),
            expected: vec![],
            refused: false,
        },
        SelectorRow {
            row: "a name declared under another type",
            selectors: Some(json!([{
                "memoryType": "SUMMARY",
                "memoryStrategyNames": ["user-facts"],
            }])),
            expected: vec![],
            refused: true,
        },
        SelectorRow {
            row: "a name the space never declared",
            selectors: Some(json!([{
                "memoryType": "SEMANTIC",
                "memoryStrategyNames": ["never-declared"],
            }])),
            expected: vec![],
            refused: true,
        },
    ];

    for row in rows {
        let mut request = json!({
            "spaceId": seeded.space_id,
            "actorId": ACTOR,
            "query": {"match_all": {}},
            "maxResults": 100,
        });
        if let Some(selectors) = row.selectors.clone() {
            request["memoryStrategies"] = selectors;
        }
        let answered = seeded.emulator.search(request).await;
        if row.refused {
            assert_eq!(
                (answered.status, answered.code().as_str(), answered.reason()),
                (400, "ValidationException", "fieldValidationFailed".to_string()),
                "case {case:?}/{:?}: expected HTTP 400 ValidationException \
                 (fieldValidationFailed), got {} with body {}",
                row.row,
                answered.status,
                answered.body
            );
            assert_eq!(
                answered.blamed_fields(),
                vec!["memoryStrategies".to_string()],
                "case {case:?}/{:?}: expected the memoryStrategies member blamed, got {}",
                row.row,
                answered.body
            );
            continue;
        }
        assert_eq!(
            answered.matched(row.row),
            seeded.expect(&row.expected),
            "case {case:?}/{:?}: the selectors {:?} matched the wrong memories; the answer \
             was {}",
            row.row,
            row.selectors,
            answered.body
        );
    }
}

/// A memory the space no longer serves is left out, and a space that serves no memories at
/// all answers the one refusal every read of its contents answers.
#[tokio::test]
async fn a_memory_the_space_does_not_serve_is_left_out() {
    let case = "not served";
    let seeded = Seeded::new(case).await;

    // "Memories past their expiry ... are left out of the results."
    seeded
        .emulator
        .expire_memory(&seeded.space_id, &seeded.id("name"));
    // "The operation returns before the memory is searchable": one still being indexed is
    // not in a ranking yet.
    seeded
        .emulator
        .defer_indexing(&seeded.space_id, &seeded.id("trip"));

    let answered = seeded.search(json!({"match_all": {}})).await;
    assert_eq!(
        answered.matched(case),
        seeded.expect(&["refund", "summary"]),
        "case {case:?}: an expired memory or one still being indexed was returned; the answer \
         was {}",
        answered.body
    );

    // A space that no longer serves its contents, and one that never did.
    for (row, status) in [
        ("deleting", osm_state::SpaceStatus::Deleting),
        ("creating", osm_state::SpaceStatus::Creating),
    ] {
        seeded.emulator.force_status(&seeded.space_id, status);
        let answered = seeded.search(json!({"match_all": {}})).await;
        assert_eq!(
            (answered.status, answered.code().as_str()),
            (404, "ResourceNotFoundException"),
            "case {case:?}/{row:?}: expected HTTP 404 ResourceNotFoundException, got {} with \
             body {}",
            answered.status,
            answered.body
        );
    }

    // A space that does not exist at all answers the same way.
    let answered = seeded
        .emulator
        .search(json!({
            "spaceId": "sp-000000000000",
            "actorId": ACTOR,
            "query": {"match_all": {}},
        }))
        .await;
    assert_eq!(
        (answered.status, answered.code().as_str()),
        (404, "ResourceNotFoundException"),
        "case {case:?}/unknown space: expected HTTP 404 ResourceNotFoundException, got {} with \
         body {}",
        answered.status,
        answered.body
    );
}

/// `sort` orders the results as it asks, and relevance orders them when it asks for
/// nothing.
#[tokio::test]
async fn sort_orders_the_results_as_it_asks() {
    let case = "sort";
    let seeded = Seeded::new(case).await;
    // One memory updated later than it was created, so the two time fields order the same
    // memories differently.
    seeded.emulator.stamp(
        &seeded.space_id,
        &seeded.id("name"),
        BASE_EPOCH_SECONDS,
        BASE_EPOCH_SECONDS + 10_000,
    );

    let rows: Vec<(&str, Option<Value>, Vec<&str>)> = vec![
        (
            "created_at ascending",
            Some(json!({"system_metadata.created_at": "asc"})),
            vec!["name", "refund", "trip", "summary"],
        ),
        (
            "created_at descending",
            Some(json!({"system_metadata.created_at": {"order": "desc"}})),
            vec!["summary", "trip", "refund", "name"],
        ),
        (
            "updated_at descending",
            Some(json!([{"system_metadata.updated_at": "desc"}])),
            vec!["name", "summary", "trip", "refund"],
        ),
        (
            "relevance, with no sort",
            None,
            // The shortest memory carrying the term covers most of its text, so it ranks
            // first; `_score` counts down by default.
            vec!["name", "refund", "trip", "summary"],
        ),
    ];

    for (row, sort, expected) in rows {
        let mut request = json!({
            "spaceId": seeded.space_id,
            "actorId": ACTOR,
            "query": {"match_all": {}},
            "maxResults": 100,
        });
        if let Some(sort) = sort.clone() {
            request["sort"] = sort;
        }
        let answered = seeded.emulator.search(request).await;
        if row == "relevance, with no sort" {
            // Every memory matches `match_all` at the same score, so the tie-break — the
            // creation order of the records — is what the order shows.
            assert_eq!(
                answered.hit_ids(row),
                expected
                    .iter()
                    .map(|name| seeded.id(name))
                    .collect::<Vec<String>>(),
                "case {case:?}/{row:?}: expected the seeding order, got {}",
                answered.body
            );
            continue;
        }
        assert_eq!(
            answered.hit_ids(row),
            expected
                .iter()
                .map(|name| seeded.id(name))
                .collect::<Vec<String>>(),
            "case {case:?}/{row:?}: the sort {sort:?} ordered the results wrongly; the answer \
             was {}",
            answered.body
        );
    }
}

/// A page is resumed only by the cursor THIS search issued: the pages together are the
/// whole ranking, the last page carries no cursor, and a cursor from another search is
/// refused.
#[tokio::test]
async fn a_page_is_resumed_only_by_the_cursor_this_search_issued() {
    let case = "paging";
    let seeded = Seeded::new(case).await;

    let mut seen: Vec<String> = Vec::new();
    let mut token: Option<String> = None;
    for page in 0..3 {
        let mut request = json!({
            "spaceId": seeded.space_id,
            "actorId": ACTOR,
            "query": {"match_all": {}},
            "sort": {"system_metadata.created_at": "asc"},
            "maxResults": 2,
        });
        if let Some(cursor) = token.clone() {
            request["nextToken"] = json!(cursor);
        }
        let answered = seeded.emulator.search(request).await;
        let row = format!("{case}/page {page}");
        seen.extend(answered.hit_ids(&row));
        token = answered.next_token();
        if page < 1 {
            assert!(
                token.is_some(),
                "case {row:?}: expected a cursor while results remain, got {}",
                answered.body
            );
        }
        if token.is_none() {
            break;
        }
    }
    assert_eq!(
        seen,
        ["name", "refund", "trip", "summary"]
            .iter()
            .map(|name| seeded.id(name))
            .collect::<Vec<String>>(),
        "case {case:?}: the pages together must be the whole ranking, once each"
    );
    assert!(
        token.is_none(),
        "case {case:?}: expected no cursor once the ranking is exhausted, got {token:?}"
    );

    // A cursor names a position in ONE ranking: presented to another query, to another
    // strategy selection, or garbled, it names none.
    let issued = seeded
        .emulator
        .search(json!({
            "spaceId": seeded.space_id,
            "actorId": ACTOR,
            "query": {"match_all": {}},
            "maxResults": 1,
        }))
        .await
        .next_token()
        .expect("a cursor for a search with results left");
    let rows: Vec<(&str, Value)> = vec![
        (
            "another query",
            json!({
                "spaceId": seeded.space_id,
                "actorId": ACTOR,
                "query": {"match": {"memory_text": "refund"}},
                "maxResults": 1,
                "nextToken": issued,
            }),
        ),
        (
            "another strategy selection",
            json!({
                "spaceId": seeded.space_id,
                "actorId": ACTOR,
                "query": {"match_all": {}},
                "memoryStrategies": [{"memoryType": "SEMANTIC"}],
                "maxResults": 1,
                "nextToken": issued,
            }),
        ),
        (
            "a token this service never issued",
            json!({
                "spaceId": seeded.space_id,
                "actorId": ACTOR,
                "query": {"match_all": {}},
                "maxResults": 1,
                "nextToken": "not-a-cursor",
            }),
        ),
    ];
    for (row, request) in rows {
        let answered = seeded.emulator.search(request).await;
        assert_eq!(
            (answered.status, answered.code().as_str(), answered.reason()),
            (400, "ValidationException", "invalidNextToken".to_string()),
            "case {case:?}/{row:?}: expected HTTP 400 ValidationException (invalidNextToken), \
             got {} with body {}",
            answered.status,
            answered.body
        );
    }
}

/// Every result is rendered from the stored record: the projection a search answers is the
/// one a read of that memory answers, plus the relevance score.
#[tokio::test]
async fn a_result_renders_the_stored_memory() {
    let case = "projection";
    let seeded = Seeded::new(case).await;

    let answered = seeded
        .search(json!({"match": {"memory_text": "Berlin"}}))
        .await;
    let results = answered.results(case);
    assert_eq!(
        results.len(),
        1,
        "case {case:?}: expected the one memory carrying the term, got {}",
        answered.body
    );
    let hit = &results[0];
    let read = seeded
        .emulator
        .call(
            "GetMemory",
            json!({"spaceId": seeded.space_id, "memoryId": seeded.id("trip")}),
        )
        .await;
    let stored = &read.ok(case)["memory"];

    for member in [
        "memoryId",
        "memoryType",
        "strategyName",
        "content",
        "systemMetadata",
        "metadata",
    ] {
        assert_eq!(
            hit[member], stored[member],
            "case {case:?}/{member:?}: a search result must render what a read of the memory \
             renders, got {} against {}",
            hit[member], stored[member]
        );
    }
    assert!(
        hit["score"].as_f64().is_some_and(|score| score > 0.0),
        "case {case:?}: expected a positive relevance score, got {}",
        hit["score"]
    );
    // "Absent for a memory created directly with CreateMemory."
    assert!(
        hit.get("sourceEventIds").is_none(),
        "case {case:?}: a memory written directly has no source events, got {}",
        hit["sourceEventIds"]
    );
}
