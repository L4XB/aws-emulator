// SPDX-License-Identifier: CC0-1.0

//! End-to-end restJson1 tests for SEARCHING THE RELATED ITEMS OF ONE CASE,
//! driven through the real `MultiServiceRouter` so every assertion goes over the
//! wire the SDK speaks.
//!
//! The rule under test: `SearchRelatedItems` reports the stored associations of
//! the ONE case the request addresses and of no other case, each projected into
//! the `RelatedItemContent` member its type names, narrowed to the associations
//! ANY of the request's type filters admits ("If no filters are provided, this
//! returns all related items associated with a case"), and cut into pages of at
//! most the requested size with an opaque token for the rest.
//!
//! The tables below are the class, not one recorded call: their rows differ in
//! the content TYPE of the association, in which case holds it, in which filter
//! clause narrows the answer and how many clauses there are, in the page size
//! (each published bound and the sizes that cut the answer in two), and in how
//! the request addresses its case — by its own id and by the reference id it
//! holds.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use crate::harness::{
    domain, field_of_type, fields_of_every_type, is_minted_id, string_at, template, title_value,
    Emulator, BODY_REJECTION_CODE,
};

/// The `IdentifierType` that reads the `caseId` path label as the case's
/// reference id (`smithy_query(query="shape", shape="IdentifierType")`).
const BY_NAME: &str = "?identifierType=NAME";

/// An Amazon Connect contact ARN: the external identifier a `Contact` item links
/// to.
const CONTACT_ARN: &str = "arn:aws:connect:us-east-1:000000000000:instance/i-1/contact/c-1";

/// A second contact ARN, for the row that filters on a contact the case holds no
/// association with.
const OTHER_CONTACT_ARN: &str = "arn:aws:connect:us-east-1:000000000000:instance/i-1/contact/c-2";

/// An Amazon Connect attached-file ARN, as a `File` item links to one.
const FILE_ARN: &str = "arn:aws:connect:us-east-1:000000000000:instance/i-1/file/f-1";

/// The reference id the searched case carries, which a request addresses it by
/// when it reads its path identifiers as names.
const REFERENCE_ID: &str = "REF-SEARCH-0001";

/// Smallest and largest `maxResults` this search admits: `@range(1..25)`
/// (`smithy_query(query="operation", operation="SearchRelatedItems")`).
const PAGE_SIZE_BOUNDS: (i32, i32) = (1, 25);

/// The resources this suite searches over: one domain, the case the search is
/// about (carrying four associations of four types) and a second case carrying
/// one of its own.
struct Fixture {
    domain_id: String,
    searched_case: String,
    other_case: String,
}

/// The `SearchRelatedItems` path of one case.
fn search_path(domain_id: &str, case_id: &str) -> String {
    format!("/domains/{domain_id}/cases/{case_id}/related-items-search")
}

/// The `CreateRelatedItem` path of one case.
fn related_items_path(domain_id: &str, case_id: &str) -> String {
    format!("/domains/{domain_id}/cases/{case_id}/related-items/")
}

/// Create a case carrying `fields` beside the `title` every create must supply.
async fn case_with(
    emulator: &Emulator,
    label: &str,
    domain_id: &str,
    template_id: &str,
    fields: Vec<Value>,
) -> String {
    let mut body = vec![title_value(label)];
    body.extend(fields);
    let created = emulator
        .ok(
            label,
            "POST",
            &format!("/domains/{domain_id}/cases"),
            json!({ "templateId": template_id, "fields": body }),
        )
        .await;
    string_at(&created, "caseId", label)
}

/// Associate one related item with a case, as the id the service minted for it.
async fn associate(
    emulator: &Emulator,
    label: &str,
    domain_id: &str,
    case_id: &str,
    item_type: &str,
    content: Value,
) -> String {
    let created = emulator
        .ok(
            label,
            "POST",
            &related_items_path(domain_id, case_id),
            json!({ "type": item_type, "content": content }),
        )
        .await;
    string_at(&created, "relatedItemId", label)
}

