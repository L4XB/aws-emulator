// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHAT the AgentCore Memory data plane's reads and writes report
//! BESIDE the values they already reported: the provenance metadata every memory record
//! carries, the resolution a reported instant carries, the retrieval mode a search reports,
//! and the shape of a created event's id.
//!
//! The rules under test:
//!
//! * every memory record a read, a listing or a search reports carries AgentCore's own
//!   provenance entries in its `metadata` map beside the entries the request that wrote the
//!   record stored — the kind of record, the kind of strategy that produced it, and the two
//!   instants its state carries (created, last written);
//! * every instant this service reports is reported at MILLISECOND resolution, which is the
//!   finest the wire carries (an epoch-seconds `smithy.api#Timestamp` number);
//! * `RetrieveMemoryRecords` reports the retrieval mode it resolved for the request's
//!   `searchCriteria` beside the records it ranked;
//! * `CreateEvent` mints an `eventId` of AgentCore's own component shape — the instant the
//!   event OCCURRED in epoch milliseconds zero-padded to a fixed width, `#`, then a
//!   fixed-width lowercase hexadecimal discriminator — so an id a client parses or orders by
//!   has the shape it has at AWS.
//!
//! Every case drives real HTTP through the same `MultiServiceRouter` the emulator serves
//! with, so the wire shape (routes, status codes, `restJson1` bodies) is exercised rather
//! than the handler functions alone. A memory STRATEGY belongs to the AgentCore control
//! plane, so the one case about a record extraction DERIVED mounts that plane beside this
//! one on the shared engine, exactly as the router mounts them.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore as agentcore;
use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol as control;

use super::harness::{
    assert_provenance_metadata, caller_metadata, create_memory_with_strategies, label,
};

/// A memory id matching `MemoryId`'s pattern
/// `^(arn:...:memory/)?[a-zA-Z][a-zA-Z0-9-_]{0,99}-[a-zA-Z0-9]{10}$`.
const MEMORY: &str = "shaped-memory-0123456789";

/// The namespace hierarchy every record of this suite sits under: a listing is SCOPED, so
/// every request states one namespace or one hierarchy.
const HIERARCHY: &str = "support";

/// The strategies the fixture container HAS, which are the only ones a create entry may name.
const FIXTURE_STRATEGIES: [&str; 1] = ["userPreference-abc123"];

/// The strategy association this plane reports for a record created with none
/// (`crate::state::CALLER_MANAGED_MEMORY_STRATEGY_ID`).
const CALLER_MANAGED_STRATEGY: &str = "CUSTOM";

/// The kind of strategy reported for a record NO strategy derived
/// (`crate::state::STRATEGY_TYPE_NONE`).
const STRATEGY_TYPE_NONE: &str = "NONE";

/// The retrieval mode a search over a free-text query resolves to
/// (`crate::state::SEARCH_TYPE_SEMANTIC`).
const SEARCH_TYPE_SEMANTIC: &str = "SEMANTIC";

/// How many decimal digits the instant component of an `eventId` carries, and how many hex
/// digits its discriminator carries, in the form AgentCore publishes event ids in
/// (`0000001747859275000#9f3a5b2c`): the epoch-millisecond instant zero-padded to nineteen
/// digits, then eight lowercase hexadecimal digits. `EventId`'s own `@pattern`
/// `^[0-9]+#[a-fA-F0-9]+$` (source: smithy_query query="shape" shape="EventId") fixes the two
/// components and the separator but neither width, so the widths are stated here rather than
/// read off the crate under test.
const PUBLISHED_INSTANT_DIGITS: usize = 19;
/// The discriminator's published width; see [`PUBLISHED_INSTANT_DIGITS`].
const PUBLISHED_DISCRIMINATOR_DIGITS: usize = 8;

/// How long a convergence poll waits for a span the emulator owes, which is far longer than
/// that span: the test waits for the CONDITION, re-reading until it holds.
const CONVERGENCE_DEADLINE: Duration = Duration::from_secs(60);
/// How long one poll of that wait sleeps before looking again.
const CONVERGENCE_POLL: Duration = Duration::from_millis(50);

/// The emulator with this service alone, request authentication off so a test signs nothing,
/// and the fixture container already created through the shared inventory the CONTROL plane's
/// `CreateMemory` writes.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    create_memory_with_strategies(&engine, MEMORY, &FIXTURE_STRATEGIES);
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(agentcore::EmulatedService::new(engine));
    router
}

