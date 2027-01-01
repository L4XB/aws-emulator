// SPDX-License-Identifier: CC0-1.0

//! What a request that NAMES a field of the domain is answered, driven end to end through the
//! real `MultiServiceRouter`.
//!
//! Three rules, each asserted over a SET of inputs rather than over one recorded request:
//!
//! * every field identifier a request configures a resource with has to resolve to a field
//!   the domain holds, and one that does not is refused with the modelled
//!   `ValidationException` (400) naming the ids that did not resolve — the domain's own event
//!   configuration is held to that rule exactly as a layout's content is, and the
//!   configuration is not stored;
//! * a layout PLACES each field it references, so a field id appearing more than once across
//!   the content of one layout is refused naming the ids that repeat, and nothing is
//!   persisted — so the layouts a later listing enumerates are exactly the ones a create
//!   accepted;
//! * a batch write whose value is not a valid value OF THE FIELD it writes does not fail the
//!   call: it returns 200, the addressed cases are reported in `failedCases` under the
//!   per-entry validation code with the sentence naming the field, and no case is updated.

use serde_json::{json, Value};

use crate::harness::{
    create_case, domain, field_of_type, fields_of_every_type, string_at, template, Emulator,
};

/// The modelled client-input error, `@httpError(400)`.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The per-entry error code a batch reports for an entry refused because of what the request
/// asked to write, read from the service rather than restated here.
const BATCH_VALIDATION_ERROR: &str =
    service_com_amazonaws_connectcases_amazonconnectcases::state::BATCH_VALIDATION_ERROR_CODE;

/// The system field a case's customer reference is written for.
const CUSTOMER_FIELD: &str =
    service_com_amazonaws_connectcases_amazonconnectcases::state::CASE_CUSTOMER_FIELD_ID;

/// A full Customer Profiles profile ARN, the form a `customer_id` value takes.
const CUSTOMER_ARN: &str = "arn:aws:profile:us-east-1:000000000000:domains/d-1/profiles/p-1";

/// The `BatchUpdateCase` route (`PUT /cases:batchUpdateCase`).
const BATCH_UPDATE_PATH: &str = "/cases:batchUpdateCase";

/// An id of the minted form that names no field of any domain in this suite.
const UNHELD_FIELD_ID: &str = "11111111-2222-4333-8444-555555555555";

/// The case-event configuration route of one domain.
fn event_configuration_path(domain_id: &str) -> String {
    format!("/domains/{domain_id}/case-event-configuration")
}

/// A `basic` layout content placing `fields` in `topPanel` and `more` in `moreInfo`.
fn layout_content(fields: &[&str], more: &[&str]) -> Value {
    let items = |ids: &[&str]| -> Vec<Value> { ids.iter().map(|id| json!({ "id": id })).collect() };
    json!({ "basic": {
        "topPanel": { "sections": [{ "fieldGroup": { "fields": items(fields) } }] },
        "moreInfo": { "sections": [{ "fieldGroup": { "fields": items(more) } }] },
    } })
}

#[tokio::test]
async fn a_case_event_configuration_names_only_fields_the_domain_holds() {
    let emulator = Emulator::new();
    let domain_id = domain(&emulator, "event-field-reference-domain").await;
    let fields = fields_of_every_type(&emulator, &domain_id).await;
    let created = field_of_type(&fields, "Text");

    // The rows span the forms the selection can take: a reserved system field the domain is
    // provisioned with, a field the domain created, several of them together, an id that
    // resolves to nothing, and one that resolves beside ids that do.
    let rows: Vec<(String, Vec<String>, Option<Vec<String>>)> = vec![
        ("a reserved system field".to_string(), vec!["title".to_string()], None),
        ("a created field".to_string(), vec![created.clone()], None),
        (
            "several fields the domain holds".to_string(),
            vec!["title".to_string(), CUSTOMER_FIELD.to_string(), created.clone()],
            None,
        ),
        (
            "one id that resolves to nothing".to_string(),
            vec![UNHELD_FIELD_ID.to_string()],
            Some(vec![UNHELD_FIELD_ID.to_string()]),
        ),
        (
            "an unresolvable id beside ones that resolve".to_string(),
            vec![created.clone(), UNHELD_FIELD_ID.to_string()],
            Some(vec![UNHELD_FIELD_ID.to_string()]),
        ),
        (
            "a deleted-looking id of another form".to_string(),
            vec!["c".repeat(300)],
            Some(vec!["c".repeat(300)]),
        ),
    ];

    for (case, selected, unresolved) in rows {
        let body = json!({
            "eventBridge": {
                "enabled": true,
                "includedData": { "caseData": { "fields": selected
                    .iter()
                    .map(|id| json!({ "id": id }))
                    .collect::<Vec<Value>>() } },
            }
        });
        let (status, answered) = emulator
            .send("PUT", &event_configuration_path(&domain_id), Some(body))
            .await;
        match unresolved {
            None => assert_eq!(
                status, 200,
                "case {case:?}: a selection of fields the domain holds must be stored, got \
                 {status} {answered:?}"
            ),
            Some(unresolved) => {
                let expected = format!(
                    "The following field IDs provided in CaseEventFieldIds do not exist: {}",
                    unresolved.join(", ")
                );
                assert_eq!(
                    (
                        status,
                        answered.get("__type").and_then(Value::as_str),
                        answered.get("message").and_then(Value::as_str),
                    ),
                    (400, Some(VALIDATION_EXCEPTION), Some(expected.as_str())),
                    "case {case:?}: expected 400 {VALIDATION_EXCEPTION} naming the ids that do \
                     not exist, got {status} {answered:?}"
                );
            }
        }
    }

    // The refused writes stored nothing: the configuration the domain holds is the last one
    // it accepted.
    let read = emulator
        .ok(
            "the configuration after the refused writes",
            "POST",
            &event_configuration_path(&domain_id),
            json!({}),
        )
        .await;
    assert_eq!(
        read.get("eventBridge"),
        Some(&json!({
            "enabled": true,
            "includedData": { "caseData": { "fields": [
                { "id": "title" },
                { "id": CUSTOMER_FIELD },
                { "id": created },
            ] } }
        })),
        "case \"the configuration after the refused writes\": expected the last accepted \
         configuration, got {read:?}"
    );
}

