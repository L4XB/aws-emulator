// SPDX-License-Identifier: CC0-1.0

//! How this service WORDS a request whose JSON BODY was refused before any handler ran.
//!
//! A body value is judged by the layer that READ it, and three layers read a body here, so
//! one refused body is not worded one way:
//!
//! * a member the service's published request schema states no rule for — the members naming
//!   another resource it has to resolve — is judged by the service's own field-format check,
//!   which refuses the body as a whole with one fixed sentence naming no field and no value;
//! * a member the model types as a UNION is a CHOICE of alternatives, and an instance whose
//!   selected alternative breaks that alternative's own rules matched NONE of them, so the
//!   report is the choice's own verdict rather than anything about the member inside it;
//! * every other body value is reported as the request-schema validator's own REPORT — the
//!   bracketed list a JSON-schema layer states, one finding per rule the request broke,
//!   worded for the CLASS of rule (a regular expression, a length bound, a numeric range),
//!   each naming the requirement from the MODEL and the value from the REQUEST, quoted whole
//!   — and not the counted AWS envelope this service states for the half of a request it
//!   judges itself (`request_line_refusal_wording.rs`).
//!
//! The suites are TABLES: a row is one input of the class the rule covers — the operation,
//! the member, the rule it broke, the form of the value, how many rules one request broke —
//! and the recorded `CreateSystem`, `CreateAssertion`, `CreatePolicy`, `CreateService`,
//! `CreateServiceFunction` and `CreateInputSource` cases are each ONE of them. The last suite
//! is the other half of the rule: the two violations this layer states no finding about keep
//! the framework's own wording, so one refusal is never reported half in one voice and half
//! in the other.
//!
//! Every case drives the real wire path (`MultiServiceRouter::dispatch`), so the refusal
//! is rendered by the same seam a client reaches.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// A SigV4 `Authorization` header whose credential scope names this service's signing
/// name (`resiliencehub`). Signature verification is off for these tests, so the value
/// only has to parse.
const SIGNED: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDTESTONLY00000000/20260101/us-east-1/resiliencehub/aws4_request, \
     SignedHeaders=host;x-amz-date, Signature=0123456789abcdef";

/// `EntityName`'s `@pattern`, transcribed from the model
/// (`smithy_query(query="operation",operation="CreateSystem")`, whose `name` targets it;
/// `CreateService$name` and `CreatePolicy$name` target the same shape).
const ENTITY_NAME_PATTERN: &str = r"^[A-Za-z0-9][A-Za-z0-9_\-]{1,59}$";

/// `EntityLabel`'s `@pattern`, from
/// `smithy_query(query="operation",operation="CreateServiceFunction")`. Close to
/// `EntityName`'s and NOT the same: this one admits a space inside the label.
const ENTITY_LABEL_PATTERN: &str = r"^[A-Za-z0-9][A-Za-z0-9 _\-]{1,59}$";

/// `ClientToken`'s `@pattern`, from the same two operations' `clientToken`.
const CLIENT_TOKEN_PATTERN: &str = r"^[A-Za-z0-9_.-]{1,64}$";

/// A well-formed `Arn` for a resource nothing was ever stored under: enough to satisfy the
/// member's own constraints so a SIBLING member's pattern violation is the only one.
const WELL_FORMED_ARN: &str =
    "arn:aws:resiliencehub:us-east-1:000000000000:service/11111111-1111-4111-8111-111111111111";

fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_resiliencehubv2_ngrhservicecore::EmulatedService::new(engine),
    );
    router
}