/// The emulator with BOTH AgentCore planes on one shared engine, for the one case whose
/// record a STRATEGY of the control plane derives.
fn emulator_with_control_plane() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(agentcore::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(control::EmulatedService::new(Arc::clone(&engine)));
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

/// `BatchCreateMemoryRecords`: the container in the path, the entries in the body.
async fn batch_create(router: &MultiServiceRouter, memory: &str, body: Value) -> (u16, Value) {
    send(
        router,
        "POST",
        &format!("/memories/{}/memoryRecords/batchCreate", label(memory)),
        Some(body),
    )
    .await
}

/// `GetMemoryRecord`: one stored record by its id.
async fn get_record(router: &MultiServiceRouter, memory: &str, record: &str) -> (u16, Value) {
    send(
        router,
        "GET",
        &format!(
            "/memories/{}/memoryRecord/{}",
            label(memory),
            label(record)
        ),
        None,
    )
    .await
}

/// `ListMemoryRecords`, narrowed by whatever the case asks for.
async fn list_records(router: &MultiServiceRouter, memory: &str, narrowing: Value) -> (u16, Value) {
    send(
        router,
        "POST",
        &format!("/memories/{}/memoryRecords", label(memory)),
        Some(narrowing),
    )
    .await
}

/// `RetrieveMemoryRecords`: the container in the path, the search criteria in the body.
async fn retrieve(router: &MultiServiceRouter, memory: &str, body: Value) -> (u16, Value) {
    send(
        router,
        "POST",
        &format!("/memories/{}/retrieve", label(memory)),
        Some(body),
    )
    .await
}

/// `CreateEvent`: the container in the path, the event in the body.
async fn create_event(router: &MultiServiceRouter, memory: &str, body: Value) -> (u16, Value) {
    send(
        router,
        "POST",
        &format!("/memories/{}/events", label(memory)),
        Some(body),
    )
    .await
}

/// `GetEvent`: one stored event by its id, so a minted id is proved to address the event it
/// was minted for.
async fn get_event(
    router: &MultiServiceRouter,
    memory: &str,
    actor: &str,
    session: &str,
    event: &str,
) -> (u16, Value) {
    send(
        router,
        "GET",
        &format!(
            "/memories/{}/actor/{}/sessions/{}/events/{}",
            label(memory),
            label(actor),
            label(session),
            label(event)
        ),
        None,
    )
    .await
}

/// Whether a reported instant carries no finer resolution than a millisecond.
///
/// Read off the number AS SERIALIZED rather than off the arithmetic: the epoch-seconds number
/// AWS reports carries at most three fraction digits, and `serde_json` renders a number in the
/// shortest decimal form that round-trips, so the digits after the point ARE the resolution
/// the response carries — no tolerance to pick, at any magnitude.
fn is_millisecond_resolution(instant: &Value) -> bool {
    let rendered = instant.to_string();
    match rendered.split_once('.') {
        Some((_, fraction)) => fraction.len() <= 3,
        None => true,
    }
}

/// Every instant reachable in `value` — a bare timestamp member and a metadata
/// `dateTimeValue` alike — as (the JSON path that reached it, the number as serialized).
fn reported_instants(value: &Value, at: &str, found: &mut Vec<(String, Value)>) {
    match value {
        Value::Object(members) => {
            for (name, member) in members {
                let path = format!("{at}.{name}");
                if matches!(
                    name.as_str(),
                    "createdAt"
                        | "updatedAt"
                        | "lastUpdatedAt"
                        | "timestamp"
                        | "eventTimestamp"
                        | "expiresAt"
                        | "dateTimeValue"
                ) && member.is_number()
                {
                    found.push((path.clone(), member.clone()));
                    continue;
                }
                reported_instants(member, &path, found);
            }
        }
        Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                reported_instants(item, &format!("{at}[{index}]"), found);
            }
        }
        _ => {}
    }
}

