// SPDX-License-Identifier: CC0-1.0

//! How long a fault this service builds around a SUBMITTED value may be, end to end over
//! HTTP.
//!
//! RULE: a message the emulator reports satisfies the modelled `@length` of the member
//! that carries it, so a sentence built around a submitted value quotes that value cut to
//! the room the sentence leaves inside that bound — the whole sentence always reported,
//! the value as far as it fits. The members that carry one are
//! `ExceptionMessageContent` for every modelled error's `Message` and
//! `BatchDescribeErrorMessageContent` for a batch entry's `ErrorMessage`
//! (`smithy_query(query="shape",
//! shape="ExceptionMessageContent,BatchDescribeErrorMessageContent")`: both
//! `@length(min: 1, max: 2048)`).
//!
//! The rule is the one this crate already states for the other values it quotes back (a
//! submitted details value in an `ErrorDetail$ErrorMessage`, a submitted scope value in a
//! `ControlError$Scope` entry); what it reaches here is every member whose boundary
//! validation this service replaces with a predicate of its own — those arrive at
//! whatever length they were sent — and `AssessmentIdentifier`, which its own
//! `@length(max: 2048)` lets fill a whole message on its own.
//!
//! Every assertion goes through the router, so each case exercises routing,
//! deserialization, the handler, the persisted state and serialization — the same path a
//! client takes.
//!
//! The rows differ along what the rule generalises over: which member carried the value
//! (nine of them, across six operations), which operation carried that member, whether
//! the bounded value is a fault's `Message` or one entry's `ErrorMessage` in a batch
//! answer, and how far past the bound the submitted value is (one character, twice it,
//! ten times it).

use std::sync::Arc;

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

/// How long a message may be: the `@length(min: 1, max: 2048)` of
/// `ExceptionMessageContent` and of `BatchDescribeErrorMessageContent`. Written out here
/// rather than read from the crate so an implementation quoting its own bound cannot make
/// this suite pass.
const MESSAGE_MAX: usize = 2048;

/// How much of the submitted value a fault must still name, however much of it the
/// message had room for: enough to see WHICH value was refused.
const NAMED_HEAD: usize = 255;

/// How long an entity id may be: the `@length(min: 1, max: 255)` of `EntityId`, the shape
/// `EntityRequest$EntityId` targets and the KEY shape of the `EntityDetails` / `Errors`
/// maps a batch read answers with (`smithy_query(query="shape", shape="EntityId,Errors")`).
/// Written out here rather than read from the crate so an implementation quoting its own
/// bound cannot make this suite pass.
const ENTITY_ID_MAX: usize = 255;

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

/// The start of `value` a fault has to name whatever else it does.
fn head(value: &str) -> String {
    value.chars().take(NAMED_HEAD).collect()
}

/// Assert `message` is a fault this service may report for `value`: inside the modelled
/// length of the member carrying it, non-empty, and still naming the value it refused.
fn assert_inside_the_message_bound(case: &str, message: &str, value: &str) {
    let length = message.chars().count();
    assert!(
        (1..=MESSAGE_MAX).contains(&length),
        "case {case:?}: the message must stay inside its modelled {MESSAGE_MAX} \
         characters, got {length}"
    );
    assert!(
        message.contains(&head(value)),
        "case {case:?}: the message must still name the value it refused, got {message:?}"
    );
}

/// One `StartChangeSet` change, with `members` merged over a change the catalog accepts —
/// so a row that malforms ONE member is refused for that member and nothing else.
fn change(members: Value) -> Value {
    let mut change = json!({
        "ChangeType": "CreateProduct",
        "Entity": {"Type": "AmiProduct@1.0"},
        "Details": json!({"ProductTitle": "modelled-answer-bounds"}).to_string(),
    });
    if let (Value::Object(target), Value::Object(extra)) = (&mut change, &members) {
        for (member, carried) in extra {
            target.insert(member.clone(), carried.clone());
        }
    }
    change
}

