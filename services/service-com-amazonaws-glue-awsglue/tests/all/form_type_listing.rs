// SPDX-License-Identifier: CC0-1.0

//! `ListFormTypes`: the metadata form types this catalog holds.
//!
//! RULE: the operation "lists the form types defined in Glue Data Catalog", so it reports
//! every form type record this account holds — the records `PutFormType` writes and
//! `GetFormType` reads back — projected to the three members `FormTypeItem` declares, one
//! `MaxResults`-sized page at a time in form-type-name order with a `NextToken` that resumes
//! the walk, and nothing the store no longer holds.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.
//!
//! The rows differ along what the rule generalises over: how many form types are stored, the
//! page size asked for (including the published bounds and one past each of them, a size
//! smaller than the stored count, one equal to it and one larger), the form and length of the
//! stored name, the size of the stored schema, and whether a record is written, updated or
//! deleted between two listings.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::state::ComAmazonawsGlueAwsglueState;
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{call, emulator, emulator_on, ok};

/// The published bounds of `ListFormTypes$MaxResults`, which targets `FormTypeMaxResults`:
/// "range 1..100" (`smithy_query operation=ListFormTypes`).
const MIN_PAGE_SIZE: i32 = 1;
const MAX_PAGE_SIZE: i32 = 100;

/// The longest `Name` the model accepts: "len 1..128" on `FormTypeName`
/// (`smithy_query shape=FormTypeItem`), whose pattern `^[A-Z]\w*$` every name below keeps to.
const MAX_NAME_LENGTH: usize = 128;

/// A name of exactly `length` characters that satisfies `FormTypeName`'s `^[A-Z]\w*$`.
fn name_of_length(length: usize) -> String {
    let mut name = String::from("L");
    name.push_str(&"o".repeat(length - 1));
    name
}

/// Store `name` as a form type of this catalog, over the wire.
async fn given_form_type(router: &MultiServiceRouter, name: &str, schema: &str) -> Value {
    ok(
        router,
        "PutFormType",
        &json!({ "Name": name, "Schema": schema }),
    )
    .await
}

/// The entries of one answer, as a list. `Items` is a required member, so a page always
/// carries one — empty when the catalog holds nothing.
fn items(page: &Value) -> Vec<Value> {
    page["Items"]
        .as_array()
        .unwrap_or_else(|| panic!("Items must be a list, got {page}"))
        .clone()
}

/// The `Name` of every entry in one answer, in the order the service returned them.
fn listed_names(page: &Value) -> Vec<String> {
    items(page)
        .iter()
        .map(|item| {
            item["Name"]
                .as_str()
                .unwrap_or_else(|| panic!("FormTypeItem.Name must be a string, got {item}"))
                .to_string()
        })
        .collect()
}

/// Walk every page the service hands out, following its own `NextToken`, and return the
/// entries in the order they were reported.
async fn walk(
    router: &MultiServiceRouter,
    case: &str,
    page_size: Option<i32>,
    limit: usize,
) -> Vec<Value> {
    let mut listed: Vec<Value> = Vec::new();
    let mut token: Option<String> = None;
    loop {
        let mut request = json!({});
        if let Some(size) = page_size {
            request["MaxResults"] = json!(size);
        }
        if let Some(cursor) = &token {
            request["NextToken"] = json!(cursor);
        }
        let page = ok(router, "ListFormTypes", &request).await;
        let entries = items(&page);
        if let Some(size) = page_size {
            assert!(
                entries.len() <= usize::try_from(size).unwrap_or(usize::MAX),
                "case {case:?}: a page must not exceed MaxResults {size}, got {entries:?}"
            );
        }
        listed.extend(entries);
        token = page
            .get("NextToken")
            .and_then(Value::as_str)
            .map(str::to_string);
        if token.is_none() {
            break;
        }
        assert!(
            listed.len() <= limit,
            "case {case:?}: the walk must terminate, got {listed:?} for {limit} form types"
        );
    }
    listed
}

