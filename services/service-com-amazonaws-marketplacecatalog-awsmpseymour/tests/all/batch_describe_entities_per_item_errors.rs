// SPDX-License-Identifier: CC0-1.0

//! Where a batch read states what is wrong with ONE entry, end to end over HTTP.
//!
//! RULE: an operation whose response models a per-item error channel keyed by the id each
//! item asked for reports an item's own failure in that channel and answers its documented
//! success status; only a fault about the REQUEST as a whole refuses the call. For
//! `BatchDescribeEntities` the channel is `Errors`, "a map of errors returned, with
//! EntityId as the key and errorDetail as the value", beside `EntityDetails`
//! (`smithy_query(query="operation", operation="BatchDescribeEntities")`, success code
//! 200), so each entry lands under the id as submitted, carrying the error a single read
//! of that id raises: `ValidationException` for an id outside the form the service
//! publishes for an entity id — `EntityId`'s
//! `@pattern("^[a-zA-Z0-9][.a-zA-Z0-9/-]+[a-zA-Z0-9]$")` inside its
//! `@length(min: 1, max: 255)` (`smithy_query(query="shape", shape="EntityId")`) — and
//! `ResourceNotFoundException` for an id inside that form the catalog does not hold. The
//! request's own members keep refusing the call: `EntityRequestList` (required,
//! `@length(min: 1, max: 20)`) and each entry's `Catalog`.
//!
//! The table's rows differ along what the rule generalises over: how each id fails (its
//! form, its length, the catalog not holding it, nothing at all), how many entries the
//! batch carries, in what order they sit, and whether the batch mixes classes — the single
//! malformed id and the malformed-beside-missing mix being two rows of it.
//!
//! Every assertion goes through the router, so each case exercises routing,
//! deserialization, the handler, the persisted state and serialization — the same path a
//! client takes.

use std::collections::BTreeMap;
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
const SIGNED_FOR_US_EAST_1: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/us-east-1/aws-marketplace/aws4_request, \
     SignedHeaders=host, Signature=abc";

/// The form the service publishes for an entity id: the modelled `EntityId` `@pattern`,
/// quoted verbatim in the sentence that refuses a value outside it. Written out here
/// rather than read from the crate, so an implementation quoting its own form cannot make
/// this suite pass.
const ENTITY_ID_PATTERN: &str = "^[a-zA-Z0-9][.a-zA-Z0-9/-]+[a-zA-Z0-9]$";

/// How long an entity id may be: `EntityId`'s `@length(min: 1, max: 255)`.
const ENTITY_ID_MAX: usize = 255;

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

    /// The JSON object at `pointer`, or an empty map when the member is absent.
    fn map(&self, pointer: &str) -> serde_json::Map<String, Value> {
        self.body
            .pointer(pointer)
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default()
    }

    /// The `(ErrorCode, ErrorMessage)` of every entry in the per-item channel, keyed by
    /// the id it is reported under — read through the map, since an id as submitted may
    /// carry a character a JSON pointer gives a meaning of its own.
    fn reported_errors(&self) -> BTreeMap<String, (String, String)> {
        self.map("/Errors")
            .into_iter()
            .map(|(key, detail)| {
                let code = detail["ErrorCode"].as_str().unwrap_or_default().to_string();
                let message = detail["ErrorMessage"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string();
                (key, (code, message))
            })
            .collect()
    }
}

async fn call(router: &MultiServiceRouter, method: &str, uri: &str, body: Option<Value>) -> Answer {
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    let mut builder = ::http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "catalog.marketplace.us-east-1.amazonaws.com")
        .header("authorization", SIGNED_FOR_US_EAST_1);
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

/// Create one entity through a change set, wait for the change set to reach a terminal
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
                "Details": json!({"ProductTitle": "batch-per-item-errors"}).to_string(),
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

/// What the rule requires the answer to say about one submitted id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Expected {
    /// Served: the entry lands in `EntityDetails`.
    Served,
    /// One `Errors` entry, `ResourceNotFoundException` and the does-not-exist sentence.
    Missing,
    /// One `Errors` entry, `ValidationException` and the pattern sentence.
    Malformed,
}

