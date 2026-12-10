// SPDX-License-Identifier: CC0-1.0

//! What a map an answer carries may be KEYED by, end to end over HTTP.
//!
//! RULE: no member of an answer carries a value the member's own modelled shape cannot
//! hold. A map keyed by a constrained shape is such a member: `BatchDescribeEntities`
//! answers `EntityDetails` and `Errors`, both keyed by `EntityId` —
//! `@pattern("^[a-zA-Z0-9][.a-zA-Z0-9/-]+[a-zA-Z0-9]$")` inside `@length(min: 1, max: 255)`
//! (`smithy_query(query="shape", shape="Errors,EntityDetails,EntityId")`) — so a submitted
//! id that shape admits is reported under itself, in the map that fits what the lookup
//! found, while a submitted id it admits nowhere could be reported under no key at all and
//! refuses the call with the modelled `ValidationException`, quoting the id in a `Message`
//! whose own shape (`ExceptionMessageContent`, `@pattern("^(.)+$")` inside
//! `@length(min: 1, max: 2048)`) admits it.
//!
//! The rows span what the rule generalises over: whether the submitted ids are inside the
//! key shape or outside it, which way an id falls outside (each class the `@pattern`
//! excludes, and the lengths its `@length` excludes), how many entries the batch carries,
//! where the offending entry sits in the list, and whether the catalog holds the entries
//! beside it.
//!
//! Every key the answer carries is checked against the modelled pattern and length as the
//! MODEL writes them, written out below rather than read from the crate, so an
//! implementation judging keys by a rule of its own cannot make this suite pass.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use regex::Regex;
use serde_json::{json, Value};
use service_com_amazonaws_marketplacecatalog_awsmpseymour::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The catalog every operation's `Catalog` member documents as its fixed value.
const CATALOG: &str = "AWSMarketplace";

/// A SigV4 credential scope naming this service's signing name (`aws-marketplace`), which
/// is what routes a request here.
const SIGNED_FOR_US_WEST_2: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/us-west-2/aws-marketplace/aws4_request, \
     SignedHeaders=host, Signature=abc";

/// The `@pattern` of the shape both maps of a batch answer are keyed by, verbatim.
const ENTITY_ID_PATTERN: &str = "^[a-zA-Z0-9][.a-zA-Z0-9/-]+[a-zA-Z0-9]$";

/// The `@length(max)` of that same shape.
const ENTITY_ID_MAX: usize = 255;

/// The `@length(max)` of `ExceptionMessageContent`, the shape a refusal's `Message`
/// targets — so a refusal quoting a far longer id still has to fit here.
const MESSAGE_MAX: usize = 2048;

/// How many entries one batch read may carry: `EntityRequestList`'s
/// `@length(min: 1, max: 20)`.
const ENTITY_REQUEST_LIST_MAX: usize = 20;

/// How long this suite waits for a change set to reach a terminal status: far longer than
/// the spans the implementation publishes, so a loaded machine is not a failure.
const RUN_DEADLINE: Duration = Duration::from_secs(60);

/// How long this suite waits between two reads of the change set it is waiting on.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// One emulator: a router carrying only this service, over one shared engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

/// What the emulator answered: the HTTP status and the JSON body.
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    /// The wire error code (`__type`), or the empty string on a success.
    fn error_code(&self) -> &str {
        let raw = self.body["__type"].as_str().unwrap_or_default();
        raw.rsplit('#').next().unwrap_or(raw)
    }

    /// The string at `pointer`, or the empty string.
    fn text(&self, pointer: &str) -> String {
        self.body
            .pointer(pointer)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }

    /// The fault this answer carries: every error of this service spells it `Message`.
    fn message(&self) -> String {
        self.text("/Message")
    }

    /// The keys of the map at `pointer`, sorted — read through the map, since an id as
    /// submitted may carry a character a JSON pointer gives a meaning of its own.
    fn keys(&self, pointer: &str) -> Vec<String> {
        let mut keys: Vec<String> = self
            .body
            .pointer(pointer)
            .and_then(Value::as_object)
            .map(|map| map.keys().cloned().collect())
            .unwrap_or_default();
        keys.sort();
        keys
    }
}

