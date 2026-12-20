// SPDX-License-Identifier: CC0-1.0

//! `UpdateMemory`, and the wire form of the provenance block every memory read answers
//! with.
//!
//! Every case drives the service through the same `MultiServiceRouter` the emulator
//! mounts, so each request takes the production walk (deserialize → validate → handle →
//! serialize) over the awsJson1_0 wire. Nothing here waits on the clock: the moves the
//! store owes (`CREATING` -> `ACTIVE`, and the indexing that makes a memory readable) are
//! brought due — or pushed out of reach — through the store itself, and the instants a
//! stored record carries are set on the record, which is what the passage of time does.
//!
//! Two rules are under test.
//!
//! * An update is applied to the stored record in place and every later read serves it:
//!   the replacement text where the request carries one, the metadata `metadataMode`
//!   resolves to, an `updatedAt` at the instant of the write, and the same `memoryId` and
//!   `memoryType` throughout. A request the service refuses writes nothing at all.
//! * A structure member the model marks `@timestampFormat("date-time")` goes onto this
//!   awsJson1_0 wire as a quoted RFC-3339 date-time STRING, not as the protocol's default
//!   epoch-seconds number; a timestamp member the model leaves unformatted keeps that
//!   default.
//!
//! Each table row below is one input its rule covers; the recorded case is one row of the
//! first table.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use aws_smithy_types::date_time::Format;
use aws_smithy_types::DateTime;
use serde_json::{json, Value};
use service_com_amazonaws_opensearchmemory_opensearchmemory::service::date_time_members::DATE_TIME_MEMBERS;
use service_com_amazonaws_opensearchmemory_opensearchmemory::state as osm_state;
use service_com_amazonaws_opensearchmemory_opensearchmemory::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region every request below is signed for.
const REGION: &str = "us-west-2";

/// The actor the memories below belong to.
const ACTOR: &str = "agent-a";

/// The strategy every memory below is written to, and the type it declares.
const STRATEGY: &str = "user_facts";
const MEMORY_TYPE: &str = "SEMANTIC";

/// The text a memory is created with, which an update replaces.
const INITIAL_CONTENT: &str = "Prefers a window seat on long flights.";

/// The metadata a memory is created with, which an update's `metadataMode` resolves
/// against.
const INITIAL_METADATA: [(&str, &str); 2] = [("team", "agents"), ("tier", "gold")];

/// The instant every stored record below is pushed back to before it is updated, so
/// `updatedAt` moving past `createdAt` is observed without depending on how fast the host
/// runs. `2023-11-14T22:13:20Z` in epoch milliseconds.
const BASE_MILLIS: i64 = 1_700_000_000_000;

/// The WHOLE sentence a memory-plane write that resolves no record is refused with: fixed
/// text that names no space, memory, actor or strategy, so the answer cannot tell a caller
/// probing ids that a memory exists but is someone else's.
const NOT_FOUND_WRITE: &str = "No memory record with the requested id exists in the space.";

