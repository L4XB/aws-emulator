// SPDX-License-Identifier: CC0-1.0

//! How the business-metadata catalog refuses a request that TARGETS an item inside one of an
//! asset's iterable forms when that item is not there.
//!
//! RULE: `IterableFormName` and `ItemIdentifier` name one target together ("the identifier of the
//! item within the iterable form. Required when iterableFormName is specified" —
//! `smithy_query(query="operation",operation="PutAttachment")`), and a form name this catalog
//! supports names a form it serves, so what such a request has left to resolve is the ITEM: an
//! identifier the asset's form holds no item under names an entity that does not exist and is
//! refused with the operation's modelled `EntityNotFoundException` at HTTP 400, in a sentence
//! that names THAT ITEM — the identifier copied from the request as its only variable part —
//! rather than the form, which the catalog does serve, or the asset, which exists.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is asserted
//! is HTTP behaviour and not a direct call into a handler.
//!
//! The rows differ along what the rule generalises over: the operation (the attachment write, the
//! attachment delete and the two glossary term operations), the supported form name the item is
//! looked for in, and how the identifier is spelled (a word, one with digits and underscores, a
//! single character, and one at the published 1087-character ceiling).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{call, emulator, error_code, error_message, ok, written_as_reported};

/// The published maximum of an item identifier: "len 1..1087" on `ItemIdentifier`
/// (`smithy_query(query="shape",shape="ItemIdentifier")`).
const MAX_ITEM_IDENTIFIER_LENGTH: usize = 1087;

/// The iterable forms this catalog serves, as the refusal of an unsupported name lists them
/// (`crate::state::SUPPORTED_ITERABLE_FORMS`): each of them names a form this surface supports,
/// so inside each of them it is the item that has to resolve.
const SUPPORTED_FORMS: [&str; 3] = ["columns", "fields", "tags"];

/// The asset type every asset below is an instance of: a definition of the catalog's own, which
/// needs no registration.
const CATALOG_ASSET_TYPE: &str = "catalog::Table";

/// A form type of the catalog's own namespace, which needs no registration either.
const CATALOG_FORM_TYPE: &str = "catalog::Resource";

/// The sentence this surface refuses an absent item with: the fixed text around the identifier
/// the request asked for, which is its only variable part.
fn item_not_found(item_identifier: &str) -> String {
    format!("Item '{item_identifier}' not found")
}

/// Store one asset and answer the identifier it is held under.
async fn given_asset(router: &MultiServiceRouter, identifier: &str) -> String {
    ok(
        router,
        "PutAsset",
        &written_as_reported(&json!({
            "Identifier": identifier,
            "Name": "Targeted",
            "AssetTypeId": CATALOG_ASSET_TYPE,
            "Forms": {},
        })),
    )
    .await;
    identifier.to_string()
}

/// One glossary term this account holds, for the association and the disassociation to name.
async fn given_glossary_term(router: &MultiServiceRouter) -> String {
    let glossary = ok(router, "CreateGlossary", &json!({ "Name": "ItemGlossary" })).await;
    let glossary_id = glossary["Id"]
        .as_str()
        .expect("the create must mint an Id")
        .to_string();
    let term = ok(
        router,
        "CreateGlossaryTerm",
        &json!({ "GlossaryIdentifier": glossary_id, "Name": "ItemTerm" }),
    )
    .await;
    term["Id"]
        .as_str()
        .expect("the create must mint an Id")
        .to_string()
}

/// Every operation that TARGETS an item inside an iterable form, as the request each of them
/// sends for one asset, one form name and one item identifier.
fn targeting(
    asset: &str,
    term: &str,
    iterable_form_name: &str,
    item_identifier: &str,
) -> Vec<(&'static str, &'static str, Value)> {
    let target = json!({
        "AssetIdentifier": asset,
        "IterableFormName": iterable_form_name,
        "ItemIdentifier": item_identifier,
    });
    let attachment = json!({
        "AttachmentName": "itemNote",
        "Content": "{\"priority\":\"high\"}",
        "FormTypeIdentifier": CATALOG_FORM_TYPE,
    });
    let terms = json!({ "GlossaryTermIdentifiers": [term] });
    vec![
        ("the attachment write", "PutAttachment", merged(&[&target, &attachment])),
        ("the attachment delete", "DeleteAttachment", merged(&[&target, &json!({ "AttachmentName": "itemNote" })])),
        (
            "the glossary term association",
            "AssociateGlossaryTerms",
            merged(&[&target, &terms]),
        ),
        (
            "the glossary term disassociation",
            "DisassociateGlossaryTerms",
            merged(&[&target, &terms]),
        ),
    ]
}

