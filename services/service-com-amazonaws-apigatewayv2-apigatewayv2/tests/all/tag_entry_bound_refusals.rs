// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the window a tag VALUE this service writes has to fall in, and
//! for the ENVELOPE the refusal of an out-of-window entry is carried in.
//!
//! The rules these cases assert, each one level above the recorded case that filed the issue:
//!
//! > **A tag value a request writes carries at most 256 characters.** `Tags` is a map whose
//! > value targets `StringWithLengthBetween1And1600`
//! > (`smithy_query(query="shape", shape="Tags")`), so the model bounds a value only at 1600 and
//! > the boundary validator refuses nothing below that — yet the resource-tagging layer this
//! > plane is fronted by bounds a value at the 256 characters AWS publishes for a tag value, and
//! > a tag may carry no value at all, so the window is 0 to 256 characters. Every operation that
//! > writes a tag collection — the tag-plane write and every create of a taggable resource —
//! > refuses a collection carrying a value outside that window with AWS's validation report,
//! > which quotes the WHOLE submitted map in key order, names the member the collection arrived
//! > in and lists the two length requirements of a map VALUE, and writes nothing. WHO states the
//! > report decides the member it names: the ARN-addressed tag plane states the tags the call
//! > ADDS, a create states its own member. A collection that breaks the KEY window as well is
//! > ONE refusal carrying both clauses, counted as the two validation errors they are.
//!
//! > **The BODY of a failure carries the exception's own modelled members and nothing else.**
//! > This service's wire is `restJson1`, which names the error SHAPE in the `x-amzn-errortype`
//! > response header — so the body of a `BadRequestException` is `{"message": "…"}`, that
//! > shape's single modelled member (`smithy_query(query="shape",
//! > shape="BadRequestException")`), with no `__type` discriminator of the AWS JSON families
//! > beside it, and the answer states the length of the envelope it carries.
//!
//! The rows vary what each rule generalises over: for the value window, WHICH writer carries the
//! collection (the tag-plane write on every taggable kind, and each create), the FORM of the
//! offending value (one character over the maximum, far over it, a non-ASCII value over it) and
//! where it sits in the map (alone, beside a storable entry, beside an offending key), beside the
//! values at each end of the window, which are stored; for the envelope, the refusal CLASS and
//! the step that answered it — a bound this handler judges, an ARN that addresses nothing, and a
//! resource the account does not hold.
//!
//! One class of failure is NOT covered here, because no seam of this crate renders it: a refusal
//! decided before a resolved operation's handler runs (an absent required member, a value outside
//! a modelled bound) is rendered by the framework's own pre-dispatch envelope, below anything
//! this crate serves, and `vendor/` is read-only.

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::api_lifecycle::{as_str, call, emulator, error_code, REGION};
use crate::domain_name_lifecycle::certificate_arn;
use crate::path_label::addressed;
use crate::portal_lifecycle::portal_content;
use crate::resource_tag_removal::{taggable_resources, TAGS};

/// The error code every refusal below carries, in the `x-amzn-errortype` header a restJson1
/// client resolves the error shape from.
const BAD_REQUEST: &str = "BadRequestException";

/// The member path the tag-plane write's refusal names: the collection it ADDS to the
/// resource. Spelled out here rather than taken from the crate's constant: a test that asserts
/// a handler's own constant back at it cannot catch the wording drifting away from the
/// service's.
const ADDED_TAGS: &str = "addedTags";

/// The member path a create's refusal names: the member its collection arrived in.
const TAGS_MEMBER: &str = "tags";

/// The most characters a tag value carries, as AWS publishes it.
const MAX_VALUE_LEN: usize = 256;

/// The most characters a tag key carries, as AWS publishes it.
const MAX_KEY_LEN: usize = 128;

/// AWS's validation report for a tag collection whose VALUE is outside the window, over the
/// WHOLE submitted map (rendered `{key=value, …}` in key order) and the member the collection
/// arrived in. Written out, bounds and all, for the reason [`ADDED_TAGS`] is.
fn tag_value_refusal(member: &str, rendered_map: &str) -> String {
    format!(
        "1 validation error detected: Value '{{{rendered_map}}}' at '{member}' failed to \
         satisfy constraint: Map value must satisfy constraint: [Member must have length less \
         than or equal to {MAX_VALUE_LEN}, Member must have length greater than or equal to 0]"
    )
}

