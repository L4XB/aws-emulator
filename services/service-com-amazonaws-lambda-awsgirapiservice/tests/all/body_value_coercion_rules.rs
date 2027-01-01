// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for a value the request BODY carries that the modelled member it is
//! bound to cannot be read from.
//!
//! RULE: such a value never becomes a value at all — it fails in the protocol's deserializer,
//! ahead of the operation — so it is answered as the FRONT END's own failure rather than as a
//! violation of a constraint this model declares: HTTP 400, `x-amzn-errortype` naming the
//! `SerializationException` shape of the namespace that declares it, and the sentence under
//! the capitalized `Message` member the framework's envelope carries, stating the CLASS of
//! value the caller sent and the modelled type that class could not become
//! (`STRING_VALUE can not be converted to an Integer`). A value that WAS read and then broke
//! a rule the model declares keeps this service's modelled `ValidationException` with its
//! lowercase `message`, and a client branches on the difference. Nothing is stored either
//! way: a request that never became an input changed nothing.
//!
//! The rows differ along what the rule generalises over: the OPERATION the body reaches
//! (`CreateFunction`, `UpdateFunctionConfiguration`, `UpdateFunctionCode`), the modelled
//! TYPE of the member the value is bound to (an integer, a string, a boolean, a structure, a
//! list), and the CLASS of value sent (a string, a flag, a fraction, a list, an object) —
//! beside the values that DO read, which must be served or refused on their own terms rather
//! than this way.
//!
//! Every suite drives real HTTP requests through the router, so the assertions are about the
//! wire behaviour. The harness (`Answer`, `json_call`, `router_on`) is the one
//! `function_lifecycle.rs` publishes.

use serde_json::{json, Value};
use std::sync::Arc;

use crate::function_lifecycle::{create_function, json_call, package_bytes, router_on, zip_file, Answer, ROLE};

/// Where the function operations are bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// The status a value the protocol could not read is refused at: the caller sent something
/// that cannot be read, so it is a client fault.
const REFUSAL_STATUS: u16 = 400;

/// The error type that refusal names. The shape belongs to the front end's own namespace
/// rather than to this service's model, and `x-amzn-errortype` names such a shape as
/// `<ShapeName>:<the URI of the namespace that declares it>`.
const SERIALIZATION_EXCEPTION: &str =
    "SerializationException:http://internal.amazon.com/coral/com.amazon.coral.service/";

/// The function every row that updates one is run against.
const HELD: &str = "body-value-function";

/// The response body as text, for an assertion that has to show what came back.
fn text(answer: &Answer) -> String {
    String::from_utf8_lossy(&answer.body).to_string()
}

/// One row: the request under test and the sentence it must be refused with, or `None` for a
/// body whose values all read.
struct Row {
    /// What failure messages name this row by.
    case: &'static str,
    /// The method and URI suffix under `FUNCTIONS_URI`, or the empty suffix for the
    /// collection itself.
    method: &'static str,
    suffix: &'static str,
    /// The request body.
    body: fn() -> Value,
    /// The sentence the refusal states, or `None` where this layer must not answer.
    refusal: Option<&'static str>,
}

