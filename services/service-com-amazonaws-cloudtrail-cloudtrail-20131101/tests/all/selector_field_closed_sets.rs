// SPDX-License-Identifier: CC0-1.0

//! The CLOSED sets an advanced-selector field is held to: the operators a field admits,
//! and the values it admits.
//!
//! Some `AdvancedFieldSelector` fields are not free-form. The model's own doc for
//! `AdvancedFieldSelector$Equals` names the fields that operator is "the only valid
//! operator" for, and the `AdvancedFieldSelector` page of the CloudTrail API Reference the
//! model's `AdvancedFieldSelector$Field` doc refers to closes two sets further: the
//! `errorCode` field of a network-activity selector carries conditions under `Equals`
//! alone and names only an error code network activity events report, and `resources.type`
//! names only a resource type data events are logged for.
//!
//! A condition outside either set is refused with `InvalidEventSelectorsException`
//! (HTTP 400) and the fixed sentence CloudTrail words that class in, over every operation
//! that stores an advanced selector set, and such a refusal applies NOTHING: the set the
//! resource already carried is the set every later read reports. A condition INSIDE both
//! sets is stored and read back verbatim.
//!
//! The expected sentences are written out here rather than read from the service, so the
//! wording is asserted against CloudTrail's refusals instead of against itself. The
//! sibling `advanced_event_selector_rules` suite covers the other rules a selector set is
//! held to.

use serde_json::{json, Map, Value};

use service_com_amazonaws_cloudtrail_cloudtrail_20131101::state::advanced_event_selectors::{
    ADVANCED_DATA_RESOURCE_TYPES, DATA_EVENT_CATEGORY, MANAGEMENT_EVENT_CATEGORY,
    NETWORK_ACTIVITY_ERROR_CODES, NETWORK_ACTIVITY_EVENT_CATEGORY,
};

use crate::emulator::Emulator;

/// The status CloudTrail answers its client errors with.
const CLIENT_ERROR_STATUS: u16 = 400;

/// The error the model declares for a selector set the service will not install
/// (`smithy_query(query="operation", operation="PutEventSelectors")`).
const INVALID_EVENT_SELECTORS: &str = "InvalidEventSelectorsException";

/// The field every advanced event selector states its category on.
const CATEGORY_FIELD: &str = "eventCategory";

/// The field a network-activity selector names the error code of the events it selects.
const ERROR_CODE_FIELD: &str = "errorCode";

/// How CloudTrail words a condition value outside the closed set its field admits: fixed
/// text naming the FIELD whose value set was broken, and nothing the request carried.
fn value_not_valid(field: &str) -> String {
    format!("The {field} field value is not valid.")
}

/// How CloudTrail words a condition stated under an operator its field does not admit:
/// fixed text naming the field and the operators it does admit.
fn only_operators(field: &str, operators: &[&str]) -> String {
    format!(
        "Only the following operators are valid with the {field} field: [{}].",
        operators.join(", ")
    )
}

/// A field selector on `field` under `Equals` of `values`.
fn equals(field: &str, values: &[&str]) -> Value {
    json!({"Field": field, "Equals": values})
}

/// A field selector on `field` under `operator` of `values`.
fn under(field: &str, operator: &str, values: &[&str]) -> Value {
    let mut field_selector = Map::new();
    field_selector.insert("Field".to_string(), json!(field));
    field_selector.insert(operator.to_string(), json!(values));
    Value::Object(field_selector)
}

/// One named selector over `field_selectors`.
fn selector(name: &str, field_selectors: Vec<Value>) -> Value {
    json!([{"Name": name, "FieldSelectors": field_selectors}])
}

/// A network-activity selector carrying `extra` beside the fields such a selector always
/// states: its category, the source whose calls it selects and the endpoint they reach.
fn network_activity(name: &str, extra: Vec<Value>) -> Value {
    let mut field_selectors = vec![
        equals(CATEGORY_FIELD, &[NETWORK_ACTIVITY_EVENT_CATEGORY]),
        equals("eventSource", &["s3.amazonaws.com"]),
        equals("vpcEndpointId", &["vpce-00000000000000001"]),
    ];
    field_selectors.extend(extra);
    selector(name, field_selectors)
}