/// AWS's report for a collection that breaks BOTH windows at once: one envelope over the key
/// clause and the value clause, counted as the two validation errors they are.
fn both_windows_refusal(member: &str, rendered_map: &str) -> String {
    format!(
        "2 validation errors detected: Value '{{{rendered_map}}}' at '{member}' failed to \
         satisfy constraint: Map keys must satisfy constraint: [Member must have length less \
         than or equal to {MAX_KEY_LEN}, Member must have length greater than or equal to 1]; \
         Value '{{{rendered_map}}}' at '{member}' failed to satisfy constraint: Map value must \
         satisfy constraint: [Member must have length less than or equal to {MAX_VALUE_LEN}, \
         Member must have length greater than or equal to 0]"
    )
}

/// The URI one tag operation of `arn` is addressed at: the ARN is the operation's one path
/// label, percent-encoded the way an SDK client sends it.
fn tags_uri(arn: &str) -> String {
    format!("{TAGS}/{}", addressed(arn))
}

/// A tag collection of one pair, for a row whose key or value is built rather than written out
/// — `json!` takes a literal key.
fn one_tag(key: &str, value: &str) -> Value {
    let mut tags = serde_json::Map::new();
    tags.insert(key.to_string(), Value::String(value.to_string()));
    Value::Object(tags)
}

/// What one request was answered, as it arrived ON THE WIRE: the status, the error shape the
/// headers named, the length they stated, and the body's own bytes — never a value stitched
/// together from more than one of those, which is what lets a case assert what the BODY carries
/// and what it does not.
struct WireAnswer {
    status: u16,
    error_shape: Option<String>,
    stated_length: Option<usize>,
    body: Vec<u8>,
}

impl WireAnswer {
    /// The body parsed as JSON — `Value::Null` for an empty body.
    fn document(&self) -> Value {
        if self.body.is_empty() {
            return Value::Null;
        }
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }
}

/// Send one signed request and read the answer off the wire ([`WireAnswer`]).
///
/// The request is built here rather than through the suite's shared `call` helpers because the
/// point of the envelope cases is what the BODY itself carries: those helpers record the error
/// shape the HEADERS named on the value they hand back, which is exactly the member these cases
/// assert the body does not have.
async fn wire_call(
    emulator: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> WireAnswer {
    let payload = match &body {
        Some(value) => Bytes::from(serde_json::to_vec(value).expect("serialize request body")),
        None => Bytes::new(),
    };
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("apigateway.{REGION}.amazonaws.com"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDTESTAPIGWV2/20261021/{REGION}/apigateway/aws4_request, \
                 SignedHeaders=host;x-amz-date, Signature=0000000000000000000000000000000000000000000000000000000000000000"
            ),
        )
        .header("content-type", "application/json")
        .body(payload)
        .expect("build the request");

    let response = emulator.dispatch(request).await;
    let status = response.status().as_u16();
    let error_shape = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|named| named.to_str().ok())
        .map(str::to_string);
    let stated_length = response
        .headers()
        .get("content-length")
        .and_then(|stated| stated.to_str().ok())
        .and_then(|stated| stated.parse::<usize>().ok());
    WireAnswer {
        status,
        error_shape,
        stated_length,
        body: response.into_body().to_vec(),
    }
}

/// Assert one request is refused 400 `BadRequestException` carrying `message`, END TO END: the
/// status, the error shape in the header a restJson1 client resolves it from, the body —
/// `{"message": …}` and NOTHING else — and the length of that envelope.
async fn assert_refused(
    emulator: &MultiServiceRouter,
    case: &str,
    method: &str,
    uri: &str,
    body: Option<Value>,
    message: &str,
) {
    let answered = wire_call(emulator, method, uri, body).await;
    let document = answered.document();
    assert_eq!(
        answered.status, 400,
        "case {case:?}: expected 400 from {method} {uri}, got {} {document}",
        answered.status
    );
    assert_eq!(
        answered.error_shape.as_deref(),
        Some(BAD_REQUEST),
        "case {case:?}: expected {BAD_REQUEST} in x-amzn-errortype, got {:?}",
        answered.error_shape
    );
    assert_eq!(
        document,
        json!({ "message": message }),
        "case {case:?}: expected the refusal body to carry the exception's one modelled member \
         and nothing else, got {document}"
    );
    assert!(
        answered.stated_length == Some(answered.body.len()),
        "case {case:?}: expected the answer to state the length of the envelope it carries \
         ({}), got {:?}",
        answered.body.len(),
        answered.stated_length
    );
}

