// SPDX-License-Identifier: CC0-1.0

//! End-to-end restJson1 tests for REMOVING a related item from the case it is associated with,
//! driven through the real `MultiServiceRouter` so every assertion goes over the wire the SDK
//! speaks.
//!
//! The rule under test: `DeleteRelatedItem` removes the one item its three identifiers address
//! from the case that holds it, answering an empty success; the item stops being reported by
//! that case's related-item search, every other item of the case stays where it is, the removal
//! is recorded in the case's audit history as an event of the related-item kind naming the type
//! of the item it was about, and a delete whose domain, case or item the service does not hold
//! is the modelled `ResourceNotFoundException` with nothing removed.
//!
//! The table below is the class, not one recorded call: its rows differ in the TYPE of item
//! removed and the shape of its content, which item of the case is removed (the first, the
//! last, the only one), and how many items the case held before.

use serde_json::{json, Value};

// The request plumbing and the lifecycle helpers live in `tests/all/harness.rs`, shared with
// this crate's other suites.
use crate::harness::{
    create_case, domain, field_of_type, fields_of_every_type, refused_as, string_at, template,
    Emulator, Refusal,
};

/// An Amazon Connect contact ARN and attached-file ARN: the external identifiers a `Contact`
/// and a `File` item link to, which belong to another service.
const CONTACT_ARN: &str = "arn:aws:connect:us-east-1:000000000000:instance/i-1/contact/c-1";
const FILE_ARN: &str = "arn:aws:connect:us-east-1:000000000000:instance/i-1/file/f-1";

/// The `AuditEventType` the removal of a related item records, from the model's own
/// enumeration (`smithy_query(query="shape",shape="AuditEventType")`).
const RELATED_ITEM_DELETED: &str = "RelatedItem.Deleted";

/// The service's generic not-found sentence, which a refusal that reports the resource through
/// its own `resourceId`/`resourceType` members carries — the wording
/// `not_found_refusal_wording.rs` pins for this service.
const RESOURCE_NOT_FOUND_SENTENCE: &str = "Requested resource not found.";

/// The sentence a call that ADDRESSES a case by its path label answers for a case the domain
/// does not hold.
fn addressed_case_sentence(case_id: &str) -> String {
    format!("A case with id '{case_id}' could not be found.")
}

/// The `CreateRelatedItem` path of one case.
fn related_items_path(domain_id: &str, case_id: &str) -> String {
    format!("/domains/{domain_id}/cases/{case_id}/related-items/")
}

/// The `DeleteRelatedItem` path of one item.
fn related_item_path(domain_id: &str, case_id: &str, related_item_id: &str) -> String {
    format!("/domains/{domain_id}/cases/{case_id}/related-items/{related_item_id}")
}

/// The audit-history path of one case.
fn history_path(domain_id: &str, case_id: &str) -> String {
    format!("/domains/{domain_id}/cases/{case_id}/audit-history")
}

/// One item a case is seeded with: its declared type and the content of that type.
struct Seeded {
    item_type: &'static str,
    content: Value,
}

/// The items one row seeds its case with, in the order they are associated.
fn seeded(text_field: &str) -> Vec<Seeded> {
    vec![
        Seeded {
            item_type: "Comment",
            content: json!({
                "comment": { "body": "called the customer back", "contentType": "Text/Plain" },
            }),
        },
        Seeded {
            item_type: "Contact",
            content: json!({ "contact": { "contactArn": CONTACT_ARN } }),
        },
        Seeded {
            item_type: "File",
            content: json!({ "file": { "fileArn": FILE_ARN } }),
        },
        Seeded {
            item_type: "Custom",
            content: json!({
                "custom": {
                    "fields": [
                        { "id": text_field, "value": { "stringValue": "order-4711" } },
                    ],
                },
            }),
        },
    ]
}

/// One row of the removal table: which of the seeded items is removed, and how many the case
/// holds before it is.
struct Row {
    case: &'static str,
    /// How many of [`seeded`]'s items the case is given, in order.
    seeded_count: usize,
    /// Which of them is removed, as its index in that order.
    removed_index: usize,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the only item of a case",
            seeded_count: 1,
            removed_index: 0,
        },
        Row {
            case: "the first item of two",
            seeded_count: 2,
            removed_index: 0,
        },
        Row {
            case: "the last item of four",
            seeded_count: 4,
            removed_index: 3,
        },
        Row {
            case: "an item in the middle of four",
            seeded_count: 4,
            removed_index: 2,
        },
    ]
}

/// The items `SearchAllRelatedItems` reports for one domain, as `(relatedItemId, type)` pairs.
async fn searched_items(
    emulator: &Emulator,
    case: &str,
    domain_id: &str,
) -> Vec<(String, String)> {
    let answered = emulator
        .ok(
            case,
            "POST",
            &format!("/domains/{domain_id}/related-items-search"),
            json!({}),
        )
        .await;
    answered
        .get("relatedItems")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: no relatedItems list in {answered:?}"))
        .iter()
        .map(|item| {
            (
                string_at(item, "relatedItemId", case),
                string_at(item, "type", case),
            )
        })
        .collect()
}

/// One page of a case's audit history, newest entry first.
async fn audit_events(
    emulator: &Emulator,
    case: &str,
    domain_id: &str,
    case_id: &str,
) -> Vec<Value> {
    let response = emulator
        .ok(case, "POST", &history_path(domain_id, case_id), json!({}))
        .await;
    response
        .get("auditEvents")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: no auditEvents list in {response:?}"))
        .clone()
}

