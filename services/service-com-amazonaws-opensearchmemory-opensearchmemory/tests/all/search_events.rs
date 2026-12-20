// SPDX-License-Identifier: CC0-1.0

//! `SearchEvents`: what a search of a space's events answers, and what it refuses.
//!
//! Every case drives the service through the same `MultiServiceRouter` the emulator
//! mounts, so each request takes the production walk (deserialize → validate → handle →
//! serialize) over the awsJson1_0 wire. Nothing here waits on the clock: the one status
//! move the store owes (`CREATING` -> `ACTIVE`) is brought due through the store itself.
//!
//! The rule under test: a search answers, from the space it names, the chunks of that
//! ACTOR's events — narrowed to the sessions it names — that the request's validated query
//! matches, ranked as `sort` asks or by relevance when it asks for nothing, and paged by
//! `maxResults` and the cursor it hands back. Each table row below is one input the rule
//! covers; the recorded case is one row of the first table.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::SystemTime;

use serde_json::{json, Value};
use service_com_amazonaws_opensearchmemory_opensearchmemory::state as osm_state;
use service_com_amazonaws_opensearchmemory_opensearchmemory::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region every request below is signed for.
const REGION: &str = "us-west-2";

/// `2026-01-01T00:00:00Z` as the epoch seconds an `EventTimestamp` carries on this
/// protocol. The seeded events step one second at a time from here.
const BASE_EPOCH_SECONDS: i64 = 1_767_225_600;

/// The actor whose events the searches below read.
const ACTOR: &str = "agent-a";