/// The selector set every case starts from, applied through the API.
fn baseline_selectors() -> Value {
    selector(
        "management-events",
        vec![
            equals(CATEGORY_FIELD, &[MANAGEMENT_EVENT_CATEGORY]),
            equals("readOnly", &["false"]),
        ],
    )
}

/// A trail named `trail` carrying [`baseline_selectors`], applied through the API so what
/// a later read reports is what the service stored.
async fn trail_with_baseline(emulator: &Emulator, trail: &str) {
    emulator
        .call(
            "CreateTrail",
            &json!({"Name": trail, "S3BucketName": format!("{trail}-bucket")}),
        )
        .await
        .expect_ok("CreateTrail");
    let applied = emulator
        .call(
            "PutEventSelectors",
            &json!({"TrailName": trail, "AdvancedEventSelectors": baseline_selectors()}),
        )
        .await;
    assert_eq!(
        applied
            .expect_ok("PutEventSelectors: the baseline")
            .get("AdvancedEventSelectors"),
        Some(&baseline_selectors()),
        "case the baseline: expected the applied set echoed back, got {:?}",
        applied.body
    );
}

/// The advanced selectors `GetEventSelectors` reports for `trail`.
async fn read_selectors(emulator: &Emulator, trail: &str, case: &str) -> Value {
    let reply = emulator
        .call("GetEventSelectors", &json!({"TrailName": trail}))
        .await;
    reply
        .expect_ok(&format!("GetEventSelectors after {case}"))
        .get("AdvancedEventSelectors")
        .cloned()
        .unwrap_or(Value::Null)
}

/// RULE: a field whose operator set is closed carries its conditions under those operators
/// and no others; anything else is refused with `InvalidEventSelectorsException` (HTTP 400)
/// and the sentence naming the operators the field admits, and the trail keeps the set it
/// already carried.
///
/// The rows differ along the FIELD whose operator set is closed, the operator the
/// condition is stated under (each of the five the model carries beside `Equals`), the
/// number of values that operator carries, and whether `Equals` is stated beside it.
#[tokio::test]
async fn a_condition_under_an_operator_its_field_does_not_admit_is_refused() {
    let emulator = Emulator::new();
    let trail = "closed-operator-sets";
    trail_with_baseline(&emulator, trail).await;
    // The one error code the field admits, so a row breaks the OPERATOR rule alone.
    let admitted_code = NETWORK_ACTIVITY_ERROR_CODES[0];

    // (case, the AdvancedEventSelectors the request carries, the field the refusal names)
    let mut rows: Vec<(String, Value, String)> = Vec::new();
    // The five operators the model carries beside `Equals`, each one a row on the
    // network-activity error code.
    for operator in [
        "NotEquals",
        "StartsWith",
        "EndsWith",
        "NotStartsWith",
        "NotEndsWith",
    ] {
        rows.push((
            format!("the error code under {operator}"),
            network_activity(
                "error-code-operator",
                vec![under(ERROR_CODE_FIELD, operator, &[admitted_code])],
            ),
            ERROR_CODE_FIELD.to_string(),
        ));
    }
    rows.extend([
        (
            "the error code under Equals and NotEquals at once".to_string(),
            network_activity(
                "error-code-both-operators",
                vec![json!({
                    "Field": ERROR_CODE_FIELD,
                    "Equals": [admitted_code],
                    "NotEquals": [admitted_code],
                })],
            ),
            ERROR_CODE_FIELD.to_string(),
        ),
        (
            "the error code negated over two values".to_string(),
            network_activity(
                "error-code-two-negated",
                vec![under(
                    ERROR_CODE_FIELD,
                    "NotEquals",
                    &[admitted_code, "AccessDenied"],
                )],
            ),
            ERROR_CODE_FIELD.to_string(),
        ),
        (
            "the read-only field negated".to_string(),
            selector(
                "read-only-negated",
                vec![
                    equals(CATEGORY_FIELD, &[MANAGEMENT_EVENT_CATEGORY]),
                    under("readOnly", "NotEquals", &["true"]),
                ],
            ),
            "readOnly".to_string(),
        ),
        (
            "the category field under a prefix match".to_string(),
            selector(
                "category-prefix",
                vec![under(CATEGORY_FIELD, "StartsWith", &["Manage"])],
            ),
            CATEGORY_FIELD.to_string(),
        ),
        (
            "the resource-type field negated".to_string(),
            selector(
                "resource-type-negated",
                vec![
                    equals(CATEGORY_FIELD, &[DATA_EVENT_CATEGORY]),
                    under("resources.type", "NotEquals", &[ADVANCED_DATA_RESOURCE_TYPES[0]]),
                ],
            ),
            "resources.type".to_string(),
        ),
    ]);

    for (case, selectors, field) in rows {
        let reply = emulator
            .call(
                "PutEventSelectors",
                &json!({"TrailName": trail, "AdvancedEventSelectors": selectors}),
            )
            .await;
        reply.expect_error(&case, CLIENT_ERROR_STATUS, INVALID_EVENT_SELECTORS);
        let expected = only_operators(&field, &["Equals"]);
        assert_eq!(
            reply.message(),
            expected,
            "case {case:?}: expected the fixed sentence {expected:?}, got {:?}",
            reply.body
        );

        let read = read_selectors(&emulator, trail, &case).await;
        assert_eq!(
            read,
            baseline_selectors(),
            "case {case:?}: a refused request must leave the applied selectors untouched, \
             got {read:?}"
        );
    }
}

