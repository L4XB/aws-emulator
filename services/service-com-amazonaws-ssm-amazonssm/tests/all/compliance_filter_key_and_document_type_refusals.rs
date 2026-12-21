// SPDX-License-Identifier: CC0-1.0

//! Two refusals this service states about a value the request SHAPE cannot carry, rather than
//! about what that value names.
//!
//! Rule 1: **a compliance read's filter `Key` has to NAME an attribute of a compliance item, so
//! a key longer than an attribute name of this service can be (64 characters, the ceiling the
//! model declares for the one shape that names one,
//! `smithy_query(query="shape",shape="AttributeName")`) names no attribute at all: it is a
//! fault in the SHAPE of the request — HTTP 400 `ValidationException` with
//! `A validation exception occurred, please re-check input values.` — and not the modelled
//! `InvalidFilter` a key that COULD name one is refused with.** The member itself admits 200
//! characters (`ComplianceStringFilterKey`), so the two bands differ and a key between them
//! reaches the handler. The rows differ along the key's LENGTH — on both sides of the
//! attribute-name ceiling and at the member's own — and along WHICH of the three compliance
//! reads carries the filter.
//!
//! Rule 2: **a `DocumentType` outside the enumerated type is refused in the CREATE's own words
//! — `Member is not a valid documentType` — rather than against the schema's value set, the way
//! the tag write judges the kind of resource it addresses; every OTHER enumerated member of
//! that create is still stated against the set the service accepts.** The rows differ along
//! which member of one request carries an enumerated type (the document TYPE and the document
//! FORMAT) and along the value outside it.
//!
//! Every case goes through the front door a client uses — the shared harness in
//! `all/parameter_store.rs` dispatches `POST /` with `X-Amz-Target: AmazonSSM.<Operation>`
//! through the multi-service router — and the compliance rows read a node this Region holds,
//! written here, so a served filter is answered out of persisted state.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::parameter_store::{call, error_code, error_message, router};

/// The sentence a compliance read refuses a `Filters` entry it cannot narrow by with: fixed
/// text, with nothing of the request in it.
const SHAPE_FAULT: &str = "A validation exception occurred, please re-check input values.";

/// The most characters an attribute NAME of this service can be spelled with
/// (`smithy_query(query="shape",shape="AttributeName")`: `length 1..64`), which is the length a
/// filter key stops naming an attribute past.
const MAX_ATTRIBUTE_NAME: usize = 64;

/// The most characters the filter KEY member itself admits
/// (`smithy_query(query="shape",shape="ComplianceStringFilterKey")`: `length 1..200`), so a key
/// between the two bands reaches the handler at all.
const MAX_FILTER_KEY: usize = 200;

/// A filter key of the length every compliance read narrows by: one of the members of a
/// compliance item (`ComplianceItem$Status`).
const A_REAL_FILTER_KEY: &str = "Status";

/// The three reads whose `Filters` are a `ComplianceStringFilter` list
/// (`smithy_query(query="shape",shape="ComplianceStringFilter")` lists them), each with the
/// other members its input requires.
fn compliance_reads() -> Vec<(&'static str, Value)> {
    vec![
        ("ListComplianceItems", json!({})),
        ("ListComplianceSummaries", json!({})),
        ("ListResourceComplianceSummaries", json!({})),
    ]
}

/// How this service states a filter key that could name an attribute and names none.
fn undefined_attribute(key: &str) -> String {
    format!("Attribute name '{key}' is not defined for the given type")
}

/// A filter key of `length` characters, spelled with a character an attribute name admits.
fn key_of_length(length: usize) -> String {
    "K".repeat(length)
}

/// One compliance read narrowed by the single filter `key`.
async fn narrowed(
    router: &MultiServiceRouter,
    operation: &str,
    rest: &Value,
    key: &str,
) -> (u16, Value) {
    let mut body = rest.clone();
    body["Filters"] = json!([{ "Key": key, "Values": ["anything"], "Type": "EQUAL" }]);
    call(router, operation, &body).await
}