async fn call(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body
        .map(|value| serde_json::to_vec(&value).expect("a JSON body serializes"))
        .unwrap_or_default();
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", SIGNED)
        .header("content-type", "application/json")
        .body(bytes::Bytes::from(payload))
        .expect("a valid test request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, parsed)
}

fn error_code(body: &Value) -> String {
    body["__type"]
        .as_str()
        .unwrap_or("<no __type>")
        .rsplit(['#', ':'])
        .next()
        .unwrap_or("<no __type>")
        .to_string()
}

fn message(body: &Value) -> String {
    body["message"].as_str().unwrap_or_default().to_string()
}

/// One entry of the report: the expression the value had to match and the value that did
/// not match it.
fn entry(pattern: &str, value: &str) -> String {
    format!("ECMA 262 regex \"{pattern}\" does not match input string \"{value}\"")
}

/// The whole report: the entries inside ONE pair of brackets.
fn report(entries: &[String]) -> String {
    format!("[{}]", entries.join(", "))
}

/// One row of the one-member table: a request carrying one value outside the `@pattern`
/// of the member it was sent for.
struct PatternCase {
    label: &'static str,
    method: &'static str,
    uri: &'static str,
    body: Option<Value>,
    /// The expression that member's value had to satisfy.
    pattern: &'static str,
    /// The value that did not satisfy it.
    value: &'static str,
}

/// RULE: a value outside the modelled `@pattern` of the BODY member it was sent for is
/// refused 400 `ValidationException` with this service's constraint report — `[ECMA 262 regex
/// "<the member's @pattern>" does not match input string "<the submitted value>"]` —
/// whichever operation and whichever member carried it.
#[tokio::test]
async fn a_value_outside_a_modelled_pattern_is_refused_with_the_constraint_report() {
    let router = emulator();

    let cases = vec![
        PatternCase {
            label: "CreateSystem name holding spaces and punctuation",
            method: "POST",
            uri: "/v2/create-system",
            body: Some(json!({"name": "bad name has spaces!"})),
            pattern: ENTITY_NAME_PATTERN,
            value: "bad name has spaces!",
        },
        PatternCase {
            label: "CreateSystem name whose first character is not alphanumeric",
            method: "POST",
            uri: "/v2/create-system",
            body: Some(json!({"name": "_leading-underscore"})),
            pattern: ENTITY_NAME_PATTERN,
            value: "_leading-underscore",
        },
        PatternCase {
            label: "CreateService name holding dots",
            method: "POST",
            uri: "/v2/create-service",
            body: Some(json!({
                "name": "name.with.dots",
                "regions": ["us-east-1"],
                "permissionModel": {"invokerRoleName": "ResilienceHubRole"},
            })),
            pattern: ENTITY_NAME_PATTERN,
            value: "name.with.dots",
        },
        PatternCase {
            label: "CreatePolicy name holding a space",
            method: "POST",
            uri: "/v2/create-policy",
            body: Some(json!({"name": "policy name"})),
            pattern: ENTITY_NAME_PATTERN,
            value: "policy name",
        },
        PatternCase {
            // `EntityLabel` admits the space `EntityName` refuses, so the entry has to
            // state the expression of the member that was sent, not one of its siblings.
            label: "CreateServiceFunction name holding an asterisk",
            method: "POST",
            uri: "/v2/create-service-function",
            body: Some(json!({
                "name": "function*label",
                "serviceArn": WELL_FORMED_ARN,
                "criticality": "PRIMARY",
            })),
            pattern: ENTITY_LABEL_PATTERN,
            value: "function*label",
        },
        PatternCase {
            label: "CreateSystem clientToken holding a space",
            method: "POST",
            uri: "/v2/create-system",
            body: Some(json!({"name": "a-well-formed-name", "clientToken": "bad token"})),
            pattern: CLIENT_TOKEN_PATTERN,
            value: "bad token",
        },
    ];

    for case in cases {
        let (status, body) = call(&router, case.method, case.uri, case.body.clone()).await;
        assert_eq!(
            status, 400,
            "case {:?}: expected 400, got {status} and {body:?}",
            case.label
        );
        let code = error_code(&body);
        assert_eq!(
            code, "ValidationException",
            "case {:?}: expected ValidationException, got {code:?}",
            case.label
        );
        let expected = report(&[entry(case.pattern, case.value)]);
        let actual = message(&body);
        assert_eq!(
            actual, expected,
            "case {:?}: expected {expected:?}, got {actual:?}",
            case.label
        );
    }
}

/// Characters `EntityName`'s `@pattern` does not admit after its first character — read
/// off the expression itself, whose tail class is `[A-Za-z0-9_\-]`, so everything outside
/// that class is a row. None of them is the character the recorded case carried.
const CHARACTERS_OUTSIDE_THE_NAME_PATTERN: [char; 10] =
    ['.', '/', '@', '*', '#', ':', ',', '+', '=', '\t'];

/// RULE: the entry quotes the value the request carried, VERBATIM — the rule generalises
/// over the value, so one row per character the expression does not admit, each inside an
/// otherwise well-formed name.
#[tokio::test]
async fn the_report_quotes_the_value_the_request_carried() {
    let router = emulator();

    for character in CHARACTERS_OUTSIDE_THE_NAME_PATTERN {
        let name = format!("ab{character}cd");
        let (status, body) = call(
            &router,
            "POST",
            "/v2/create-system",
            Some(json!({"name": name})),
        )
        .await;
        assert_eq!(
            status, 400,
            "case name={name:?}: expected 400, got {status} and {body:?}"
        );
        let expected = report(&[entry(ENTITY_NAME_PATTERN, &name)]);
        let actual = message(&body);
        assert_eq!(
            actual, expected,
            "case name={name:?}: expected {expected:?}, got {actual:?}"
        );
    }
}

/// One row of the declining table: a request breaking a constraint this layer states no
/// finding for.
struct OtherClassCase {
    label: &'static str,
    method: &'static str,
    uri: &'static str,
    body: Option<Value>,
}

/// RULE: a refusal holding one violation this layer states no finding ABOUT keeps the
/// framework's own wording, whole — a message half in one voice and half in the other is
/// worse than one consistent voice. Those are: a `@required` member the request left out
/// (a JSON Schema states the missing properties as the SCHEMA spells them, which the
/// refusal seam cannot build), and a MAP below its modelled entry minimum, which no
/// sentence of that layer states.
#[tokio::test]
async fn a_violation_this_layer_has_no_finding_for_keeps_the_framework_wording() {
    let router = emulator();

    let cases = vec![
        OtherClassCase {
            label: "a required member the request left out",
            method: "POST",
            uri: "/v2/create-system",
            body: Some(json!({"description": "no name at all"})),
        },
        OtherClassCase {
            label: "a second required member the request left out",
            method: "POST",
            uri: "/v2/create-assertion",
            body: Some(json!({"serviceArn": WELL_FORMED_ARN})),
        },
        OtherClassCase {
            label: "a map below its modelled entry minimum",
            method: "POST",
            uri: "/v2/create-system",
            body: Some(json!({"name": "a-well-formed-name", "tags": {}})),
        },
    ];

    for case in cases {
        let (status, body) = call(&router, case.method, case.uri, case.body.clone()).await;
        assert_eq!(
            status, 400,
            "case {:?}: expected 400, got {status} and {body:?}",
            case.label
        );
        let code = error_code(&body);
        assert_eq!(
            code, "ValidationException",
            "case {:?}: expected ValidationException, got {code:?}",
            case.label
        );
        let actual = message(&body);
        assert!(
            actual.contains("validation error") && !actual.starts_with('['),
            "case {:?}: expected the framework's validation wording, got {actual:?}",
            case.label
        );
    }
}

/// The finding for a string shorter than the `@length` minimum of the member it was sent
/// for: the string, its length, and that minimum.
fn too_short(value: &str, length: usize, min: i64) -> String {
    format!("string \"{value}\" is too short (length: {length}, required minimum: {min})")
}

/// The finding for a string longer than that member's `@length` maximum.
fn too_long(value: &str, length: usize, max: i64) -> String {
    format!("string \"{value}\" is too long (length: {length}, maximum allowed: {max})")
}

/// The finding for a MAP carrying more entries than its `@length` maximum admits: the
/// entry count the request carried and that maximum. A map is the request's own JSON
/// OBJECT, so its ceiling is reported as a property count and no value is quoted.
fn too_many_properties(found: usize, max: i64) -> String {
    format!("object has too many properties (found {found} but schema requires at most {max})")
}

/// The finding for a number above the `@range` maximum of the member it was sent for.
fn above_maximum(value: &str, max: &str) -> String {
    format!("numeric instance is greater than the required maximum (maximum: {max}, found: {value})")
}

/// The finding for a number below that member's `@range` minimum.
fn below_minimum(value: &str, min: &str) -> String {
    format!("numeric instance is lower than the required minimum (minimum: {min}, found: {value})")
}

/// The finding the validator states about ITSELF for a property whose declared type carries
/// a `format` attribute it implements no check for.
fn unsupported_format(attribute: &str) -> String {
    format!("format attribute \"{attribute}\" not supported")
}

/// The finding for an instance validated against a CHOICE of schemas that matched other
/// than exactly one of them.
fn matched_schemas(matched: usize, alternatives: usize) -> String {
    format!("instance failed to match exactly one schema (matched {matched} out of {alternatives})")
}

/// How many alternatives the service's published schema offers for `ResourceConfiguration`,
/// as the recorded refusal of a `resourceConfiguration` that provided no field reports it —
/// seven, where the model lists five members.
const RESOURCE_CONFIGURATION_ALTERNATIVES: usize = 7;

/// How many alternatives the published schema offers for `ReportOutputConfiguration`: the one
/// member the model declares for it (`s3`), which is also the count the recorded refusal of a
/// report destination's bucket path states.
const REPORT_OUTPUT_ALTERNATIVES: usize = 1;

/// A well-formed ARN for an Amazon EKS cluster: enough to satisfy the `clusterArn` member's
/// own constraints, so a value DEEPER inside the same alternative is the only one outside
/// its rules.
const WELL_FORMED_EKS_CLUSTER_ARN: &str =
    "arn:aws:eks:us-east-1:000000000000:cluster/storefront";

/// How many values one resource tag may carry: `TagValueList`'s `@length` maximum
/// (`smithy_query(query="shape", shape="TagValueList")`).
const MAX_TAG_VALUES: usize = 10;

/// One row of the report table: a request breaking one or more rules of its schema, and the
/// findings the report is to list, in order.
struct ReportCase {
    label: &'static str,
    method: &'static str,
    uri: &'static str,
    body: Option<Value>,
    findings: Vec<String>,
}

/// Drive every row of a report table and assert the whole report.
async fn assert_reports(router: &MultiServiceRouter, cases: Vec<ReportCase>) {
    for case in cases {
        let (status, body) = call(router, case.method, case.uri, case.body.clone()).await;
        assert_eq!(
            status, 400,
            "case {:?}: expected 400, got {status} and {body:?}",
            case.label
        );
        let code = error_code(&body);
        assert_eq!(
            code, "ValidationException",
            "case {:?}: expected ValidationException, got {code:?}",
            case.label
        );
        let expected = report(&case.findings);
        let actual = message(&body);
        assert_eq!(
            actual, expected,
            "case {:?}: expected {expected:?}, got {actual:?}",
            case.label
        );
    }
}

/// RULE: a string outside the `@length` bounds of the BODY member it was sent for is reported
/// as that layer's finding for its class — the string, the length it had and the bound it
/// broke — and a value breaking its member's `@length` AND its `@pattern` is reported as
/// both findings inside the one bracketed list. A MAP outside its own `@length` is the
/// request's JSON object, so its ceiling is reported as a property count.
///
/// The rows span the bound that was broken (minimum, maximum), the member (a top-level body
/// member, a map) and whether the value broke one rule or two.
#[tokio::test]
async fn a_string_outside_its_modelled_length_is_reported_as_the_schema_finding() {
    let router = emulator();
    // `TagMap` is `len 1..50` (`smithy_query(query="shape", shape="TagMap")`), so one entry
    // past its maximum is a map outside its length.
    let too_many_tags: Value = (0..51)
        .map(|index| (format!("key-{index}"), Value::from("v")))
        .collect::<serde_json::Map<String, Value>>()
        .into();

    let cases = vec![
        ReportCase {
            // `AssertionText` is `len 1..1000` and carries no `@pattern`, so an empty text
            // breaks exactly one rule.
            label: "CreateAssertion text at zero length",
            method: "POST",
            uri: "/v2/create-assertion",
            body: Some(json!({"serviceArn": WELL_FORMED_ARN, "text": ""})),
            findings: vec![too_short("", 0, 1)],
        },
        ReportCase {
            label: "CreateSystem name one character below EntityName's minimum",
            method: "POST",
            uri: "/v2/create-system",
            body: Some(json!({"name": "a"})),
            findings: vec![too_short("a", 1, 2), entry(ENTITY_NAME_PATTERN, "a")],
        },
        ReportCase {
            label: "CreateSystem tags one entry past TagMap's maximum",
            method: "POST",
            uri: "/v2/create-system",
            body: Some(json!({"name": "a-well-formed-name", "tags": too_many_tags})),
            findings: vec![too_many_properties(51, 50)],
        },
    ];

    assert_reports(&router, cases).await;
}

/// `EntityDescription`'s `@length` maximum, from
/// `smithy_query(query="operation",operation="CreateServiceFunction")`, whose `description`
/// targets it.
const DESCRIPTION_MAX_LENGTH: usize = 500;

/// `AssertionText`'s `@length` maximum, from
/// `smithy_query(query="shape",shape="AssertionText")`.
const ASSERTION_TEXT_MAX_LENGTH: usize = 1000;

/// RULE: the finding quotes the value the REQUEST carried, whole, and states the length of
/// THAT value — not of any rendering of it — so a caller that reads the length to decide how
/// much to trim reads a number above the maximum it just broke.
///
/// The rows span the member and how far past its maximum the value is, each well past the
/// ceiling the framework's own walk renders a value through.
#[tokio::test]
async fn the_report_quotes_the_whole_value_and_states_its_own_length() {
    let router = emulator();
    // (case, the operation, the body, the member's maximum, the value it carried)
    let rows: [(&str, &str, Value, usize, String); 3] = [
        (
            "CreateServiceFunction description one character past EntityDescription's maximum",
            "/v2/create-service-function",
            json!({
                "name": "a-well-formed-name",
                "serviceArn": WELL_FORMED_ARN,
                "criticality": "PRIMARY",
            }),
            DESCRIPTION_MAX_LENGTH,
            "d".repeat(DESCRIPTION_MAX_LENGTH + 1),
        ),
        (
            "CreateServiceFunction description well past it",
            "/v2/create-service-function",
            json!({
                "name": "a-well-formed-name",
                "serviceArn": WELL_FORMED_ARN,
                "criticality": "PRIMARY",
            }),
            DESCRIPTION_MAX_LENGTH,
            "sentence. ".repeat(DESCRIPTION_MAX_LENGTH / 2),
        ),
        (
            "CreateAssertion text one character past AssertionText's maximum",
            "/v2/create-assertion",
            json!({"serviceArn": WELL_FORMED_ARN}),
            ASSERTION_TEXT_MAX_LENGTH,
            "t".repeat(ASSERTION_TEXT_MAX_LENGTH + 1),
        ),
    ];

    for (case, uri, body, max, value) in rows {
        let member = if uri.ends_with("create-assertion") {
            "text"
        } else {
            "description"
        };
        let mut body = body;
        body[member] = Value::from(value.clone());
        let (status, answered) = call(&router, "POST", uri, Some(body)).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status} and {answered:?}"
        );
        let expected = report(&[too_long(&value, value.chars().count(), max as i64)]);
        let actual = message(&answered);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
    }

    // A value AT the maximum clears the bound, so the request reaches the handler, which
    // refuses the `serviceArn` nothing is stored under: the findings above report the length
    // the request carried rather than refusing every long value.
    let (status, answered) = call(
        &router,
        "POST",
        "/v2/create-service-function",
        Some(json!({
            "name": "a-well-formed-name",
            "serviceArn": WELL_FORMED_ARN,
            "criticality": "PRIMARY",
            "description": "d".repeat(DESCRIPTION_MAX_LENGTH),
        })),
    )
    .await;
    assert_eq!(
        status, 404,
        "case \"a description at the published maximum\": expected the handler's 404, got \
         {status} and {answered:?}"
    );
}