/// Assert that one listed entry reports the record `GetFormType` reads back under the same
/// identifier: the same id, the same name and the same last-written instant.
async fn assert_agrees_with_read(router: &MultiServiceRouter, case: &str, item: &Value) {
    let id = item["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the entry must carry an Id, got {item}"));
    let read = ok(router, "GetFormType", &json!({ "Identifier": id })).await;
    assert_eq!(
        read.get("Id").and_then(Value::as_str),
        Some(id),
        "case {case:?}: the listed Id must be the one a read reports, got {read}"
    );
    assert_eq!(
        read.get("Name"),
        item.get("Name"),
        "case {case:?}: GetFormType({id}) must report the listed name, got {read} for {item}"
    );
    assert_eq!(
        read.get("UpdatedAt"),
        item.get("UpdatedAt"),
        "case {case:?}: GetFormType({id}) must report the listed instant, got {read} for {item}"
    );
}

#[tokio::test]
async fn every_stored_form_type_is_listed_and_paged() {
    // (case, how many form types are stored, the page size asked for)
    let rows: &[(&str, usize, Option<i32>)] = &[
        ("no form types at all", 0, None),
        ("one form type, no page size", 1, None),
        // The published lower bound of `MaxResults`.
        ("the smallest page the model accepts", 5, Some(MIN_PAGE_SIZE)),
        ("a page smaller than the stored count", 7, Some(3)),
        ("a page exactly the stored count", 4, Some(4)),
        ("a page larger than the stored count", 3, Some(50)),
        // The published upper bound.
        ("the largest page the model accepts", 6, Some(MAX_PAGE_SIZE)),
    ];

    for (case, stored, page_size) in rows {
        let router = emulator();

        // Written out of name order, so the listing's own order is what is asserted.
        let expected: Vec<String> = (0..*stored).map(|index| format!("Form{index:02}")).collect();
        for name in expected.iter().rev() {
            given_form_type(&router, name, &format!("structure {name} {{ a: String }}")).await;
        }

        let listed = walk(&router, case, *page_size, *stored).await;
        let names: Vec<String> = listed
            .iter()
            .map(|item| item["Name"].as_str().unwrap_or_default().to_string())
            .collect();
        assert_eq!(
            names, expected,
            "case {case:?}: expected every stored form type in name order, got {names:?}"
        );

        // A form type the listing reports is one `GetFormType` resolves, and the same
        // record: one record, two reads.
        for item in &listed {
            assert_agrees_with_read(&router, case, item).await;
        }
    }
}

#[tokio::test]
async fn a_listed_form_type_carries_the_summary_members_the_catalog_stores() {
    let router = emulator();

    let long_name = name_of_length(MAX_NAME_LENGTH);
    // The rows differ along the form and length of the name and along the size of the stored
    // schema: every one of them is a summary of the same three members.
    let rows: Vec<(&str, String, String)> = vec![
        (
            "a one-character name",
            "A".to_string(),
            "x".to_string(),
        ),
        (
            "a name carrying digits and underscores",
            "Order_Form_2".to_string(),
            "structure Order_Form_2 { total: Integer }".to_string(),
        ),
        (
            "a schema carrying newlines and non-ASCII text",
            "MultilineForm".to_string(),
            "structure Multiline {\n\tname: String — añejo\n}".to_string(),
        ),
        (
            "a name at the modelled length bound",
            long_name.clone(),
            "structure Long { a: String }".to_string(),
        ),
    ];

    for (_, name, schema) in &rows {
        given_form_type(&router, name, schema).await;
    }

    let listed = walk(&router, "summary members", None, rows.len()).await;
    assert_eq!(
        listed.len(),
        rows.len(),
        "case summary members: expected {} form types, got {listed:?}",
        rows.len()
    );

    for (case, name, schema) in &rows {
        let item = listed
            .iter()
            .find(|item| item["Name"].as_str() == Some(name.as_str()))
            .unwrap_or_else(|| panic!("case {case:?}: {name} must be listed, got {listed:?}"));
        // `FormTypeItem` is a summary of three members (`smithy_query shape=FormTypeItem`):
        // the schema a form type defines is reported by `GetFormType` and not here.
        assert!(
            item.get("Schema").is_none(),
            "case {case:?}: a listed form type must report no Schema, got {item}"
        );
        assert!(
            item.get("UpdatedAt").is_some(),
            "case {case:?}: a listed form type must report the instant it was last written, \
             got {item}"
        );
        assert_agrees_with_read(&router, case, item).await;

        // The identifier the listing reports addresses the record, and the read carries the
        // schema the listing leaves out.
        let read = ok(
            &router,
            "GetFormType",
            &json!({ "Identifier": item["Id"].as_str().unwrap_or_default() }),
        )
        .await;
        assert_eq!(
            read.get("Schema").and_then(Value::as_str),
            Some(schema.as_str()),
            "case {case:?}: GetFormType must report the schema the catalog stores, got {read}"
        );
    }
}