/// The entries one create case sends, labelled, in the order they are created — so the
/// creation order a listing reports them in is known.
///
/// The rows differ along what the provenance rule generalises over: whether the request
/// stored metadata of its own at all, which `MemoryRecordMetadataValue` member each entry's
/// metadata carries (every one the model declares: `stringValue`, `stringListValue`,
/// `numberValue`, `dateTimeValue`), whether the entry named a strategy, and the namespace
/// depth.
fn created_entries() -> Vec<(&'static str, Value)> {
    vec![
        (
            "no metadata at all, no strategy",
            json!({
                "requestIdentifier": "shaped-1",
                "namespaces": ["support/facts/actor-1"],
                "content": {"text": "The preferred meeting day is Tuesday."},
                "timestamp": 1_700_000_000,
            }),
        ),
        (
            "a string entry, under a named strategy",
            json!({
                "requestIdentifier": "shaped-2",
                "namespaces": ["support/facts/actor-2"],
                "content": {"text": "lives in Berlin"},
                "timestamp": 1_700_000_100,
                "memoryStrategyId": "userPreference-abc123",
                "metadata": {"topic": {"stringValue": "travel"}},
            }),
        ),
        (
            "a string-list entry and a number entry",
            json!({
                "requestIdentifier": "shaped-3",
                "namespaces": ["support/preferences/actor-1"],
                "content": {"text": "likes aisle seats"},
                "timestamp": 1_700_000_200,
                "metadata": {
                    "tags": {"stringListValue": ["travel", "seats"]},
                    "confidence": {"numberValue": 0.5},
                },
            }),
        ),
        (
            "a date-time entry, at the hierarchy root",
            json!({
                "requestIdentifier": "shaped-4",
                "namespaces": ["support"],
                "content": {"text": "the account is a frequent flyer"},
                "timestamp": 1_700_000_300,
                "metadata": {"observedAt": {"dateTimeValue": 1_699_999_999}},
            }),
        ),
    ]
}

/// Create the suite's fixture records, one batch per entry so their creation order is known.
/// Answers the (label, `memoryRecordId`, the entry as sent) rows, oldest first.
async fn created_fixture(
    router: &MultiServiceRouter,
) -> Vec<(&'static str, String, Value)> {
    let mut created = Vec::new();
    for (case, entry) in created_entries() {
        let (status, body) = batch_create(router, MEMORY, json!({"records": [entry]})).await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected HTTP 201 from BatchCreateMemoryRecords, got {status} with \
             {body:?}"
        );
        let id = body["successfulRecords"][0]["memoryRecordId"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert!(
            !id.is_empty(),
            "case {case:?}: expected a minted memoryRecordId, got {body:?}"
        );
        created.push((case, id, entry));
    }
    created
}