/// RULE: a number outside the `@range` of the BODY member it was sent for is reported as the
/// finding for its class — the bound the model declares and the value the request carried —
/// beside the finding the validator states about the `format` attribute that member's
/// declared type carries and it implements no check for: a fractional member's ahead of the
/// value's finding, an integral member's after it.
///
/// The rows span the bound (minimum, maximum) and the member's declared type (a `double` and
/// an `integer`, which owe different attributes in different positions).
#[tokio::test]
async fn a_number_outside_its_modelled_range_is_reported_as_the_schema_finding() {
    let router = emulator();

    let cases = vec![
        ReportCase {
            label: "CreatePolicy availabilitySlo.target above AvailabilitySlo's maximum",
            method: "POST",
            uri: "/v2/create-policy",
            body: Some(json!({"name": "slo-too-high", "availabilitySlo": {"target": 100.5}})),
            findings: vec![unsupported_format("double"), above_maximum("100.5", "100")],
        },
        ReportCase {
            label: "CreatePolicy availabilitySlo.target below AvailabilitySlo's minimum",
            method: "POST",
            uri: "/v2/create-policy",
            body: Some(json!({"name": "slo-too-low", "availabilitySlo": {"target": -0.5}})),
            findings: vec![unsupported_format("double"), below_minimum("-0.5", "0")],
        },
        ReportCase {
            label: "CreatePolicy multiAz.rtoInMinutes below its minimum",
            method: "POST",
            uri: "/v2/create-policy",
            body: Some(json!({"name": "rto-negative", "multiAz": {"rtoInMinutes": -1}})),
            findings: vec![below_minimum("-1", "0"), unsupported_format("int32")],
        },
        ReportCase {
            label: "CreatePolicy multiRegion.rpoInMinutes below its minimum",
            method: "POST",
            uri: "/v2/create-policy",
            body: Some(json!({"name": "rpo-negative", "multiRegion": {"rpoInMinutes": -5}})),
            findings: vec![below_minimum("-5", "0"), unsupported_format("int32")],
        },
        ReportCase {
            label: "CreatePolicy dataRecovery.timeBetweenBackupsInMinutes below its minimum",
            method: "POST",
            uri: "/v2/create-policy",
            body: Some(json!({
                "name": "backups-negative",
                "dataRecovery": {"timeBetweenBackupsInMinutes": -1},
            })),
            findings: vec![below_minimum("-1", "0"), unsupported_format("int32")],
        },
    ];

    assert_reports(&router, cases).await;

    // Each published bound is INSIDE the range, so a value AT it is served rather than
    // reported: the minute targets are `@range` 0...
    // `AvailabilitySlo$target` is `@range` 0..100 as well, but the service offers only
    // discrete availability levels inside that range, so the values served at that member
    // are those levels (the lowest and the highest of them here; the whole set, and the
    // refusal of a value outside it, is pinned in `availability_slo_allowed_targets.rs`).
    for (case, method, uri, body) in [
        (
            "the lowest availability SLO target the service offers",
            "POST",
            "/v2/create-policy",
            Some(json!({"name": "slo-lowest-offered", "availabilitySlo": {"target": 99.9}})),
        ),
        (
            "the highest availability SLO target the service offers",
            "POST",
            "/v2/create-policy",
            Some(json!({"name": "slo-highest-offered", "availabilitySlo": {"target": 99.99}})),
        ),
        (
            "the minute targets at their minimum",
            "POST",
            "/v2/create-policy",
            Some(json!({
                "name": "minutes-at-minimum",
                "multiAz": {"rtoInMinutes": 0, "rpoInMinutes": 0},
                "dataRecovery": {"timeBetweenBackupsInMinutes": 0},
            })),
        ),
    ] {
        let (status, body) = call(&router, method, uri, body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: a value at a published bound must be served, got {status} and \
             {body:?}"
        );
    }
}