/// Another actor in the same space, whose events no search for [`ACTOR`] may return.
const OTHER_ACTOR: &str = "agent-b";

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
        // Signatures are not under test here; the request still carries a SigV4
        // credential scope, because that is what routes it and names its region.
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

    /// Bring the status move the clock owes due, the way the passage of time would: the
    /// due instant lives on the record, so moving it into the past is exactly what the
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

    /// Put the space into `DELETING` without waiting, so a read of a space that no longer
    /// serves its events can be observed.
    fn mark_deleting(&self, space_id: &str) {
        let state = osm_state::service_state(&*self.engine).expect("the service state");
        let mut store = state.lock();
        if let Some(space) = store.spaces.get_mut(space_id) {
            space.status = osm_state::SpaceStatus::Deleting;
            space.pending = None;
        }
    }

    /// A fresh `ACTIVE` space.
    async fn active_space(&self, case: &str, name: &str) -> String {
        let created = self.call("CreateSpace", json!({"name": name})).await;
        let space_id = created.ok(case)["spaceId"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        self.bring_pending_due();
        space_id
    }

    /// One stored event, answered with the `eventId` the service minted for it.
    async fn create_event(&self, case: &str, request: Value) -> String {
        let created = self.call("CreateEvent", request).await;
        created.ok(case)["event"]["eventId"]
            .as_str()
            .unwrap_or_default()
            .to_string()
    }

    async fn search(&self, request: Value) -> Call {
        self.call("SearchEvents", request).await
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

    /// The `eventId` of every result, in the order the response lists them.
    fn hit_ids(&self, case: &str) -> Vec<String> {
        self.ok(case)["events"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: events must be a list, got {}", self.body))
            .iter()
            .map(|hit| hit["eventId"].as_str().unwrap_or_default().to_string())
            .collect()
    }

    /// The same ids, sorted, for a case that is about WHICH chunks match rather than their
    /// order.
    fn matched(&self, case: &str) -> Vec<String> {
        let mut ids = self.hit_ids(case);
        ids.sort();
        ids
    }

    fn scores(&self, case: &str) -> Vec<f64> {
        self.ok(case)["events"]
            .as_array()
            .map(|hits| {
                hits.iter()
                    .map(|hit| hit["score"].as_f64().unwrap_or_default())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The `createdAt` of every result, as the instant its date-time string names.
    ///
    /// `SystemMetadata.createdAt` carries `@timestampFormat("date-time")`, so the member is
    /// a quoted RFC-3339 string on this wire and has to be read back as one: a numeric read
    /// of it would collapse every result to the same value and assert nothing about the
    /// order under test.
    fn created_at(&self, case: &str) -> Vec<f64> {
        self.ok(case)["events"]
            .as_array()
            .map(|hits| {
                hits.iter()
                    .map(|hit| {
                        let rendered = hit["systemMetadata"]["createdAt"]
                            .as_str()
                            .unwrap_or_else(|| {
                                panic!(
                                    "case {case:?}: createdAt must be a date-time string, got {}",
                                    hit["systemMetadata"]["createdAt"]
                                )
                            });
                        aws_smithy_types::DateTime::from_str(
                            rendered,
                            aws_smithy_types::date_time::Format::DateTime,
                        )
                        .unwrap_or_else(|error| {
                            panic!(
                                "case {case:?}: createdAt must be an RFC-3339 instant, got \
                                 {rendered:?} ({error})"
                            )
                        })
                        .as_secs_f64()
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    fn next_token(&self) -> Option<String> {
        self.body
            .get("nextToken")
            .and_then(Value::as_str)
            .map(str::to_string)
    }
}

/// A `conversational` payload carrying one turn per `text`.
fn conversation(turns: &[&str]) -> Value {
    json!({"conversational": {"unified": {"source": {"object": {
        "messages": turns
            .iter()
            .map(|text| json!({"role": "USER", "content": {"text": text}}))
            .collect::<Vec<Value>>()
    }}}}})
}

/// The store every table below reads: one space holding four events, one of them another
/// actor's.
struct Seeded {
    emulator: Emulator,
    space_id: String,
    /// `eventId` by the short name the cases use.
    events: BTreeMap<&'static str, String>,
}

impl Seeded {
    async fn new(case: &str) -> Self {
        let emulator = Emulator::new();
        let space_id = emulator.active_space(case, "agent memory").await;
        let mut events = BTreeMap::new();

        // A two-turn conversation: "a search covers both conversation turns and chunks of
        // documents", so this event holds TWO chunks.
        events.insert(
            "refund",
            emulator
                .create_event(
                    case,
                    json!({
                        "spaceId": space_id,
                        "actorId": ACTOR,
                        "sessionId": "session-one",
                        "eventTimestamp": BASE_EPOCH_SECONDS,
                        "payload": conversation(&[
                            "please refund the order",
                            "the refund will reach your credit card",
                        ]),
                        "metadata": {"topic": "billing"},
                    }),
                )
                .await,
        );
        events.insert(
            "password",
            emulator
                .create_event(
                    case,
                    json!({
                        "spaceId": space_id,
                        "actorId": ACTOR,
                        "sessionId": "session-one",
                        "eventTimestamp": BASE_EPOCH_SECONDS + 1,
                        "payload": conversation(&["reset the password for my credit card portal"]),
                        "metadata": {"topic": "support"},
                    }),
                )
                .await,
        );
        // A stored JSON document: one chunk, searched by its own keys and values.
        events.insert(
            "ticket",
            emulator
                .create_event(
                    case,
                    json!({
                        "spaceId": space_id,
                        "actorId": ACTOR,
                        "sessionId": "session-two",
                        "eventTimestamp": BASE_EPOCH_SECONDS + 2,
                        "payload": {"structuredData": {"source": {"json": {
                            "ticket": "refund requested",
                            "amount": 42,
                        }}}},
                        "metadata": {"topic": "billing"},
                    }),
                )
                .await,
        );
        // Another actor's event, in the same space and session, carrying the same words.
        events.insert(
            "other-actor",
            emulator
                .create_event(
                    case,
                    json!({
                        "spaceId": space_id,
                        "actorId": OTHER_ACTOR,
                        "sessionId": "session-one",
                        "eventTimestamp": BASE_EPOCH_SECONDS + 3,
                        "payload": conversation(&["please refund the order"]),
                        "metadata": {"topic": "billing"},
                    }),
                )
                .await,
        );
        Self {
            emulator,
            space_id,
            events,
        }
    }

    fn id(&self, name: &str) -> String {
        self.events
            .get(name)
            .unwrap_or_else(|| panic!("the seeded event {name}"))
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

/// Each supported query type, over the same store, matches the chunks it names and no
/// others.
///
/// The query types are the ones `SearchQuery`'s own doc lists as supported
/// (`smithy_query(query="doc",shape="SearchQuery")`); the rows differ in form (a bare
/// string, an object with a boost), in what they read (text, a metadata tag, an event ID,
/// an instant) and in how they compose (`bool`, `hybrid`, `function_score`).
#[tokio::test]
async fn each_supported_query_type_matches_the_chunks_it_names() {
    let case = "query types";
    let seeded = Seeded::new(case).await;
    let refund = seeded.id("refund");
    let password = seeded.id("password");
    let ticket = seeded.id("ticket");
    let created_at_two = chrono_like_iso(BASE_EPOCH_SECONDS + 2);

    let rows: Vec<(&str, Value, Vec<&str>)> = vec![
        (
            "match_all",
            json!({"match_all": {}}),
            vec!["refund", "refund", "password", "ticket"],
        ),
        (
            "match",
            json!({"match": {"text": "refund"}}),
            vec!["refund", "refund", "ticket"],
        ),
        (
            "match with a boost",
            json!({"match": {"text": {"query": "password", "boost": 3}}}),
            vec!["password"],
        ),
        (
            "match_phrase",
            json!({"match_phrase": {"text": "credit card"}}),
            vec!["refund", "password"],
        ),
        (
            "match_phrase that no turn carries contiguously",
            json!({"match_phrase": {"text": "card credit"}}),
            vec![],
        ),
        (
            "term on a metadata tag",
            json!({"term": {"metadata.topic": "billing"}}),
            vec!["refund", "refund", "ticket"],
        ),
        (
            "term on text",
            json!({"term": {"text": "password"}}),
            vec!["password"],
        ),
        (
            "terms on event_ids",
            json!({"terms": {"event_ids": [password, ticket]}}),
            vec!["password", "ticket"],
        ),
        (
            "ids",
            json!({"ids": {"values": [refund]}}),
            vec!["refund", "refund"],
        ),
        (
            "exists on a metadata tag",
            json!({"exists": {"field": "metadata.topic"}}),
            vec!["refund", "refund", "password", "ticket"],
        ),
        (
            "exists on a metadata tag nothing carries",
            json!({"exists": {"field": "metadata.absent"}}),
            vec![],
        ),
        (
            "range on created_at, as an ISO 8601 instant",
            json!({"range": {"system_metadata.created_at": {"gte": created_at_two}}}),
            vec!["ticket"],
        ),
        (
            "range on created_at, as epoch milliseconds",
            json!({"range": {"system_metadata.created_at": {
                "lt": (BASE_EPOCH_SECONDS + 1) * 1000,
            }}}),
            vec!["refund", "refund"],
        ),
        (
            "bool must with must_not",
            json!({"bool": {
                "must": [{"match": {"text": "refund"}}],
                "must_not": [{"term": {"metadata.topic": "billing"}}],
            }}),
            vec![],
        ),
        (
            "bool must with filter",
            json!({"bool": {
                "must": [{"match": {"text": "refund"}}],
                "filter": [{"term": {"metadata.topic": "billing"}}],
            }}),
            vec!["refund", "refund", "ticket"],
        ),
        (
            "bool should",
            json!({"bool": {"should": [
                {"match": {"text": "password"}},
                {"term": {"event_ids": ticket}},
            ]}}),
            vec!["password", "ticket"],
        ),
        (
            "constant_score",
            json!({"constant_score": {
                "filter": {"term": {"metadata.topic": "support"}},
                "boost": 3,
            }}),
            vec!["password"],
        ),
        (
            "boosting",
            json!({"boosting": {
                "positive": {"match": {"text": "refund"}},
                "negative": {"term": {"metadata.topic": "support"}},
                "negative_boost": 0.2,
            }}),
            vec!["refund", "refund", "ticket"],
        ),
        (
            "function_score with a decay on created_at",
            json!({"function_score": {
                "query": {"match": {"text": "refund"}},
                "functions": [{"gauss": {"system_metadata.created_at": {"scale": "30d"}}}],
            }}),
            vec!["refund", "refund", "ticket"],
        ),
        (
            "neural",
            json!({"neural": {"vector": {"query_text": "refund", "k": 5}}}),
            vec!["refund", "refund", "ticket"],
        ),
        (
            "hybrid",
            json!({"hybrid": {"queries": [
                {"match": {"text": "refund"}},
                {"match": {"text": "password"}},
            ]}}),
            vec!["refund", "refund", "password", "ticket"],
        ),
    ];

    for (row, query, expected) in rows {
        let answered = seeded.search(query.clone()).await;
        assert_eq!(
            answered.matched(row),
            seeded.expect(&expected),
            "case {case:?}/{row:?}: the query {query} matched the wrong chunks; \
             the answer was {}",
            answered.body
        );
        // No search for this actor ever reaches another actor's event, whatever it asks.
        assert!(
            !answered.hit_ids(row).contains(&seeded.id("other-actor")),
            "case {case:?}/{row:?}: a search for {ACTOR} returned {OTHER_ACTOR}'s event"
        );
    }
}

/// `2026-01-01T00:00:02Z`-style text for an epoch second, without pulling in a date
/// library: the cases only need the instants this file itself seeds.
fn chrono_like_iso(epoch_seconds: i64) -> String {
    ::aws_smithy_types::DateTime::from_secs(epoch_seconds)
        .fmt(::aws_smithy_types::date_time::Format::DateTime)
        .expect("render the instant")
}

/// One row of the scope table: its name, the actor it searches for, the sessions it names
/// and the chunks it must answer.
struct ScopeRow {
    row: &'static str,
    actor: &'static str,
    sessions: Option<Vec<&'static str>>,
    expected: Vec<&'static str>,
}

/// A search is scoped to one actor, and to the sessions `sessionIds` names.
#[tokio::test]
async fn a_search_is_scoped_to_one_actor_and_the_sessions_it_names() {
    let case = "scope";
    let seeded = Seeded::new(case).await;

    let rows = vec![
        ScopeRow {
            row: "every session of the actor",
            actor: ACTOR,
            sessions: None,
            expected: vec!["refund", "refund", "password", "ticket"],
        },
        ScopeRow {
            row: "one session",
            actor: ACTOR,
            sessions: Some(vec!["session-two"]),
            expected: vec!["ticket"],
        },
        ScopeRow {
            row: "both sessions",
            actor: ACTOR,
            sessions: Some(vec!["session-one", "session-two"]),
            expected: vec!["refund", "refund", "password", "ticket"],
        },
        ScopeRow {
            row: "a session the actor has no event in",
            actor: ACTOR,
            sessions: Some(vec!["session-three"]),
            expected: vec![],
        },
        ScopeRow {
            row: "the other actor",
            actor: OTHER_ACTOR,
            sessions: None,
            expected: vec!["other-actor"],
        },
        ScopeRow {
            row: "the other actor, in the session they share",
            actor: OTHER_ACTOR,
            sessions: Some(vec!["session-one"]),
            expected: vec!["other-actor"],
        },
    ];

    for ScopeRow {
        row,
        actor,
        sessions,
        expected,
    } in rows
    {
        let mut request = json!({
            "spaceId": seeded.space_id,
            "actorId": actor,
            "query": {"match_all": {}},
            "maxResults": 100,
        });
        if let Some(sessions) = sessions {
            request["sessionIds"] = json!(sessions);
        }
        let answered = seeded.emulator.search(request.clone()).await;
        assert_eq!(
            answered.matched(row),
            seeded.expect(&expected),
            "case {case:?}/{row:?}: {request} answered the wrong chunks: {}",
            answered.body
        );
    }
}

/// Relevance orders the results by default, and `sort` reorders them.
#[tokio::test]
async fn results_are_ranked_by_relevance_and_reordered_by_sort() {
    let case = "ranking";
    let seeded = Seeded::new(case).await;

    let by_relevance = seeded.search(json!({"match": {"text": "refund"}})).await;
    let scores = by_relevance.scores("relevance");
    assert!(
        scores.len() == 3 && scores.windows(2).all(|pair| pair[0] >= pair[1]),
        "case {case:?}: the default order is most relevant first, got {scores:?} from {}",
        by_relevance.body
    );
    assert!(
        scores.iter().all(|score| *score > 0.0),
        "case {case:?}: every result carries the score it was ranked by, got {scores:?}"
    );

    let rows: Vec<(&str, Value, bool)> = vec![
        ("created_at as a bare field name", json!("system_metadata.created_at"), false),
        (
            "created_at, ascending",
            json!({"system_metadata.created_at": "asc"}),
            false,
        ),
        (
            "created_at, descending",
            json!({"system_metadata.created_at": "desc"}),
            true,
        ),
        (
            "updated_at, as an order object",
            json!({"system_metadata.updated_at": {"order": "desc"}}),
            true,
        ),
        (
            "an array of sort entries",
            json!([{"system_metadata.created_at": "asc"}, "_score"]),
            false,
        ),
    ];

    for (row, sort, descending) in rows {
        let answered = seeded
            .emulator
            .search(json!({
                "spaceId": seeded.space_id,
                "actorId": ACTOR,
                "query": {"match_all": {}},
                "sort": sort.clone(),
                "maxResults": 100,
            }))
            .await;
        let instants = answered.created_at(row);
        let ordered = instants.windows(2).all(|pair| {
            if descending {
                pair[0] >= pair[1]
            } else {
                pair[0] <= pair[1]
            }
        });
        assert!(
            instants.len() == 4 && ordered,
            "case {case:?}/{row:?}: sort {sort} must order the results by the instant \
             ({} order), got {instants:?}",
            if descending { "descending" } else { "ascending" }
        );
    }
}

/// A result is the matching CHUNK of an event, not the whole event.
#[tokio::test]
async fn a_result_carries_the_matching_chunk_of_its_event() {
    let case = "chunks";
    let seeded = Seeded::new(case).await;

    let answered = seeded
        .search(json!({"match_phrase": {"text": "reach your credit card"}}))
        .await;
    let hits = answered.ok(case)["events"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        hits.len(),
        1,
        "case {case:?}: one turn of one event carries that phrase, got {}",
        answered.body
    );
    let hit = &hits[0];
    assert_eq!(
        hit["matchedContent"].as_str(),
        Some("the refund will reach your credit card"),
        "case {case:?}: matchedContent is the text of the matching chunk, got {hit}"
    );
    assert_eq!(
        hit["eventId"].as_str(),
        Some(seeded.id("refund").as_str()),
        "case {case:?}: the chunk names the event it came from, got {hit}"
    );
    assert_eq!(
        hit["systemMetadata"]["actorId"].as_str(),
        Some(ACTOR),
        "case {case:?}: the chunk's provenance names its actor, got {hit}"
    );
    assert_eq!(
        hit["systemMetadata"]["sessionId"].as_str(),
        Some("session-one"),
        "case {case:?}: the chunk's provenance names its session, got {hit}"
    );
    assert_eq!(
        hit["systemMetadata"]["createdAt"], hit["systemMetadata"]["updatedAt"],
        "case {case:?}: an event chunk is never modified, so updatedAt equals createdAt, \
         got {hit}"
    );
    assert_eq!(
        hit["metadata"]["topic"].as_str(),
        Some("billing"),
        "case {case:?}: the chunk carries its event's metadata, got {hit}"
    );

    // A search reports; it changes nothing a later caller sees.
    let again = seeded
        .search(json!({"match_phrase": {"text": "reach your credit card"}}))
        .await;
    assert_eq!(
        again.ok(case)["events"],
        answered.ok(case)["events"],
        "case {case:?}: searching twice must answer the same results"
    );
}

/// `maxResults` and the cursor page one ranking exactly once.
#[tokio::test]
async fn paging_walks_the_ranking_once() {
    let case = "paging";
    let seeded = Seeded::new(case).await;

    let whole = seeded.search(json!({"match_all": {}})).await;
    let expected = whole.hit_ids(case);
    assert_eq!(
        expected.len(),
        4,
        "case {case:?}: the store holds four chunks for this actor, got {}",
        whole.body
    );

    for page_size in [1_usize, 2, 3] {
        let row = format!("maxResults {page_size}");
        let mut walked: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        // Far more looks than there are pages, so the loop ends on the cursor rather than
        // on the bound.
        for _ in 0..16 {
            let mut request = json!({
                "spaceId": seeded.space_id,
                "actorId": ACTOR,
                "query": {"match_all": {}},
                "maxResults": page_size,
            });
            if let Some(token) = token.as_ref() {
                request["nextToken"] = json!(token);
            }
            let page = seeded.emulator.search(request).await;
            let ids = page.hit_ids(&row);
            assert!(
                ids.len() <= page_size,
                "case {case:?}/{row}: a page holds at most maxResults results, got {}",
                page.body
            );
            walked.extend(ids);
            token = page.next_token();
            if token.is_none() {
                break;
            }
        }
        assert!(
            token.is_none(),
            "case {case:?}/{row}: the search must run out of pages"
        );
        assert_eq!(
            walked, expected,
            "case {case:?}/{row}: paging must walk the ranking once, in its order"
        );
    }

    // A cursor names the search it was issued for and no other.
    let first = seeded
        .emulator
        .search(json!({
            "spaceId": seeded.space_id,
            "actorId": ACTOR,
            "query": {"match_all": {}},
            "maxResults": 1,
        }))
        .await;
    let token = first.next_token().unwrap_or_default();
    let rows: Vec<(&str, Value)> = vec![
        ("a token no response carried", json!("not-a-token")),
        ("a re-cased copy of a cursor", json!(token.to_uppercase())),
        (
            "a cursor from a different query",
            json!(token.clone()),
        ),
    ];
    for (row, carried) in rows {
        let query = if row == "a cursor from a different query" {
            json!({"match": {"text": "refund"}})
        } else {
            json!({"match_all": {}})
        };
        let refused = seeded
            .emulator
            .search(json!({
                "spaceId": seeded.space_id,
                "actorId": ACTOR,
                "query": query,
                "maxResults": 1,
                "nextToken": carried,
            }))
            .await;
        assert_eq!(
            (refused.status, refused.code().as_str(), refused.reason().as_str()),
            (400, "ValidationException", "invalidNextToken"),
            "case {case:?}/{row:?}: expected HTTP 400 ValidationException invalidNextToken, \
             got HTTP {} with body {}",
            refused.status,
            refused.body
        );
    }
}

/// Every query the service does not accept is refused with the reason the model declares
/// for it — never evaluated, and never answered as an empty match.
#[tokio::test]
async fn an_unacceptable_query_is_refused_with_the_modelled_reason() {
    let case = "refusals";
    let seeded = Seeded::new(case).await;

    // Six `bool` levels: one past the five `SearchQuery`'s doc allows.
    let mut nested = json!({"match_all": {}});
    for _ in 0..6 {
        nested = json!({"bool": {"must": [nested]}});
    }

    let rows: Vec<(&str, Value, &str)> = vec![
        (
            "a query type the service doesn't support",
            json!({"wildcard": {"text": "ref*"}}),
            "disallowedQueryType",
        ),
        (
            "aggregations",
            json!({"aggs": {"topics": {"terms": {"field": "metadata.topic"}}}}),
            "disallowedQueryType",
        ),
        (
            "the actor field",
            json!({"term": {"system_metadata.actor_id": ACTOR}}),
            "nonFilterableField",
        ),
        (
            "the session field",
            json!({"term": {"system_metadata.session_id": "session-one"}}),
            "nonFilterableField",
        ),
        (
            "a field that doesn't exist",
            json!({"match": {"summary": "refund"}}),
            "unknownField",
        ),
        (
            "a range on a text field",
            json!({"range": {"text": {"gte": "a"}}}),
            "fieldIndexMismatch",
        ),
        (
            "a match on an instant field",
            json!({"match": {"system_metadata.created_at": "2026"}}),
            "fieldIndexMismatch",
        ),
        ("a bool nested six levels", nested, "queryNestingTooDeep"),
        (
            "eleven event IDs in one terms clause",
            json!({"terms": {"event_ids": (0..11)
                .map(|ordinal| format!("ev-{ordinal:012x}"))
                .collect::<Vec<String>>()}}),
            "queryBodyTooLarge",
        ),
        (
            "a query text past 2,048 characters",
            json!({"match": {"text": "a".repeat(2049)}}),
            "fieldValidationFailed",
        ),
        (
            "a neural k over 100",
            json!({"neural": {"vector": {"query_text": "refund", "k": 101}}}),
            "fieldValidationFailed",
        ),
        (
            "two distinct neural query texts",
            json!({"bool": {"should": [
                {"neural": {"vector": {"query_text": "refund"}}},
                {"neural": {"vector": {"query_text": "password"}}},
            ]}}),
            "queryBodyTooLarge",
        ),
        (
            "a query body that can't be parsed",
            json!({"match": {"text": {"text": "refund"}}}),
            "malformedQueryBody",
        ),
        (
            "a query that names no query type",
            json!({}),
            "malformedQueryBody",
        ),
        (
            "a query that is not an object at all",
            json!("refund"),
            "malformedQueryBody",
        ),
        (
            "a query body past 64 KB",
            json!({"terms": {"metadata.topic": (0..100)
                .map(|ordinal| format!("{ordinal:0>1000}"))
                .collect::<Vec<String>>()}}),
            "queryBodyTooLarge",
        ),
    ];

    for (row, query, reason) in rows {
        let refused = seeded.search(query.clone()).await;
        assert_eq!(
            (
                refused.status,
                refused.code().as_str(),
                refused.reason().as_str()
            ),
            (400, "ValidationException", reason),
            "case {case:?}/{row:?}: the query {query} must be refused with reason {reason}, \
             got HTTP {} with body {}",
            refused.status,
            refused.body
        );
    }

    // The same holds for `sort`, which is validated by its own rules.
    let refused = seeded
        .emulator
        .search(json!({
            "spaceId": seeded.space_id,
            "actorId": ACTOR,
            "query": {"match_all": {}},
            "sort": {"metadata.topic": "asc"},
        }))
        .await;
    assert_eq!(
        (refused.status, refused.code().as_str()),
        (400, "ValidationException"),
        "case {case:?}: sorting is supported only on _score and the instants, got HTTP {} \
         with body {}",
        refused.status,
        refused.body
    );
}

/// A space a search cannot read answers `ResourceNotFoundException`.
#[tokio::test]
async fn a_space_that_serves_no_events_is_not_found() {
    let case = "missing space";
    let seeded = Seeded::new(case).await;

    let missing = seeded
        .emulator
        .search(json!({
            "spaceId": "sp-000000000999",
            "actorId": ACTOR,
            "query": {"match_all": {}},
        }))
        .await;
    assert_eq!(
        (missing.status, missing.code().as_str()),
        (404, "ResourceNotFoundException"),
        "case {case:?}: a space this store holds no record for is not found, got HTTP {} \
         with body {}",
        missing.status,
        missing.body
    );

    seeded.emulator.mark_deleting(&seeded.space_id);
    let deleting = seeded.search(json!({"match_all": {}})).await;
    assert_eq!(
        (deleting.status, deleting.code().as_str()),
        (404, "ResourceNotFoundException"),
        "case {case:?}: a space being deleted serves none of its events, got HTTP {} \
         with body {}",
        deleting.status,
        deleting.body
    );
}