/// RULE: every memory record a read, a listing or a search reports carries AgentCore's own
/// provenance entries beside the caller's own, with the two instants read off the record's
/// state — and a listing reports the container's records in creation order.
#[tokio::test]
async fn every_reported_memory_record_carries_the_services_provenance_metadata() {
    let router = emulator();
    let fixture = created_fixture(&router).await;

    // The same records read three ways: one by one, as a listing of the hierarchy, and as the
    // ranking of a search whose query every record's content answers in part.
    let (status, listed) = list_records(
        &router,
        MEMORY,
        json!({"namespacePath": HIERARCHY, "maxResults": 100}),
    )
    .await;
    assert_eq!(
        status, 200,
        "expected HTTP 200 from ListMemoryRecords, got {status} with {listed:?}"
    );
    let summaries = listed["memoryRecordSummaries"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        summaries
            .iter()
            .map(|summary| summary["memoryRecordId"].as_str().unwrap_or_default())
            .collect::<Vec<&str>>(),
        fixture
            .iter()
            .map(|(_, id, _)| id.as_str())
            .collect::<Vec<&str>>(),
        "expected the container's records in creation order, got {listed:?}"
    );

    let (status, retrieved) = retrieve(
        &router,
        MEMORY,
        json!({
            "namespacePath": HIERARCHY,
            "searchCriteria": {"searchQuery": "the preferred seats in Berlin on Tuesday", "topK": 100},
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "expected HTTP 200 from RetrieveMemoryRecords, got {status} with {retrieved:?}"
    );
    let ranked = retrieved["memoryRecordSummaries"]
        .as_array()
        .cloned()
        .unwrap_or_default();

    for (case, id, sent) in &fixture {
        let (status, read) = get_record(&router, MEMORY, id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from GetMemoryRecord, got {status} with {read:?}"
        );
        let summary = summaries
            .iter()
            .find(|summary| summary["memoryRecordId"].as_str() == Some(id.as_str()))
            .unwrap_or_else(|| panic!("case {case:?}: the listing reported no such record"));
        let scored = ranked
            .iter()
            .find(|summary| summary["memoryRecordId"].as_str() == Some(id.as_str()))
            .unwrap_or_else(|| panic!("case {case:?}: the search ranked no such record"));

        for (surface, reported) in [
            ("GetMemoryRecord", &read["memoryRecord"]),
            ("ListMemoryRecords", summary),
            ("RetrieveMemoryRecords", scored),
        ] {
            let named = format!("{case:?}/{surface}");
            // The caller's own entries, reported unchanged beside the service's.
            assert_eq!(
                caller_metadata(&reported["metadata"]),
                sent.get("metadata").cloned().unwrap_or(Value::Null),
                "case {named}: expected the stored metadata back unchanged, got {:?}",
                reported["metadata"]
            );
            assert_provenance_metadata(&named, &reported["metadata"]);
            // A record a caller wrote itself was derived by no strategy, whatever strategy
            // its entry grouped it under.
            assert_eq!(
                reported["metadata"]["x-amz-agentcore-memory-strategyType"]["stringValue"],
                json!(STRATEGY_TYPE_NONE),
                "case {named}: expected the record to report no deriving strategy, got {:?}",
                reported["metadata"]
            );
            // The two instants are the record's own state, not instants of the read.
            assert_eq!(
                reported["metadata"]["x-amz-agentcore-memory-createdAt"]["dateTimeValue"],
                reported["createdAt"],
                "case {named}: expected the reported creation instant, got {:?}",
                reported["metadata"]
            );
            assert_eq!(
                reported["metadata"]["x-amz-agentcore-memory-updatedAt"]["dateTimeValue"],
                reported["createdAt"],
                "case {named}: a record nothing has written over was last written when it \
                 was created, got {:?}",
                reported["metadata"]
            );
            // The strategy association is the one the entry asked for, or the one this plane
            // reports for a record created with none: a metadata entry replaces no member.
            let expected_strategy = sent
                .get("memoryStrategyId")
                .and_then(Value::as_str)
                .unwrap_or(CALLER_MANAGED_STRATEGY);
            assert_eq!(
                reported["memoryStrategyId"], expected_strategy,
                "case {named}: expected memoryStrategyId {expected_strategy:?}, got {:?}",
                reported["memoryStrategyId"]
            );
        }
    }
}

/// RULE: a record long-term extraction DERIVED reports the kind of the strategy that derived
/// it, read off the control plane that owns the strategy — the one row of the provenance rule
/// whose strategy kind is not "none".
#[tokio::test]
async fn a_derived_record_reports_the_kind_of_the_strategy_that_derived_it() {
    let (router, engine) = emulator_with_control_plane();
    let (status, created) = send(
        &router,
        "POST",
        "/memories/create",
        Some(json!({
            "name": "derived_provenance_fixture",
            // `eventExpiryDuration` is `@range(3..365)` and required.
            "eventExpiryDuration": 7,
            "memoryStrategies": [{"semanticMemoryStrategy": {
                "name": "facts",
                "namespaceTemplates": ["/support/{actorId}/{sessionId}/"],
            }}],
        })),
    )
    .await;
    assert_eq!(
        status, 202,
        "expected HTTP 202 from CreateMemory, got {status} with {created:?}"
    );
    let memory = created["memory"]["id"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let strategy_type = created["memory"]["strategies"][0]["type"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert!(
        !strategy_type.is_empty(),
        "expected the created strategy to report its kind, got {created:?}"
    );

    // The strategy is ACTIVE and the extraction of the accepted message is due once the
    // clock has made them so: the test moves the clock rather than waiting for it.
    let already_due = SystemTime::now() - Duration::from_secs(3_600);
    {
        let state = control::state::service_state(&*engine).expect("the control plane's state");
        let mut store = state.lock();
        for held in store.memories.values_mut() {
            held.settles_at = already_due;
        }
    }
    let (status, event) = create_event(
        &router,
        &memory,
        json!({
            "actorId": "alpha",
            "sessionId": "s1",
            "eventTimestamp": 1_700_000_000,
            "payload": [{"conversational": {"content": {"text": "window seats, please"}, "role": "USER"}}],
        }),
    )
    .await;
    assert_eq!(
        status, 201,
        "expected HTTP 201 from CreateEvent, got {status} with {event:?}"
    );
    {
        let state = agentcore::state::service_state(&*engine).expect("the service state");
        let mut store = state.lock();
        for held in store.memories.values_mut() {
            for actor in held.actors.values_mut() {
                for session in actor.sessions.values_mut() {
                    for stored in &mut session.events {
                        stored.extraction_due_at = already_due;
                    }
                }
            }
        }
    }

    // Wait for the CONDITION — the derived record is reported — rather than for a span.
    let deadline = SystemTime::now() + CONVERGENCE_DEADLINE;
    let derived = loop {
        let (status, listed) = list_records(
            &router,
            &memory,
            json!({"namespacePath": "support", "maxResults": 100}),
        )
        .await;
        assert_eq!(
            status, 200,
            "expected HTTP 200 from ListMemoryRecords, got {status} with {listed:?}"
        );
        let summaries = listed["memoryRecordSummaries"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        if let Some(first) = summaries.first() {
            break first.clone();
        }
        assert!(
            SystemTime::now() < deadline,
            "expected the due extraction to derive a record, got {listed:?}"
        );
        tokio::time::sleep(CONVERGENCE_POLL).await;
    };

    assert_provenance_metadata("a derived record", &derived["metadata"]);
    assert_eq!(
        derived["metadata"]["x-amz-agentcore-memory-strategyType"]["stringValue"],
        json!(strategy_type),
        "case \"a derived record\": expected the kind of the deriving strategy \
         ({strategy_type:?}), got {:?}",
        derived["metadata"]
    );
    assert_eq!(
        caller_metadata(&derived["metadata"]),
        Value::Null,
        "case \"a derived record\": no request stored metadata on it, got {:?}",
        derived["metadata"]
    );
}

/// RULE: every instant this service reports is reported at millisecond resolution — the
/// finest its wire carries — whichever surface reports it and whether it is a timestamp
/// member or a metadata `dateTimeValue`.
#[tokio::test]
async fn every_reported_instant_carries_at_most_millisecond_resolution() {
    let router = emulator();
    let fixture = created_fixture(&router).await;

    // One row per surface that reports a record's instants, plus the event surface, whose
    // own instants are reported the same way. An expiry is stated as well, so the reported
    // `expiresAt` of a record is among the instants walked.
    let (status, expiring) = batch_create(
        &router,
        MEMORY,
        json!({
            "records": [{
                "requestIdentifier": "shaped-expiring",
                "namespaces": ["support/facts/actor-3"],
                "content": {"text": "expires in a month"},
                "timestamp": 1_700_000_400,
            }],
            // `recordExpiryDurationDays` is `@range(min: 31)` — "The minimum is 31 days" —
            // so 31 is the shortest expiry a batch may configure.
            "recordExpirySpecification": {"recordExpiryDurationDays": 31},
        }),
    )
    .await;
    assert_eq!(
        status, 201,
        "expected HTTP 201 from BatchCreateMemoryRecords, got {status} with {expiring:?}"
    );
    let expiring_id = expiring["successfulRecords"][0]["memoryRecordId"]
        .as_str()
        .unwrap_or_default()
        .to_string();

    let mut bodies: Vec<(String, Value)> = Vec::new();
    let mut read_cases: Vec<(String, String)> = fixture
        .iter()
        .map(|(case, id, _)| ((*case).to_string(), id.clone()))
        .collect();
    read_cases.push(("a record carrying an expiry".to_string(), expiring_id));
    for (case, id) in &read_cases {
        let (status, read) = get_record(&router, MEMORY, id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from GetMemoryRecord, got {status} with {read:?}"
        );
        bodies.push((format!("{case:?}/GetMemoryRecord"), read));
    }
    let (_, listed) = list_records(
        &router,
        MEMORY,
        json!({"namespacePath": HIERARCHY, "maxResults": 100}),
    )
    .await;
    bodies.push(("ListMemoryRecords".to_string(), listed));
    let (_, retrieved) = retrieve(
        &router,
        MEMORY,
        json!({
            "namespacePath": HIERARCHY,
            "searchCriteria": {"searchQuery": "seats", "topK": 100},
        }),
    )
    .await;
    bodies.push(("RetrieveMemoryRecords".to_string(), retrieved));
    let (_, event) = create_event(
        &router,
        MEMORY,
        json!({
            "actorId": "alpha",
            "sessionId": "s1",
            "eventTimestamp": 1_700_000_000,
            "payload": [{"conversational": {"content": {"text": "hello"}, "role": "USER"}}],
        }),
    )
    .await;
    bodies.push(("CreateEvent".to_string(), event));

    for (case, body) in &bodies {
        let mut instants = Vec::new();
        reported_instants(body, "$", &mut instants);
        assert!(
            !instants.is_empty(),
            "case {case}: expected the response to report an instant, got {body:?}"
        );
        for (path, instant) in instants {
            assert!(
                is_millisecond_resolution(&instant),
                "case {case}: expected {path} at millisecond resolution, got {instant}"
            );
        }
    }
}

/// RULE: `RetrieveMemoryRecords` reports the retrieval mode it resolved for the request's
/// `searchCriteria`, beside the records it ranked.
///
/// The rows span what the criteria vary along: the query itself, the `topK` the ranking is
/// sized by (its published minimum and maximum), the strategy the search narrows by, a
/// metadata expression, the namespace scope (exact and hierarchical), a query no record
/// answers at all, and a page smaller than the ranking.
#[tokio::test]
async fn a_search_reports_the_retrieval_mode_it_resolved() {
    let router = emulator();
    let fixture = created_fixture(&router).await;

    // (case, the search body)
    let cases: Vec<(&str, Value)> = vec![
        (
            "a query every record answers in part",
            json!({
                "namespacePath": HIERARCHY,
                "searchCriteria": {"searchQuery": "seats in Berlin"},
            }),
        ),
        (
            "topK at its published minimum",
            json!({
                "namespacePath": HIERARCHY,
                "searchCriteria": {"searchQuery": "seats", "topK": 1},
            }),
        ),
        (
            "topK at its published maximum",
            json!({
                "namespacePath": HIERARCHY,
                "searchCriteria": {"searchQuery": "seats", "topK": 100},
            }),
        ),
        (
            "narrowed by the strategy one record is grouped under",
            json!({
                "namespacePath": HIERARCHY,
                "searchCriteria": {
                    "searchQuery": "Berlin",
                    "memoryStrategyId": "userPreference-abc123",
                },
            }),
        ),
        (
            "narrowed by a metadata expression",
            json!({
                "namespacePath": HIERARCHY,
                "searchCriteria": {
                    "searchQuery": "seats",
                    "metadataFilters": [
                        {"left": {"metadataKey": "topic"}, "operator": "EXISTS"}
                    ],
                },
            }),
        ),
        (
            "scoped to one exact namespace",
            json!({
                "namespace": "/support/facts/actor-1/",
                "searchCriteria": {"searchQuery": "Tuesday"},
            }),
        ),
        (
            "a query no record answers",
            json!({
                "namespacePath": HIERARCHY,
                "searchCriteria": {"searchQuery": "quarterly revenue forecast"},
            }),
        ),
        (
            "a page smaller than the ranking",
            json!({
                "namespacePath": HIERARCHY,
                "maxResults": 1,
                "searchCriteria": {"searchQuery": "seats", "topK": 2},
            }),
        ),
    ];

    for (case, body) in cases {
        let (status, answered) = retrieve(&router, MEMORY, body.clone()).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from RetrieveMemoryRecords, got {status} with \
             {answered:?}"
        );
        assert_eq!(
            answered["searchType"],
            json!(SEARCH_TYPE_SEMANTIC),
            "case {case:?}: expected the resolved retrieval mode, got {answered:?}"
        );
        let ranked = answered["memoryRecordSummaries"]
            .as_array()
            .cloned()
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected the ranked summaries beside the retrieval mode, got {answered:?}")
            });
        assert!(
            ranked.len() <= fixture.len(),
            "case {case:?}: expected at most the container's records ({}), got {answered:?}",
            fixture.len()
        );
    }

    // The mode is reported whatever the container holds, so a search of a container with no
    // record at all reports it too.
    let empty = emulator();
    let (status, answered) = retrieve(
        &empty,
        MEMORY,
        json!({
            "namespacePath": HIERARCHY,
            "searchCriteria": {"searchQuery": "seats"},
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"a container holding no record\": expected HTTP 200, got {status} with \
         {answered:?}"
    );
    assert_eq!(
        answered["searchType"],
        json!(SEARCH_TYPE_SEMANTIC),
        "case \"a container holding no record\": expected the resolved retrieval mode, got \
         {answered:?}"
    );
    assert_eq!(
        answered["memoryRecordSummaries"],
        json!([]),
        "case \"a container holding no record\": expected an empty ranking, got {answered:?}"
    );
}

/// RULE: a created event's `eventId` carries AgentCore's own component shape — the instant
/// the event OCCURRED in epoch milliseconds, zero-padded to a fixed width, `#`, then a
/// fixed-width lowercase hexadecimal discriminator — and the id addresses the event it was
/// minted for.
///
/// The rows span what one event varies along: the actor, the session (named and
/// service-minted), the payload kind, the branch, and the instant the event carries —
/// including an event that happened EARLIER than one already written and an instant carrying
/// milliseconds rather than whole seconds, which are the rows that tell the event's own
/// instant apart from the write's clock reading and milliseconds apart from seconds. The ids
/// of a run are additionally all distinct, which is what a client addressing an event by its
/// id relies on.
#[tokio::test]
async fn a_created_events_id_carries_the_services_component_shape() {
    let router = emulator();

    // (case, the instant the event occurred in epoch milliseconds, the rest of the event)
    let cases: Vec<(&str, u64, Value)> = vec![
        (
            "a conversational turn in a named session",
            1_700_000_000_000,
            json!({
                "actorId": "alpha",
                "sessionId": "s1",
                "payload": [{"conversational": {"content": {"text": "hello"}, "role": "USER"}}],
            }),
        ),
        (
            "a second event of the same session",
            1_700_000_001_000,
            json!({
                "actorId": "alpha",
                "sessionId": "s1",
                "payload": [{"conversational": {"content": {"text": "and again"}, "role": "ASSISTANT"}}],
            }),
        ),
        (
            "another actor, with no session named at all",
            1_700_000_002_000,
            json!({
                "actorId": "beta",
                "payload": [{"conversational": {"content": {"text": "a session of its own"}, "role": "USER"}}],
            }),
        ),
        (
            "an instant carrying milliseconds, not whole seconds",
            1_700_000_002_250,
            json!({
                "actorId": "beta",
                "sessionId": "s4",
                "payload": [{"conversational": {"content": {"text": "a quarter second later"}, "role": "USER"}}],
            }),
        ),
        (
            "a blob payload on a named branch",
            1_700_000_003_000,
            json!({
                "actorId": "gamma",
                "sessionId": "s2",
                "payload": [{"blob": [1, 2, {"nested": true}]}],
                "branch": {"name": "experiment"},
            }),
        ),
        (
            "an event that happened long before the ones already written",
            900_000_000_000,
            json!({
                "actorId": "delta",
                "sessionId": "s3",
                "payload": [{"conversational": {"content": {"text": "long ago"}, "role": "USER"}}],
            }),
        ),
        (
            "a second event at an instant already used",
            900_000_000_000,
            json!({
                "actorId": "delta",
                "sessionId": "s3",
                "payload": [{"conversational": {"content": {"text": "at the same instant"}, "role": "ASSISTANT"}}],
            }),
        ),
    ];

    // (the instant the event occurred, the id minted for it), in creation order.
    let mut minted: Vec<(u64, String)> = Vec::new();
    for (case, occurred_at_millis, members) in cases {
        let mut body = members;
        // `eventTimestamp` is an epoch-SECONDS number on the wire, so a millisecond instant
        // reaches the service as a fraction of a second.
        body["eventTimestamp"] = json!(occurred_at_millis as f64 / 1000.0);
        let (status, created) = create_event(&router, MEMORY, body.clone()).await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected HTTP 201 from CreateEvent, got {status} with {created:?}"
        );
        let event_id = created["event"]["eventId"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        let (instant, discriminator) = event_id
            .split_once('#')
            .unwrap_or_else(|| panic!("case {case:?}: expected a two-component eventId, got {event_id:?}"));

        // The whole published form in one assertion: the event's OWN instant in epoch
        // milliseconds, padded to the published width, then the separator, then a
        // discriminator of the published width — whose digits are the only part the service
        // is free to choose.
        let instant_digits = PUBLISHED_INSTANT_DIGITS;
        assert_eq!(
            event_id,
            format!("{occurred_at_millis:0instant_digits$}#{discriminator}"),
            "case {case:?}: expected the event's instant {occurred_at_millis} padded to \
             {instant_digits} digits, got {event_id:?}"
        );
        assert_eq!(
            instant.len(),
            PUBLISHED_INSTANT_DIGITS,
            "case {case:?}: expected {PUBLISHED_INSTANT_DIGITS} digits of instant, got \
             {event_id:?}"
        );
        assert_eq!(
            discriminator.len(),
            PUBLISHED_DISCRIMINATOR_DIGITS,
            "case {case:?}: expected {PUBLISHED_DISCRIMINATOR_DIGITS} digits of discriminator, \
             got {event_id:?}"
        );
        assert!(
            discriminator
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase()),
            "case {case:?}: expected a lowercase hexadecimal discriminator, got {event_id:?}"
        );

        // The id addresses the event it was minted for, whichever session the event landed
        // in — the one the request named, or the one the service minted for it.
        let session = created["event"]["sessionId"].as_str().unwrap_or_default();
        let actor = created["event"]["actorId"].as_str().unwrap_or_default();
        let (status, fetched) = get_event(&router, MEMORY, actor, session, &event_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the minted id to address its event, got {status} with \
             {fetched:?}"
        );
        assert_eq!(
            fetched["event"]["eventId"].as_str(),
            Some(event_id.as_str()),
            "case {case:?}: expected the same id back, got {fetched:?}"
        );
        minted.push((occurred_at_millis, event_id));
    }

    let mut distinct: Vec<&String> = minted.iter().map(|(_, id)| id).collect();
    distinct.sort();
    distinct.dedup();
    assert_eq!(
        distinct.len(),
        minted.len(),
        "expected every minted eventId to be distinct, got {minted:?}"
    );
    // The point of ONE padded width: a whole id is comparable as TEXT, so a client that orders
    // the ids it holds — without parsing either component — reads them back in the order the
    // events it named HAPPENED, which is the order this plane reports a session's events in.
    // An unpadded instant breaks exactly this, because text comparison takes a shorter instant
    // for a smaller one only by accident, and an id carrying the write's clock reading breaks
    // it for the event written after the fact.
    let mut by_text: Vec<&(u64, String)> = minted.iter().collect();
    by_text.sort_by(|left, right| left.1.cmp(&right.1));
    let mut by_instant: Vec<&(u64, String)> = minted.iter().collect();
    by_instant.sort_by_key(|(occurred_at, _)| *occurred_at);
    assert_eq!(
        by_text.iter().map(|(at, _)| *at).collect::<Vec<u64>>(),
        by_instant.iter().map(|(at, _)| *at).collect::<Vec<u64>>(),
        "expected the ids to sort as text the way their events' instants sort, got {minted:?}"
    );
    let widths: Vec<usize> = minted.iter().map(|(_, id)| id.len()).collect();
    assert!(
        widths.iter().all(|width| *width == widths[0]),
        "expected every minted eventId to be one width, got {minted:?}"
    );
}

/// RULE (the provenance rule at the metadata map's published bound): a record whose request
/// stored as much metadata as `MemoryRecordMetadataMap` admits is still READ BACK with every
/// entry it stored and with the service's provenance entries beside them.
///
/// `MemoryRecordMetadataMap` is `@length(min: 1, max: 20)` (source: smithy_query
/// query="shape" shape="MemoryRecordMetadataMap"), which is a constraint on what a request
/// may CARRY: the validating walk runs on operation inputs, so a create at the bound is
/// accepted and the read that reports those entries plus the reserved ones is served. The rows
/// are the bound itself and one entry below it.
#[tokio::test]
async fn a_record_at_the_metadata_bound_is_read_back_with_its_provenance() {
    let router = emulator();

    // Rows: (case, how many entries of the caller's own the create stores). The published
    // maximum of the map, and one below it.
    for (case, entries) in [("one below the map's maximum", 19_usize), ("the map's maximum", 20)] {
        let metadata: serde_json::Map<String, Value> = (0..entries)
            .map(|index| (format!("key-{index}"), json!({"stringValue": format!("v{index}")})))
            .collect();
        let (status, created) = batch_create(
            &router,
            MEMORY,
            json!({
                "records": [{
                    "requestIdentifier": format!("bound-{entries}"),
                    "namespaces": [format!("support/facts/bound-{entries}")],
                    "content": {"text": "a record carrying all the metadata it may"},
                    "timestamp": 1_700_000_500,
                    "metadata": Value::Object(metadata.clone()),
                }],
            }),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected HTTP 201 from BatchCreateMemoryRecords, got {status} with \
             {created:?}"
        );
        let id = created["successfulRecords"][0]["memoryRecordId"]
            .as_str()
            .unwrap_or_default()
            .to_string();

        let (status, read) = get_record(&router, MEMORY, &id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the read of a record at the metadata bound to be served, \
             got {status} with {read:?}"
        );
        assert_eq!(
            caller_metadata(&read["memoryRecord"]["metadata"]),
            Value::Object(metadata),
            "case {case:?}: expected every stored entry back unchanged, got {:?}",
            read["memoryRecord"]["metadata"]
        );
        assert_provenance_metadata(case, &read["memoryRecord"]["metadata"]);
        let reported = read["memoryRecord"]["metadata"]
            .as_object()
            .map_or(0, serde_json::Map::len);
        assert_eq!(
            reported,
            entries + 4,
            "case {case:?}: expected the stored entries and the four reserved ones, got {:?}",
            read["memoryRecord"]["metadata"]
        );
    }
}
