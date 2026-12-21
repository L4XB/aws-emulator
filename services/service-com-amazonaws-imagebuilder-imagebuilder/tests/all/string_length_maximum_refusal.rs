// SPDX-License-Identifier: CC0-1.0

//! How this service refuses a STRING longer than its member's modelled `@length` maximum,
//! end to end over restJson1.
//!
//! The rule under test: such a value is refused with HTTP 400
//! `InvalidParameterValueException` in this API's own parameter sentence — "The value
//! supplied for parameter '<member>' is not valid. <member> must be shorter than or equal to
//! <max> characters" — naming the parameter as the API addresses it and the length the value
//! had to stay within, rather than the framework's own constraint report, and echoing none of
//! the value it refused. The rule is about the CLASS of constraint and not about one member,
//! so a value AT the maximum is not refused for its length and every operation that carries
//! such a member states the same sentence. It is the sibling of the `@length` MINIMUM rule,
//! which `tests/all/string_length_minimum_refusal.rs` owns.
//!
//! Where each clause comes from:
//! `smithy_query(query="operation",operation="SendWorkflowStepAction,CreateComponent,PutComponentPolicy")`
//! reports the bounded members below — `clientToken` targeting `ClientToken` (`@length`
//! 1..64), `description` and `reason` targeting `NonEmptyString` (1..1024), `data` targeting
//! `InlineComponentData` (1..16000) and `policy` targeting `ResourcePolicyDocument` (1..30000)
//! — and `smithy_query(query="shape",shape="InvalidParameterValueException")` the error they
//! are refused with (a client error, `@httpError` 400, carrying one `message`). The bound the
//! sentence states is read off the violation rather than from a table, which is what the four
//! different maxima below are rows for.
//!
//! The rows differ along what the rule generalises over: which operation carried the value
//! (a step action, two creates and a policy write), which member it sat in (`clientToken`,
//! `reason`, `description`, `data`, `policy`), how large the modelled maximum is (64, 1024,
//! 16000, 30000), whether the operation also needs a resource that does not exist (the value
//! is judged before any lookup), and whether the value is one character past the bound or
//! exactly at it.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every case signs for.
const REGION: &str = "us-west-2";

/// The account every ARN below names, the one this emulator mints resources under.
const ACCOUNT: &str = "000000000000";

/// The error a refused parameter value carries.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValueException";

/// A step-execution id of the modelled form, naming no step this store holds: the member
/// bounds are judged before the step is resolved.
const STEP_EXECUTION_ID: &str = "step-01234567-89ab-cdef-0123-456789abcdef";

/// One emulator with an empty store, mounted exactly as the router mounts it.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_imagebuilder_imagebuilder::EmulatedService::new(engine),
    );
    router
}

/// Status and parsed body of one call, with the `x-amzn-errortype` header folded into
/// `__type` so one accessor reads either.
async fn call(router: &MultiServiceRouter, method: &str, uri: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("imagebuilder.{REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDIMAGEBUILDER/20260101/{REGION}/imagebuilder/\
                 aws4_request, SignedHeaders=host, Signature=0000"
            ),
        )
        .body(bytes::Bytes::from(
            serde_json::to_vec(body).expect("serialize the request body"),
        ))
        .expect("a well-formed test request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let error_type = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let raw = response.into_body();
    let mut parsed: Value = if raw.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&raw)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&raw).to_string()))
    };
    if let (Some(error_type), Value::Object(map)) = (error_type, &mut parsed) {
        map.entry("__type")
            .or_insert_with(|| Value::String(error_type));
    }
    (status, parsed)
}

/// The error code a refusal carries, from `__type` (restJson1 renders the shape there,
/// optionally namespace-qualified).
fn error_code(case: &str, body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: expected an error shape, got {body}"))
        .rsplit(['#', '/'])
        .next()
        .unwrap_or_default()
        .to_string()
}

/// The `message` a response carries, or the empty string when it carries none.
fn message(body: &Value) -> &str {
    body.get("message").and_then(Value::as_str).unwrap_or("")
}

/// One case: the operation addressed, the member under test, the modelled maximum its value
/// had to stay within, and the request body carrying the value under test in that member.
struct Row {
    case: &'static str,
    method: &'static str,
    operation: &'static str,
    member: &'static str,
    maximum: usize,
    body: fn(&str) -> Value,
}

/// The sentence this service states for a value longer than `member`'s `@length` maximum.
fn refusal(member: &str, maximum: usize) -> String {
    format!(
        "The value supplied for parameter '{member}' is not valid. {member} must be shorter \
         than or equal to {maximum} characters"
    )
}