#[tokio::test]
async fn the_listing_reflects_what_the_store_holds_now() {
    let router = emulator();

    // Nothing stored yet: the listing is an empty `Items` rather than a refusal.
    let empty = ok(&router, "ListFormTypes", &json!({})).await;
    assert_eq!(
        listed_names(&empty),
        Vec::<String>::new(),
        "case nothing stored: expected an empty listing, got {empty}"
    );

    for name in ["KeptOne", "KeptTwo", "Removed"] {
        given_form_type(&router, name, &format!("structure {name} {{ a: String }}")).await;
    }

    let before = ok(&router, "ListFormTypes", &json!({})).await;
    assert_eq!(
        listed_names(&before),
        vec![
            "KeptOne".to_string(),
            "KeptTwo".to_string(),
            "Removed".to_string()
        ],
        "case after the puts: expected every stored form type, got {before}"
    );

    // Listing is reporting only: two listings in a row agree, so a read changed nothing a
    // later caller sees.
    let again = ok(&router, "ListFormTypes", &json!({})).await;
    assert_eq!(
        again, before,
        "case listed twice: a listing must change nothing, got {again} then {before}"
    );

    // A put under a stored name is an UPDATE: the listing still reports one record for it,
    // and the entry still reports the instant that record now carries.
    let updated_put = given_form_type(
        &router,
        "KeptOne",
        "structure KeptOne { a: String, b: Integer }",
    )
    .await;
    let updated = ok(&router, "ListFormTypes", &json!({})).await;
    assert_eq!(
        listed_names(&updated),
        listed_names(&before),
        "case after an update: the set of records is unchanged by it, got {updated}"
    );
    let updated_entry = items(&updated)
        .into_iter()
        .find(|item| item["Name"].as_str() == Some("KeptOne"))
        .unwrap_or_else(|| panic!("case after an update: KeptOne must be listed, got {updated}"));
    assert_eq!(
        updated_entry.get("Id").and_then(Value::as_str),
        updated_put.get("Id").and_then(Value::as_str),
        "case after an update: the listed Id must be the one the put reports, got \
         {updated_entry} for {updated_put}"
    );
    assert_agrees_with_read(&router, "after an update", &updated_entry).await;

    // A form type the store no longer holds is not listed.
    ok(
        &router,
        "DeleteFormType",
        &json!({ "Identifier": "Removed" }),
    )
    .await;
    let after = ok(&router, "ListFormTypes", &json!({})).await;
    assert_eq!(
        listed_names(&after),
        vec!["KeptOne".to_string(), "KeptTwo".to_string()],
        "case after the delete: a form type the store no longer holds must not be listed, \
         got {after}"
    );

    // A record written after a listing is reported by the next one, in name order.
    given_form_type(&router, "AddedLater", "structure AddedLater { a: String }").await;
    let grown = ok(&router, "ListFormTypes", &json!({})).await;
    assert_eq!(
        listed_names(&grown),
        vec![
            "AddedLater".to_string(),
            "KeptOne".to_string(),
            "KeptTwo".to_string()
        ],
        "case after a later put: expected the new record in name order, got {grown}"
    );
}

#[tokio::test]
async fn a_page_resumes_at_the_entry_after_the_token() {
    let router = emulator();
    let names = ["Alpha", "Bravo", "Charlie", "Delta"];
    for name in names {
        given_form_type(&router, name, &format!("structure {name} {{ a: String }}")).await;
    }

    // (case, the page size, the names of the first page, whether a token must follow it)
    let rows: &[(&str, i32, &[&str], bool)] = &[
        ("one at a time", 1, &["Alpha"], true),
        ("two at a time", 2, &["Alpha", "Bravo"], true),
        ("three at a time", 3, &["Alpha", "Bravo", "Charlie"], true),
        (
            "every form type in one page",
            4,
            &["Alpha", "Bravo", "Charlie", "Delta"],
            false,
        ),
    ];

    for (case, page_size, first, continues) in rows {
        let page = ok(&router, "ListFormTypes", &json!({ "MaxResults": page_size })).await;
        assert_eq!(
            listed_names(&page),
            first
                .iter()
                .map(|name| (*name).to_string())
                .collect::<Vec<_>>(),
            "case {case:?}: expected the first {page_size} form types in name order, got {page}"
        );
        let token = page
            .get("NextToken")
            .and_then(Value::as_str)
            .map(str::to_string);
        assert_eq!(
            token.is_some(),
            *continues,
            "case {case:?}: expected a continuation token {continues}, got {page}"
        );

        // Continuing from the token reports the REST of the form types, each exactly once.
        if let Some(cursor) = &token {
            let next = ok(&router, "ListFormTypes", &json!({ "NextToken": cursor })).await;
            let rest: Vec<String> = names
                .iter()
                .filter(|name| !first.contains(name))
                .map(|name| (*name).to_string())
                .collect();
            assert_eq!(
                listed_names(&next),
                rest,
                "case {case:?}: expected the form types after the first page, got {next}"
            );
        }
    }
}