/// The one sentence the service's own field-format check refuses a body with: wholly fixed
/// text, naming no field, no bound and no value.
const FIELD_FORMAT_MESSAGE: &str = "The request body has one or more fields that are not \
                                    valid. Check the field formats in the API reference.";

/// `KmsKeyId`'s `@length` maximum, from `smithy_query(query="shape", shape="KmsKeyId")`.
const KMS_KEY_ID_MAX_LENGTH: usize = 2048;

/// RULE: a body member the service's published request schema states no rule for — the
/// members naming another resource it has to resolve — is judged by the service's own
/// field-format check, which refuses the body AS A WHOLE with one fixed sentence: no member,
/// no bound and no value, whichever of those members broke whichever of its constraints.
///
/// The rows span the member (the KMS key a policy or a service names, a user journey an
/// associated system names), the operation carrying it, the depth it sits at, and the rule it
/// broke (a `@length` minimum, a `@length` maximum, a `@pattern`).
#[tokio::test]
async fn a_member_the_schema_states_no_rule_for_is_refused_with_the_field_format_sentence() {
    let router = emulator();
    // (case, the operation, the body)
    let rows: Vec<(&str, &str, Value)> = vec![
        (
            "CreatePolicy kmsKeyId below KmsKeyId's minimum",
            "/v2/create-policy",
            json!({"name": "a-well-formed-name", "kmsKeyId": ""}),
        ),
        (
            "CreatePolicy kmsKeyId one character past its maximum",
            "/v2/create-policy",
            json!({
                "name": "a-well-formed-name",
                "kmsKeyId": "k".repeat(KMS_KEY_ID_MAX_LENGTH + 1),
            }),
        ),
        (
            "CreateService kmsKeyId below that same minimum",
            "/v2/create-service",
            json!({
                "name": "a-well-formed-name",
                "regions": ["us-east-1"],
                "permissionModel": {"invokerRoleName": "ResilienceHubRole"},
                "kmsKeyId": "",
            }),
        ),
        (
            "CreateService a user journey an associated system names, at zero length",
            "/v2/create-service",
            json!({
                "name": "a-well-formed-name",
                "regions": ["us-east-1"],
                "permissionModel": {"invokerRoleName": "ResilienceHubRole"},
                "associatedSystems": [{
                    "systemArn": WELL_FORMED_ARN,
                    "userJourneyIds": [""],
                }],
            }),
        ),
        (
            "CreateService a user journey id holding a space, outside UserJourneyId's pattern",
            "/v2/create-service",
            json!({
                "name": "a-well-formed-name",
                "regions": ["us-east-1"],
                "permissionModel": {"invokerRoleName": "ResilienceHubRole"},
                "associatedSystems": [{
                    "systemArn": WELL_FORMED_ARN,
                    "userJourneyIds": ["two words"],
                }],
            }),
        ),
    ];

    for (case, uri, body) in rows {
        let (status, answered) = call(&router, "POST", uri, Some(body)).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status} and {answered:?}"
        );
        let code = error_code(&answered);
        assert_eq!(
            code, "ValidationException",
            "case {case:?}: expected ValidationException, got {code:?}"
        );
        let actual = message(&answered);
        assert_eq!(
            actual, FIELD_FORMAT_MESSAGE,
            "case {case:?}: expected {FIELD_FORMAT_MESSAGE:?}, got {actual:?}"
        );
    }

    // The CONTROL: a member the published schema does state a rule for, on the same operation
    // and in the same request, is reported by that schema's validator instead — so the
    // sentence above belongs to those members and not to the operation that carried them.
    let (status, answered) = call(
        &router,
        "POST",
        "/v2/create-policy",
        Some(json!({"name": "policy name", "kmsKeyId": "a-key-id"})),
    )
    .await;
    assert_eq!(
        status, 400,
        "case \"a published member beside one the schema omits\": expected 400, got {status} \
         and {answered:?}"
    );
    let expected = report(&[entry(ENTITY_NAME_PATTERN, "policy name")]);
    let actual = message(&answered);
    assert_eq!(
        actual, expected,
        "case \"a published member beside one the schema omits\": expected {expected:?}, got \
         {actual:?}"
    );

    // And a value those members DO admit is not refused by that check at all: a `kmsKeyId` at
    // its published maximum clears the field-format check, so whatever the request is
    // answered with, it is not that sentence.
    let (status, answered) = call(
        &router,
        "POST",
        "/v2/create-policy",
        Some(json!({
            "name": "a-well-formed-name",
            "kmsKeyId": "k".repeat(KMS_KEY_ID_MAX_LENGTH),
        })),
    )
    .await;
    let actual = message(&answered);
    assert_ne!(
        actual, FIELD_FORMAT_MESSAGE,
        "case \"a kmsKeyId at the published maximum\": the field-format check admits it, got \
         {status} and {answered:?}"
    );
}