#[tokio::test]
async fn a_layout_places_each_field_it_references_exactly_once() {
    let emulator = Emulator::new();
    let domain_id = domain(&emulator, "layout-duplicate-field-domain").await;
    let fields = fields_of_every_type(&emulator, &domain_id).await;
    let first = field_of_type(&fields, "Text");
    let second = field_of_type(&fields, "Number");

    // The rows differ in WHERE the repeat sits: twice in one field group, twice across the
    // two panels, three times, and the accepted shapes beside them — each field placed once,
    // and a layout that places none.
    let rows: Vec<(String, Value, Option<Vec<String>>)> = vec![
        (
            "each field placed once".to_string(),
            layout_content(&[&first], &[&second]),
            None,
        ),
        (
            "a layout placing no field at all".to_string(),
            layout_content(&[], &[]),
            None,
        ),
        (
            "one field placed twice in one group".to_string(),
            layout_content(&[&first, &first], &[]),
            Some(vec![first.clone()]),
        ),
        (
            "one field placed in both panels".to_string(),
            layout_content(&[&first], &[&first]),
            Some(vec![first.clone()]),
        ),
        (
            "two fields each placed twice".to_string(),
            layout_content(&[&first, &second], &[&first, &second]),
            Some(vec![first.clone(), second.clone()]),
        ),
        (
            "a system field placed twice".to_string(),
            layout_content(&["summary", "summary"], &[]),
            Some(vec!["summary".to_string()]),
        ),
    ];

    let mut accepted: Vec<String> = Vec::new();
    for (index, (case, content, duplicates)) in rows.into_iter().enumerate() {
        let name = format!("layout-{index}");
        let body = json!({ "name": name, "content": content });
        let (status, answered) = emulator
            .send("POST", &format!("/domains/{domain_id}/layouts"), Some(body))
            .await;
        match duplicates {
            None => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: a layout placing each field once must be created, got \
                     {status} {answered:?}"
                );
                accepted.push(string_at(&answered, "layoutId", &case));
            }
            Some(duplicates) => {
                let expected = format!(
                    "The following field IDs were provided more than once in content: {}",
                    duplicates.join(", ")
                );
                assert_eq!(
                    (
                        status,
                        answered.get("__type").and_then(Value::as_str),
                        answered.get("message").and_then(Value::as_str),
                    ),
                    (400, Some(VALIDATION_EXCEPTION), Some(expected.as_str())),
                    "case {case:?}: expected 400 {VALIDATION_EXCEPTION} naming the repeated \
                     ids, got {status} {answered:?}"
                );
            }
        }
    }

    // Nothing persisted for a refused create, so the listing enumerates exactly the layouts
    // the domain holds — the ones a create accepted.
    let listed = emulator
        .ok(
            "the layouts of the domain",
            "POST",
            &format!("/domains/{domain_id}/layouts-list"),
            json!({}),
        )
        .await;
    let ids: Vec<String> = listed
        .get("layouts")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("ListLayouts reported no layouts: {listed:?}"))
        .iter()
        .filter_map(|entry| entry.get("layoutId").and_then(Value::as_str))
        .map(str::to_string)
        .collect();
    assert_eq!(
        ids, accepted,
        "case \"the layouts of the domain\": the enumeration must hold exactly the accepted \
         layouts, got {listed:?}"
    );

    // An update is held to the same rule, and a refused update leaves the layout as it was.
    let layout_id = accepted
        .first()
        .unwrap_or_else(|| panic!("no layout was accepted"));
    let (status, answered) = emulator
        .send(
            "PUT",
            &format!("/domains/{domain_id}/layouts/{layout_id}"),
            Some(json!({ "content": layout_content(&[&first, &first], &[]) })),
        )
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
            Some(
                format!("The following field IDs were provided more than once in content: {first}")
                    .as_str()
            )
        ),
        "case \"an update placing one field twice\": expected the same refusal the create \
         answers, got {status} {answered:?}"
    );
}