/// RULE: a field whose value set is closed names only a value of that set; a value outside
/// it is refused with `InvalidEventSelectorsException` (HTTP 400) and the sentence naming
/// the field whose value set was broken, and the trail keeps the set it already carried.
///
/// The rows differ along the FORM of the value outside the set: another service error
/// code, the admitted code in another case, the admitted code with surrounding text, an
/// empty value, and an admitted value carrying an outside one beside it.
#[tokio::test]
async fn an_error_code_outside_the_published_set_is_refused() {
    let emulator = Emulator::new();
    let trail = "closed-value-sets";
    trail_with_baseline(&emulator, trail).await;
    let admitted_code = NETWORK_ACTIVITY_ERROR_CODES[0];
    // The admitted code written in another case, and with text around it: a different
    // value either way, since the published set is matched exactly.
    let mis_cased = admitted_code.to_lowercase();
    let suffixed = format!("{admitted_code}Error");

    // (case, the error-code values the selector carries)
    let rows: Vec<(String, Vec<&str>)> = vec![
        (
            "an error code another service answers with".to_string(),
            vec!["AccessDenied"],
        ),
        (
            "an error code of no service at all".to_string(),
            vec!["Sim2RealDenied"],
        ),
        (
            "the admitted code in another case".to_string(),
            vec![mis_cased.as_str()],
        ),
        (
            "the admitted code with text appended".to_string(),
            vec![suffixed.as_str()],
        ),
        (
            "an error code of nothing but blanks".to_string(),
            vec![" "],
        ),
        (
            "the admitted code beside one outside the set".to_string(),
            vec![admitted_code, "AccessDenied"],
        ),
    ];

    for (case, values) in rows {
        let selectors =
            network_activity("error-code-value", vec![equals(ERROR_CODE_FIELD, &values)]);
        let reply = emulator
            .call(
                "PutEventSelectors",
                &json!({"TrailName": trail, "AdvancedEventSelectors": selectors}),
            )
            .await;
        reply.expect_error(&case, CLIENT_ERROR_STATUS, INVALID_EVENT_SELECTORS);
        let expected = value_not_valid(ERROR_CODE_FIELD);
        assert_eq!(
            reply.message(),
            expected,
            "case {case:?}: expected the fixed sentence {expected:?}, got {:?}",
            reply.body
        );

        let read = read_selectors(&emulator, trail, &case).await;
        assert_eq!(
            read,
            baseline_selectors(),
            "case {case:?}: a refused request must leave the applied selectors untouched, \
             got {read:?}"
        );
    }
}