#[tokio::test]
async fn a_page_size_outside_the_published_range_is_refused() {
    let router = emulator();
    given_form_type(&router, "BoundedForm", "structure BoundedForm { a: String }").await;

    // `MaxResults` targets `FormTypeMaxResults`, range 1..100: one past each published bound
    // is refused by the modelled constraint rather than served as some other page size.
    for (case, max_results) in [
        ("below the minimum", MIN_PAGE_SIZE - 1),
        ("above the maximum", MAX_PAGE_SIZE + 1),
    ] {
        let (status, body) = call(&router, "ListFormTypes", &json!({ "MaxResults": max_results })).await;
        assert_eq!(
            status, 400,
            "case {case:?}: MaxResults={max_results} must be refused, got {status} {body}"
        );
    }

    // Each published bound itself is served.
    for (case, max_results) in [("the minimum", MIN_PAGE_SIZE), ("the maximum", MAX_PAGE_SIZE)] {
        let page = ok(&router, "ListFormTypes", &json!({ "MaxResults": max_results })).await;
        assert_eq!(
            listed_names(&page),
            vec!["BoundedForm".to_string()],
            "case {case:?}: MaxResults={max_results} must be served, got {page}"
        );
    }
}

#[tokio::test]
async fn the_default_page_is_the_largest_the_model_accepts() {
    // A request naming no `MaxResults` is served the largest page the member admits, so a
    // store holding more than that is walked in exactly two pages.
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let router = emulator_on(Arc::clone(&engine));
    let stored = usize::try_from(MAX_PAGE_SIZE).unwrap_or_default() + 5;

    // Seeded directly: reaching past the default page over the wire would exercise the
    // transport rather than the page size.
    {
        let state = engine.state::<ComAmazonawsGlueAwsglueState>();
        let mut store = state.lock();
        let seeded_at = std::time::SystemTime::now();
        for index in 0..stored {
            let name = format!("Seeded{index:03}");
            store.form_types.insert(
                name.clone(),
                service_com_amazonaws_glue_awsglue::state::FormTypeEntry::new(
                    name,
                    "structure Seeded {}".to_string(),
                    seeded_at,
                ),
            );
        }
    }

    let first = ok(&router, "ListFormTypes", &json!({})).await;
    assert_eq!(
        items(&first).len(),
        usize::try_from(MAX_PAGE_SIZE).unwrap_or_default(),
        "case the default page: expected {MAX_PAGE_SIZE} entries, got {}",
        items(&first).len()
    );
    let token = first
        .get("NextToken")
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| panic!("case the default page: expected a token, got {first}"));

    let second = ok(&router, "ListFormTypes", &json!({ "NextToken": token })).await;
    assert_eq!(
        items(&second).len(),
        stored - usize::try_from(MAX_PAGE_SIZE).unwrap_or_default(),
        "case the rest of the walk: expected the remaining entries, got {second}"
    );
    assert!(
        second.get("NextToken").is_none(),
        "case the rest of the walk: the last page must carry no token, got {second}"
    );

    // The two pages concatenate to the whole set, each record exactly once.
    let mut walked = listed_names(&first);
    walked.extend(listed_names(&second));
    let expected: Vec<String> = (0..stored).map(|index| format!("Seeded{index:03}")).collect();
    assert_eq!(
        walked, expected,
        "case the whole walk: expected every stored form type in name order, got {walked:?}"
    );
}