#[tokio::test]
async fn a_batch_entry_whose_value_the_field_does_not_accept_is_reported_as_failed() {
    let emulator = Emulator::new();
    let domain_id = domain(&emulator, "batch-value-validity-domain").await;
    let fields = fields_of_every_type(&emulator, &domain_id).await;
    let text_field = field_of_type(&fields, "Text");
    let template_id = template(&emulator, &domain_id, "batch-value-template", &[]).await;
    let first = create_case(
        &emulator,
        "the first case",
        &domain_id,
        &template_id,
        &text_field,
    )
    .await;
    let second = create_case(
        &emulator,
        "the second case",
        &domain_id,
        &template_id,
        &text_field,
    )
    .await;

    /// The `customerId` of a batch update, written as the top-level parameter. `fields` is a
    /// required member that "can be an empty list when you provide the top-level title,
    /// status, or customerId parameters", which is what this request does.
    fn batch(domain_id: &str, cases: &[&String], customer_id: &str) -> Value {
        json!({
            "domainId": domain_id,
            "cases": cases
                .iter()
                .map(|case_id| json!({ "caseIdentifier": { "caseId": case_id } }))
                .collect::<Vec<Value>>(),
            "fields": [],
            "customerId": customer_id,
        })
    }

    /// The sentence a rejected value is reported with, naming the field it was written for.
    fn invalid_value(field_id: &str) -> String {
        format!("Invalid value for field: {field_id}.")
    }

    // The rows differ along the form of the customer reference and how many cases the request
    // addresses: a full profile ARN is written, and a value that is not one fails the entries
    // it was sent for whatever else the request carries.
    let rows: Vec<(&str, Vec<&String>, String, bool)> = vec![
        (
            "a full profile arn, one case",
            vec![&first],
            CUSTOMER_ARN.to_string(),
            true,
        ),
        (
            "a full profile arn, two cases",
            vec![&first, &second],
            CUSTOMER_ARN.to_string(),
            true,
        ),
        (
            "an identifier that is not an arn at all",
            vec![&first],
            "not-a-profile".to_string(),
            false,
        ),
        (
            "an arn of another service",
            vec![&first],
            "arn:aws:connect:us-east-1:000000000000:instance/i-1/agent/a-1".to_string(),
            false,
        ),
        (
            "a profile arn naming no profile",
            vec![&first],
            "arn:aws:profile:us-east-1:000000000000:domains/d-1".to_string(),
            false,
        ),
        (
            "an invalid identifier over two cases",
            vec![&first, &second],
            "still-not-a-profile".to_string(),
            false,
        ),
    ];

    for (case, addressed, customer_id, admitted) in rows {
        let answered = emulator
            .ok(
                case,
                "PUT",
                BATCH_UPDATE_PATH,
                batch(&domain_id, &addressed, &customer_id),
            )
            .await;
        let successful = answered
            .get("successfulCases")
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("case {case:?}: no successfulCases list in {answered:?}"));
        let failed = answered
            .get("failedCases")
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("case {case:?}: no failedCases list in {answered:?}"));
        if admitted {
            assert_eq!(
                (successful.len(), failed.len()),
                (addressed.len(), 0),
                "case {case:?}: every addressed case must be updated, got {answered:?}"
            );
            continue;
        }
        assert_eq!(
            (successful.len(), failed.len()),
            (0, addressed.len()),
            "case {case:?}: no case may be updated and every entry must be reported as \
             failed, got {answered:?}"
        );
        for (entry, case_id) in failed.iter().zip(&addressed) {
            assert_eq!(
                (
                    entry.get("errorCode").and_then(Value::as_str),
                    entry.get("errorMessage").and_then(Value::as_str),
                    entry
                        .get("caseIdentifier")
                        .and_then(|identifier| identifier.get("caseId"))
                        .and_then(Value::as_str),
                ),
                (
                    Some(BATCH_VALIDATION_ERROR),
                    Some(invalid_value(CUSTOMER_FIELD).as_str()),
                    Some(case_id.as_str()),
                ),
                "case {case:?}: expected the per-entry validation failure naming the field, \
                 got {entry:?}"
            );
        }
    }

    // The case holds the value the accepted write stored, and nothing the refused ones sent.
    let read = emulator
        .ok(
            "the case after the refused batches",
            "POST",
            &format!("/domains/{domain_id}/cases/{first}"),
            json!({ "fields": [{ "id": CUSTOMER_FIELD }] }),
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
        json!({ "stringValue": CUSTOMER_ARN }),
        "case \"the case after the refused batches\": expected the profile ARN the accepted \
         write stored, got {read:?}"
    );
}