/// The entry the rule requires for `entity_id`, as `(ErrorCode, ErrorMessage)`.
fn required_entry(entity_id: &str, expected: Expected) -> (String, String) {
    match expected {
        Expected::Served => unreachable!("a served entry carries no error"),
        Expected::Missing => (
            "ResourceNotFoundException".to_string(),
            format!("Requested entity '{entity_id}' does not exist."),
        ),
        Expected::Malformed => (
            "ValidationException".to_string(),
            format!(
                "Requested entity id '{entity_id}' is invalid. It should match with \
                 {ENTITY_ID_PATTERN}."
            ),
        ),
    }
}

/// RULE: each entry of a batch read is reported under the id as submitted — in
/// `EntityDetails` when the catalog holds it, and otherwise in the per-item `Errors`
/// channel with the code and sentence a single read of that id raises — and the call
/// answers 200 whatever its entries resolve to, so one entry's fault costs the caller
/// nothing but that entry.
#[tokio::test]
async fn each_entry_of_a_batch_read_carries_its_own_outcome() {
    let router = emulator();
    let held = held_entity(&router).await;

    // Ids no change set ever created, each inside the published form.
    let missing_one = "prod-peritem01".to_string();
    let missing_two = "prod-peritem02".to_string();
    // Ids outside the published form, one class each: a character the form admits
    // nowhere, one the wider `ResourceId` admits, a separator at an edge, a value shorter
    // than the three characters the form needs, the empty id its `min: 1` excludes, and a
    // value one character past its `max`.
    let malformed_spaces = "bad entity id!".to_string();
    let malformed_underscore = "prod_abcdef".to_string();
    let malformed_edge = "-prod-abcdef".to_string();
    let malformed_short = "ab".to_string();
    let malformed_empty = String::new();
    let malformed_long = "a".repeat(ENTITY_ID_MAX + 1);

    // (case, the ids one batch asks for, what the rule requires for each)
    let rows: Vec<(&str, Vec<(String, Expected)>)> = vec![
        (
            "one malformed id alone",
            vec![(malformed_spaces.clone(), Expected::Malformed)],
        ),
        (
            "a malformed id beside a well-formed one the catalog does not hold",
            vec![
                (missing_one.clone(), Expected::Missing),
                (malformed_spaces.clone(), Expected::Malformed),
            ],
        ),
        (
            "the same mix in the other order",
            vec![
                (malformed_spaces.clone(), Expected::Malformed),
                (missing_one.clone(), Expected::Missing),
            ],
        ),
        (
            "a malformed id between an entity the catalog holds and a missing one",
            vec![
                (held.clone(), Expected::Served),
                (malformed_underscore.clone(), Expected::Malformed),
                (missing_two.clone(), Expected::Missing),
            ],
        ),
        (
            "every class the form excludes in one batch",
            vec![
                (malformed_spaces.clone(), Expected::Malformed),
                (malformed_underscore.clone(), Expected::Malformed),
                (malformed_edge.clone(), Expected::Malformed),
                (malformed_short.clone(), Expected::Malformed),
                (malformed_empty.clone(), Expected::Malformed),
                (malformed_long.clone(), Expected::Malformed),
            ],
        ),
        (
            "a batch whose every entry resolves",
            vec![(held.clone(), Expected::Served)],
        ),
        (
            "a batch of well-formed ids the catalog does not hold",
            vec![
                (missing_one.clone(), Expected::Missing),
                (missing_two.clone(), Expected::Missing),
            ],
        ),
    ];

    for (case, asked) in &rows {
        let entity_ids: Vec<String> = asked.iter().map(|(id, _)| id.clone()).collect();
        let answer = batch_read(&router, &entity_ids).await;
        assert_eq!(
            (answer.status, answer.error_code()),
            (200, ""),
            "case {case:?}: a batch read answers 200 whatever its entries resolve to, got \
             {} {:?} with {:?}",
            answer.status,
            answer.error_code(),
            answer.body
        );

        let expected_served: Vec<String> = asked
            .iter()
            .filter(|(_, expected)| *expected == Expected::Served)
            .map(|(id, _)| id.clone())
            .collect();
        let mut served: Vec<String> = answer.map("/EntityDetails").keys().cloned().collect();
        served.sort();
        let mut expected_served_sorted = expected_served.clone();
        expected_served_sorted.sort();
        assert_eq!(
            served, expected_served_sorted,
            "case {case:?}: EntityDetails must hold exactly the entities the catalog has, \
             got {:?}",
            answer.body
        );

        let expected_errors: BTreeMap<String, (String, String)> = asked
            .iter()
            .filter(|(_, expected)| *expected != Expected::Served)
            .map(|(id, expected)| (id.clone(), required_entry(id, *expected)))
            .collect();
        assert_eq!(
            answer.reported_errors(),
            expected_errors,
            "case {case:?}: every entry that failed must be reported under the id as \
             submitted, with the code and sentence a single read of it raises, got {:?}",
            answer.body
        );
    }

    // The entity the catalog holds reads back exactly as it did: reporting a bad entry
    // wrote nothing.
    let after = batch_read(&router, std::slice::from_ref(&held)).await;
    assert!(
        after.map("/EntityDetails").contains_key(&held),
        "the catalog must still serve the entity it holds, got {:?}",
        after.body
    );
}

