// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP coverage of what the three tagging operations resolve a
//! `data-automation-library` ARN — and the ARNs of the ingestion jobs submitted against it —
//! AGAINST.
//!
//! RULE under test: a tagging call resolves its `resourceARN` against the resources the store
//! holds AS OF the instant of the call, so a resource whose removal the clock has already
//! made due resolves to nothing for `TagResource`, `UntagResource` and `ListTagsForResource`
//! exactly as it does for the operations addressed at that resource — the modelled
//! `ResourceNotFoundException` (HTTP 404) with this service's tagging sentence, never a 200
//! reporting or writing a tag list of a resource that no longer exists. A resource the clock
//! owes nothing for is untouched by that resolution.
//!
//! The suites are TABLE-driven along what the rule generalises over: the tagging OPERATION,
//! the resource KIND the ARN names (the released library itself and an ingestion job its
//! removal releases with it), whether the removal has fallen due, and which resources of the
//! store the clock owes nothing for. Nothing here asserts on elapsed time: the case that
//! waits for a real settling polls the CONDITION under a deadline far larger than the span,
//! and every other case puts the due instant where it needs it instead of waiting for it.

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_bedrock_amazonbedrockcontrolplaneservice::EmulatedService as ControlPlane;
use service_com_amazonaws_bedrockdataautomation_amazonbedrockkeystonebuildtimeservice::state::ComAmazonawsBedrockdataautomationAmazonbedrockkeystonebuildtimeserviceState as ServiceState;
use service_com_amazonaws_bedrockdataautomation_amazonbedrockkeystonebuildtimeservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use crate::support::{encode_label, string_at};

/// The Region every case signs for.
const REGION: &str = "us-east-1";

/// How long the one case that waits for a real settling is willing to wait, and how often it
/// looks again. The deadline is far larger than the service's deletion span, so a loaded host
/// cannot fail a case a fast one passes; what is asserted is the CONDITION, never the time it
/// took.
const SETTLING_DEADLINE: Duration = Duration::from_secs(60);
const LOOK_AGAIN_AFTER: Duration = Duration::from_millis(25);

/// How far into the future a case puts a due instant it wants NOT to have arrived, and how
/// far into the past one it wants to have arrived. Both are generous: no case depends on how
/// fast the host runs.
const WELL_AHEAD: Duration = Duration::from_secs(3_600);

fn authorization() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDTESTKEY/20240101/{REGION}/bedrock/aws4_request, \
         SignedHeaders=host, Signature=0123456789abcdef"
    )
}

/// This service beside the Bedrock control plane on ONE engine, which is how the assembled
/// emulator mounts them — and the only way a request on the three shared tagging paths
/// reaches this model's handlers. The engine handle lets a case assert what the store HOLDS
/// and put a due instant where the case needs it.
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    router.register_service(ControlPlane::new(Arc::clone(&engine)));
    (router, engine)
}

async fn call(router: &MultiServiceRouter, method: &str, uri: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "bedrock-data-automation.amazonaws.com")
        .header("content-type", "application/json")
        .header("authorization", authorization())
        .body(Bytes::from(
            serde_json::to_vec(body).expect("serializable body"),
        ))
        .expect("a valid test request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let decoded = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, decoded)
}

/// A `TagList` out of `(key, value)` pairs.
fn tag_list(pairs: &[(&str, &str)]) -> Value {
    Value::Array(
        pairs
            .iter()
            .map(|(key, value)| json!({ "key": key, "value": value }))
            .collect(),
    )
}

/// The pairs `tag_list` was built from, as a listing reports them.
fn held(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
        .collect()
}

/// The three tagging operations, as a table row names the one it drives.
#[derive(Clone, Copy, Debug)]
enum Tagging {
    Tag,
    Untag,
    List,
}

impl Tagging {
    /// The operation's name, as a case label and a refusal assertion quote it.
    fn name(self) -> &'static str {
        match self {
            Tagging::Tag => "TagResource",
            Tagging::Untag => "UntagResource",
            Tagging::List => "ListTagsForResource",
        }
    }

    /// Drive this operation against `resource_arn`.
    async fn call(self, router: &MultiServiceRouter, resource_arn: &str) -> (u16, Value) {
        match self {
            Tagging::Tag => {
                call(
                    router,
                    "POST",
                    "/tagResource",
                    &json!({
                        "resourceARN": resource_arn,
                        "tags": tag_list(&[("env", "test")]),
                    }),
                )
                .await
            }
            Tagging::Untag => {
                call(
                    router,
                    "POST",
                    "/untagResource",
                    &json!({ "resourceARN": resource_arn, "tagKeys": ["tier"] }),
                )
                .await
            }
            Tagging::List => {
                call(
                    router,
                    "POST",
                    "/listTagsForResource",
                    &json!({ "resourceARN": resource_arn }),
                )
                .await
            }
        }
    }
}