/// RULE 1: a key too long to be an attribute name is the request-shape fault, a key that could
/// be one is the undefined attribute it names, and the real key is served.
#[tokio::test]
async fn a_compliance_filter_key_too_long_to_name_an_attribute_is_a_request_fault() {
    let router = router();

    // (case, the key the filter carries, the class and sentence the read answers)
    let cases: Vec<(&str, String, &str, String)> = vec![
        (
            "a key one character short of the attribute-name ceiling",
            key_of_length(MAX_ATTRIBUTE_NAME - 1),
            "InvalidFilter",
            undefined_attribute(&key_of_length(MAX_ATTRIBUTE_NAME - 1)),
        ),
        (
            "a key at the attribute-name ceiling",
            key_of_length(MAX_ATTRIBUTE_NAME),
            "InvalidFilter",
            undefined_attribute(&key_of_length(MAX_ATTRIBUTE_NAME)),
        ),
        (
            "a key one character past the attribute-name ceiling",
            key_of_length(MAX_ATTRIBUTE_NAME + 1),
            "ValidationException",
            SHAPE_FAULT.to_string(),
        ),
        (
            "a key at the member's own ceiling",
            key_of_length(MAX_FILTER_KEY),
            "ValidationException",
            SHAPE_FAULT.to_string(),
        ),
        (
            "a short key naming no attribute",
            "Colour".to_string(),
            "InvalidFilter",
            undefined_attribute("Colour"),
        ),
    ];

    for (operation, rest) in compliance_reads() {
        for (case, key, class, sentence) in &cases {
            let (status, response) = narrowed(&router, operation, &rest, key).await;
            assert_eq!(
                (status, error_code(&response).as_str()),
                (400, *class),
                "case {case:?} at {operation}: expected 400 {class} for a {}-character key, got \
                 {status} {response}",
                key.chars().count()
            );
            assert_eq!(
                error_message(&response),
                *sentence,
                "case {case:?} at {operation}: expected {sentence:?}, got {response}"
            );
        }

        // A key that DOES name an attribute of a compliance item narrows the read rather than
        // being refused, so the length rule refuses nothing the service serves.
        let (status, response) = narrowed(&router, operation, &rest, A_REAL_FILTER_KEY).await;
        assert_eq!(
            status, 200,
            "case a key naming an attribute at {operation}: the read must be served, got \
             {status} {response}"
        );
    }
}

/// RULE 2: the create judges the document TYPE itself, and states every other enumerated
/// member against the set the service accepts.
#[tokio::test]
async fn a_document_type_outside_the_enum_is_stated_in_the_creates_own_words() {
    let router = router();

    let (status, response) = call(
        &router,
        "CreateDocument",
        &json!({
            "Name": "DocumentTypeOutsideTheEnum",
            "Content": r#"{"schemaVersion":"2.2","mainSteps":[]}"#,
            "DocumentType": "NotAType",
        }),
    )
    .await;
    assert_eq!(
        (status, error_code(&response).as_str()),
        (400, "ValidationException"),
        "case a document type outside the enum: expected 400 ValidationException, got {status} \
         {response}"
    );
    let expected = "1 validation error detected: Value at 'documentType' failed to satisfy \
                    constraint: Member is not a valid documentType";
    assert_eq!(
        error_message(&response),
        expected,
        "case a document type outside the enum: expected {expected:?}, got {response}"
    );

    // The sibling enumerated member of the same create is still stated against the value set:
    // what the operation judges itself is the one member, not every member it carries.
    let (status, response) = call(
        &router,
        "CreateDocument",
        &json!({
            "Name": "DocumentFormatOutsideTheEnum",
            "Content": r#"{"schemaVersion":"2.2","mainSteps":[]}"#,
            "DocumentType": "Command",
            "DocumentFormat": "TOML",
        }),
    )
    .await;
    assert_eq!(
        (status, error_code(&response).as_str()),
        (400, "ValidationException"),
        "case a document format outside the enum: expected 400 ValidationException, got \
         {status} {response}"
    );
    let stated = error_message(&response);
    assert!(
        stated.contains("Value at 'documentFormat' failed to satisfy constraint: Member must \
                         satisfy enum value set: ["),
        "case a document format outside the enum: expected the clause stating the value set, \
         got {stated:?}"
    );
    assert!(
        !stated.contains("is not a valid documentFormat"),
        "case a document format outside the enum: only the document type is judged by the \
         create itself, got {stated:?}"
    );
}