async fn fixture(emulator: &Emulator, name: &str) -> Fixture {
    let domain_id = domain(emulator, name).await;
    let fields = fields_of_every_type(emulator, &domain_id).await;
    let number_field = field_of_type(&fields, "Number");
    let template_id = template(emulator, &domain_id, &format!("{name}-template"), &[]).await;
    let searched_case = case_with(
        emulator,
        "the searched case",
        &domain_id,
        &template_id,
        vec![json!({ "id": "reference_id", "value": { "stringValue": REFERENCE_ID } })],
    )
    .await;
    let other_case = case_with(emulator, "another case", &domain_id, &template_id, vec![]).await;

    // Four associations of four types on the searched case, so a filter has
    // something to narrow and something to leave out.
    for (label, item_type, content) in [
        (
            "the searched case's comment",
            "Comment",
            json!({ "comment": { "body": "the searched comment", "contentType": "Text/Plain" } }),
        ),
        (
            "the searched case's contact",
            "Contact",
            json!({ "contact": { "contactArn": CONTACT_ARN } }),
        ),
        (
            "the searched case's file",
            "File",
            json!({ "file": { "fileArn": FILE_ARN } }),
        ),
        (
            "the searched case's custom item",
            "Custom",
            json!({
                "custom": { "fields": [{ "id": number_field, "value": { "doubleValue": 3.0 } }] }
            }),
        ),
    ] {
        associate(
            emulator,
            label,
            &domain_id,
            &searched_case,
            item_type,
            content,
        )
        .await;
    }
    associate(
        emulator,
        "the other case's comment",
        &domain_id,
        &other_case,
        "Comment",
        json!({ "comment": { "body": "another comment", "contentType": "Text/Plain" } }),
    )
    .await;

    Fixture {
        domain_id,
        searched_case,
        other_case,
    }
}

/// One page of a search: the entries it reported and the cursor for the rest.
async fn search(
    emulator: &Emulator,
    case: &str,
    path: &str,
    body: Value,
) -> (Vec<Value>, Option<String>) {
    let answer = emulator.ok(case, "POST", path, body).await;
    let items = answer
        .get("relatedItems")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: no relatedItems list in {answer:?}"))
        .clone();
    let token = answer
        .get("nextToken")
        .and_then(Value::as_str)
        .map(str::to_string);
    (items, token)
}

/// Every entry a search reports, following its cursor to the end.
async fn walk(
    emulator: &Emulator,
    case: &str,
    path: &str,
    body: &Value,
    page_size: Option<i32>,
) -> Vec<Value> {
    let mut collected: Vec<Value> = Vec::new();
    let mut token: Option<String> = None;
    loop {
        let mut request = body.clone();
        if let Some(size) = page_size {
            request["maxResults"] = json!(size);
        }
        if let Some(cursor) = &token {
            request["nextToken"] = json!(cursor);
        }
        let (items, next) = search(emulator, case, path, request).await;
        if let Some(size) = page_size {
            assert!(
                items.len() <= size as usize,
                "case {case:?}: a page holds at most {size} entries, got {items:?}"
            );
        }
        collected.extend(items);
        match next {
            Some(cursor) => token = Some(cursor),
            None => return collected,
        }
        assert!(
            collected.len() <= 100,
            "case {case:?}: following the cursor must terminate, got {collected:?}"
        );
    }
}

/// The `type` of every entry a search reported, as a set.
fn reported_types(items: &[Value], case: &str) -> BTreeSet<String> {
    items
        .iter()
        .map(|item| string_at(item, "type", case))
        .collect()
}

/// The `relatedItemId` of every entry a search reported, in order.
fn reported_ids(items: &[Value], case: &str) -> Vec<String> {
    items
        .iter()
        .map(|item| string_at(item, "relatedItemId", case))
        .collect()
}

