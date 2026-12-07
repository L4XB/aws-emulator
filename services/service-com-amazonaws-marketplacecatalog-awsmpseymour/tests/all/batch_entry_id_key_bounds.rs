// SPDX-License-Identifier: CC0-1.0

//! What a batch read reports per ENTRY, end to end over HTTP.
//!
//! RULE: this operation's answer carries a per-item error channel — `Errors`, keyed by the
//! `EntityId` that was asked for — so whatever is wrong with ONE entry is reported for
//! that entry, under the id as submitted, carrying the error a single read of the same id
//! raises: `ValidationException` and the pattern sentence for an id outside the form this
//! service publishes for an entity id (`EntityId`'s
//! `@pattern("^[a-zA-Z0-9][.a-zA-Z0-9/-]+[a-zA-Z0-9]$")` inside its
//! `@length(min: 1, max: 255)`, `smithy_query(query="shape",
//! shape="EntityId,Errors,EntityDetails")`), `ResourceNotFoundException` and the
//! does-not-exist sentence for an id inside that form the catalog does not hold. The call
//! itself is served either way, and every entry beside the offending one is answered on
//! its own terms.
//!
//! The rows span what the rule generalises over: the size of the submitted id (at the
//! bound, one past it, far past it, empty), its form (an id the catalog holds, a
//! well-formed id it does not, ids broken each way the published form excludes), where in
//! the request list it sits (first, last, alone, beside entries that resolve), and how many
//! entries the batch carries (one, two, and the modelled maximum of twenty).
//!
//! Every assertion goes through the router, so each case exercises routing,
//! deserialization, the handler, the persisted state and serialization — the same path a
//! client takes.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_marketplacecatalog_awsmpseymour::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The catalog every operation's `Catalog` member documents as its fixed value.
const CATALOG: &str = "AWSMarketplace";

/// A SigV4 credential scope naming this service's signing name (`aws-marketplace`), which
/// is what routes a request here.
const SIGNED_FOR_EU_WEST_1: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/eu-west-1/aws-marketplace/aws4_request, \
     SignedHeaders=host, Signature=abc";

/// How long an entity id may be: the `@length(min: 1, max: 255)` of `EntityId`, the shape
/// `EntityRequest$EntityId` targets and the key shape of both maps this operation answers
/// with. Written out here rather than read from the crate so an implementation quoting its
/// own bound cannot make this suite pass.
const ENTITY_ID_MAX: usize = 255;

/// The syntax the service publishes for an entity id: the modelled `EntityId` `@pattern`,
/// quoted verbatim in the refusal for a value outside it.
const ENTITY_ID_PATTERN: &str = "^[a-zA-Z0-9][.a-zA-Z0-9/-]+[a-zA-Z0-9]$";

/// How many entries one batch read may carry: `EntityRequestList`'s `@length(min: 1,
/// max: 20)` (`smithy_query(query="operation", operation="BatchDescribeEntities")`).
const ENTITY_REQUEST_LIST_MAX: usize = 20;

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

    /// The keys of the JSON object at `pointer`, sorted.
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

    /// The value the map at `pointer` holds under `key`, addressed through the map rather
    /// than through a JSON pointer: an id as submitted may carry the `/` and `~` a pointer
    /// gives a meaning of its own.
    fn entry(&self, pointer: &str, key: &str) -> Option<Value> {
        self.body
            .pointer(pointer)
            .and_then(Value::as_object)
            .and_then(|map| map.get(key).cloned())
    }
}

async fn call(router: &MultiServiceRouter, method: &str, uri: &str, body: Option<Value>) -> Answer {
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    let mut builder = ::http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "catalog.marketplace.eu-west-1.amazonaws.com")
        .header("authorization", SIGNED_FOR_EU_WEST_1);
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

/// An entity id of exactly `length` characters, inside the published entity-id syntax.
fn entity_id(length: usize) -> String {
    "a".repeat(length)
}

