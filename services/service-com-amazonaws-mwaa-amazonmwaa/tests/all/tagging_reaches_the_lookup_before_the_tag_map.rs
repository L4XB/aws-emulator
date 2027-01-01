// SPDX-License-Identifier: CC0-1.0

//! WHEN the tagging write measures the tag map it carries, end to end over HTTP through the
//! router this service mounts in production.
//!
//! RULE under test: a write to the `/tags/{ResourceArn}` surface addresses its environment in
//! the URI and RESOLVES it before anything inside the tag map is measured — so a request
//! naming no environment of this Region is the resource lookup's own refusal (HTTP 404,
//! `NotFoundException`, its one-line sentence) whatever the keys of its map spell, and a
//! constraint on a tag KEY never pre-empts that lookup. The surface's own ARN PARSE still runs
//! first, because the address has to be readable before anything can be resolved from it — and
//! once the address HAS resolved the map is measured: a key outside `TagKey`'s own set is then
//! refused with the map-key clause, in the same sentence the create that seeds the same map
//! carries.
//!
//! The rows span what the rule generalises over rather than the one request that exposed it:
//! the key's length (one character past the modelled maximum, far past it, and the empty key),
//! the characters in it (one outside the key shape's expression, and a non-ASCII one inside
//! it), how many entries the map carries, and a legal key as the control — each addressed to
//! an absent environment, to an environment of another Region and to the stored environment,
//! whose served writes round-trip through `ListTagsForResource`.
//!
//! The bounds named below are the model's own
//! (`smithy_query(query="shape", shape="TagKey,TagMap", model_path="services/service-com-amazonaws-mwaa-amazonmwaa/smithy-model/com-amazonaws-mwaa-amazonmwaa.json")`:
//! `TagKey` is `@length(1, 128)` with `@pattern(^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$)` and `TagMap`
//! is `@length(1, 50)`).

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// A signed-looking request header so the router's `can_handle` resolves this service by its
/// SigV4 credential scope, the way an SDK request does. Signature verification is off in this
/// harness, so the signature value is never checked.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDTEST/20260101/us-east-1/airflow/aws4_request, \
     SignedHeaders=host, Signature=0000";

/// The canonical emulator account id every emulated ARN carries.
const ACCOUNT: &str = "000000000000";

/// The region the `AUTHORIZATION` scope signs for.
const REGION: &str = "us-east-1";

/// The response header restJson1 resolves an error shape from.
const ERROR_TYPE_HEADER: &str = "x-amzn-errortype";

/// The wire error code the resource LOOKUP publishes for an ARN that names no environment,
/// spelled out here rather than read from the crate so this suite pins what a client's error
/// dispatch really sees.
const NOT_FOUND_EXCEPTION: &str = "NotFoundException";

/// The code a refusal about the request's own values carries, for the same reason.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The sentence that lookup carries, for the same reason.
const RESOURCE_NOT_FOUND: &str = "Resource was not found";

/// The code the surface's own ARN PARSE publishes for an address it cannot read.
const BAD_REQUEST_EXCEPTION: &str = "BadRequestException";

/// `TagKey`'s own `@length` maximum.
const TAG_KEY_MAX_LENGTH: usize = 128;

/// One HTTP answer, reduced to what this suite asserts on.
struct Answer {
    status: u16,
    error_type_header: Option<String>,
    body: Vec<u8>,
}

impl Answer {
    fn document(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }

    fn message(&self) -> String {
        let document = self.document();
        document
            .get("message")
            .or_else(|| document.get("Message"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }

    /// The wire error code a restJson1 client resolves: the `x-amzn-errortype` header first,
    /// then the body's own discriminator.
    fn error_code(&self) -> String {
        let named = self.error_type_header.clone().unwrap_or_else(|| {
            self.document()
                .get("__type")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        });
        named
            .rsplit(['#', '/'])
            .next()
            .unwrap_or_default()
            .split(':')
            .next()
            .unwrap_or_default()
            .to_string()
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }
}

/// The emulator, assembled exactly as the router assembles it: one shared engine behind one
/// mounted service.
struct Harness {
    router: MultiServiceRouter,
}

impl Harness {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_mwaa_amazonmwaa::EmulatedService::new(Arc::clone(&engine)),
        );
        Self { router }
    }

    async fn send(&self, method: &str, uri: &str, body: Option<Value>) -> Answer {
        let payload = body
            .map(|value| serde_json::to_vec(&value).expect("a serialisable body"))
            .unwrap_or_default();
        let request = http::Request::builder()
            .method(method)
            .uri(uri)
            .header("host", "api.airflow.us-east-1.amazonaws.com")
            .header("authorization", AUTHORIZATION)
            .header("content-type", "application/json")
            .body(bytes::Bytes::from(payload))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let error_type_header = response
            .headers()
            .get(ERROR_TYPE_HEADER)
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        Answer {
            status: response.status().as_u16(),
            error_type_header,
            body: response.into_body().to_vec(),
        }
    }