/// Seed one domain, one case and `count` related items, answering
/// `(domain_id, case_id, items)` where `items` is `(relatedItemId, type)` in association order.
async fn seeded_case(
    emulator: &Emulator,
    case: &str,
    domain_name: &str,
    count: usize,
) -> (String, String, Vec<(String, String)>) {
    let domain_id = domain(emulator, domain_name).await;
    let fields = fields_of_every_type(emulator, &domain_id).await;
    let text_field = field_of_type(&fields, "Text");
    let template_id = template(
        emulator,
        &domain_id,
        &format!("{domain_name}-template"),
        std::slice::from_ref(&text_field),
    )
    .await;
    let case_id = create_case(emulator, case, &domain_id, &template_id, &text_field).await;
    let mut items = Vec::new();
    for item in seeded(&text_field).into_iter().take(count) {
        let created = emulator
            .ok(
                case,
                "POST",
                &related_items_path(&domain_id, &case_id),
                json!({ "type": item.item_type, "content": item.content }),
            )
            .await;
        items.push((
            string_at(&created, "relatedItemId", case),
            item.item_type.to_string(),
        ));
    }
    (domain_id, case_id, items)
}

/// Removing one item takes exactly that item away: the case stops reporting it, every other
/// item it held stays, and the removal is recorded in the case's audit history.
#[tokio::test]
async fn deleting_a_related_item_removes_only_that_item() {
    for (index, row) in rows().into_iter().enumerate() {
        let emulator = Emulator::new();
        let case = row.case;
        let (domain_id, case_id, items) = seeded_case(
            &emulator,
            case,
            &format!("related-item-deletion-{index}"),
            row.seeded_count,
        )
        .await;
        assert_eq!(
            items.len(),
            row.seeded_count,
            "case {case:?}: expected the case to be seeded with {} items, got {items:?}",
            row.seeded_count
        );
        let (removed_id, removed_type) = items[row.removed_index].clone();

        let (status, answered) = emulator
            .send(
                "DELETE",
                &related_item_path(&domain_id, &case_id, &removed_id),
                None,
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DeleteRelatedItem, got {status} with \
             {answered:?}"
        );

        let remaining = searched_items(&emulator, case, &domain_id).await;
        let expected: Vec<(String, String)> = items
            .iter()
            .filter(|(id, _)| id != &removed_id)
            .cloned()
            .collect();
        let mut sorted_remaining = remaining.clone();
        let mut sorted_expected = expected.clone();
        sorted_remaining.sort();
        sorted_expected.sort();
        assert_eq!(
            sorted_remaining, sorted_expected,
            "case {case:?}: expected only {removed_id} to be gone, got {remaining:?}"
        );

        // The removal is an edit of the case, recorded as one, and the newest event is it.
        let events = audit_events(&emulator, case, &domain_id, &case_id).await;
        let newest = events
            .first()
            .unwrap_or_else(|| panic!("case {case:?}: an empty audit history: {events:?}"));
        assert_eq!(
            (
                newest.get("type").and_then(Value::as_str),
                newest.get("relatedItemType").and_then(Value::as_str),
            ),
            (Some(RELATED_ITEM_DELETED), Some(removed_type.as_str())),
            "case {case:?}: expected the removal to be recorded naming the item's own type, \
             got {newest:?}"
        );

        // The delete is of ONE item: asking again is the modelled not-found, since the item is
        // no longer there to remove.
        refused_as(
            &emulator,
            case,
            "DELETE",
            &related_item_path(&domain_id, &case_id, &removed_id),
            None,
            &Refusal {
                resource_type: "related-item",
                resource_id: &removed_id,
                sentence: RESOURCE_NOT_FOUND_SENTENCE,
            },
        )
        .await;
    }
}

/// A delete whose domain, case or item the service does not hold is the modelled refusal about
/// the identifier that could not be resolved, and nothing is removed.
#[tokio::test]
async fn deleting_a_related_item_the_service_does_not_hold_is_refused() {
    let emulator = Emulator::new();
    let case = "a delete naming what the service does not hold";
    let (domain_id, case_id, items) = seeded_case(&emulator, case, "related-item-refusals", 2).await;
    let held = items[0].0.clone();

    let missing_id = "11111111-2222-3333-4444-555555555555";
    // The item: the domain and the case resolve, the item does not.
    refused_as(
        &emulator,
        "an item the case does not hold",
        "DELETE",
        &related_item_path(&domain_id, &case_id, missing_id),
        None,
        &Refusal {
            resource_type: "related-item",
            resource_id: missing_id,
            sentence: RESOURCE_NOT_FOUND_SENTENCE,
        },
    )
    .await;
    // The case: the domain resolves, the case does not, so the refusal is about the case.
    let addressed = addressed_case_sentence(missing_id);
    refused_as(
        &emulator,
        "a case the domain does not hold",
        "DELETE",
        &related_item_path(&domain_id, missing_id, &held),
        None,
        &Refusal {
            resource_type: "case",
            resource_id: missing_id,
            sentence: &addressed,
        },
    )
    .await;
    // The domain: nothing beneath it can be addressed at all.
    let (status, refused) = emulator
        .send(
            "DELETE",
            &related_item_path(missing_id, &case_id, &held),
            None,
        )
        .await;
    assert_eq!(
        (status, refused.get("__type").and_then(Value::as_str)),
        (404, Some("ResourceNotFoundException")),
        "case {case:?}: expected the modelled not-found for a domain this service does not \
         hold, got {status} with {refused:?}"
    );

    // Nothing was removed by any of the three refusals.
    let mut remaining = searched_items(&emulator, case, &domain_id).await;
    let mut expected = items.clone();
    remaining.sort();
    expected.sort();
    assert_eq!(
        remaining, expected,
        "case {case:?}: expected a refused delete to leave the case exactly as it was"
    );
}
