// SPDX-License-Identifier: CC0-1.0

//! The SYNTAX of a test parameter's KEY, and where that syntax is judged: `CreateTest` /
//! `UpdateTest`.
//!
//! The rule under test: a `parameters` key is held to the constraints the modelled key shape
//! declares — `@length` 1..256 and `@pattern` `^[\w.-]+$`
//! (`smithy_query(query="shape", shape="TestParameters")`) — and a key outside them is refused
//! 400 `ValidationException` with the counted envelope over one clause naming the MAP member
//! and what a key of it has to satisfy. That check runs BEFORE the template's own reading of
//! which parameters it declares, so a key that breaks the API's own syntax is never reported
//! as a parameter some template does not offer: a caller can tell the two apart.
//!
//! Why a handler applies it at all: a map's KEY is the one part of a shape the generated
//! schemas do not carry, so the validating walk in front of every handler judges a
//! `parameters` entry against the VALUE shape alone and reports nothing about the key it
//! arrived under.
//!
//! The suites are TABLES over the classes of break the key shape defines — a length floor, a
//! length ceiling, each character the expression does not admit — driven on both operations
//! that accept a `parameters` map, and the refusal is asserted whole.

use serde_json::{json, Value};

use crate::test_configuration::{
    assert_refusal, create_policy, create_service, create_test, emulator, get_test,
    required_parameters, template_arn, test_of, DEPENDENCY_VALIDATION_TEMPLATE, REGION,
};
use crate::test_parameter_contract::update_test;

/// The longest a parameter key may be: `ParameterKey`'s `@length` maximum.
const PARAMETER_KEY_MAX_LENGTH: usize = 256;

/// The whole message such a refusal states: the counted envelope over one clause naming the
/// map member and, inside it, every requirement a key of that map has to satisfy — the
/// `@length` bounds the model declares and the expression, quoted without the anchors a
/// whole-value expression wraps it in.
const MAP_KEY_MESSAGE: &str = "1 validation error detected: Value at 'parameters' failed to \
                               satisfy constraint: Map keys must satisfy constraint: [Member \
                               must have length less than or equal to 256, Member must have \
                               length greater than or equal to 1, Member must satisfy regular \
                               expression pattern: [\\w.-]+]";

/// The keys the modelled key shape does NOT admit, one row per class of break.
///
/// SOURCE: the key shape's own constraints — `@length` 1..256 bounds the first two rows, and
/// the remaining rows each carry one character outside the expression's class `[\w.-]`, none
/// of them a character any row of the suites in `test_parameter_contract.rs` carries.
fn malformed_keys() -> Vec<(&'static str, String)> {
    let mut rows: Vec<(&'static str, String)> = vec![
        ("a key below the length minimum", String::new()),
        (
            "a key one character past the length maximum",
            "k".repeat(PARAMETER_KEY_MAX_LENGTH + 1),
        ),
    ];
    for (case, character) in [
        ("a key holding a space", ' '),
        ("a key holding a slash", '/'),
        ("a key holding a colon", ':'),
        ("a key holding an asterisk", '*'),
        ("a key holding a plus sign", '+'),
        ("a key holding a comma", ','),
    ] {
        rows.push((case, format!("re{character}gion")));
    }
    rows
}

/// RULE: a `parameters` key outside the modelled key shape is refused with the clause naming
/// the map member and what a key of it has to satisfy — on the create as much as on the
/// update, whichever key broke whichever of its constraints, and with nothing of the stored
/// test changed by the refusal.
#[tokio::test]
async fn a_parameter_key_outside_its_modelled_shape_is_refused_with_the_map_key_clause() {
    let router = emulator();
    let case = "the parameter key grammar";
    let arn = template_arn(&router, DEPENDENCY_VALIDATION_TEMPLATE).await;
    let policy_arn = create_policy(
        &router,
        case,
        "KeyGrammarPolicy",
        &json!({"multiAz": {"rtoInMinutes": 15}}),
    )
    .await;
    let service_arn = create_service(&router, case, "KeyGrammarService", Some(&policy_arn)).await;
    let stored = required_parameters(DEPENDENCY_VALIDATION_TEMPLATE);
    let (status, answered) = create_test(
        &router,
        json!({
            "serviceArn": service_arn,
            "testTemplateArn": arn,
            "parameters": stored,
        }),
    )
    .await;
    let created = test_of(case, status, &answered);
    let test_id = created["testId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no minted testId in {created:?}"))
        .to_string();

    for (row, key) in malformed_keys() {
        let mut parameters = serde_json::Map::new();
        parameters.insert(key.clone(), json!([REGION]));
        let parameters = Value::Object(parameters);

        let (status, body) = create_test(
            &router,
            json!({
                "serviceArn": service_arn,
                "testTemplateArn": arn,
                "parameters": parameters,
            }),
        )
        .await;
        assert_refusal(row, status, &body, 400, "ValidationException", MAP_KEY_MESSAGE);

        let (status, body) = update_test(
            &router,
            json!({
                "serviceArn": service_arn,
                "testId": test_id,
                "parameters": parameters,
            }),
        )
        .await;
        assert_refusal(row, status, &body, 400, "ValidationException", MAP_KEY_MESSAGE);

        let (status, read) = get_test(&router, &service_arn, &test_id).await;
        assert_eq!(
            status, 200,
            "case {row:?}: reading the test back expected HTTP 200, got {status} {read:?}"
        );
        assert_eq!(
            read["test"]["parameters"], stored,
            "case {row:?}: a refused update leaves the stored parameter map untouched, got {:?}",
            read["test"]["parameters"]
        );
    }
}

/// RULE: the key's own syntax is judged BEFORE the template's reading of which parameters it
/// declares, so a key that breaks that syntax is refused as a malformed key even when the
/// template would also have no parameter of that name — while a WELL-FORMED key the template
/// does not declare is still refused as the unknown parameter it is.
#[tokio::test]
async fn a_malformed_key_is_refused_before_the_templates_own_parameter_list() {
    let router = emulator();
    let case = "the key syntax before the template's list";
    let arn = template_arn(&router, DEPENDENCY_VALIDATION_TEMPLATE).await;
    let policy_arn = create_policy(
        &router,
        case,
        "KeyOrderPolicy",
        &json!({"multiAz": {"rtoInMinutes": 15}}),
    )
    .await;
    let service_arn = create_service(&router, case, "KeyOrderService", Some(&policy_arn)).await;

    // (case, the key the request carried, the refusal it earns)
    let rows: Vec<(&str, String, &str)> = vec![
        (
            "a malformed key the template also does not declare",
            "not a parameter".to_string(),
            MAP_KEY_MESSAGE,
        ),
        (
            "a malformed key past the length maximum",
            "k".repeat(PARAMETER_KEY_MAX_LENGTH + 1),
            MAP_KEY_MESSAGE,
        ),
        (
            "a well-formed key the template does not declare",
            "intensity".to_string(),
            "Unknown parameter provided. Valid parameters for this template: dependencies, \
             duration, region.",
        ),
    ];

    for (row, key, message) in rows {
        let mut parameters = serde_json::Map::new();
        parameters.insert(key, json!(["1"]));
        let (status, body) = create_test(
            &router,
            json!({
                "serviceArn": service_arn,
                "testTemplateArn": arn,
                "parameters": Value::Object(parameters),
            }),
        )
        .await;
        assert_refusal(row, status, &body, 400, "ValidationException", message);
    }
}
