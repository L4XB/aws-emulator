// SPDX-License-Identifier: CC0-1.0

//! The bounds a request's values are held to that the MODEL does not state, driven end to
//! end through the real `MultiServiceRouter`.
//!
//! Every constraint the model declares on a request body is already measured before a
//! handler runs — the framework's validating walk measures the ones a member's schema
//! carries, and the layer ahead of the handlers measures the ones a UNION member carries,
//! which that walk cannot see — and all of them are answered with that layer's own code and
//! its one fixed sentence. What neither can measure is a bound the model does not declare at
//! all, and this service has two:
//!
//! * the TEXT a field value writes against a field carries at most
//!   [`MAX_FIELD_VALUE_TEXT_CHARS`] characters, well inside the `@length(max: 4100)` the
//!   model declares on `FieldValueUnion$stringValue`, and a write past it is refused with the
//!   modelled `ValidationException` stating the requirement of the bound it broke — before
//!   anything is stored;
//! * a search's CONTAINMENT term carries at most [`MAX_CONTAINS_FILTER_VALUE_CHARS`]
//!   characters, and a term past it is refused with the service's fixed sentence for that
//!   limit rather than answered with an empty page.
//!
//! Each rule is asserted over a SET of inputs: every operation that writes a field value, at
//! the bound and past it, over the union variants that carry text and the ones that do not;
//! and every search that narrows with a containment term, at each end of the limit and at
//! each place in the filter tree a clause can sit. The rows that break a bound the model DOES
//! declare are here too, so the two answers cannot spread over one another.

use serde_json::{json, Value};
use service_com_amazonaws_connectcases_amazonconnectcases::state::{
    contains_filter_value_too_long, MAX_CONTAINS_FILTER_VALUE_CHARS, MAX_FIELD_VALUE_TEXT_CHARS,
};

use crate::harness::{
    create_case, domain, field_of_type, fields_of_every_type, template, title_value, Emulator,
    BODY_REJECTION_CODE, INVALID_REQUEST_BODY,
};

/// The modelled client-input error, `@httpError(400)`, the handlers state their own refusals
/// under.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The `@length` maximum the model declares on `FieldValueUnion$stringValue`
/// (`smithy_query(query="shape", shape="FieldValueUnion")`) — the ceiling a field value's
/// text is held to at the union member it rides in, which the layer ahead of the handlers
/// measures.
const STRING_VALUE_MAX: usize = 4_100;

/// The whole message a write past the service's own bound on a field value's text is refused
/// with: the requirement half of the clause the framework states for a `@length` maximum,
/// naming neither the member that carried the value nor the value itself.
fn value_too_long() -> String {
    format!("Member must have length less than or equal to {MAX_FIELD_VALUE_TEXT_CHARS}")
}

/// The resources these rules are exercised against: a domain, one field of each modelled
/// type, a template and a case.
struct Fixture {
    domain_id: String,
    template_id: String,
    case_id: String,
    text_field: String,
    user_field: String,
    number_field: String,
}

impl Fixture {
    async fn new(emulator: &Emulator, name: &str) -> Self {
        let domain_id = domain(emulator, name).await;
        let fields = fields_of_every_type(emulator, &domain_id).await;
        let text_field = field_of_type(&fields, "Text");
        let template_id = template(emulator, &domain_id, &format!("{name}-template"), &[]).await;
        let case_id = create_case(emulator, name, &domain_id, &template_id, &text_field).await;
        Self {
            domain_id,
            template_id,
            case_id,
            text_field,
            user_field: field_of_type(&fields, "User"),
            number_field: field_of_type(&fields, "Number"),
        }
    }

    fn cases_path(&self) -> String {
        format!("/domains/{}/cases", self.domain_id)
    }

    fn case_path(&self) -> String {
        format!("/domains/{}/cases/{}", self.domain_id, self.case_id)
    }

    fn related_items_path(&self) -> String {
        format!(
            "/domains/{}/cases/{}/related-items/",
            self.domain_id, self.case_id
        )
    }