/// The rows, spanning the operations, the modelled member types and the classes of value a
/// caller can send for each.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "an integer member of UpdateFunctionConfiguration sent as a JSON string",
            method: "PUT",
            suffix: "configuration",
            body: || json!({ "Timeout": "30" }),
            refusal: Some("STRING_VALUE can not be converted to an Integer"),
        },
        Row {
            case: "another integer member of the same operation sent as a JSON string",
            method: "PUT",
            suffix: "configuration",
            body: || json!({ "MemorySize": "512" }),
            refusal: Some("STRING_VALUE can not be converted to an Integer"),
        },
        Row {
            case: "an integer member sent as a flag",
            method: "PUT",
            suffix: "configuration",
            body: || json!({ "Timeout": true }),
            refusal: Some("BOOLEAN_VALUE can not be converted to an Integer"),
        },
        Row {
            case: "an integer member sent as a fraction",
            method: "PUT",
            suffix: "configuration",
            body: || json!({ "MemorySize": 512.5 }),
            refusal: Some("NUMBER_VALUE can not be converted to an Integer"),
        },
        Row {
            case: "a string member sent as a number",
            method: "PUT",
            suffix: "configuration",
            body: || json!({ "Description": 7 }),
            refusal: Some("NUMBER_VALUE can not be converted to a String"),
        },
        Row {
            case: "a structure member sent as a list",
            method: "PUT",
            suffix: "configuration",
            body: || json!({ "Environment": [] }),
            refusal: Some("Expected structure or null"),
        },
        Row {
            case: "a list member sent as a string",
            method: "PUT",
            suffix: "configuration",
            body: || json!({ "Layers": "one" }),
            refusal: Some("Expected list or null"),
        },
        Row {
            case: "a nested integer member sent as a JSON string",
            method: "PUT",
            suffix: "configuration",
            body: || json!({ "EphemeralStorage": { "Size": "512" } }),
            refusal: Some("STRING_VALUE can not be converted to an Integer"),
        },
        Row {
            case: "a list member of UpdateFunctionCode sent as a string",
            method: "PUT",
            suffix: "code",
            body: || json!({ "Architectures": "x86_64" }),
            refusal: Some("Expected list or null"),
        },
        Row {
            case: "a boolean member of UpdateFunctionCode sent as a JSON string",
            method: "PUT",
            suffix: "code",
            body: || json!({ "Publish": "true" }),
            refusal: Some("STRING_VALUE can not be converted to a Boolean"),
        },
        // The values that DO read: each is served, or refused on its own terms, but never as
        // a value the protocol could not read.
        Row {
            case: "an integer member sent as an integer",
            method: "PUT",
            suffix: "configuration",
            body: || json!({ "Timeout": 30 }),
            refusal: None,
        },
        Row {
            case: "an integer member sent as a whole float",
            method: "PUT",
            suffix: "configuration",
            body: || json!({ "Timeout": 30.0 }),
            refusal: None,
        },
        Row {
            case: "an integer member outside its modelled range",
            method: "PUT",
            suffix: "configuration",
            body: || json!({ "Timeout": 99_999 }),
            refusal: None,
        },
        Row {
            case: "a nested integer member sent as an integer",
            method: "PUT",
            suffix: "configuration",
            body: || json!({ "EphemeralStorage": { "Size": 1024 } }),
            refusal: None,
        },
        Row {
            case: "a structure member sent as a structure",
            method: "PUT",
            suffix: "configuration",
            body: || json!({ "Environment": { "Variables": { "A": "b" } } }),
            refusal: None,
        },
    ]
}

/// The `CreateFunction` rows, which cannot share a held function: each builds the whole
/// request.
fn create_rows() -> Vec<(&'static str, Value, Option<&'static str>)> {
    vec![
        (
            "an integer member of CreateFunction sent as a JSON string",
            json!({
                "FunctionName": "body-value-create-string",
                "Role": ROLE,
                "Runtime": "python3.12",
                "Handler": "index.handler",
                "MemorySize": "256",
                "Code": { "ZipFile": zip_file(&package_bytes(64)) },
            }),
            Some("STRING_VALUE can not be converted to an Integer"),
        ),
        (
            "the same request with that member as an integer",
            json!({
                "FunctionName": "body-value-create-number",
                "Role": ROLE,
                "Runtime": "python3.12",
                "Handler": "index.handler",
                "MemorySize": 256,
                "Code": { "ZipFile": zip_file(&package_bytes(64)) },
            }),
            None,
        ),
    ]
}