/// One request object carrying every member of `parts`, in order.
fn merged(parts: &[&Value]) -> Value {
    let mut request = serde_json::Map::new();
    for part in parts {
        for (member, value) in part.as_object().expect("each part is an object") {
            request.insert(member.clone(), value.clone());
        }
    }
    Value::Object(request)
}

/// RULE: inside a form this catalog serves, an identifier the asset holds no item under is the
/// modelled miss NAMING THAT ITEM — whichever operation targeted it, in whichever form, however
/// the identifier is spelled — and nothing is written.
#[tokio::test]
async fn an_absent_item_inside_a_supported_form_is_refused_naming_that_item() {
    let router = emulator();
    let asset = given_asset(&router, "item-target-asset").await;
    let term = given_glossary_term(&router).await;

    // (case, the identifier the request targets)
    let identifiers: Vec<(&str, String)> = vec![
        ("a word", "order_id".to_string()),
        ("digits and underscores", "column_12_b".to_string()),
        ("a single character", "c".to_string()),
        (
            "an identifier at the published ceiling",
            "i".repeat(MAX_ITEM_IDENTIFIER_LENGTH),
        ),
    ];

    for iterable_form_name in SUPPORTED_FORMS {
        for (identifier_case, item_identifier) in &identifiers {
            for (operation_case, operation, request) in
                targeting(&asset, &term, iterable_form_name, item_identifier)
            {
                let case = format!("{identifier_case} in {iterable_form_name:?}, {operation_case}");
                let (status, body) = call(&router, operation, &request).await;
                assert_eq!(
                    status, 400,
                    "case {case:?}: expected 400, got {status} with {body}"
                );
                assert!(
                    error_code(&body).ends_with("EntityNotFoundException"),
                    "case {case:?}: an item that is not there is a miss, got {:?} in {body}",
                    error_code(&body)
                );
                let expected = item_not_found(item_identifier);
                assert_eq!(
                    error_message(&body),
                    expected,
                    "case {case:?}: expected the absent item to be named, got {:?}",
                    error_message(&body)
                );
                // The sentence is about the ITEM: the form this catalog does serve and the asset
                // that exists are named nowhere in it.
                assert!(
                    !error_message(&body).contains(iterable_form_name)
                        && !error_message(&body).contains(&asset),
                    "case {case:?}: the refusal must name neither the form nor the asset, got \
                     {:?}",
                    error_message(&body)
                );
            }
        }
    }

    // None of those requests wrote anything: the asset still carries no attachment and no
    // glossary term.
    let read = ok(&router, "GetAsset", &json!({ "Identifier": &asset })).await;
    assert_eq!(
        read.get("Attachments"),
        Some(&json!({})),
        "a refused request must write nothing, got {read}"
    );
    assert_eq!(
        read["GlossaryTerms"].as_array().map(Vec::len).unwrap_or(0),
        0,
        "a refused request must associate nothing, got {read}"
    );
}

/// RULE: the refusal states the identifier THIS request sent, so two requests that differ only
/// in the item they name are refused in two different sentences — the identifier is the
/// sentence's one variable part and is echoed exactly as sent, whatever else the request carries.
#[tokio::test]
async fn the_refusal_states_the_identifier_this_request_sent() {
    let router = emulator();
    let asset = given_asset(&router, "echoed-item-asset").await;
    let term = given_glossary_term(&router).await;

    // Two identifiers that differ only in their last character, asked for under the same form:
    // each refusal names its own.
    for item_identifier in ["order_id", "order_ie"] {
        for (operation_case, operation, request) in
            targeting(&asset, &term, "columns", item_identifier)
        {
            let (status, body) = call(&router, operation, &request).await;
            assert_eq!(
                status, 400,
                "case {item_identifier:?}, {operation_case}: expected 400, got {status} with \
                 {body}"
            );
            assert_eq!(
                error_message(&body),
                item_not_found(item_identifier),
                "case {item_identifier:?}, {operation_case}: the refusal must echo the identifier \
                 this request sent, got {:?}",
                error_message(&body)
            );
        }
    }
}