/// The tags a `ListTagsForResource` reported, as `(key, value)` pairs in the order served.
fn reported(case: &str, status: u16, payload: &Value) -> Vec<(String, String)> {
    assert_eq!(
        status, 200,
        "case {case:?}: expected ListTagsForResource 200, got {status} with {payload:?}"
    );
    payload
        .get("tags")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: no tags member in {payload:?}"))
        .iter()
        .map(|tag| {
            (
                string_at(tag, "key", case),
                tag.get("value")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
            )
        })
        .collect()
}

/// `ListTagsForResource` on `resource_arn`.
async fn list_tags(router: &MultiServiceRouter, resource_arn: &str) -> (u16, Value) {
    Tagging::List.call(router, resource_arn).await
}

/// A library created through `PUT /data-automation-libraries/` with the tags `tags` names.
async fn given_library(router: &MultiServiceRouter, name: &str, tags: Value) -> String {
    let (status, payload) = call(
        router,
        "PUT",
        "/data-automation-libraries/",
        &json!({ "libraryName": name, "tags": tags }),
    )
    .await;
    assert_eq!(
        status, 201,
        "the fixture library {name:?} must be created, got {status} with {payload:?}"
    );
    string_at(&payload, "libraryArn", name)
}

/// A blueprint created through `PUT /blueprints/` with the tags `tags` names.
async fn given_blueprint(router: &MultiServiceRouter, name: &str, tags: Value) -> String {
    let (status, payload) = call(
        router,
        "PUT",
        "/blueprints/",
        &json!({
            "blueprintName": name,
            "type": "DOCUMENT",
            "schema": r#"{"class":"invoice"}"#,
            "tags": tags,
        }),
    )
    .await;
    assert_eq!(
        status, 201,
        "the fixture blueprint {name:?} must be created, got {status} with {payload:?}"
    );
    payload
        .get("blueprint")
        .and_then(|blueprint| blueprint.get("blueprintArn"))
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("the create answers the blueprint's ARN, got {payload:?}"))
        .to_string()
}

/// An ingestion job submitted against `library_arn` with the tags `tags` names.
async fn given_ingestion_job(
    router: &MultiServiceRouter,
    library_arn: &str,
    entity_id: &str,
    tags: Value,
) -> String {
    let body = json!({
        "entityType": "VOCABULARY",
        "operationType": "UPSERT",
        "inputConfiguration": {
            "inlinePayload": {
                "upsertEntitiesInfo": [{
                    "vocabulary": {
                        "entityId": entity_id,
                        "language": "EN",
                        "phrases": [{ "text": "mockingbird" }],
                    },
                }],
            },
        },
        "outputConfiguration": { "s3Uri": format!("s3://bda-ingestion/output/{entity_id}") },
        "tags": tags,
    });
    let uri = format!(
        "/data-automation-libraries/{}/library-ingestion-jobs/",
        encode_label(library_arn)
    );
    let (status, payload) = call(router, "PUT", &uri, &body).await;
    assert_eq!(
        status, 201,
        "the fixture ingestion job {entity_id:?} must be submitted, got {status} with {payload:?}"
    );
    string_at(&payload, "jobArn", entity_id)
}

/// Accept the delete of the library `library_arn` names.
async fn accept_deletion(router: &MultiServiceRouter, library_arn: &str) {
    let uri = format!(
        "/data-automation-libraries/{}/",
        encode_label(library_arn)
    );
    let (status, payload) = call(router, "DELETE", &uri, &json!({})).await;
    assert_eq!(
        status, 200,
        "the fixture delete of {library_arn} must be accepted, got {status} with {payload:?}"
    );
}