/// Every call that carries `value` in a member this service judges with a predicate of
/// its own — so the whole submitted value reaches the fault that quotes it — as
/// (member, method, uri, body).
fn faults_quoting(value: &str) -> Vec<(&'static str, &'static str, String, Option<Value>)> {
    vec![
        (
            "DescribeEntity EntityId",
            "GET",
            format!("/DescribeEntity?catalog={CATALOG}&entityId={value}"),
            None,
        ),
        (
            "ListEntities Catalog",
            "POST",
            "/ListEntities".to_string(),
            Some(json!({"Catalog": value, "EntityType": "AmiProduct"})),
        ),
        (
            "ListEntities EntityType",
            "POST",
            "/ListEntities".to_string(),
            Some(json!({"Catalog": CATALOG, "EntityType": value})),
        ),
        (
            "StartChangeSet ChangeSetName",
            "POST",
            "/StartChangeSet".to_string(),
            Some(json!({
                "Catalog": CATALOG,
                "ChangeSet": [change(json!({}))],
                "ChangeSetName": value,
            })),
        ),
        (
            "StartChangeSet ClientRequestToken",
            "POST",
            "/StartChangeSet".to_string(),
            Some(json!({
                "Catalog": CATALOG,
                "ChangeSet": [change(json!({}))],
                "ClientRequestToken": value,
            })),
        ),
        (
            "StartChangeSet ChangeSet.Entity.Type",
            "POST",
            "/StartChangeSet".to_string(),
            Some(json!({
                "Catalog": CATALOG,
                "ChangeSet": [change(json!({"Entity": {"Type": value}}))],
            })),
        ),
        (
            "StartChangeSet ChangeSet.Entity.Identifier",
            "POST",
            "/StartChangeSet".to_string(),
            Some(json!({
                "Catalog": CATALOG,
                "ChangeSet": [change(json!({
                    "ChangeType": "UpdateInformation",
                    "Entity": {"Type": "AmiProduct@1.0", "Identifier": value},
                }))],
            })),
        ),
        (
            "StartChangeSet ChangeSet.ChangeName",
            "POST",
            "/StartChangeSet".to_string(),
            Some(json!({
                "Catalog": CATALOG,
                "ChangeSet": [change(json!({"ChangeName": value}))],
            })),
        ),
        (
            "DescribeAssessment AssessmentIdentifier",
            "POST",
            "/DescribeAssessment".to_string(),
            Some(json!({"Catalog": CATALOG, "AssessmentIdentifier": value})),
        ),
        (
            "StartChangeSet ChangeSet.ChangeType",
            "POST",
            "/StartChangeSet".to_string(),
            Some(json!({
                "Catalog": CATALOG,
                "ChangeSet": [change(json!({"ChangeType": value}))],
            })),
        ),
        (
            "ListEntities Sort.SortBy",
            "POST",
            "/ListEntities".to_string(),
            Some(json!({
                "Catalog": CATALOG,
                "EntityType": "AmiProduct",
                "Sort": {"SortBy": value},
            })),
        ),
        (
            "ListTagsForResource ResourceArn",
            "POST",
            "/ListTagsForResource".to_string(),
            Some(json!({"ResourceArn": value})),
        ),
    ]
}

/// RULE: a top-level fault that quotes a submitted value stays inside the length its
/// `Message` declares, and still names the value it refused — for every member whose
/// published syntax this service judges itself, so no value a caller can send takes the
/// fault out of contract.
#[tokio::test]
async fn a_top_level_fault_quoting_a_submitted_value_stays_inside_its_message_length() {
    let router = emulator();

    for size in [MESSAGE_MAX + 1, MESSAGE_MAX * 2, MESSAGE_MAX * 10] {
        let value = "a".repeat(size);
        for (member, method, uri, body) in faults_quoting(&value) {
            let case = format!("{member} of {size} characters");
            let answer = call(&router, method, &uri, body).await;
            assert_eq!(
                (answer.status, answer.error_code()),
                (422, "ValidationException"),
                "case {case:?}: a value outside the published syntax must be the modelled \
                 422, got {} {:?} with {:?}",
                answer.status,
                answer.error_code(),
                answer.body
            );
            assert_inside_the_message_bound(&case, &answer.message(), &value);
        }
    }
}