    fn search_path(&self) -> String {
        format!("/domains/{}/cases-search", self.domain_id)
    }

    fn related_items_search_path(&self) -> String {
        format!(
            "/domains/{}/cases/{}/related-items-search",
            self.domain_id, self.case_id
        )
    }
}

/// One `fields` entry writing `value` against `field_id`.
fn field(field_id: &str, value: Value) -> Value {
    json!({ "id": field_id, "value": value })
}

/// A custom related item's content writing `value` against `field_id`.
fn custom(field_id: &str, value: Value) -> Value {
    json!({ "custom": { "fields": [field(field_id, value)] } })
}

#[tokio::test]
async fn every_path_that_writes_a_field_value_holds_its_text_to_the_same_bound() {
    let emulator = Emulator::new();
    let fixture = Fixture::new(&emulator, "value-text-bound-domain").await;
    let at_the_bound = "v".repeat(MAX_FIELD_VALUE_TEXT_CHARS);
    let past_the_bound = "v".repeat(MAX_FIELD_VALUE_TEXT_CHARS + 1);
    let user_arn = format!(
        "arn:aws:connect:us-east-1:000000000000:instance/i-1/agent/{}",
        "a".repeat(MAX_FIELD_VALUE_TEXT_CHARS)
    );

    // Each row is one operation that writes a field value, with a value at the bound and a
    // value one character past it, over the union variants that carry text (`stringValue`,
    // `userArnValue`) and one that carries none. `admitted` says which of the two the row is.
    let rows: Vec<(String, &'static str, String, Value, bool)> = vec![
        (
            "CreateCase at the bound".to_string(),
            "POST",
            fixture.cases_path(),
            json!({
                "templateId": fixture.template_id,
                "fields": [title_value("a title"), field(&fixture.text_field, json!({ "stringValue": at_the_bound }))],
            }),
            true,
        ),
        (
            "CreateCase one character past the bound".to_string(),
            "POST",
            fixture.cases_path(),
            json!({
                "templateId": fixture.template_id,
                "fields": [title_value("a title"), field(&fixture.text_field, json!({ "stringValue": past_the_bound }))],
            }),
            false,
        ),
        (
            "UpdateCase at the bound".to_string(),
            "PUT",
            fixture.case_path(),
            json!({ "fields": [field(&fixture.text_field, json!({ "stringValue": at_the_bound }))] }),
            true,
        ),
        (
            "UpdateCase one character past the bound".to_string(),
            "PUT",
            fixture.case_path(),
            json!({ "fields": [field(&fixture.text_field, json!({ "stringValue": past_the_bound }))] }),
            false,
        ),
        (
            "UpdateCase writing a user arn past the bound".to_string(),
            "PUT",
            fixture.case_path(),
            json!({ "fields": [field(&fixture.user_field, json!({ "userArnValue": format!("{user_arn}x") }))] }),
            false,
        ),
        (
            "UpdateCase writing a value that carries no text".to_string(),
            "PUT",
            fixture.case_path(),
            json!({ "fields": [field(&fixture.number_field, json!({ "doubleValue": 42.5 }))] }),
            true,
        ),
        (
            "BatchUpdateCase at the bound".to_string(),
            "PUT",
            "/cases:batchUpdateCase".to_string(),
            json!({
                "domainId": fixture.domain_id,
                "cases": [{ "caseIdentifier": { "caseId": fixture.case_id } }],
                "fields": [{
                    "fieldIdentifier": { "id": fixture.text_field },
                    "value": { "stringValue": at_the_bound },
                }],
            }),
            true,
        ),
        (
            "BatchUpdateCase one character past the bound".to_string(),
            "PUT",
            "/cases:batchUpdateCase".to_string(),
            json!({
                "domainId": fixture.domain_id,
                "cases": [{ "caseIdentifier": { "caseId": fixture.case_id } }],
                "fields": [{
                    "fieldIdentifier": { "id": fixture.text_field },
                    "value": { "stringValue": past_the_bound },
                }],
            }),
            false,
        ),
        (
            "CreateRelatedItem at the bound".to_string(),
            "POST",
            fixture.related_items_path(),
            json!({
                "type": "Custom",
                "content": custom(&fixture.text_field, json!({ "stringValue": at_the_bound })),
            }),
            true,
        ),
        (
            "CreateRelatedItem one character past the bound".to_string(),
            "POST",
            fixture.related_items_path(),
            json!({
                "type": "Custom",
                "content": custom(&fixture.text_field, json!({ "stringValue": past_the_bound })),
            }),
            false,
        ),
    ];

    for (case, method, path, body, admitted) in rows {
        let (status, answered) = emulator.send(method, &path, Some(body)).await;
        if admitted {
            assert_eq!(
                status, 200,
                "case {case:?}: a value at the bound must be written, got {status} {answered:?}"
            );
            continue;
        }
        assert_eq!(
            (
                status,
                answered.get("__type").and_then(Value::as_str),
                answered.get("message").and_then(Value::as_str),
            ),
            (
                400,
                Some(VALIDATION_EXCEPTION),
                Some(value_too_long().as_str())
            ),
            "case {case:?}: expected 400 {VALIDATION_EXCEPTION} stating the bound, got {status} \
             {answered:?}"
        );
    }
}