/// RULE, the other side of it: a fault about the REQUEST — its entry list, or an entry's
/// `Catalog` — still refuses the whole call, so moving an item's own fault into the
/// per-item channel did not move the request's.
///
/// The rows span the request members the rule leaves refusing the call: the entry list
/// absent, empty and one entry past its modelled maximum, and an entry naming a catalog
/// this service does not serve or no catalog name at all — each carried beside entries
/// that would otherwise have been reported.
#[tokio::test]
async fn a_malformed_request_still_refuses_the_whole_batch_read() {
    let router = emulator();

    let too_many: Vec<Value> = (0..=ENTITY_REQUEST_LIST_MAX)
        .map(|index| json!({"Catalog": CATALOG, "EntityId": format!("prod-request{index:03}")}))
        .collect();

    // (case, request body, the status the refusal takes: a member held to exactly the
    // model's own constraint is refused at the boundary, before any handler runs, so that
    // refusal takes the protocol's own 400, while a member this service judges itself is
    // the handler's modelled `ValidationException` and its 422. The CODE is the same
    // either way, which is what a client branches on.)
    let rows: Vec<(&str, Value, u16)> = vec![
        ("no entry list at all", json!({}), 400),
        ("an empty entry list", json!({"EntityRequestList": []}), 400),
        (
            "one entry past the modelled maximum",
            json!({"EntityRequestList": too_many}),
            400,
        ),
        (
            "an entry naming a catalog this service does not serve",
            json!({"EntityRequestList": [
                {"Catalog": "AWSMarketplace", "EntityId": "prod-request001"},
                {"Catalog": "SomeOtherCatalog", "EntityId": "bad entity id!"},
            ]}),
            422,
        ),
        (
            "an entry whose catalog is no catalog name at all",
            json!({"EntityRequestList": [
                {"Catalog": ".not-a-catalog", "EntityId": "prod-request001"},
            ]}),
            422,
        ),
    ];

    for (case, body, status) in rows {
        let answer = call(
            &router,
            "POST",
            "/BatchDescribeEntities",
            Some(body.clone()),
        )
        .await;
        assert_eq!(
            (answer.status, answer.error_code()),
            (status, "ValidationException"),
            "case {case:?}: a malformed request is refused for the whole call, got {} {:?} \
             with {:?}",
            answer.status,
            answer.error_code(),
            answer.body
        );
        assert!(
            answer.body.pointer("/EntityDetails").is_none()
                && answer.body.pointer("/Errors").is_none(),
            "case {case:?}: a refused call reports no entry at all, got {:?}",
            answer.body
        );
    }
}