/// Assert that `answer` is (or is not) the protocol's own refusal of an unreadable value.
fn assert_refusal(case: &str, answer: &Answer, refusal: Option<&str>) {
    match refusal {
        Some(sentence) => {
            assert_eq!(
                answer.status,
                REFUSAL_STATUS,
                "case {case:?}: expected {REFUSAL_STATUS}, got {} {}",
                answer.status,
                text(answer)
            );
            assert_eq!(
                answer.header("x-amzn-errortype").as_deref(),
                Some(SERIALIZATION_EXCEPTION),
                "case {case:?}: expected the error type {SERIALIZATION_EXCEPTION:?}, got {:?}",
                answer.header("x-amzn-errortype")
            );
            assert_eq!(
                answer.string("Message").as_deref(),
                Some(sentence),
                "case {case:?}: expected the capitalized Message {sentence:?}, got {}",
                text(answer)
            );
            // The framework's envelope, not this model's: a client reading the lowercase
            // member of a modelled error finds nothing here, which is how the two classes of
            // refusal are told apart.
            assert_eq!(
                answer.string("message"),
                None,
                "case {case:?}: a protocol failure carries no modelled message member, got {}",
                text(answer)
            );
        }
        None => assert_ne!(
            answer.header("x-amzn-errortype").as_deref(),
            Some(SERIALIZATION_EXCEPTION),
            "case {case:?}: a value the protocol reads must not be answered as one it could \
             not read, got {}",
            text(answer)
        ),
    }
}

/// RULE: a body value the modelled member it is bound to cannot be read from is answered as
/// the front end's own failure, and a value that reads never is.
#[tokio::test]
async fn an_unreadable_body_value_is_answered_as_the_protocols_own_failure() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);

    let created = create_function(
        &router,
        &json!({
            "FunctionName": HELD,
            "Role": ROLE,
            "Runtime": "python3.12",
            "Handler": "index.handler",
            "Code": { "ZipFile": zip_file(&package_bytes(64)) },
        }),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "setup: CreateFunction must answer 201, got {} {}",
        created.status,
        text(&created)
    );

    for row in rows() {
        let uri = format!("{FUNCTIONS_URI}/{HELD}/{}", row.suffix);
        let answer = json_call(&router, row.method, &uri, &(row.body)()).await;
        assert_refusal(row.case, &answer, row.refusal);
    }

    for (case, body, refusal) in create_rows() {
        let answer = create_function(&router, &body).await;
        assert_refusal(case, &answer, refusal);
    }
}

/// RULE: a refused request changed nothing — the function reads back exactly as it was.
#[tokio::test]
async fn a_request_that_never_became_an_input_stores_nothing() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let name = "body-value-unchanged";

    let created = create_function(
        &router,
        &json!({
            "FunctionName": name,
            "Role": ROLE,
            "Runtime": "python3.12",
            "Handler": "index.handler",
            "Timeout": 7,
            "MemorySize": 256,
            "Code": { "ZipFile": zip_file(&package_bytes(64)) },
        }),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "setup: CreateFunction must answer 201, got {} {}",
        created.status,
        text(&created)
    );
    let read_back = || async {
        json_call(
            &router,
            "GET",
            &format!("{FUNCTIONS_URI}/{name}/configuration"),
            &Value::Null,
        )
        .await
        .json()
    };
    let before = read_back().await;

    let refused = json_call(
        &router,
        "PUT",
        &format!("{FUNCTIONS_URI}/{name}/configuration"),
        &json!({ "Timeout": "900", "MemorySize": "1024", "Description": "not applied" }),
    )
    .await;
    assert_eq!(
        refused.status,
        REFUSAL_STATUS,
        "expected the unreadable update to be refused, got {} {}",
        refused.status,
        text(&refused)
    );

    let after = read_back().await;
    for member in ["Timeout", "MemorySize", "Description", "RevisionId"] {
        assert_eq!(
            after.get(member),
            before.get(member),
            "member {member:?}: a request that never became an input must change nothing, got \
             {:?} after {:?}",
            after.get(member),
            before.get(member)
        );
    }
}