/// The cases, each carrying `value` in the member under test.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "an idempotency token on the step action",
            method: "PUT",
            operation: "SendWorkflowStepAction",
            member: "clientToken",
            maximum: 64,
            body: |value| {
                json!({
                    "stepExecutionId": STEP_EXECUTION_ID,
                    "imageBuildVersionArn":
                        format!("arn:aws:imagebuilder:{REGION}:{ACCOUNT}:image/maximum/1.0.0/1"),
                    "action": "RESUME",
                    "clientToken": value,
                })
            },
        },
        Row {
            case: "a reason on the step action",
            method: "PUT",
            operation: "SendWorkflowStepAction",
            member: "reason",
            maximum: 1024,
            body: |value| {
                json!({
                    "stepExecutionId": STEP_EXECUTION_ID,
                    "imageBuildVersionArn":
                        format!("arn:aws:imagebuilder:{REGION}:{ACCOUNT}:image/maximum/1.0.0/1"),
                    "action": "STOP",
                    "clientToken": "maximum-0001",
                    "reason": value,
                })
            },
        },
        Row {
            case: "an idempotency token on the component create",
            method: "PUT",
            operation: "CreateComponent",
            member: "clientToken",
            maximum: 64,
            body: |value| {
                json!({
                    "name": "maximum-token-component",
                    "semanticVersion": "1.0.0",
                    "platform": "Linux",
                    "data": COMPONENT_DOCUMENT,
                    "clientToken": value,
                })
            },
        },
        Row {
            case: "a description on the component create",
            method: "PUT",
            operation: "CreateComponent",
            member: "description",
            maximum: 1024,
            body: |value| {
                json!({
                    "name": "maximum-description-component",
                    "semanticVersion": "1.0.0",
                    "platform": "Linux",
                    "data": COMPONENT_DOCUMENT,
                    "clientToken": "maximum-0002",
                    "description": value,
                })
            },
        },
        Row {
            case: "an inline component document on the component create",
            method: "PUT",
            operation: "CreateComponent",
            member: "data",
            maximum: 16000,
            body: |value| {
                json!({
                    "name": "maximum-data-component",
                    "semanticVersion": "1.0.0",
                    "platform": "Linux",
                    "clientToken": "maximum-0003",
                    "data": value,
                })
            },
        },
        Row {
            case: "a policy document on the component policy write",
            method: "PUT",
            operation: "PutComponentPolicy",
            member: "policy",
            maximum: 30000,
            body: |value| {
                json!({
                    "componentArn": format!(
                        "arn:aws:imagebuilder:{REGION}:{ACCOUNT}:component/maximum/1.0.0/1"
                    ),
                    "policy": value,
                })
            },
        },
    ]
}

/// A component document with one build phase, so nothing but the member under test can decide
/// the answer of a create that carries it.
const COMPONENT_DOCUMENT: &str = concat!(
    "name: Maximum\n",
    "schemaVersion: 1.0\n",
    "phases:\n",
    "  - name: build\n",
    "    steps:\n",
    "      - name: Run\n",
    "        action: ExecuteBash\n",
    "        inputs:\n",
    "          commands:\n",
    "            - echo hello\n",
);

#[tokio::test]
async fn a_string_over_its_length_maximum_is_refused_as_that_parameters_value() {
    let router = emulator();

    for row in rows() {
        let case = row.case;
        // One character past the modelled bound: the shortest value the bound refuses.
        let body = (row.body)(&"x".repeat(row.maximum + 1));
        let (status, answer) =
            call(&router, row.method, &format!("/{}", row.operation), &body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {answer}"
        );
        let code = error_code(case, &answer);
        assert_eq!(
            code, INVALID_PARAMETER_VALUE,
            "case {case:?}: expected {INVALID_PARAMETER_VALUE}, got {code:?} with {answer}"
        );
        let expected = refusal(row.member, row.maximum);
        let actual = message(&answer);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
    }
}

#[tokio::test]
async fn the_refusal_echoes_nothing_of_the_value_it_refused() {
    let router = emulator();

    // The value is the one thing the sentence does not carry: a caller's token or document
    // must not travel back out in the message, however long it was.
    for row in rows() {
        let case = row.case;
        let submitted = "z".repeat(row.maximum + 7);
        let body = (row.body)(&submitted);
        let (status, answer) =
            call(&router, row.method, &format!("/{}", row.operation), &body).await;
        let actual = message(&answer);
        assert!(
            !actual.contains(&submitted),
            "case {case:?}: expected the refused value withheld, got {status} with {answer}"
        );
        let expected = refusal(row.member, row.maximum);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
    }
}

#[tokio::test]
async fn a_string_at_its_length_maximum_is_not_refused_for_its_length() {
    let router = emulator();

    // The control: a value of exactly the modelled maximum is inside the bound, so whatever
    // the operation answers, the length of that member is not what refused it.
    for row in rows() {
        let case = row.case;
        let longest = "x".repeat(row.maximum);
        let body = (row.body)(&longest);
        let (status, answer) =
            call(&router, row.method, &format!("/{}", row.operation), &body).await;
        let unexpected = refusal(row.member, row.maximum);
        let actual = message(&answer);
        assert_ne!(
            actual, unexpected,
            "case {case:?}: a value at the maximum must not be refused for its length, got \
             {status} with {answer}"
        );
    }
}