/// The values outside the window, each with the map its report quotes (one entry per row, so
/// the whole map IS the offending entry): the forms the bound generalises over.
fn out_of_bound_values() -> Vec<(&'static str, Value, String)> {
    let over = "v".repeat(MAX_VALUE_LEN + 1);
    let far_over = "w".repeat(MAX_VALUE_LEN * 4);
    // A value of non-ASCII letters is bounded by how many LETTERS it has, the way a value of
    // ASCII ones is.
    let non_ascii = "é".repeat(MAX_VALUE_LEN + 1);
    vec![
        (
            "a value one character over the 256-character maximum",
            one_tag("env", &over),
            format!("env={over}"),
        ),
        (
            "a value far over the maximum",
            one_tag("env", &far_over),
            format!("env={far_over}"),
        ),
        (
            "a value of non-ASCII letters over the maximum",
            one_tag("env", &non_ascii),
            format!("env={non_ascii}"),
        ),
    ]
}

#[tokio::test]
async fn a_tag_write_refuses_a_value_outside_the_published_window_and_writes_nothing() {
    let emulator = emulator();
    let created = json!({ "team": "payments" });
    let targets = taggable_resources(&emulator, "bounded-values", &created).await;

    for target in &targets {
        for (form, tags, rendered) in out_of_bound_values() {
            let case = format!("{form} written onto {}", target.kind);
            assert_refused(
                &emulator,
                &case,
                "POST",
                &tags_uri(&target.arn),
                Some(json!({ "tags": tags })),
                &tag_value_refusal(ADDED_TAGS, &rendered),
            )
            .await;
        }

        // An offending value BESIDE a storable entry: the collection is refused as a whole, so
        // the storable entry is not written either, and the report quotes the whole map the
        // request carried, in KEY order.
        let over = "v".repeat(MAX_VALUE_LEN + 1);
        let mut mixed = serde_json::Map::new();
        mixed.insert("team".to_string(), Value::String("payments".to_string()));
        mixed.insert("env".to_string(), Value::String(over.clone()));
        let case = format!(
            "an offending value beside a storable entry, on {}",
            target.kind
        );
        assert_refused(
            &emulator,
            &case,
            "POST",
            &tags_uri(&target.arn),
            Some(json!({ "tags": Value::Object(mixed) })),
            &tag_value_refusal(ADDED_TAGS, &format!("env={over}, team=payments")),
        )
        .await;

        // And a collection whose ONE entry breaks both windows at once: one refusal carrying
        // both clauses.
        let long_key = "k".repeat(MAX_KEY_LEN + 1);
        let case = format!("a key and a value both over their maximum, on {}", target.kind);
        assert_refused(
            &emulator,
            &case,
            "POST",
            &tags_uri(&target.arn),
            Some(json!({ "tags": one_tag(&long_key, &over) })),
            &both_windows_refusal(ADDED_TAGS, &format!("{long_key}={over}")),
        )
        .await;
    }

    // Not one refused write reached a record: every resource carries exactly the collection it
    // was created with.
    for target in &targets {
        let case = format!("the tags of {} after the refusals", target.kind);
        let (status, reported) = call(&emulator, "GET", &tags_uri(&target.arn), None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetTags, got {status} {reported}"
        );
        assert_eq!(
            reported.get("tags"),
            Some(&created),
            "case {case:?}: expected a refused tag write to write nothing, got {reported}"
        );
    }

    // Both ENDS of the window are storable, so the refusal bounds the value rather than
    // forbidding a long or an empty one.
    let api = &targets[0];
    let at_bound = "v".repeat(MAX_VALUE_LEN);
    let mut expected = serde_json::Map::new();
    expected.insert("team".to_string(), json!("payments"));
    expected.insert("notes".to_string(), Value::String(at_bound.clone()));
    expected.insert("flag".to_string(), json!(""));
    for (case, tags) in [
        (
            "a value at the 256-character maximum",
            one_tag("notes", &at_bound),
        ),
        ("a value of no characters at all", one_tag("flag", "")),
    ] {
        let (status, answered) = call(
            &emulator,
            "POST",
            &tags_uri(&api.arn),
            Some(json!({ "tags": tags })),
        )
        .await;
        assert_eq!(
            status, 204,
            "case {case:?}: expected 204 from TagResource, got {status} {answered}"
        );
    }
    let (status, reported) = call(&emulator, "GET", &tags_uri(&api.arn), None).await;
    assert_eq!(
        status, 200,
        "case \"the tags of the api after both accepted writes\": expected 200 from GetTags, \
         got {status} {reported}"
    );
    assert_eq!(
        reported.get("tags"),
        Some(&Value::Object(expected)),
        "case \"the tags of the api after both accepted writes\": expected both values at the \
         window's ends beside the created one, got {reported}"
    );
}