/// Put the removal the accepted delete of `library_arn` owes AT `due`, writing straight to
/// the store so no case has to wait for a clock to pass. `due` in the past is a removal the
/// clock has already made due; `due` well ahead is one it has not.
fn removal_due_at(engine: &Arc<engine::InMemoryEngine>, library_arn: &str, due: SystemTime) {
    let store = engine.state::<ServiceState>();
    let mut guard = store.lock();
    let record = guard
        .libraries
        .get_mut(library_arn)
        .unwrap_or_else(|| panic!("{library_arn} must still be stored"));
    assert!(
        record.deletion_due.is_some(),
        "the fixture delete of {library_arn} must have left a removal owed"
    );
    record.deletion_due = Some(due);
}

/// Whether the store HOLDS a library under `library_arn`, and how many ingestion jobs it
/// holds in all.
fn stored(engine: &Arc<engine::InMemoryEngine>, library_arn: &str) -> (bool, usize) {
    let store = engine.state::<ServiceState>();
    let guard = store.lock();
    (
        guard.libraries.contains_key(library_arn),
        guard.ingestion_jobs.len(),
    )
}

/// Assert that `operation` answered the modelled `ResourceNotFoundException` for
/// `resource_arn`: HTTP 404 and the tagging sentence `<Kind> <resourceARN> does not exist`.
fn assert_not_found(case: &str, kind: &str, resource_arn: &str, status: u16, payload: &Value) {
    assert_eq!(
        status, 404,
        "case {case:?}: expected 404, got {status} with {payload:?}"
    );
    let expected = format!("{kind} {resource_arn} does not exist");
    let message = payload
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or_default();
    assert_eq!(
        message, expected,
        "case {case:?}: expected {expected:?}, got {message:?}"
    );
}

/// RULE: once the removal an accepted delete owes has fallen due, every tagging operation
/// resolves the library's ARN — and the ARN of an ingestion job its removal releases with it
/// — to nothing, and answers the modelled 404 rather than reporting or writing a tag list of
/// a resource that no longer exists.
///
/// The rows span the three operations over both resource kinds. Each row stands up its own
/// store, so no earlier row's call has already settled the one it reads.
#[tokio::test]
async fn a_due_library_removal_is_settled_before_a_tagging_call_resolves_its_arn() {
    // (case, the operation, whether the ARN addressed is the job's, the kind word the
    //  refusal names that resource kind by)
    let rows: [(&str, Tagging, bool, &str); 6] = [
        ("the released library", Tagging::List, false, "Library"),
        ("the released library", Tagging::Tag, false, "Library"),
        ("the released library", Tagging::Untag, false, "Library"),
        (
            "an ingestion job the removal released with it",
            Tagging::List,
            true,
            "Ingestion Job",
        ),
        (
            "an ingestion job the removal released with it",
            Tagging::Tag,
            true,
            "Ingestion Job",
        ),
        (
            "an ingestion job the removal released with it",
            Tagging::Untag,
            true,
            "Ingestion Job",
        ),
    ];

    for (resource, operation, address_the_job, kind) in rows {
        let case = format!("{resource} / {}", operation.name());
        let (router, engine) = emulator();
        let library =
            given_library(&router, "released-library", tag_list(&[("tier", "gold")])).await;
        let job = given_ingestion_job(&router, &library, "released-entity", tag_list(&[("tier", "gold")]))
            .await;

        // Both ARNs resolve while the library is still there, so the row's refusal is about
        // the settlement and not about an ARN that never named anything.
        let addressed = if address_the_job { &job } else { &library };
        let (status, payload) = list_tags(&router, addressed).await;
        assert_eq!(
            reported(&case, status, &payload),
            held(&[("tier", "gold")]),
            "case {case:?}: the listing must report the create's tag before the delete"
        );

        accept_deletion(&router, &library).await;
        // The removal the clock owes is placed in the PAST, which is what a caller that
        // waited out the span and made no library call in between observes.
        removal_due_at(&engine, &library, SystemTime::now() - WELL_AHEAD);

        let (status, payload) = operation.call(&router, addressed).await;
        assert_not_found(&case, kind, addressed, status, &payload);

        // The settlement the call performed is the store's, not that one call's: the record
        // and the jobs released with it are gone for every later reader too.
        let (library_stored, jobs_stored) = stored(&engine, &library);
        assert!(
            !library_stored,
            "case {case:?}: expected the released library to be gone from the store, it is \
             still held"
        );
        assert_eq!(
            jobs_stored, 0,
            "case {case:?}: expected the released library's ingestion jobs to be gone, {jobs_stored} \
             remain"
        );
    }
}