/// The model this service is generated from, embedded at compile time so the corrected
/// member list is checked against the model rather than against a copy of it.
const MODEL: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/smithy-model/com-amazonaws-opensearchmemory-opensearchmemory.json"
));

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
                if memory.pending_index.is_some() {
                    memory.pending_index = Some(SystemTime::UNIX_EPOCH);
                }
            }
        }
    }

    /// Push the indexing of every memory out of reach, so an update of a memory that is
    /// still being indexed is observed without depending on how fast the host runs.
    fn defer_indexing(&self) {
        let state = osm_state::service_state(&*self.engine).expect("the service state");
        let mut store = state.lock();
        for space in store.spaces.values_mut() {
            for memory in space.memories.values_mut() {
                memory.pending_index = Some(SystemTime::now() + Duration::from_secs(3600));
            }
        }
    }

    /// Bring the expiry of one stored memory into the past, the way the passage of time
    /// would.
    fn expire_memory(&self, space_id: &str, memory_id: &str) {
        self.with_memory(space_id, memory_id, |memory| {
            memory.expires_at_millis = Some(0);
        });
    }

    /// Put the instants a stored memory carries where this test needs them, which is what
    /// the record having been written at that instant leaves behind.
    fn set_instants(&self, space_id: &str, memory_id: &str, created: i64, updated: i64) {
        self.with_memory(space_id, memory_id, |memory| {
            memory.created_at_millis = created;
            memory.updated_at_millis = updated;
        });
    }

    fn with_memory(
        &self,
        space_id: &str,
        memory_id: &str,
        edit: impl FnOnce(&mut osm_state::memories::StoredMemory),
    ) {
        let state = osm_state::service_state(&*self.engine).expect("the service state");
        let mut store = state.lock();
        if let Some(memory) = store
            .spaces
            .get_mut(space_id)
            .and_then(|space| space.memories.get_mut(memory_id))
        {
            edit(memory);
        }
    }

    /// Put the space into `status` without waiting, so an operation on a space that is not
    /// ready can be observed.
    fn force_status(&self, space_id: &str, status: osm_state::SpaceStatus) {
        let state = osm_state::service_state(&*self.engine).expect("the service state");
        let mut store = state.lock();
        if let Some(space) = store.spaces.get_mut(space_id) {
            space.status = status;
            space.pending = None;
        }
    }

    /// The stored memory record, so a test can see what a write persisted beyond what it
    /// answered.
    fn stored_memory(
        &self,
        space_id: &str,
        memory_id: &str,
    ) -> Option<osm_state::memories::StoredMemory> {
        let state = osm_state::service_state(&*self.engine).expect("the service state");
        let store = state.lock();
        store
            .spaces
            .get(space_id)
            .and_then(|space| space.memories.get(memory_id))
            .cloned()
    }

    /// A fresh `ACTIVE` space declaring [`STRATEGY`], holding one readable memory with
    /// [`INITIAL_CONTENT`] and [`INITIAL_METADATA`], whose instants both sit at
    /// [`BASE_MILLIS`].
    async fn seeded(case: &str) -> (Self, String, String) {
        let emulator = Self::new();
        let created = emulator
            .call(
                "CreateSpace",
                json!({
                    "name": format!("space for {case}"),
                    "memoryStrategies": [{"type": MEMORY_TYPE, "name": STRATEGY}],
                }),
            )
            .await;
        let space_id = created.ok(case)["spaceId"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        emulator.bring_pending_due();

        let written = emulator
            .call(
                "CreateMemory",
                json!({
                    "spaceId": space_id,
                    "name": STRATEGY,
                    "actorId": ACTOR,
                    "sessionId": "session-one",
                    "content": INITIAL_CONTENT,
                    "metadata": metadata_value(&INITIAL_METADATA),
                }),
            )
            .await;
        let memory_id = written.ok(case)["memory"]["memoryId"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        emulator.bring_indexing_due();
        emulator.set_instants(&space_id, &memory_id, BASE_MILLIS, BASE_MILLIS);
        (emulator, space_id, memory_id)
    }

    async fn get_memory(&self, space_id: &str, memory_id: &str) -> Call {
        self.call(
            "GetMemory",
            json!({"spaceId": space_id, "memoryId": memory_id}),
        )
        .await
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

    fn message(&self) -> String {
        self.body
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }

    fn assert_error(&self, case: &str, status: u16, code: &str) {
        assert_eq!(
            (self.status, self.code().as_str()),
            (status, code),
            "case {case:?}: expected HTTP {status} {code}, got HTTP {} {:?} with body {}",
            self.status,
            self.code(),
            self.body
        );
    }
}

/// The wire map a list of pairs goes out as.
fn metadata_value(entries: &[(&str, &str)]) -> Value {
    Value::Object(
        entries
            .iter()
            .map(|(key, value)| ((*key).to_string(), json!(value)))
            .collect(),
    )
}

/// The metadata of an answered `Memory`, as pairs that compare.
fn metadata_of(memory: &Value) -> BTreeMap<String, String> {
    memory["metadata"]
        .as_object()
        .map(|map| {
            map.iter()
                .map(|(key, value)| {
                    (
                        key.clone(),
                        value.as_str().unwrap_or_default().to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The instant a `@timestampFormat("date-time")` member names, in epoch milliseconds.
///
/// It reads the member as a STRING on purpose: a numeric read of a member the model marks
/// `date-time` is exactly the defect this file pins, and would quietly compare zero
/// against zero.
fn instant_millis(case: &str, member: &str, value: &Value) -> i64 {
    let rendered = value.as_str().unwrap_or_else(|| {
        panic!("case {case:?}: {member} must be a date-time string, got {value}")
    });
    let parsed = DateTime::from_str(rendered, Format::DateTime).unwrap_or_else(|error| {
        panic!("case {case:?}: {member} must be an RFC-3339 instant, got {rendered:?} ({error})")
    });
    parsed.secs() * 1_000 + i64::from(parsed.subsec_nanos()) / 1_000_000
}

/// One row of the update table: what the request supplies, and the memory it must leave.
struct Edit {
    case: &'static str,
    /// The replacement text, or `None` for a request that leaves the text alone.
    content: Option<String>,
    /// The metadata the request supplies, or `None` for one that supplies none.
    metadata: Option<Vec<(&'static str, &'static str)>>,
    /// `metadataMode`, or `None` for a request that leaves it to the default.
    metadata_mode: Option<&'static str>,
    /// The text the memory must read as afterwards.
    expected_content: String,
    /// The metadata the memory must carry afterwards.
    expected_metadata: Vec<(&'static str, &'static str)>,
}

/// An update is applied to the stored record, and `GetMemory` serves it from then on.
#[tokio::test]
async fn update_memory_is_applied_in_place_and_read_back() {
    // The rows differ along everything the rule generalises over: which fields the request
    // supplies, how `metadataMode` combines the supplied map with the stored one, and the
    // length of the replacement text — one character, a sentence, and the modelled
    // 16,000-character bound of `MemoryUpdateContent`.
    let rows = [
        Edit {
            case: "content-only",
            content: Some("Now prefers an aisle seat.".to_string()),
            metadata: None,
            metadata_mode: None,
            expected_content: "Now prefers an aisle seat.".to_string(),
            expected_metadata: INITIAL_METADATA.to_vec(),
        },
        Edit {
            case: "content-of-one-character",
            content: Some("x".to_string()),
            metadata: None,
            metadata_mode: None,
            expected_content: "x".to_string(),
            expected_metadata: INITIAL_METADATA.to_vec(),
        },
        Edit {
            case: "content-at-the-modelled-bound",
            content: Some("y".repeat(16_000)),
            metadata: None,
            metadata_mode: None,
            expected_content: "y".repeat(16_000),
            expected_metadata: INITIAL_METADATA.to_vec(),
        },
        Edit {
            case: "metadata-only-replaces-by-default",
            content: None,
            metadata: Some(vec![("tier", "silver")]),
            metadata_mode: None,
            expected_content: INITIAL_CONTENT.to_string(),
            // "Replace the stored metadata with exactly the entries supplied, removing any
            // key not present. The default."
            expected_metadata: vec![("tier", "silver")],
        },
        Edit {
            case: "metadata-replace-stated-explicitly",
            content: None,
            metadata: Some(vec![("region", "eu-west-1")]),
            metadata_mode: Some("REPLACE"),
            expected_content: INITIAL_CONTENT.to_string(),
            expected_metadata: vec![("region", "eu-west-1")],
        },
        Edit {
            case: "metadata-merge-keeps-what-it-does-not-supply",
            content: None,
            metadata: Some(vec![("tier", "silver"), ("region", "eu-west-1")]),
            metadata_mode: Some("MERGE"),
            expected_content: INITIAL_CONTENT.to_string(),
            // "Keys that you don't supply keep their values."
            expected_metadata: vec![("region", "eu-west-1"), ("team", "agents"), ("tier", "silver")],
        },
        Edit {
            case: "metadata-merge-empty-value-removes-the-key",
            content: None,
            metadata: Some(vec![("tier", "")]),
            metadata_mode: Some("MERGE"),
            expected_content: INITIAL_CONTENT.to_string(),
            // "An entry whose value is the empty string removes that key."
            expected_metadata: vec![("team", "agents")],
        },
        Edit {
            case: "content-and-metadata-together",
            content: Some("Travels with a folding bicycle.".to_string()),
            metadata: Some(vec![("team", "agents"), ("mode", "bike")]),
            metadata_mode: Some("MERGE"),
            expected_content: "Travels with a folding bicycle.".to_string(),
            expected_metadata: vec![("mode", "bike"), ("team", "agents"), ("tier", "gold")],
        },
    ];

    for row in rows {
        let case = row.case;
        let (emulator, space_id, memory_id) = Emulator::seeded(case).await;

        let mut request = json!({"spaceId": space_id, "memoryId": memory_id});
        if let Some(content) = row.content.as_deref() {
            request["content"] = json!(content);
        }
        if let Some(metadata) = row.metadata.as_deref() {
            request["metadata"] = metadata_value(metadata);
        }
        if let Some(mode) = row.metadata_mode {
            request["metadataMode"] = json!(mode);
        }

        let updated = emulator.call("UpdateMemory", request).await;
        let answered = updated.ok(case)["memory"].clone();

        // "The updated memory, in the same shape that GetMemory returns."
        let read_back = emulator.get_memory(&space_id, &memory_id).await;
        let served = read_back.ok(case)["memory"].clone();
        assert_eq!(
            served, answered,
            "case {case:?}: GetMemory must serve exactly the memory UpdateMemory answered, \
             got {served} after {answered}"
        );

        assert_eq!(
            served["content"].as_str(),
            Some(row.expected_content.as_str()),
            "case {case:?}: the memory must read as the text the update leaves, got {} \
             characters",
            served["content"].as_str().unwrap_or_default().len()
        );
        let expected_metadata: BTreeMap<String, String> = row
            .expected_metadata
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect();
        assert_eq!(
            metadata_of(&served),
            expected_metadata,
            "case {case:?}: the memory must carry the metadata the mode resolves to, got {served}"
        );

        // "The memory keeps its memoryId across updates", and "memoryType can't be
        // changed".
        assert_eq!(
            (served["memoryId"].as_str(), served["memoryType"].as_str()),
            (Some(memory_id.as_str()), Some(MEMORY_TYPE)),
            "case {case:?}: an update keeps the memory's id and type, got {served}"
        );
        assert_eq!(
            served["strategyName"].as_str(),
            Some(STRATEGY),
            "case {case:?}: an update keeps the strategy the memory belongs to, got {served}"
        );

        // "`updatedAt` equals `createdAt` for a memory that has never been updated" — this
        // one has, so the write moved it on while leaving `createdAt` where it was.
        let provenance = &served["systemMetadata"];
        let created_at = instant_millis(case, "createdAt", &provenance["createdAt"]);
        let updated_at = instant_millis(case, "updatedAt", &provenance["updatedAt"]);
        assert_eq!(
            created_at, BASE_MILLIS,
            "case {case:?}: an update does not move createdAt, got {provenance}"
        );
        assert!(
            updated_at > created_at,
            "case {case:?}: an update moves updatedAt past createdAt, got {provenance}"
        );

        // The answer is the STORED record, not the request: the store holds the new text.
        let stored = emulator
            .stored_memory(&space_id, &memory_id)
            .unwrap_or_else(|| panic!("case {case:?}: the memory must still be stored"));
        assert_eq!(
            (stored.content.as_str(), stored.updated_at_millis),
            (row.expected_content.as_str(), updated_at),
            "case {case:?}: the record itself must carry the edit"
        );
        // "An update does not move the expiry."
        assert_eq!(
            stored.expires_at_millis, None,
            "case {case:?}: the space keeps its memories forever, so the update sets no \
             expiry, got {:?}",
            stored.expires_at_millis
        );
    }
}

/// A second update of the same memory lands on top of the first: the edits are applied to
/// the record, never to the request that created it.
#[tokio::test]
async fn updates_accumulate_on_the_stored_record() {
    let case = "successive-updates";
    let (emulator, space_id, memory_id) = Emulator::seeded(case).await;

    for (step, text) in ["first replacement", "second replacement"]
        .into_iter()
        .enumerate()
    {
        let answered = emulator
            .call(
                "UpdateMemory",
                json!({"spaceId": space_id, "memoryId": memory_id, "content": text}),
            )
            .await;
        let memory = answered.ok(case)["memory"].clone();
        assert_eq!(
            memory["content"].as_str(),
            Some(text),
            "case {case:?}/step {step}: the update must serve the text it supplied, got {memory}"
        );
    }

    let served = emulator.get_memory(&space_id, &memory_id).await;
    assert_eq!(
        served.ok(case)["memory"]["content"].as_str(),
        Some("second replacement"),
        "case {case:?}: the last update is what a read serves, got {}",
        served.body
    );
}

/// RULE: a member the model marks `@timestampFormat("date-time")` is a quoted RFC-3339
/// date-time string on this wire, whichever instant it names.
#[tokio::test]
async fn system_metadata_timestamps_are_date_time_strings() {
    // The rows differ along what the rendering generalises over: the epoch itself, a whole
    // second, an instant carrying sub-second digits, and one well past the recorded run.
    // Each expected text is the RFC-3339 rendering of that instant in UTC.
    let rows: [(i64, &str); 4] = [
        (0, "1970-01-01T00:00:00Z"),
        (BASE_MILLIS, "2023-11-14T22:13:20Z"),
        (BASE_MILLIS + 405, "2023-11-14T22:13:20.405Z"),
        (1_793_374_981_000, "2026-10-30T15:43:01Z"),
    ];

    for (millis, expected) in rows {
        let case = format!("instant-{millis}");
        let (emulator, space_id, memory_id) = Emulator::seeded(&case).await;
        emulator.set_instants(&space_id, &memory_id, millis, millis);

        let served = emulator.get_memory(&space_id, &memory_id).await;
        let provenance = served.ok(&case)["memory"]["systemMetadata"].clone();
        for member in ["createdAt", "updatedAt"] {
            assert_eq!(
                provenance[member].as_str(),
                Some(expected),
                "case {case:?}: {member} must be the date-time string {expected:?}, got {}",
                provenance[member]
            );
        }

        // The same block, from the same shape, on the write path's own answer.
        let updated = emulator
            .call(
                "UpdateMemory",
                json!({
                    "spaceId": space_id,
                    "memoryId": memory_id,
                    "metadata": metadata_value(&INITIAL_METADATA),
                }),
            )
            .await;
        let after = updated.ok(&case)["memory"]["systemMetadata"].clone();
        assert_eq!(
            after["createdAt"].as_str(),
            Some(expected),
            "case {case:?}: UpdateMemory reports createdAt in the same form, got {after}"
        );
        assert!(
            after["updatedAt"].is_string(),
            "case {case:?}: UpdateMemory reports updatedAt as a date-time string, got {after}"
        );
    }
}

/// The format is supplied at the protocol seam over a list of MEMBER ids, which is what
/// makes every projection carrying such a member — `GetMemory`, `UpdateMemory`,
/// `ListMemories`, `SearchMemories` and `SearchEvents` for the provenance block, and the
/// whole event plane for its instants — answer the same wire form. The list the service is
/// built with must therefore be the model's own `date-time` members, re-derived here from
/// the model document rather than from a copy of it.
#[test]
fn the_corrected_member_list_is_the_models_own_date_time_members() {
    let parsed: Value = serde_json::from_str(MODEL).expect("the model document is JSON");
    let shapes = parsed["shapes"]
        .as_object()
        .expect("the model document carries a shapes object");
    // A member is a `date-time` one when it declares the trait itself, or when the
    // timestamp shape it targets declares it — Smithy resolves a member's format from
    // either, and this model uses both: `SystemMetadata`'s two members carry the trait
    // directly, while every `eventTimestamp` inherits it from the `EventTimestamp` shape.
    let declares_date_time = |declaration: &Value| {
        let on_the_member = declaration["traits"]["smithy.api#timestampFormat"] == "date-time";
        let on_its_target = declaration["target"]
            .as_str()
            .and_then(|target| shapes.get(target))
            .is_some_and(|target| target["traits"]["smithy.api#timestampFormat"] == "date-time");
        on_the_member || on_its_target
    };
    let mut modelled: Vec<String> = Vec::new();
    for (shape_id, shape) in shapes {
        // A structure's or a union's members, each named as its member schema is.
        for (member, declaration) in shape["members"].as_object().into_iter().flatten() {
            if declares_date_time(declaration) {
                modelled.push(format!("{shape_id}${member}"));
            }
        }
        // A list's single element declaration, whose member schema is named `member`.
        if declares_date_time(&shape["member"]) {
            modelled.push(format!("{shape_id}$member"));
        }
    }
    modelled.sort();

    let mut declared: Vec<String> = DATE_TIME_MEMBERS
        .iter()
        .map(|member| (*member).to_string())
        .collect();
    declared.sort();
    assert_eq!(
        declared, modelled,
        "the corrected member list must be the model's own `date-time` members; declared \
         {declared:?}, the model marks {modelled:?}"
    );
}

/// A timestamp member the model leaves unformatted keeps the protocol's default, so the
/// rule above is the trait's and not "every timestamp of this service".
#[tokio::test]
async fn an_unformatted_timestamp_stays_an_epoch_number() {
    let case = "space-created-at";
    let (emulator, space_id, _) = Emulator::seeded(case).await;

    // `GetSpaceResponse$createdAt` targets `smithy.api#Timestamp` and carries no
    // `@timestampFormat`, so awsJson1_0's own default — epoch seconds — is correct for it.
    let described = emulator
        .call("GetSpace", json!({"spaceId": space_id}))
        .await;
    let body = described.ok(case).clone();
    assert!(
        body["createdAt"].as_f64().unwrap_or_default() > 1_600_000_000.0,
        "case {case:?}: a timestamp the model leaves unformatted stays an epoch-seconds \
         number, got {}",
        body["createdAt"]
    );
}

/// The same rule on the event plane, both ways: the model marks every `eventTimestamp`
/// member `date-time`, so `CreateEvent` READS the date-time string a client sends and every
/// projection of the event reports that instant as one.
#[tokio::test]
async fn event_timestamps_round_trip_as_date_time_strings() {
    let case = "event-timestamps";
    let emulator = Emulator::new();
    let created = emulator
        .call("CreateSpace", json!({"name": format!("space for {case}")}))
        .await;
    let space_id = created.ok(case)["spaceId"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    emulator.bring_pending_due();

    // The instant the client states, in the form the model declares for the member.
    let occurred = "2026-10-30T15:43:01Z";
    let submitted = emulator
        .call(
            "CreateEvent",
            json!({
                "spaceId": space_id,
                "actorId": ACTOR,
                "sessionId": "session-one",
                "eventTimestamp": occurred,
                "payload": {"conversational": {"unified": {"source": {"object": {
                    "messages": [{"role": "USER", "content": {"text": "Booked the aisle seat."}}],
                }}}}},
            }),
        )
        .await;
    let detail = submitted.ok(case)["event"].clone();
    assert_eq!(
        detail["eventTimestamp"].as_str(),
        Some(occurred),
        "case {case:?}: the stored event must report the instant the client stated, as the \
         date-time string the model declares, got {detail}"
    );
    let event_id = detail["eventId"].as_str().unwrap_or_default().to_string();

    let read_back = emulator
        .call(
            "GetEvent",
            json!({"spaceId": space_id, "eventId": event_id}),
        )
        .await;
    assert_eq!(
        read_back.ok(case)["event"]["eventTimestamp"].as_str(),
        Some(occurred),
        "case {case:?}: GetEvent reports the same instant in the same form, got {}",
        read_back.body
    );

    let listed = emulator
        .call(
            "ListEvents",
            json!({"spaceId": space_id, "actorId": ACTOR, "sessionId": "session-one"}),
        )
        .await;
    assert_eq!(
        listed.ok(case)["events"][0]["eventTimestamp"].as_str(),
        Some(occurred),
        "case {case:?}: a listed event summary reports it in the same form, got {}",
        listed.body
    );
}

/// One row of the refusal table: a request, and the answer it earns.
struct Refusal {
    case: &'static str,
    /// Everything the request carries beside `spaceId` and `memoryId`.
    request: fn() -> Value,
    /// What the store looks like when the request arrives.
    setup: fn(&Emulator, &str, &str),
    /// Whether the request names the memory that was seeded; `false` names another id.
    names_the_memory: bool,
    /// Whether the record is still in the store when the refusal is answered. Only the
    /// expiry row says no: the clock purging a memory past its expiry is a move the store
    /// owes whoever calls next, not something the refused update did.
    still_stored: bool,
    status: u16,
    code: &'static str,
    /// The whole message, where the class has one fixed sentence.
    message: Option<&'static str>,
}

/// A request the service refuses writes NOTHING: the memory keeps its text, its metadata
/// and its instants.
#[tokio::test]
async fn a_refused_update_changes_nothing() {
    let rows = [
        Refusal {
            case: "neither-content-nor-metadata",
            request: || json!({}),
            setup: |_, _, _| {},
            names_the_memory: true,
            still_stored: true,
            status: 400,
            code: "ValidationException",
            message: Some("The request must supply content or metadata."),
        },
        Refusal {
            case: "blank-content",
            request: || json!({"content": "   "}),
            setup: |_, _, _| {},
            names_the_memory: true,
            still_stored: true,
            status: 400,
            code: "ValidationException",
            message: Some("The memory content can't be blank."),
        },
        Refusal {
            case: "reserved-metadata-key",
            request: || json!({"metadata": {"documentS3Source": "s3://bucket/key"}}),
            setup: |_, _, _| {},
            names_the_memory: true,
            still_stored: true,
            status: 400,
            code: "ValidationException",
            message: Some("The metadata key documentS3Source is reserved by the service."),
        },
        Refusal {
            case: "merge-past-the-resulting-entry-bound",
            // Two stored entries plus fourteen more is sixteen, one past `MetadataMap`'s
            // modelled `length {max: 15}`: "Limits apply to the resulting metadata, not to
            // the request", and the request itself carries only fourteen.
            request: || {
                json!({
                    "metadataMode": "MERGE",
                    "metadata": Value::Object(
                        (0..14)
                            .map(|index| (format!("key{index}"), json!("v")))
                            .collect(),
                    ),
                })
            },
            setup: |_, _, _| {},
            names_the_memory: true,
            still_stored: true,
            status: 400,
            code: "ValidationException",
            message: None,
        },
        Refusal {
            case: "unknown-memory-id",
            request: || json!({"content": "replacement"}),
            setup: |_, _, _| {},
            names_the_memory: false,
            still_stored: true,
            status: 404,
            code: "ResourceNotFoundException",
            message: Some(NOT_FOUND_WRITE),
        },
        Refusal {
            case: "another-actors-memory",
            request: || json!({"content": "replacement", "actorId": "agent-b"}),
            setup: |_, _, _| {},
            names_the_memory: true,
            still_stored: true,
            status: 404,
            code: "ResourceNotFoundException",
            message: Some(NOT_FOUND_WRITE),
        },
        Refusal {
            case: "another-strategys-memory",
            request: || json!({"content": "replacement", "strategyName": "weekly"}),
            setup: |_, _, _| {},
            names_the_memory: true,
            still_stored: true,
            status: 404,
            code: "ResourceNotFoundException",
            message: Some(NOT_FOUND_WRITE),
        },
        Refusal {
            case: "still-being-indexed",
            request: || json!({"content": "replacement"}),
            setup: |emulator, _, _| emulator.defer_indexing(),
            names_the_memory: true,
            still_stored: true,
            status: 404,
            code: "ResourceNotFoundException",
            message: Some(NOT_FOUND_WRITE),
        },
        Refusal {
            case: "past-its-expiry",
            request: || json!({"content": "replacement"}),
            setup: |emulator, space_id, memory_id| emulator.expire_memory(space_id, memory_id),
            names_the_memory: true,
            still_stored: false,
            status: 404,
            code: "ResourceNotFoundException",
            message: Some(NOT_FOUND_WRITE),
        },
        Refusal {
            case: "space-still-provisioning",
            request: || json!({"content": "replacement"}),
            setup: |emulator, space_id, _| {
                emulator.force_status(space_id, osm_state::SpaceStatus::Creating)
            },
            names_the_memory: true,
            still_stored: true,
            status: 409,
            code: "ConflictException",
            message: None,
        },
        Refusal {
            case: "space-being-deleted",
            request: || json!({"content": "replacement"}),
            setup: |emulator, space_id, _| {
                emulator.force_status(space_id, osm_state::SpaceStatus::Deleting)
            },
            names_the_memory: true,
            still_stored: true,
            status: 409,
            code: "ConflictException",
            message: None,
        },
    ];

    for row in rows {
        let case = row.case;
        let (emulator, space_id, memory_id) = Emulator::seeded(case).await;
        (row.setup)(&emulator, &space_id, &memory_id);

        let named = if row.names_the_memory {
            memory_id.clone()
        } else {
            "mem-00000000dead".to_string()
        };
        let mut request = (row.request)();
        request["spaceId"] = json!(space_id);
        request["memoryId"] = json!(named);

        let refused = emulator.call("UpdateMemory", request).await;
        refused.assert_error(case, row.status, row.code);
        if let Some(message) = row.message {
            assert_eq!(
                refused.message(),
                message,
                "case {case:?}: expected the whole sentence {message:?}, got {}",
                refused.body
            );
        }

        // Nothing was written: the record still reads as it was seeded.
        let stored = emulator.stored_memory(&space_id, &memory_id);
        if !row.still_stored {
            assert!(
                stored.is_none(),
                "case {case:?}: a memory past its expiry is purged, got {stored:?}"
            );
            continue;
        }
        let stored = stored
            .unwrap_or_else(|| panic!("case {case:?}: the memory must still be stored"));
        let expected_metadata: BTreeMap<String, String> = INITIAL_METADATA
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect();
        assert_eq!(
            (
                stored.content.as_str(),
                stored.metadata.clone(),
                stored.updated_at_millis
            ),
            (INITIAL_CONTENT, expected_metadata, BASE_MILLIS),
            "case {case:?}: a refused update must leave the record untouched"
        );
    }
}