#[tokio::test]
async fn a_bound_the_model_declares_is_still_answered_by_the_layer_ahead_of_the_handlers() {
    // The two answers must not spread over one another: a value past the `@length` the model
    // declares at the union member it rides in, and every other modelled constraint of the
    // same body, stay the body rejection.
    let emulator = Emulator::new();
    let fixture = Fixture::new(&emulator, "modelled-bound-domain").await;
    let rows: Vec<(&str, Value)> = vec![
        (
            "a field value past the modelled union-member ceiling",
            json!({
                "type": "Custom",
                "content": custom(&fixture.text_field, json!({ "stringValue": "v".repeat(STRING_VALUE_MAX + 1) })),
            }),
        ),
        (
            "a custom field id past its modelled maximum",
            json!({
                "type": "Custom",
                "content": custom(&"i".repeat(501), json!({ "stringValue": "a value" })),
            }),
        ),
        (
            "a custom content carrying no field at all",
            json!({ "type": "Custom", "content": { "custom": { "fields": [] } } }),
        ),
        (
            "a comment body past its modelled maximum",
            json!({
                "type": "Comment",
                "content": { "comment": { "body": "b".repeat(15_001), "contentType": "Text/Plain" } },
            }),
        ),
    ];

    for (case, body) in rows {
        let (status, answered) = emulator
            .send("POST", &fixture.related_items_path(), Some(body))
            .await;
        assert_eq!(
            (
                status,
                answered.get("__type").and_then(Value::as_str),
                answered.get("message").and_then(Value::as_str),
            ),
            (
                400,
                Some(BODY_REJECTION_CODE),
                Some(INVALID_REQUEST_BODY)
            ),
            "case {case:?}: expected the body rejection, got {status} {answered:?}"
        );
    }
}