/// RULE: a union body that matches other than exactly one of the alternatives its schema
/// publishes — including one whose SELECTED alternative breaks that alternative's own rules,
/// which matches none of them — is reported as the CHOICE's own finding: how many
/// alternatives the submitted object matched, out of how many the schema offers, and nothing
/// about the member inside it or the internal shape it was read as. It holds wherever the
/// union sits: at a top-level member, and at the elements of a list of unions nested inside
/// another structure.
///
/// The rows span how many alternatives the body matched (none, two), WHY it matched none (an
/// object providing no alternative at all, one providing a field the union does not declare,
/// and one whose provided alternative carries a value outside its own `@length`, `@pattern` or
/// element ceiling — at the alternative's own member and deeper inside it) and which of this
/// model's two unions carried it.
#[tokio::test]
async fn a_union_outside_exactly_one_alternative_is_reported_as_the_choice_finding() {
    let router = emulator();

    let cases = vec![
        ReportCase {
            label: "CreateInputSource resourceConfiguration with no field",
            method: "POST",
            uri: "/v2/create-input-source",
            body: Some(json!({
                "serviceArn": WELL_FORMED_ARN,
                "resourceConfiguration": {},
            })),
            findings: vec![matched_schemas(0, RESOURCE_CONFIGURATION_ALTERNATIVES)],
        },
        ReportCase {
            label: "CreateInputSource resourceConfiguration with an undeclared field",
            method: "POST",
            uri: "/v2/create-input-source",
            body: Some(json!({
                "serviceArn": WELL_FORMED_ARN,
                "resourceConfiguration": {"notAnAlternative": "x"},
            })),
            findings: vec![matched_schemas(0, RESOURCE_CONFIGURATION_ALTERNATIVES)],
        },
        ReportCase {
            label: "CreateInputSource resourceConfiguration with two fields",
            method: "POST",
            uri: "/v2/create-input-source",
            body: Some(json!({
                "serviceArn": WELL_FORMED_ARN,
                "resourceConfiguration": {
                    "cfnStackArn": WELL_FORMED_ARN,
                    "designFileS3Url": "s3://bucket/design.json",
                },
            })),
            findings: vec![matched_schemas(2, RESOURCE_CONFIGURATION_ALTERNATIVES)],
        },
        ReportCase {
            label: "CreateInputSource eks.clusterArn below Arn's length minimum",
            method: "POST",
            uri: "/v2/create-input-source",
            body: Some(json!({
                "serviceArn": WELL_FORMED_ARN,
                "resourceConfiguration": {"eks": {
                    "clusterArn": "arn:aws:e:aa-a-1:000000000000:",
                }},
            })),
            findings: vec![matched_schemas(0, RESOURCE_CONFIGURATION_ALTERNATIVES)],
        },
        ReportCase {
            label: "CreateInputSource eks.namespaces element outside EksNamespace's pattern",
            method: "POST",
            uri: "/v2/create-input-source",
            body: Some(json!({
                "serviceArn": WELL_FORMED_ARN,
                "resourceConfiguration": {"eks": {
                    "clusterArn": WELL_FORMED_EKS_CLUSTER_ARN,
                    "namespaces": ["Storefront"],
                }},
            })),
            findings: vec![matched_schemas(0, RESOURCE_CONFIGURATION_ALTERNATIVES)],
        },
        ReportCase {
            label: "CreateInputSource a resource tag carrying one value too many",
            method: "POST",
            uri: "/v2/create-input-source",
            body: Some(json!({
                "serviceArn": WELL_FORMED_ARN,
                "resourceConfiguration": {"resourceTags": [{
                    "key": "team",
                    "values": (0..=MAX_TAG_VALUES).map(|index| format!("v{index}"))
                        .collect::<Vec<String>>(),
                }]},
            })),
            findings: vec![matched_schemas(0, RESOURCE_CONFIGURATION_ALTERNATIVES)],
        },
        ReportCase {
            label: "CreateService a report bucket path outside S3BucketPath's pattern",
            method: "POST",
            uri: "/v2/create-service",
            body: Some(json!({
                "name": "a-well-formed-name",
                "regions": ["us-east-1"],
                "permissionModel": {"invokerRoleName": "ResilienceHubRole"},
                "reportConfiguration": {"reportOutputs": [{"s3": {
                    "bucketPath": "NotABucketPath",
                    "bucketOwner": "000000000000",
                }}]},
            })),
            findings: vec![matched_schemas(0, REPORT_OUTPUT_ALTERNATIVES)],
        },
        ReportCase {
            label: "CreateService a report bucket path below S3BucketPath's minimum",
            method: "POST",
            uri: "/v2/create-service",
            body: Some(json!({
                "name": "a-well-formed-name",
                "regions": ["us-east-1"],
                "permissionModel": {"invokerRoleName": "ResilienceHubRole"},
                "reportConfiguration": {"reportOutputs": [{"s3": {
                    "bucketPath": "",
                    "bucketOwner": "000000000000",
                }}]},
            })),
            findings: vec![matched_schemas(0, REPORT_OUTPUT_ALTERNATIVES)],
        },
        ReportCase {
            label: "CreateService a report bucket owner that is not an account id",
            method: "POST",
            uri: "/v2/create-service",
            body: Some(json!({
                "name": "a-well-formed-name",
                "regions": ["us-east-1"],
                "permissionModel": {"invokerRoleName": "ResilienceHubRole"},
                "reportConfiguration": {"reportOutputs": [{"s3": {
                    "bucketPath": "reports-bucket/ngrh/",
                    "bucketOwner": "not-an-account",
                }}]},
            })),
            findings: vec![matched_schemas(0, REPORT_OUTPUT_ALTERNATIVES)],
        },
    ];

    assert_reports(&router, cases).await;

    // A body providing EXACTLY one alternative satisfies the choice and reaches the
    // handler, which refuses the `serviceArn` nothing is stored under — so the finding
    // above reports the choice rather than refusing every configuration.
    let (status, body) = call(
        &router,
        "POST",
        "/v2/create-input-source",
        Some(json!({
            "serviceArn": WELL_FORMED_ARN,
            "resourceConfiguration": {"cfnStackArn": WELL_FORMED_ARN},
        })),
    )
    .await;
    assert_eq!(
        status, 404,
        "case \"one alternative, for a service that is not stored\": expected the handler's \
         404, got {status} and {body:?}"
    );
}

