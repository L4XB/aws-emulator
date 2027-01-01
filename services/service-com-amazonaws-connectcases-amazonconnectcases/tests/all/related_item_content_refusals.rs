// SPDX-License-Identifier: CC0-1.0

//! What a related-item write answers for `content` carrying a value outside a bound the model
//! declares at a union MEMBER, and what a batch reports for an entry naming no case.
//!
//! Two rules, each asserted over a set of inputs rather than over one recorded request:
//!
//! * a request BODY carrying a value outside a bound the model declares at a UNION member is
//!   refused by the layer AHEAD of the handlers, under that layer's own code and its one fixed
//!   sentence — the same answer a body breaking a bound on a STRUCTURE member gets, so which
//!   kind of member carried the value cannot change which layer answers. The rows span both
//!   ends of the bound, both paths that reach the constrained member and both operations that
//!   take a content union.
//! * a batch entry naming a case the domain does not hold is reported in `failedItems` with the
//!   fixed sentence the service states for that class, interpolating nothing. The rows span a
//!   batch that fails whole, one that partly succeeds, and one failing more than one entry.
//!
//! Which related-item TYPES this batch operation serves, and how it names one it does not, is
//! `batch_case_operations.rs`.

use serde_json::{json, Value};

use crate::harness::{
    create_case, domain, field_of_type, fields_of_every_type, template, Emulator,
    BODY_REJECTION_CODE, INVALID_REQUEST_BODY,
};

/// The per-entry error code a batch reports for an identifier naming no case of the domain,
/// read from the service rather than restated here.
const CASE_NOT_FOUND: &str =
    service_com_amazonaws_connectcases_amazonconnectcases::state::BATCH_CASE_NOT_FOUND_CODE;

/// `BatchCreateRelatedItem`'s route: an operation over cases of one domain, whose own URI
/// names no domain.
const BATCH_PATH: &str = "/cases:batchCreateRelatedItem";

/// `BatchCreateRelatedItem` over one case, with `content`.
fn batch_body(domain_id: &str, case_id: &str, content: Value) -> Value {
    json!({
        "domainId": domain_id,
        "cases": [{ "caseIdentifier": { "caseId": case_id } }],
        "content": content,
    })
}

/// A comment, the one content this batch operation serves.
fn comment() -> Value {
    json!({ "comment": { "body": "a batched comment", "contentType": "Text/Plain" } })
}