#[tokio::test]
async fn a_refused_value_writes_nothing() {
    // The bound is measured before anything is resolved or stored, so a refused write leaves
    // the case exactly as it was: the value a later read reports is the one the admitted
    // write stored, and the refused association attached nothing.
    let emulator = Emulator::new();
    let fixture = Fixture::new(&emulator, "value-text-state-domain").await;
    let stored = "the value the case keeps";

    emulator
        .ok(
            "an accepted update",
            "PUT",
            &fixture.case_path(),
            json!({ "fields": [field(&fixture.text_field, json!({ "stringValue": stored }))] }),
        )
        .await;
    let (status, _) = emulator
        .send(
            "PUT",
            &fixture.case_path(),
            Some(json!({
                "fields": [field(
                    &fixture.text_field,
                    json!({ "stringValue": "v".repeat(MAX_FIELD_VALUE_TEXT_CHARS + 1) }),
                )],
            })),
        )
        .await;
    assert_eq!(status, 400, "case \"a refused update\": expected HTTP 400");

    let read = emulator
        .ok(
            "the case after the refused update",
            "POST",
            &fixture.case_path(),
            json!({ "fields": [{ "id": fixture.text_field }] }),
        )
        .await;
    let reported = read
        .get("fields")
        .and_then(Value::as_array)
        .and_then(|fields| fields.first())
        .and_then(|entry| entry.get("value"))
        .cloned()
        .unwrap_or(Value::Null);
    assert_eq!(
        reported,
        json!({ "stringValue": stored }),
        "case \"a refused update\": the case must still hold the value that was written, got \
         {read:?}"
    );

    let (status, _) = emulator
        .send(
            "POST",
            &fixture.related_items_path(),
            Some(json!({
                "type": "Custom",
                "content": custom(
                    &fixture.text_field,
                    json!({ "stringValue": "v".repeat(MAX_FIELD_VALUE_TEXT_CHARS + 1) }),
                ),
            })),
        )
        .await;
    assert_eq!(
        status, 400,
        "case \"a refused association\": expected HTTP 400"
    );
    let found = emulator
        .ok(
            "the items the case holds",
            "POST",
            &fixture.related_items_search_path(),
            json!({}),
        )
        .await;
    assert_eq!(
        found
            .get("relatedItems")
            .and_then(Value::as_array)
            .map(Vec::len),
        Some(0),
        "case \"a refused association\": the case must hold no related item, got {found:?}"
    );
}