    /// Create one environment with every optional member absent.
    async fn create(&self, name: &str) -> Answer {
        self.send(
            "PUT",
            &format!("/environments/{name}"),
            Some(json!({
                "ExecutionRoleArn": format!("arn:aws:iam::{ACCOUNT}:role/mwaa-execution"),
                "SourceBucketArn": "arn:aws:s3:::my-airflow-bucket",
                "DagS3Path": "dags",
                "NetworkConfiguration": {
                    "SubnetIds": ["subnet-00000000000000001", "subnet-00000000000000002"],
                    "SecurityGroupIds": ["sg-00000000000000001"],
                },
            })),
        )
        .await
    }
}

/// Percent-encode the characters an ARN carries that are not legal in a single (non-greedy)
/// `@httpLabel` segment — exactly what an SDK does for `ResourceArn`.
fn encode_label(value: &str) -> String {
    value.replace(':', "%3A").replace('/', "%2F")
}

/// The ARN of an environment of this account and Region.
fn environment_arn(name: &str) -> String {
    format!("arn:aws:airflow:{REGION}:{ACCOUNT}:environment/{name}")
}

/// The tag maps a row sends: `(case, map, whether every key of it is inside the set the model
/// declares for `TagKey`)`. Which rows are inside the set is stated here rather than computed,
/// so the expectation is not a second derivation of the check under test.
fn tag_maps() -> Vec<(String, Value, bool)> {
    let one_past_the_maximum = "k".repeat(TAG_KEY_MAX_LENGTH + 1);
    let far_past_the_maximum = "k".repeat(TAG_KEY_MAX_LENGTH * 8);
    vec![
        (
            "a key one character past the maximum".to_string(),
            json!({ one_past_the_maximum.clone(): "data" }),
            false,
        ),
        (
            "a key far past the maximum".to_string(),
            json!({ far_past_the_maximum.clone(): "data" }),
            false,
        ),
        ("the empty key".to_string(), json!({ "": "data" }), false),
        (
            "a key outside the key shape's expression".to_string(),
            json!({ "owner!": "data" }),
            false,
        ),
        (
            "an over-long key beside a legal one".to_string(),
            json!({ "owner": "data", one_past_the_maximum.clone(): "data" }),
            false,
        ),
        (
            "a non-ASCII key the shape admits".to_string(),
            json!({ "clé": "data" }),
            true,
        ),
        (
            "a key inside the shape's set".to_string(),
            json!({ "owner": "data" }),
            true,
        ),
    ]
}

/// The whole message a write whose tag map carries a key outside `TagKey`'s set is refused
/// with, once the ARN it is addressed by has resolved: the member, then the requirement set in
/// the order a clause lists it — the `@length` maximum, its minimum, then the `@pattern` as this
/// service advertises it (anchored at both ends in the model, so quoted without the anchors).
/// Spelled out here rather than read from the crate, so a reworded refusal fails.
fn map_key_clause() -> String {
    format!(
        "1 validation error detected: Value at 'tags' failed to satisfy constraint: Map keys \
         must satisfy constraint: [Member must have length less than or equal to \
         {TAG_KEY_MAX_LENGTH}, Member must have length greater than or equal to 1, Member must \
         satisfy regular expression pattern: {TAG_KEY_EXPRESSION}]"
    )
}

/// `TagKey`'s own `@pattern`, as this service ADVERTISES it: the expression the model declares
/// without the whole-value anchor pair it wraps it in.
const TAG_KEY_EXPRESSION: &str = r"([\p{L}\p{Z}\p{N}_.:/=+\-@]*)";

/// RULE: whatever the tag map's keys spell, a write addressed to an environment this Region
/// does not hold is the resource lookup's own 404 — the map is measured only after the address
/// has been resolved.
#[tokio::test]
async fn a_tag_key_outside_its_shapes_set_still_reaches_the_resource_lookup() {
    let harness = Harness::new();
    assert_eq!(
        harness.create("Tagged").await.status,
        200,
        "the fixture create must succeed"
    );

    for (case, tags, _inside) in tag_maps() {
        for (where_case, arn) in [
            ("an environment nothing created", environment_arn("NeverCreated")),
            (
                "an environment of another Region",
                format!("arn:aws:airflow:eu-west-3:{ACCOUNT}:environment/Tagged"),
            ),
        ] {
            let case = format!("{case} / {where_case}");
            let answer = harness
                .send(
                    "POST",
                    &format!("/tags/{}", encode_label(&arn)),
                    Some(json!({ "Tags": tags.clone() })),
                )
                .await;
            assert_eq!(
                answer.status, 404,
                "case {case:?}: expected the lookup's 404, got {} {}",
                answer.status,
                answer.text()
            );
            assert_eq!(
                answer.error_code(),
                NOT_FOUND_EXCEPTION,
                "case {case:?}: expected {NOT_FOUND_EXCEPTION}, got {:?}",
                answer.error_code()
            );
            assert_eq!(
                answer.message(),
                RESOURCE_NOT_FOUND,
                "case {case:?}: expected {RESOURCE_NOT_FOUND:?}, got {:?}",
                answer.message()
            );
        }
    }
}