#[tokio::test]
async fn a_value_outside_a_union_members_declared_bound_is_refused_as_a_body() {
    let emulator = Emulator::new();
    let domain_id = domain(&emulator, "union-bound-domain").await;
    let fields = fields_of_every_type(&emulator, &domain_id).await;
    let text = field_of_type(&fields, "Text");
    let template_id = template(&emulator, &domain_id, "union-bound-template", &[]).await;
    let case_id = create_case(&emulator, "a bounded case", &domain_id, &template_id, &text).await;

    /// A `Custom` content whose one field value is `length` characters long.
    fn custom(field_id: &str, length: usize) -> Value {
        json!({ "custom": { "fields": [
            { "id": field_id, "value": { "stringValue": "v".repeat(length) } }
        ] } })
    }

    /// An `Sla` content whose target values carry one string `length` characters long.
    fn sla(field_id: &str, length: usize) -> Value {
        json!({ "sla": { "slaInputConfiguration": {
            "name": "an sla",
            "type": "CaseField",
            "fieldId": field_id,
            "targetFieldValues": [{ "stringValue": "v".repeat(length) }],
            "targetSlaMinutes": 60,
        } } })
    }

    // `FieldValueUnion$stringValue` is `@length(max 4100)`
    // (`smithy_query(query="shape", shape="FieldValueUnion")`): the rows sit one character
    // over that maximum and far over it, on each path that reaches the member and through
    // each operation that takes a content union. The admitted rows sit at the bound the
    // SERVICE accepts for the text a field value writes, which is the tighter of the two and
    // is answered by the handler rather than by this layer (`request_bound_validation.rs`);
    // an SLA's target values are not written against a field, so they reach the modelled
    // maximum itself.
    let rows: Vec<(String, String, Value, bool)> = vec![
        (
            "batch custom one under the written-value bound".to_string(),
            BATCH_PATH.to_string(),
            batch_body(&domain_id, &case_id, custom(&text, 499)),
            true,
        ),
        (
            "batch custom at the written-value bound".to_string(),
            BATCH_PATH.to_string(),
            batch_body(&domain_id, &case_id, custom(&text, 500)),
            true,
        ),
        (
            "batch custom one over the bound".to_string(),
            BATCH_PATH.to_string(),
            batch_body(&domain_id, &case_id, custom(&text, 4_101)),
            false,
        ),
        (
            "batch sla target values at the bound".to_string(),
            BATCH_PATH.to_string(),
            batch_body(&domain_id, &case_id, sla(&text, 4_100)),
            true,
        ),
        (
            "batch sla target values over the bound".to_string(),
            BATCH_PATH.to_string(),
            batch_body(&domain_id, &case_id, sla(&text, 4_101)),
            false,
        ),
        (
            "single custom at the written-value bound".to_string(),
            format!("/domains/{domain_id}/cases/{case_id}/related-items/"),
            json!({ "type": "Custom", "content": custom(&text, 500) }),
            true,
        ),
        (
            "single custom one over the bound".to_string(),
            format!("/domains/{domain_id}/cases/{case_id}/related-items/"),
            json!({ "type": "Custom", "content": custom(&text, 4_101) }),
            false,
        ),
        (
            "single custom far over the bound".to_string(),
            format!("/domains/{domain_id}/cases/{case_id}/related-items/"),
            json!({ "type": "Custom", "content": custom(&text, 9_000) }),
            false,
        ),
    ];

    for (case, path, body, admitted) in rows {
        let (status, answered) = emulator.send("POST", &path, Some(body)).await;
        let message = answered
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let error_type = answered
            .get("__type")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let rejected_as_a_body =
            message == INVALID_REQUEST_BODY && error_type == BODY_REJECTION_CODE;
        assert_eq!(
            rejected_as_a_body,
            !admitted,
            "case {case:?}: expected the body rejection={}, got {status} {error_type}: \
             {message:?}",
            !admitted
        );
        if !admitted {
            assert_eq!(
                status, 400,
                "case {case:?}: a refused body is HTTP 400, got {status} {answered:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_batch_entry_naming_no_case_of_the_domain_reports_the_fixed_not_found_sentence() {
    let emulator = Emulator::new();
    let domain_id = domain(&emulator, "failed-items-domain").await;
    let fields = fields_of_every_type(&emulator, &domain_id).await;
    let text = field_of_type(&fields, "Text");
    let template_id = template(&emulator, &domain_id, "failed-items-template", &[]).await;
    let case_id = create_case(&emulator, "a real case", &domain_id, &template_id, &text).await;

    /// The fixed text reported for a case the domain does not hold, interpolating nothing: the
    /// entry already carries the identifier that failed in its own `caseIdentifier`.
    const CASE_COULD_NOT_BE_FOUND: &str = "The case could not be found";

    // The rows differ in how many entries fail and whether any succeeds beside them: an entry
    // is processed independently of the others, so the per-entry sentence cannot depend on its
    // neighbours.
    let rows: Vec<(&str, Vec<&str>, Vec<&str>)> = vec![
        (
            "one entry, naming no case",
            vec!["11111111-1111-1111-1111-111111111111"],
            vec!["11111111-1111-1111-1111-111111111111"],
        ),
        (
            "one real case beside one that does not exist",
            vec![&case_id, "22222222-2222-2222-2222-222222222222"],
            vec!["22222222-2222-2222-2222-222222222222"],
        ),
        (
            "two entries, neither naming a case",
            vec![
                "33333333-3333-3333-3333-333333333333",
                "44444444-4444-4444-4444-444444444444",
            ],
            vec![
                "33333333-3333-3333-3333-333333333333",
                "44444444-4444-4444-4444-444444444444",
            ],
        ),
    ];

    for (case, addressed, expected_failures) in rows {
        let cases: Vec<Value> = addressed
            .iter()
            .map(|id| json!({ "caseIdentifier": { "caseId": id } }))
            .collect();
        let answered = emulator
            .ok(
                case,
                "POST",
                BATCH_PATH,
                json!({ "domainId": domain_id, "cases": cases, "content": comment() }),
            )
            .await;
        let failed = answered
            .get("failedItems")
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("case {case:?}: no failedItems list in {answered:?}"));
        assert_eq!(
            failed.len(),
            expected_failures.len(),
            "case {case:?}: expected {} failed entries, got {answered:?}",
            expected_failures.len()
        );
        for (entry, expected_id) in failed.iter().zip(expected_failures) {
            assert_eq!(
                entry.get("errorMessage").and_then(Value::as_str),
                Some(CASE_COULD_NOT_BE_FOUND),
                "case {case:?}: expected {CASE_COULD_NOT_BE_FOUND:?}, got {entry:?}"
            );
            assert_eq!(
                entry.get("errorCode").and_then(Value::as_str),
                Some(CASE_NOT_FOUND),
                "case {case:?}: expected the {CASE_NOT_FOUND} code, got {entry:?}"
            );
            assert_eq!(
                entry
                    .get("caseIdentifier")
                    .and_then(|identifier| identifier.get("caseId"))
                    .and_then(Value::as_str),
                Some(expected_id),
                "case {case:?}: the entry must name the identifier that failed, got {entry:?}"
            );
        }
    }
}