/// One row of the filter table: what it is a case of, the filter the search carries, and the
/// `(error code, message)` it must be refused with — `None` for a filter the search answers.
type FilterRow = (String, Value, Option<(&'static str, String)>);

#[tokio::test]
async fn a_containment_term_is_held_to_the_length_a_search_accepts_for_one() {
    let emulator = Emulator::new();
    let fixture = Fixture::new(&emulator, "filter-term-bound-domain").await;

    /// A filter comparing `field_id` with a term of `length` characters under `comparison`.
    fn filter(comparison: &str, field_id: &str, length: usize) -> Value {
        json!({ "field": { comparison: {
            "id": field_id,
            "value": { "stringValue": "q".repeat(length) },
        } } })
    }

    // The rows differ along the comparison the clause names, the length of the term and where
    // in the filter tree the clause sits. A comparison that is not containment is NOT held to
    // this limit — the recorded traffic answers one far longer than it — so only the modelled
    // ceiling applies there.
    let too_long = contains_filter_value_too_long();
    let rows: Vec<FilterRow> = vec![
        (
            "a containment term at the accepted length".to_string(),
            filter(
                "contains",
                &fixture.text_field,
                MAX_CONTAINS_FILTER_VALUE_CHARS,
            ),
            None,
        ),
        (
            "a containment term one character past it".to_string(),
            filter(
                "contains",
                &fixture.text_field,
                MAX_CONTAINS_FILTER_VALUE_CHARS + 1,
            ),
            Some((VALIDATION_EXCEPTION, too_long.clone())),
        ),
        (
            "a containment term nested under not".to_string(),
            json!({ "not": filter("contains", &fixture.text_field, MAX_CONTAINS_FILTER_VALUE_CHARS + 1) }),
            Some((VALIDATION_EXCEPTION, too_long.clone())),
        ),
        (
            "a containment term nested in an andAll clause".to_string(),
            json!({ "andAll": [
                filter("contains", &fixture.text_field, 8),
                filter("contains", &fixture.text_field, MAX_CONTAINS_FILTER_VALUE_CHARS + 1),
            ] }),
            Some((VALIDATION_EXCEPTION, too_long.clone())),
        ),
        (
            "a containment term nested in an orAll clause".to_string(),
            json!({ "orAll": [
                filter("contains", &fixture.text_field, MAX_CONTAINS_FILTER_VALUE_CHARS + 1),
            ] }),
            Some((VALIDATION_EXCEPTION, too_long)),
        ),
        (
            "a containment term past the modelled union-member ceiling".to_string(),
            filter("contains", &fixture.text_field, STRING_VALUE_MAX + 1),
            Some((BODY_REJECTION_CODE, INVALID_REQUEST_BODY.to_string())),
        ),
        (
            "an equalTo term far longer than a containment term may be".to_string(),
            filter("equalTo", &fixture.text_field, 1_000),
            None,
        ),
        (
            "an equalTo term past the modelled union-member ceiling".to_string(),
            filter("equalTo", &fixture.text_field, STRING_VALUE_MAX + 1),
            Some((BODY_REJECTION_CODE, INVALID_REQUEST_BODY.to_string())),
        ),
        (
            "more filter clauses in one list than the model admits".to_string(),
            json!({ "andAll": (0..11)
                .map(|_| filter("equalTo", &fixture.text_field, 4))
                .collect::<Vec<Value>>() }),
            Some((BODY_REJECTION_CODE, INVALID_REQUEST_BODY.to_string())),
        ),
    ];

    for (case, filter, refusal) in rows {
        let (status, answered) = emulator
            .send(
                "POST",
                &fixture.search_path(),
                Some(json!({ "filter": filter })),
            )
            .await;
        match refusal {
            None => assert_eq!(
                status, 200,
                "case {case:?}: expected the search to be answered, got {status} {answered:?}"
            ),
            Some((code, message)) => assert_eq!(
                (
                    status,
                    answered.get("__type").and_then(Value::as_str),
                    answered.get("message").and_then(Value::as_str),
                ),
                (400, Some(code), Some(message.as_str())),
                "case {case:?}: expected 400 {code} stating {message:?}, got {status} \
                 {answered:?}"
            ),
        }
    }
}

#[tokio::test]
async fn the_same_term_limit_holds_for_every_search_of_this_service() {
    // The limit belongs to the comparison, not to one operation: a term too long for a search
    // of cases is too long for a search of the related items of a case, and for a search of
    // every related item of the domain.
    let emulator = Emulator::new();
    let fixture = Fixture::new(&emulator, "related-item-term-bound-domain").await;
    let term = "q".repeat(MAX_CONTAINS_FILTER_VALUE_CHARS + 1);
    let filters = json!([{ "custom": { "fields": { "field": { "contains": {
        "id": fixture.text_field,
        "value": { "stringValue": term },
    } } } } }]);

    for (case, path) in [
        ("SearchRelatedItems", fixture.related_items_search_path()),
        (
            "SearchAllRelatedItems",
            format!("/domains/{}/related-items-search", fixture.domain_id),
        ),
    ] {
        let (status, answered) = emulator
            .send("POST", &path, Some(json!({ "filters": filters })))
            .await;
        assert_eq!(
            (
                status,
                answered.get("__type").and_then(Value::as_str),
                answered.get("message").and_then(Value::as_str),
            ),
            (
                400,
                Some(VALIDATION_EXCEPTION),
                Some(contains_filter_value_too_long().as_str()),
            ),
            "case {case:?}: expected the same refusal a search of cases answers, got {status} \
             {answered:?}"
        );
    }

    // A term the searches accept narrows as it always did, so the limit refuses nothing else.
    let admitted = json!([{ "custom": { "fields": { "field": { "contains": {
        "id": fixture.text_field,
        "value": { "stringValue": "a customer note" },
    } } } } }]);
    let answer = emulator
        .ok(
            "a term the search accepts",
            "POST",
            &fixture.related_items_search_path(),
            json!({ "filters": admitted }),
        )
        .await;
    assert!(
        answer.get("relatedItems").and_then(Value::as_array).is_some(),
        "case \"a term the search accepts\": expected a result set, got {answer:?}"
    );
}