/// The id of one entity this catalog holds: started through a change set, then read back
/// off the entity list once the clock has carried that change set to a terminal status.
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
                "Details": json!({"ProductTitle": "batch-entry-id-key-bounds"}).to_string(),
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

    // The wait is for the CONDITION — the change set reaching a terminal status — bounded
    // by a deadline generous enough for a loaded machine.
    let deadline = Instant::now() + Duration::from_secs(60);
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
            ["PREPARING", "APPLYING"].contains(&status.as_str()),
            "change set {change_set_id} must reach SUCCEEDED, reported {status:?} with {:?}",
            described.body
        );
        assert!(
            Instant::now() < deadline,
            "change set {change_set_id} must reach SUCCEEDED, last reported {status:?}"
        );
        std::thread::sleep(Duration::from_millis(20));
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
        .unwrap_or_else(|| panic!("the applied change set must leave one entity: {:?}", listed.body))
}

/// RULE: every key a batch read answers with is one of the ids that were asked for, and an
/// entry whose id the published form admits is reported under its own id — in
/// `EntityDetails` when the catalog holds it and in `Errors` when it does not.
#[tokio::test]
async fn every_key_a_batch_read_answers_is_one_asked_for_and_inside_the_key_shape() {
    let router = emulator();
    let held = held_entity(&router).await;

    /// A well-formed id no change set ever created.
    const MISSING: &str = "prod-keybounds01";

    // (case, the ids one batch asks for)
    let served: Vec<(String, Vec<String>)> = vec![
        ("an id at the key's modelled length".to_string(), vec![entity_id(ENTITY_ID_MAX)]),
        ("the shortest id the published form admits".to_string(), vec!["ab1".to_string()]),
        ("an id the catalog holds".to_string(), vec![held.clone()]),
        (
            "an id the catalog holds beside one it does not".to_string(),
            vec![held.clone(), MISSING.to_string()],
        ),
        (
            "an id carrying the separators the form admits in the middle".to_string(),
            vec!["a0.b-c/d1".to_string()],
        ),
        (
            "every entry the list may carry, each inside the shape".to_string(),
            (0..ENTITY_REQUEST_LIST_MAX)
                .map(|index| format!("prod-keybounds{index:02}"))
                .collect(),
        ),
    ];

    for (case, asked) in served {
        let answer = batch_read(&router, &asked).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: a batch read of entries the key shape admits answers 200, got \
             {} with {:?}",
            answer.status, answer.body
        );
        let mut reported = answer.keys("/Errors");
        reported.extend(answer.keys("/EntityDetails"));
        assert_eq!(
            reported.len(),
            asked.len(),
            "case {case:?}: every entry asked for must be reported exactly once, got {:?}",
            answer.body
        );
        for key in &reported {
            let length = key.chars().count();
            assert!(
                (1..=ENTITY_ID_MAX).contains(&length),
                "case {case:?}: a reported key must stay inside the modelled \
                 {ENTITY_ID_MAX} characters of the key shape, got {length}"
            );
            assert!(
                asked.contains(key),
                "case {case:?}: a reported key must be one of the ids asked for, got \
                 {key:?} for {asked:?}"
            );
        }
        if asked.contains(&held) {
            assert!(
                answer.keys("/EntityDetails").contains(&held),
                "case {case:?}: the entity the catalog holds must be served, got {:?}",
                answer.body
            );
        }
    }
}