/// One create of a taggable resource: the collection it carries, and the URI it is addressed
/// at.
struct CreateRow {
    case: &'static str,
    uri: String,
    /// The members the create carries beside its `tags`.
    members: Value,
}

#[tokio::test]
async fn every_create_that_carries_a_tag_collection_refuses_a_value_outside_the_window() {
    let emulator = emulator();

    // The api the stage row is created under, carrying no tag of its own.
    let (status, api) = call(
        &emulator,
        "POST",
        "/v2/apis",
        Some(json!({ "name": "bounded-value-create-parent", "protocolType": "HTTP" })),
    )
    .await;
    assert_eq!(
        status, 201,
        "expected 201 from the CreateApi the stage row is created under, got {status} {api}"
    );
    let api_id = as_str(&api, "apiId");

    // One row per create of a taggable resource: all six kinds whose modelled shape carries a
    // `Tags` member.
    let rows = vec![
        CreateRow {
            case: "CreateApi",
            uri: "/v2/apis".to_string(),
            members: json!({ "name": "bounded-value-api", "protocolType": "HTTP" }),
        },
        CreateRow {
            case: "CreateStage",
            uri: format!("/v2/apis/{api_id}/stages"),
            members: json!({ "stageName": "bounded-value-stage" }),
        },
        CreateRow {
            case: "CreateVpcLink",
            uri: "/v2/vpclinks".to_string(),
            members: json!({
                "name": "bounded-value-link",
                "subnetIds": ["subnet-0a1b2c3d"]
            }),
        },
        CreateRow {
            case: "CreateDomainName",
            uri: "/v2/domainnames".to_string(),
            members: json!({
                "domainName": "bounded-value.example.com",
                "domainNameConfigurations": [
                    { "certificateArn": certificate_arn("bounded-value") }
                ]
            }),
        },
        CreateRow {
            case: "CreatePortal",
            uri: "/v2/portals".to_string(),
            members: json!({
                "authorization": { "none": {} },
                "endpointConfiguration": { "none": {} },
                "portalContent": portal_content("Bounded Value Portal")
            }),
        },
        CreateRow {
            case: "CreatePortalProduct",
            uri: "/v2/portalproducts".to_string(),
            members: json!({ "displayName": "Bounded Value Product" }),
        },
    ];

    let over = "v".repeat(MAX_VALUE_LEN + 1);
    for row in &rows {
        let mut body = row.members.clone();
        body["tags"] = one_tag("env", &over);
        let case = format!("{} carrying a value over the maximum", row.case);
        // A create states the member its OWN collection arrived in, not the tag plane's.
        assert_refused(
            &emulator,
            &case,
            "POST",
            &row.uri,
            Some(body),
            &tag_value_refusal(TAGS_MEMBER, &format!("env={over}")),
        )
        .await;
    }

    // And nothing was minted: each collection reader reports no resource at all, so a refused
    // create is not a resource carrying an out-of-window tag.
    for (case, uri) in [
        ("the apis after the refused creates", "/v2/vpclinks"),
        ("the domain names after the refused creates", "/v2/domainnames"),
        ("the portals after the refused creates", "/v2/portals"),
        (
            "the portal products after the refused creates",
            "/v2/portalproducts",
        ),
    ] {
        let (status, listed) = call(&emulator, "GET", uri, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from the collection reader at {uri}, got {status} \
             {listed}"
        );
        let items = listed
            .get("items")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        assert!(
            items.is_empty(),
            "case {case:?}: expected a refused create to mint nothing, got {listed}"
        );
    }
}