async fn call(router: &MultiServiceRouter, method: &str, uri: &str, body: Option<Value>) -> Answer {
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    let mut builder = ::http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "catalog.marketplace.us-west-2.amazonaws.com")
        .header("authorization", SIGNED_FOR_US_WEST_2);
    if !payload.is_empty() {
        builder = builder.header("content-type", "application/json");
    }
    let request = builder
        .body(Bytes::from(payload))
        .expect("the test request is well formed");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            panic!(
                "{method} {uri} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    Answer { status, body }
}

/// The batch read of `entity_ids`, every entry naming the one catalog this service has.
async fn batch_read(router: &MultiServiceRouter, entity_ids: &[String]) -> Answer {
    let entries: Vec<Value> = entity_ids
        .iter()
        .map(|entity_id| json!({"Catalog": CATALOG, "EntityId": entity_id}))
        .collect();
    call(
        router,
        "POST",
        "/BatchDescribeEntities",
        Some(json!({"EntityRequestList": entries})),
    )
    .await
}

/// Create one entity through a change set, wait for that change set to reach a terminal
/// status (polled for the CONDITION, never slept for a fixed time) and answer the id the
/// catalog ends up holding.
async fn held_entity(router: &MultiServiceRouter) -> String {
    let started = call(
        router,
        "POST",
        "/StartChangeSet",
        Some(json!({
            "Catalog": CATALOG,
            "ChangeSet": [{
                "ChangeType": "CreateProduct",
                "Entity": {"Type": "AmiProduct@1.0"},
                "Details": json!({"ProductTitle": "answer-key-shape"}).to_string(),
            }],
        })),
    )
    .await;
    assert_eq!(
        started.status, 200,
        "StartChangeSet must answer 200, got {} with {:?}",
        started.status, started.body
    );
    let change_set_id = started.text("/ChangeSetId");

    let deadline = Instant::now() + RUN_DEADLINE;
    loop {
        let described = call(
            router,
            "GET",
            &format!("/DescribeChangeSet?catalog={CATALOG}&changeSetId={change_set_id}"),
            None,
        )
        .await;
        let status = described.text("/Status");
        if status == "SUCCEEDED" {
            break;
        }
        assert!(
            matches!(status.as_str(), "PREPARING" | "APPLYING"),
            "the change set must succeed, got status {status:?} with {:?}",
            described.body
        );
        assert!(
            Instant::now() < deadline,
            "change set {change_set_id} never reached a terminal status, last {status:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }

    let listed = call(
        router,
        "POST",
        "/ListEntities",
        Some(json!({"Catalog": CATALOG, "EntityType": "AmiProduct"})),
    )
    .await;
    listed
        .body
        .pointer("/EntitySummaryList/0/EntityId")
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| {
            panic!(
                "the applied change set must leave a readable entity, got {:?}",
                listed.body
            )
        })
}

/// Whether the modelled key shape can hold `value`: inside its `@length` and matching its
/// `@pattern`, both as the model states them.
fn key_shape_admits(pattern: &Regex, value: &str) -> bool {
    value.chars().count() <= ENTITY_ID_MAX && pattern.is_match(value)
}

/// RULE: every key a batch read answers with is a value the modelled key shape can hold
/// and one of the ids the call asked for; a submitted id that shape admits nowhere refuses
/// the call with the modelled `ValidationException`, naming the id in its message, and the
/// answer carries no map at all.
#[tokio::test]
async fn every_key_a_batch_read_answers_is_one_the_key_shape_admits() {
    let router = emulator();
    let held = held_entity(&router).await;
    let pattern = Regex::new(ENTITY_ID_PATTERN).expect("the modelled pattern is a regex");

    // Ids the key shape admits: the shortest form it allows, one at its `@length(max)`,
    // one carrying every separator it admits in the middle, and the id the catalog holds.
    let inside: Vec<String> = vec![
        "ab1".to_string(),
        "a".repeat(ENTITY_ID_MAX),
        "a0.b-c/d1".to_string(),
        "prod-keyshape01".to_string(),
        held.clone(),
    ];
    // Ids the key shape admits nowhere, one class each: a character the pattern admits
    // nowhere, a character only the wider `ResourceId` admits, a separator first, a
    // separator last, a value shorter than the pattern's three characters, the empty id
    // its `@length(min: 1)` excludes, one character past its `@length(max)`, and one far
    // past the room a refusal has to quote it in.
    let outside: Vec<String> = vec![
        "bad entity id!".to_string(),
        "prod_abcdef".to_string(),
        "-prod-abcdef".to_string(),
        "prod-abcdef.".to_string(),
        "ab".to_string(),
        String::new(),
        "a".repeat(ENTITY_ID_MAX + 1),
        "a".repeat(MESSAGE_MAX * 3),
    ];

    // (case, the ids one batch asks for) — batches of every size the list admits, and the
    // offending entry first, last and in the middle of what sits beside it.
    let mut batches: Vec<(String, Vec<String>)> = vec![
        ("every id the key shape admits".to_string(), inside.clone()),
        (
            "one id the catalog holds, alone".to_string(),
            vec![held.clone()],
        ),
        (
            "every entry the list may carry".to_string(),
            (0..ENTITY_REQUEST_LIST_MAX)
                .map(|index| format!("prod-keyshape{index:03}"))
                .collect(),
        ),
    ];
    for id in &outside {
        batches.push((format!("the id {id:?} alone"), vec![id.clone()]));
        batches.push((
            format!("the id {id:?} first, beside entries that resolve"),
            vec![id.clone(), held.clone(), "prod-keyshape02".to_string()],
        ));
        batches.push((
            format!("the id {id:?} last, beside entries that resolve"),
            vec![held.clone(), "prod-keyshape02".to_string(), id.clone()],
        ));
        batches.push((
            format!("the id {id:?} between two entries that resolve"),
            vec![held.clone(), id.clone(), "prod-keyshape02".to_string()],
        ));
    }

    for (case, asked) in batches {
        let answer = batch_read(&router, &asked).await;
        let refused = asked.iter().find(|id| !key_shape_admits(&pattern, id));

        if let Some(id) = refused {
            assert_eq!(
                (answer.status, answer.error_code()),
                (422, "ValidationException"),
                "case {case:?}: an id the key shape admits nowhere must refuse the call, \
                 got {} {:?} with {:?}",
                answer.status,
                answer.error_code(),
                answer.body
            );
            let message = answer.message();
            let length = message.chars().count();
            assert!(
                (1..=MESSAGE_MAX).contains(&length),
                "case {case:?}: the refusal's message must stay inside the modelled \
                 {MESSAGE_MAX} characters, got {length}"
            );
            assert!(
                message.starts_with("[Requested entity id '")
                    && message.ends_with(&format!(
                        "' is invalid. It should match with {ENTITY_ID_PATTERN}.]"
                    )),
                "case {case:?}: the refusal must name the rejected id and the form it had \
                 to satisfy, got {message:?}"
            );
            let quoted: String = id.chars().take(64).collect();
            assert!(
                quoted.is_empty() || message.contains(&quoted),
                "case {case:?}: the refusal must quote the id it rejected, got {message:?}"
            );
            assert!(
                answer.body.pointer("/Errors").is_none()
                    && answer.body.pointer("/EntityDetails").is_none(),
                "case {case:?}: a refused call carries no map at all, got {:?}",
                answer.body
            );
            continue;
        }

        assert_eq!(
            (answer.status, answer.error_code()),
            (200, ""),
            "case {case:?}: a batch of ids the key shape admits must be served, got {} \
             {:?} with {:?}",
            answer.status,
            answer.error_code(),
            answer.body
        );
        let mut reported = answer.keys("/Errors");
        reported.extend(answer.keys("/EntityDetails"));
        for key in &reported {
            assert!(
                key_shape_admits(&pattern, key),
                "case {case:?}: every key the answer carries must be a value the modelled \
                 key shape ({ENTITY_ID_PATTERN}, at most {ENTITY_ID_MAX} characters) can \
                 hold, got {key:?}"
            );
            assert!(
                asked.contains(key),
                "case {case:?}: every key the answer carries must be an id the call asked \
                 for, got {key:?} for {asked:?}"
            );
        }
        let mut expected = asked.clone();
        expected.sort();
        expected.dedup();
        let mut answered = reported.clone();
        answered.sort();
        assert_eq!(
            answered, expected,
            "case {case:?}: every entry asked for must be reported exactly once, got {:?}",
            answer.body
        );
    }
}