#[tokio::test]
async fn a_case_search_reports_the_associations_of_that_case_and_of_no_other() {
    let emulator = Emulator::new();
    let fixture = fixture(&emulator, "case-related-items-domain").await;
    let domain_id = fixture.domain_id.clone();

    let case = "every association of the searched case";
    let (items, token) = search(
        &emulator,
        case,
        &search_path(&domain_id, &fixture.searched_case),
        json!({}),
    )
    .await;
    assert_eq!(
        token, None,
        "case {case:?}: four associations fit one page, got {items:?}"
    );
    assert_eq!(
        reported_types(&items, case),
        ["Comment", "Contact", "Custom", "File"]
            .into_iter()
            .map(str::to_string)
            .collect::<BTreeSet<String>>(),
        "case {case:?}: a search with no filter reports every association of the case, got \
         {items:?}"
    );
    for item in &items {
        let related_item_id = string_at(item, "relatedItemId", case);
        assert!(
            is_minted_id(&related_item_id),
            "case {case:?}: the relatedItemId must be the server-minted id, got \
             {related_item_id:?}"
        );
        assert!(
            item.get("associationTime").and_then(Value::as_str).is_some(),
            "case {case:?}: every entry reports when the association was made, got {item:?}"
        );
    }
    // The content reads back exactly as it was written, for the one type whose
    // reader's union derives nothing.
    let comment = items
        .iter()
        .find(|item| item.get("type").and_then(Value::as_str) == Some("Comment"))
        .unwrap_or_else(|| panic!("case {case:?}: no comment in {items:?}"));
    assert_eq!(
        comment.get("content"),
        Some(&json!({
            "comment": { "body": "the searched comment", "contentType": "Text/Plain" }
        })),
        "case {case:?}: a comment reads back as it was written, got {comment:?}"
    );

    // The second case's own association is reported for THAT case and for no
    // other: a search is about the case the path addresses.
    let case = "every association of the other case";
    let (others, _) = search(
        &emulator,
        case,
        &search_path(&domain_id, &fixture.other_case),
        json!({}),
    )
    .await;
    assert_eq!(
        reported_types(&others, case),
        ["Comment"]
            .into_iter()
            .map(str::to_string)
            .collect::<BTreeSet<String>>(),
        "case {case:?}: the other case holds one association of its own, got {others:?}"
    );
    let searched_ids: BTreeSet<String> = reported_ids(&items, "the searched case")
        .into_iter()
        .collect();
    for other in reported_ids(&others, case) {
        assert!(
            !searched_ids.contains(&other),
            "case {case:?}: no association of another case is reported, got {other:?} in \
             {searched_ids:?}"
        );
    }

    // The case may be addressed by the reference id it holds, which resolves the
    // same associations.
    let case = "the searched case addressed by its reference id";
    let (by_name, _) = search(
        &emulator,
        case,
        &format!("{}{BY_NAME}", search_path(&domain_id, REFERENCE_ID)),
        json!({}),
    )
    .await;
    assert_eq!(
        reported_ids(&by_name, case)
            .into_iter()
            .collect::<BTreeSet<String>>(),
        searched_ids,
        "case {case:?}: addressing the case by its reference id reports the same associations, \
         got {by_name:?}"
    );
}

#[tokio::test]
async fn a_case_search_reports_the_associations_any_of_its_filters_admits() {
    let emulator = Emulator::new();
    let fixture = fixture(&emulator, "filtered-case-related-items-domain").await;
    let path = search_path(&fixture.domain_id, &fixture.searched_case);

    // The rows differ in which clause narrows the answer, in how many clauses
    // there are ("The filters work as an OR condition"), and in whether the
    // clause admits anything at all.
    let rows: Vec<(&str, Value, Vec<&str>)> = vec![
        ("one type", json!([{ "comment": {} }]), vec!["Comment"]),
        ("another type", json!([{ "file": {} }]), vec!["File"]),
        (
            "two types at once",
            json!([{ "comment": {} }, { "contact": {} }]),
            vec!["Comment", "Contact"],
        ),
        (
            "a clause naming the contact the case is linked to",
            json!([{ "contact": { "contactArn": CONTACT_ARN } }]),
            vec!["Contact"],
        ),
        (
            "a clause naming a contact the case is not linked to",
            json!([{ "contact": { "contactArn": OTHER_CONTACT_ARN } }]),
            vec![],
        ),
        (
            "three types, one of which admits nothing",
            json!([{ "custom": {} }, { "file": {} }, { "sla": {} }]),
            vec!["Custom", "File"],
        ),
    ];

    for (label, filters, expected) in &rows {
        let case = format!("a search filtered on {label}");
        let (items, _) = search(&emulator, &case, &path, json!({ "filters": filters })).await;
        assert_eq!(
            reported_types(&items, &case),
            expected
                .iter()
                .map(|item_type| (*item_type).to_string())
                .collect::<BTreeSet<String>>(),
            "case {case:?}: expected the types {expected:?}, got {items:?}"
        );
    }
}