/// RULE: wording a refusal changes nothing about the store — a create refused for a value
/// outside its member's pattern leaves no resource behind, so a later read sees exactly
/// what it saw before.
#[tokio::test]
async fn a_refused_create_leaves_the_store_untouched() {
    let router = emulator();

    // A service that WAS accepted, so the read after the refusals has something to still
    // see: a count that was zero both times would also hold for a store nothing reaches.
    let (status, created) = call(
        &router,
        "POST",
        "/v2/create-service",
        Some(json!({
            "name": "a-well-formed-name",
            "regions": ["us-east-1"],
            "permissionModel": {"invokerRoleName": "ResilienceHubRole"},
        })),
    )
    .await;
    assert_eq!(status, 200, "creating the service to read back: got {created:?}");
    let (status, before) = call(&router, "GET", "/v2/list-services", None).await;
    assert_eq!(status, 200, "listing before the refusals: got {before:?}");
    let names_before = summary_names(&before);
    assert_eq!(
        names_before,
        vec!["a-well-formed-name".to_string()],
        "listing before the refusals: expected the one created service, got {names_before:?}"
    );

    for name in ["bad name has spaces!", "_leading-underscore", "name.with.dots"] {
        let (status, body) = call(
            &router,
            "POST",
            "/v2/create-service",
            Some(json!({
                "name": name,
                "regions": ["us-east-1"],
                "permissionModel": {"invokerRoleName": "ResilienceHubRole"},
            })),
        )
        .await;
        assert_eq!(
            status, 400,
            "case name={name:?}: expected 400, got {status} and {body:?}"
        );
    }

    let (status, after) = call(&router, "GET", "/v2/list-services", None).await;
    assert_eq!(status, 200, "listing after the refusals: got {after:?}");
    let names_after = summary_names(&after);
    assert_eq!(
        names_after, names_before,
        "case a refused create: expected {names_before:?} still stored, got {names_after:?}"
    );
}

/// The `name` of every service `ListServices` reported, in the order it reported them.
fn summary_names(body: &Value) -> Vec<String> {
    body["serviceSummaries"]
        .as_array()
        .unwrap_or_else(|| panic!("no serviceSummaries array in {body:?}"))
        .iter()
        .map(|summary| {
            summary["name"]
                .as_str()
                .unwrap_or_else(|| panic!("no name in {summary:?}"))
                .to_string()
        })
        .collect()
}