/// RULE: the resolution settles only what the clock has already made due — a resource whose
/// removal is not owed, or not owed YET, is read and written exactly as before.
///
/// The rows span a library the clock owes nothing for, a library whose accepted removal is
/// still ahead (reported `DELETING`, and taggable while it lasts), and a blueprint standing
/// beside a library whose removal has already fallen due.
#[tokio::test]
async fn a_removal_the_clock_has_not_made_due_leaves_the_tagging_surface_as_it_was() {
    // (case, whether the target's delete is accepted, whether a second library's removal is
    //  already due, whether the target is the blueprint)
    let rows: [(&str, bool, bool, bool); 3] = [
        ("a library the clock owes nothing for", false, false, false),
        ("a library whose removal is still ahead", true, false, false),
        (
            "a blueprint beside a library whose removal has fallen due",
            false,
            true,
            true,
        ),
    ];

    for (case, accept_delete, settle_a_neighbour, target_the_blueprint) in rows {
        let (router, engine) = emulator();
        let library = given_library(&router, "live-library", tag_list(&[("tier", "gold")])).await;
        let blueprint =
            given_blueprint(&router, "live-blueprint", tag_list(&[("tier", "gold")])).await;
        if accept_delete {
            accept_deletion(&router, &library).await;
            // The removal is owed WELL ahead, so the row never races the span.
            removal_due_at(&engine, &library, SystemTime::now() + WELL_AHEAD);
        }
        if settle_a_neighbour {
            let neighbour =
                given_library(&router, "neighbour-library", tag_list(&[("tier", "bronze")])).await;
            accept_deletion(&router, &neighbour).await;
            removal_due_at(&engine, &neighbour, SystemTime::now() - WELL_AHEAD);
        }

        let addressed = if target_the_blueprint {
            &blueprint
        } else {
            &library
        };

        let (status, payload) = Tagging::Tag.call(&router, addressed).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected TagResource 200, got {status} with {payload:?}"
        );
        let (status, payload) = list_tags(&router, addressed).await;
        assert_eq!(
            reported(case, status, &payload),
            held(&[("tier", "gold"), ("env", "test")]),
            "case {case:?}: the listing must report the create's tag and the tag just written"
        );
        let (library_stored, _) = stored(&engine, &library);
        assert!(
            library_stored,
            "case {case:?}: expected the library the clock owes nothing for yet to still be \
             stored"
        );
    }
}

/// RULE, end to end with no store poking at all: a caller that accepts a library's deletion
/// and then makes NO library, entity or ingestion call reaches the 404 through the tagging
/// surface alone, and the library is gone from the store from that answer onwards.
///
/// The condition is polled, never timed: the case looks again until the refusal arrives or
/// [`SETTLING_DEADLINE`] passes, and asserts nothing about how long it took.
#[tokio::test]
async fn the_tagging_surface_alone_reaches_the_released_library() {
    let (router, engine) = emulator();
    let library = given_library(&router, "settling-library", tag_list(&[("tier", "gold")])).await;
    let job = given_ingestion_job(
        &router,
        &library,
        "settling-entity",
        tag_list(&[("tier", "gold")]),
    )
    .await;
    accept_deletion(&router, &library).await;

    let deadline = Instant::now() + SETTLING_DEADLINE;
    loop {
        let (status, payload) = list_tags(&router, &library).await;
        if status == 404 {
            assert_not_found(
                "the settled library through ListTagsForResource",
                "Library",
                &library,
                status,
                &payload,
            );
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case \"the settled library through ListTagsForResource\": the accepted deletion \
             never settled for the tagging surface; the last listing answered {status} with \
             {payload:?}"
        );
        std::thread::sleep(LOOK_AGAIN_AFTER);
    }

    // The two writing operations and the job's own ARN answer the same way, and the store
    // holds neither the library nor the job any more.
    for (operation, kind, arn) in [
        (Tagging::Tag, "Library", &library),
        (Tagging::Untag, "Library", &library),
        (Tagging::List, "Ingestion Job", &job),
    ] {
        let case = format!("the settled library through {}", operation.name());
        let (status, payload) = operation.call(&router, arn).await;
        assert_not_found(&case, kind, arn, status, &payload);
    }
    let (library_stored, jobs_stored) = stored(&engine, &library);
    assert!(
        !library_stored,
        "case \"after the settling\": expected the library to be gone from the store, it is \
         still held"
    );
    assert_eq!(
        jobs_stored, 0,
        "case \"after the settling\": expected its ingestion jobs to be gone, {jobs_stored} \
         remain"
    );
}