/// RULE, for what a batch read answers: an entry's `ErrorMessage` stays inside the
/// modelled `@length` of `BatchDescribeErrorMessageContent` and still names the id it is
/// about, and the entry is keyed by the id as submitted, since that is the only key the
/// caller could look its own entry up by — which is always a value the key shape admits,
/// because an id it does not admit refuses the call instead, in a top-level fault held to
/// its own modelled length (the sentence whole, the quote cut to the room it leaves).
///
/// The rows differ along the size of the submitted id: the shortest id the published
/// syntax admits, one in between, the published bound, one past it, twice the message bound
/// and ten times it. Each is asked for alone and beside an id the catalog does not hold,
/// so the rule is asserted on a mixed batch too.
#[tokio::test]
async fn a_batch_answer_keys_and_messages_stay_inside_their_modelled_lengths() {
    let router = emulator();
    /// A well-formed id no change set created, for the entry beside the one under test.
    const MISSING: &str = "prod-answerbounds01";

    for size in [
        3,
        64,
        ENTITY_ID_MAX,
        ENTITY_ID_MAX + 1,
        MESSAGE_MAX * 2,
        MESSAGE_MAX * 10,
    ] {
        let entity_id = "a".repeat(size);
        // An id of alphanumerics is inside the published syntax exactly while it is
        // inside the modelled length, so what the call answers follows from its size:
        // inside it, the per-entry channel keyed by the id; outside it, the refusal of the
        // whole call, since no key of the answer could hold the id.
        let inside_the_key_shape = size <= ENTITY_ID_MAX;
        for beside in [false, true] {
            let case = format!(
                "an entry of {size} characters{}",
                if beside { ", beside a missing id" } else { " alone" }
            );
            let mut entries = vec![json!({"Catalog": CATALOG, "EntityId": entity_id})];
            if beside {
                entries.push(json!({"Catalog": CATALOG, "EntityId": MISSING}));
            }
            let asked = entries.len();
            let answer = call(
                &router,
                "POST",
                "/BatchDescribeEntities",
                Some(json!({"EntityRequestList": entries})),
            )
            .await;
            if !inside_the_key_shape {
                assert_eq!(
                    (answer.status, answer.error_code()),
                    (422, "ValidationException"),
                    "case {case:?}: an id no key of the answer could hold must refuse the \
                     call, got {} {:?} with {:?}",
                    answer.status,
                    answer.error_code(),
                    answer.body
                );
                assert_inside_the_message_bound(&case, &answer.message(), &entity_id);
                assert!(
                    answer.body.pointer("/Errors").is_none()
                        && answer.body.pointer("/EntityDetails").is_none(),
                    "case {case:?}: a refused call reports no entry at all, got {:?}",
                    answer.body
                );
                continue;
            }
            assert_eq!(
                (answer.status, answer.error_code()),
                (200, ""),
                "case {case:?}: a batch read of ids the key shape admits reports each entry \
                 rather than refusing the call, got {} {:?} with {:?}",
                answer.status,
                answer.error_code(),
                answer.body
            );
            let reported = answer
                .body
                .pointer("/Errors")
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default();
            assert_eq!(
                reported.len(),
                asked,
                "case {case:?}: every entry must be reported once, got {:?}",
                answer.body
            );
            for (key, detail) in &reported {
                let message = detail["ErrorMessage"].as_str().unwrap_or_default();
                assert_inside_the_message_bound(&case, message, key);
                let length = key.chars().count();
                assert!(
                    (1..=ENTITY_ID_MAX).contains(&length),
                    "case {case:?}: a reported key must stay inside the modelled \
                     {ENTITY_ID_MAX} characters of the key shape, got {length}"
                );
            }
            let entry = reported.get(&entity_id).unwrap_or_else(|| {
                panic!(
                    "case {case:?}: the entry must be reported under the id that was asked \
                     for, got {:?}",
                    answer.body
                )
            });
            assert_eq!(
                entry["ErrorCode"].as_str().unwrap_or_default(),
                "ResourceNotFoundException",
                "case {case:?}: the entry must carry the code a single read of that id \
                 raises, got {entry:?}"
            );
        }
    }

    // An id INSIDE that length but outside the published form is the other half of the
    // same rule: no key of the answer could hold it either, so the call is refused in a
    // sentence held to the same bound, and the entry beside it is reported not at all.
    for size in [3, ENTITY_ID_MAX] {
        let entity_id = format!("{}!", "a".repeat(size - 1));
        let case = format!("a malformed entry of {size} characters");
        let answer = call(
            &router,
            "POST",
            "/BatchDescribeEntities",
            Some(json!({"EntityRequestList": [
                {"Catalog": CATALOG, "EntityId": entity_id},
                {"Catalog": CATALOG, "EntityId": MISSING},
            ]})),
        )
        .await;
        assert_eq!(
            (answer.status, answer.error_code()),
            (422, "ValidationException"),
            "case {case:?}: a malformed entry refuses the call, got {} {:?} with {:?}",
            answer.status,
            answer.error_code(),
            answer.body
        );
        assert_inside_the_message_bound(&case, &answer.message(), &entity_id);
        assert!(
            answer.body.pointer("/Errors").is_none()
                && answer.body.pointer("/EntityDetails").is_none(),
            "case {case:?}: a refused call reports no entry at all, got {:?}",
            answer.body
        );
    }
}