#[tokio::test]
async fn a_case_search_pages_its_answer_and_refuses_what_it_cannot_honour() {
    let emulator = Emulator::new();
    let fixture = fixture(&emulator, "paged-case-related-items-domain").await;
    let domain_id = fixture.domain_id.clone();
    let path = search_path(&domain_id, &fixture.searched_case);

    let case = "the whole answer in one page";
    let whole = walk(&emulator, case, &path, &json!({}), None).await;
    let expected = reported_ids(&whole, case);
    assert_eq!(
        expected.len(),
        4,
        "case {case:?}: every association of the case must be reported, got {whole:?}"
    );

    // One row per page size spanning the class: each published bound, and the
    // sizes in between that cut this answer into two or more pages.
    for size in [PAGE_SIZE_BOUNDS.0, 2, 3, PAGE_SIZE_BOUNDS.1] {
        let case = format!("paged at {size}");
        let walked = walk(&emulator, &case, &path, &json!({}), Some(size)).await;
        assert_eq!(
            reported_ids(&walked, &case),
            expected,
            "case {case:?}: following the cursor reports every association exactly once, in the \
             same order, got {walked:?}"
        );
    }

    let (_, issued) = search(&emulator, "a cursor into this search", &path, json!({
        "maxResults": 1
    }))
    .await;
    let issued = issued.expect("a search cut at one entry hands out a cursor");

    // One row per request this search cannot answer, with the status and code it
    // must be refused with: a value the MODEL does not admit is a body
    // rejection, refused ahead of the handler, while a reference or a cursor the
    // store cannot resolve is the handler's own modelled refusal.
    let rows: Vec<(&str, String, Value, u16, &str)> = vec![
        (
            "a case this domain does not hold",
            search_path(&domain_id, "00000000-0000-4000-8000-000000000000"),
            json!({}),
            404,
            "ResourceNotFoundException",
        ),
        (
            "a reference id no case of this domain holds",
            format!(
                "{}{BY_NAME}",
                search_path(&domain_id, "REF-NOTHING-HOLDS-THIS")
            ),
            json!({}),
            404,
            "ResourceNotFoundException",
        ),
        (
            "a domain this store does not hold",
            search_path("a-domain-nothing-holds", &fixture.searched_case),
            json!({}),
            404,
            "ResourceNotFoundException",
        ),
        (
            "a page size below the published minimum",
            path.clone(),
            json!({ "maxResults": PAGE_SIZE_BOUNDS.0 - 1 }),
            400,
            BODY_REJECTION_CODE,
        ),
        (
            "a page size above the published maximum",
            path.clone(),
            json!({ "maxResults": PAGE_SIZE_BOUNDS.1 + 1 }),
            400,
            BODY_REJECTION_CODE,
        ),
        (
            "a custom filter on a field the domain holds no record of",
            path.clone(),
            json!({
                "filters": [{
                    "custom": {
                        "fields": {
                            "field": {
                                "equalTo": {
                                    "id": "no-such-field",
                                    "value": { "stringValue": "x" },
                                },
                            },
                        },
                    },
                }],
            }),
            400,
            "ValidationException",
        ),
        (
            "a cursor this search never issued",
            path.clone(),
            json!({ "nextToken": "not-a-token-this-service-issued" }),
            400,
            "ValidationException",
        ),
        (
            "a cursor issued for a search with other criteria",
            path.clone(),
            json!({ "nextToken": issued, "filters": [{ "comment": {} }] }),
            400,
            "ValidationException",
        ),
    ];

    for (case, refused_path, body, status, code) in rows {
        let (actual_status, actual_code, message) = emulator
            .failure_detail(case, "POST", &refused_path, Some(body))
            .await;
        assert_eq!(
            (actual_status, actual_code.as_str()),
            (status, code),
            "case {case:?}: expected HTTP {status} {code}, got {actual_status} {actual_code}: \
             {message}"
        );
        assert!(
            !message.is_empty(),
            "case {case:?}: a refusal must carry a message, got {actual_code}"
        );
    }
}