#[tokio::test]
async fn every_failure_carries_the_error_shape_in_the_header_and_its_members_in_the_body() {
    let emulator = emulator();

    // An api to address the tag plane at, and the ARN forms the refusals below are keyed on.
    let (status, api) = call(
        &emulator,
        "POST",
        "/v2/apis",
        Some(json!({ "name": "failure-envelope", "protocolType": "HTTP" })),
    )
    .await;
    assert_eq!(
        status, 201,
        "expected 201 from CreateApi, got {status} {api}"
    );
    let api_id = as_str(&api, "apiId");
    // The account-less management ARN API Gateway names its own control-plane resources by.
    let arn = format!("arn:aws:apigateway:{REGION}::/apis/{api_id}");

    // Three refusal CLASSES, each answered by a different step of this service: a bound the
    // handler judges, an ARN that addresses nothing, and a resource the account does not hold.
    //
    // (case, method, uri, body, expected status, expected error shape)
    let rows: Vec<FailureRow> = vec![
        (
            "a tag value over the window, which the handler judges",
            "POST",
            tags_uri(&arn),
            Some(json!({ "tags": one_tag("env", &"v".repeat(MAX_VALUE_LEN + 1)) })),
            400,
            BAD_REQUEST,
        ),
        (
            "a ResourceArn that is no ARN of a taggable resource",
            "POST",
            tags_uri("not-an-arn"),
            Some(json!({ "tags": { "team": "payments" } })),
            400,
            BAD_REQUEST,
        ),
        (
            "a well-formed ARN the account holds no record for",
            "POST",
            tags_uri(&format!("arn:aws:apigateway:{REGION}::/apis/zzzzzzzzzz")),
            Some(json!({ "tags": { "team": "payments" } })),
            404,
            "NotFoundException",
        ),
    ];

    for (case, method, uri, body, expected_status, expected_shape) in rows {
        let answered = wire_call(&emulator, method, &uri, body.clone()).await;
        let document = answered.document();
        assert_eq!(
            answered.status, expected_status,
            "case {case:?}: expected {expected_status} from {method} {uri}, got {} {document}",
            answered.status
        );
        assert_eq!(
            answered.error_shape.as_deref().map(shape_named),
            Some(expected_shape),
            "case {case:?}: expected {expected_shape} in x-amzn-errortype, got {:?}",
            answered.error_shape
        );
        // The BODY carries the exception's own modelled members and nothing else: a `message`
        // that says something, and no shape discriminator of the AWS JSON families.
        let members: Vec<&str> = document
            .as_object()
            .map(|members| members.keys().map(String::as_str).collect())
            .unwrap_or_default();
        assert_eq!(
            members,
            vec!["message"],
            "case {case:?}: expected the body to carry the modelled member alone, got {document}"
        );
        assert!(
            !as_str(&document, "message").is_empty(),
            "case {case:?}: expected the refusal to say something, got {document}"
        );
        // And the CLASS every other suite of this crate reads a failure as is the one the
        // header names: the same request through the shared harness, whose `error_code` reads
        // the shape off the headers for exactly this reason.
        let (status, through_the_harness) = call(&emulator, method, &uri, body).await;
        assert_eq!(
            (status, error_code(&through_the_harness).as_str()),
            (expected_status, expected_shape),
            "case {case:?}: expected the suites' own reading of the class to be the header's, \
             got {status} {through_the_harness}"
        );
    }
}

/// One refusal class of the envelope rule: what it exercises, the call that earns it, and the
/// status and error shape it is answered with.
type FailureRow = (
    &'static str,
    &'static str,
    String,
    Option<Value>,
    u16,
    &'static str,
);

/// The bare error SHAPE a header value names: the namespace a renderer may prefix is not part
/// of the name, and no SDK reads it as one.
pub(crate) fn shape_named(raw: &str) -> &str {
    raw.trim().rsplit('#').next().unwrap_or(raw).trim()
}