/// RULE: a condition INSIDE both closed sets is stored and read back verbatim — every
/// error code the published set carries, under the operator the field admits.
#[tokio::test]
async fn an_error_code_the_published_set_carries_is_applied_and_read_back() {
    let emulator = Emulator::new();
    let trail = "closed-sets-accepted";
    trail_with_baseline(&emulator, trail).await;

    // (case, the AdvancedEventSelectors the request carries) — one row per published
    // error code, so no entry of the set is left untested.
    let mut rows: Vec<(String, Value)> = NETWORK_ACTIVITY_ERROR_CODES
        .iter()
        .map(|code| {
            (
                format!("the error code {code} under Equals"),
                network_activity("error-code", vec![equals(ERROR_CODE_FIELD, &[code])]),
            )
        })
        .collect();
    rows.push((
        "a network-activity selector naming no error code at all".to_string(),
        network_activity(
            "no-error-code",
            vec![json!({"Field": "eventName", "StartsWith": ["Get"]})],
        ),
    ));

    for (case, selectors) in rows {
        let reply = emulator
            .call(
                "PutEventSelectors",
                &json!({"TrailName": trail, "AdvancedEventSelectors": selectors}),
            )
            .await;
        assert_eq!(
            reply.expect_ok(&case).get("AdvancedEventSelectors"),
            Some(&selectors),
            "case {case:?}: expected the set stored as given, got {:?}",
            reply.body
        );

        let read = read_selectors(&emulator, trail, &case).await;
        assert_eq!(
            read,
            selectors,
            "case {case:?}: expected the applied set read back verbatim, got {read:?}"
        );
    }
}

/// RULE: the same closed sets hold over an EVENT DATA STORE's selectors, since they are
/// the one `AdvancedEventSelectors` shape — a create outside them stores nothing, and a
/// create inside them is read back verbatim.
#[tokio::test]
async fn an_event_data_store_is_held_to_the_same_closed_sets() {
    let emulator = Emulator::new();
    let admitted_code = NETWORK_ACTIVITY_ERROR_CODES[0];

    // (case, the selector set, the message the refusal carries)
    let rows: Vec<(String, Value, String)> = vec![
        (
            "a store naming an error code outside the set".to_string(),
            network_activity(
                "store-error-code-value",
                vec![equals(ERROR_CODE_FIELD, &["AccessDenied"])],
            ),
            value_not_valid(ERROR_CODE_FIELD),
        ),
        (
            "a store negating the error code".to_string(),
            network_activity(
                "store-error-code-operator",
                vec![under(ERROR_CODE_FIELD, "NotEquals", &[admitted_code])],
            ),
            only_operators(ERROR_CODE_FIELD, &["Equals"]),
        ),
    ];

    for (index, (case, selectors, message)) in rows.into_iter().enumerate() {
        let created = emulator
            .call(
                "CreateEventDataStore",
                &json!({
                    "Name": format!("lake-closed-sets-{index}"),
                    "AdvancedEventSelectors": selectors,
                }),
            )
            .await;
        created.expect_error(&case, CLIENT_ERROR_STATUS, INVALID_EVENT_SELECTORS);
        assert_eq!(
            created.message(),
            message,
            "case {case:?} on CreateEventDataStore: expected {message:?}, got {:?}",
            created.body
        );
    }

    // A set INSIDE both closed sets still applies, so the rows above refuse the rule and
    // not the operation.
    let admitted = network_activity(
        "store-error-code",
        vec![equals(ERROR_CODE_FIELD, &[admitted_code])],
    );
    let created = emulator
        .call(
            "CreateEventDataStore",
            &json!({"Name": "lake-closed-sets-admitted", "AdvancedEventSelectors": admitted}),
        )
        .await;
    let case = "a store naming the admitted error code";
    let body = created.expect_ok(case).clone();
    assert_eq!(
        body.get("AdvancedEventSelectors"),
        Some(&admitted),
        "case {case:?}: expected the set stored as given, got {body:?}"
    );
    let identifier = body
        .get("EventDataStoreArn")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let read = emulator
        .call("GetEventDataStore", &json!({"EventDataStore": identifier}))
        .await;
    assert_eq!(
        read.expect_ok(case).get("AdvancedEventSelectors"),
        Some(&admitted),
        "case {case:?}: expected the created set read back verbatim, got {:?}",
        read.body
    );
}