/// RULE: an id outside the published form is reported for ITS OWN entry — with the fault a
/// single read of the same id raises — whatever sits beside it in the batch and wherever in
/// the request list it sits, and the catalog is left as it was.
#[tokio::test]
async fn an_id_outside_the_published_form_is_reported_for_its_own_entry() {
    let router = emulator();
    let held = held_entity(&router).await;

    // What the rule generalises over: the sizes the published form's `@length` excludes —
    // one character past the bound, far past it, far enough past it that the sentence
    // quoting the id has to cut the quote, and the empty id its `min: 1` excludes — and
    // the forms its `@pattern` excludes: a character the pattern admits nowhere, one the
    // wider `ResourceId` admits, a separator at an edge, and a value too short.
    let outside = [
        entity_id(ENTITY_ID_MAX + 1),
        entity_id(1024),
        entity_id(ENTITY_ID_MAX * 20),
        String::new(),
        "bad entity id!".to_string(),
        "ent_1".to_string(),
        "-ab1".to_string(),
        "ab1.".to_string(),
        "ab".to_string(),
    ];

    for id in outside {
        // Where the offending entry sits: alone, first, last.
        let batches = [
            ("alone", vec![id.clone()]),
            ("first, beside the held entity", vec![id.clone(), held.clone()]),
            ("last, beside the held entity", vec![held.clone(), id.clone()]),
        ];
        for (position, asked) in batches {
            let case = format!("the id {id:?} ({} characters), {position}", id.chars().count());
            let answer = batch_read(&router, &asked).await;
            assert_eq!(
                (answer.status, answer.error_code()),
                (200, ""),
                "case {case:?}: an id outside the published form is one entry's fault, not \
                 the call's, got {} {:?} with {:?}",
                answer.status,
                answer.error_code(),
                answer.body
            );
            let detail = answer.entry("/Errors", &id).unwrap_or_else(|| {
                panic!(
                    "case {case:?}: the entry must be reported under the id as submitted, \
                     got {:?}",
                    answer.body
                )
            });
            assert_eq!(
                detail["ErrorCode"].as_str().unwrap_or_default(),
                "ValidationException",
                "case {case:?}: the entry must carry the code a single read of that id \
                 raises, got {detail:?}"
            );
            let message = detail["ErrorMessage"].as_str().unwrap_or_default();
            assert!(
                message.starts_with("Requested entity id '")
                    && message.ends_with(&format!(
                        "' is invalid. It should match with {ENTITY_ID_PATTERN}."
                    )),
                "case {case:?}: the entry must carry the sentence a single read of that id \
                 raises, got {message:?}"
            );
            assert!(
                answer.entry("/EntityDetails", &id).is_none(),
                "case {case:?}: an id that named no entity must not be served, got {:?}",
                answer.body
            );
            if asked.contains(&held) {
                assert!(
                    answer.keys("/EntityDetails").contains(&held),
                    "case {case:?}: the entry beside it must still be served, got {:?}",
                    answer.body
                );
            }

            // The read changed nothing: the entity still reads back as it did.
            let after = batch_read(&router, std::slice::from_ref(&held)).await;
            assert!(
                after.keys("/EntityDetails").contains(&held),
                "case {case:?}: the catalog must still serve the entity it holds, got {:?}",
                after.body
            );
        }
    }
}

/// RULE, across the two read paths: a single read and a batch read of the SAME id outside
/// the published form state the same fault — the single read as its modelled error, the
/// batch read as that entry's error, the brackets a top-level `Message` wraps its sentence
/// in being the only difference — so neither path accepts a value the other refuses.
#[tokio::test]
async fn one_read_and_a_batch_of_them_state_the_same_fault_for_the_same_id() {
    let router = emulator();

    for id in [
        entity_id(ENTITY_ID_MAX + 1),
        entity_id(1024),
        // Over-long AND outside the published form, so one answer covers both halves.
        format!("{}!", entity_id(ENTITY_ID_MAX)),
        // Inside the length, outside the form: the other half on its own.
        "ent_1".to_string(),
    ] {
        let case = format!("the id {id:?} ({} characters)", id.chars().count());
        let single = call(
            &router,
            "GET",
            &format!(
                "/DescribeEntity?catalog={CATALOG}&entityId={}",
                id.replace('!', "%21")
            ),
            None,
        )
        .await;
        let batched = batch_read(&router, std::slice::from_ref(&id)).await;
        assert_eq!(
            (single.status, single.error_code()),
            (422, "ValidationException"),
            "case {case:?}: the single read must refuse it, got {} {:?} with {:?}",
            single.status,
            single.error_code(),
            single.body
        );
        assert_eq!(
            batched.status, 200,
            "case {case:?}: the batch read must serve the call and report the entry, got \
             {} with {:?}",
            batched.status, batched.body
        );
        let detail = batched.entry("/Errors", &id).unwrap_or_else(|| {
            panic!(
                "case {case:?}: the entry must be reported under the id as submitted, got \
                 {:?}",
                batched.body
            )
        });
        let unbracketed = single
            .message()
            .strip_prefix('[')
            .and_then(|message| message.strip_suffix(']'))
            .unwrap_or_default()
            .to_string();
        assert_eq!(
            (
                detail["ErrorCode"].as_str().unwrap_or_default(),
                detail["ErrorMessage"].as_str().unwrap_or_default()
            ),
            (single.error_code(), unbracketed.as_str()),
            "case {case:?}: both paths must state the same fault, got {detail:?} beside \
             {:?}",
            single.message()
        );
    }
}