/// RULE, the other half: once the address HAS resolved, the map is measured — a key outside
/// `TagKey`'s own set is refused with the map-key clause, and a map whose keys are inside it is
/// written and reads back.
#[tokio::test]
async fn a_resolved_write_measures_the_tag_map_it_carries() {
    let harness = Harness::new();
    let stored = "Tagged";
    assert_eq!(
        harness.create(stored).await.status,
        200,
        "the fixture create must succeed"
    );
    let label = encode_label(&environment_arn(stored));

    // Every row the lookup above answers 404 for, sent at the STORED environment instead: the
    // key check is what answers each of them — one sentence for every key outside the set,
    // whatever it spells, and the write itself for a map whose keys are inside it.
    for (case, tags, inside) in tag_maps() {
        let answer = harness
            .send(
                "POST",
                &format!("/tags/{label}"),
                Some(json!({ "Tags": tags.clone() })),
            )
            .await;
        if inside {
            assert_eq!(
                answer.status, 200,
                "case {case:?}: a map whose keys are inside their set is served, got {} {}",
                answer.status,
                answer.text()
            );
            continue;
        }
        assert_eq!(
            answer.status, 400,
            "case {case:?}: a key outside its shape's set is refused, got {} {}",
            answer.status,
            answer.text()
        );
        assert_eq!(
            answer.error_code(),
            VALIDATION_EXCEPTION,
            "case {case:?}: expected {VALIDATION_EXCEPTION}, got {:?}",
            answer.error_code()
        );
        assert_eq!(
            answer.message(),
            map_key_clause(),
            "case {case:?}: expected {:?}, got {:?}",
            map_key_clause(),
            answer.message()
        );
    }

    // And none of the refused writes reached the tag map: only the legal rows are there.
    let listed = harness.send("GET", &format!("/tags/{label}"), None).await;
    assert_eq!(
        listed.document().get("Tags").cloned(),
        Some(json!({ "owner": "data", "cl\u{e9}": "data" })),
        "only the keys inside their set are stored, got {}",
        listed.text()
    );
}

/// RULE, the other half: the ADDRESS is still parsed before the map is read, and a write the
/// lookup serves still writes the map it carried — read back through `ListTagsForResource`.
#[tokio::test]
async fn the_address_is_parsed_first_and_a_resolved_write_still_round_trips() {
    let harness = Harness::new();
    let stored = "Tagged";
    assert_eq!(
        harness.create(stored).await.status,
        200,
        "the fixture create must succeed"
    );

    // An unreadable address beside an over-long key is the surface's own parse refusal: the
    // address is read before anything the body holds.
    let over_long = "k".repeat(TAG_KEY_MAX_LENGTH + 1);
    let unparseable = harness
        .send(
            "POST",
            &format!("/tags/{}", encode_label("not-an-mwaa-arn")),
            Some(json!({ "Tags": { over_long.clone(): "data" } })),
        )
        .await;
    assert_eq!(
        unparseable.status, 400,
        "an address the surface cannot read is refused by it, got {} {}",
        unparseable.status,
        unparseable.text()
    );
    assert_eq!(
        unparseable.error_code(),
        BAD_REQUEST_EXCEPTION,
        "expected the parse refusal's own code, got {:?}: {}",
        unparseable.error_code(),
        unparseable.text()
    );

    // And the resolved write is served and readable back.
    let label = encode_label(&environment_arn(stored));
    let tagged = harness
        .send(
            "POST",
            &format!("/tags/{label}"),
            Some(json!({ "Tags": { "owner": "data", "clé": "équipe" } })),
        )
        .await;
    assert_eq!(
        tagged.status,
        200,
        "tagging the stored environment must succeed, got {} {}",
        tagged.status,
        tagged.text()
    );
    let listed = harness.send("GET", &format!("/tags/{label}"), None).await;
    assert_eq!(
        listed.document().get("Tags").cloned(),
        Some(json!({ "owner": "data", "clé": "équipe" })),
        "the written pairs must read back, got {}",
        listed.text()
    );
}
