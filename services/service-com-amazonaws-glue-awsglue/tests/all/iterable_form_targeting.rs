// SPDX-License-Identifier: CC0-1.0

//! How the business-metadata catalog's attachment surface reads the ITERABLE-FORM target, the
//! form type an attachment is held to, and the ceiling on an asset's glossary terms.
//!
//! Three rules, each asserted over a set of inputs:
//!
//! * `IterableFormName` and `ItemIdentifier` name ONE target together ("Required when
//!   iterableFormName is specified" — `smithy_query(query="operation",
//!   operation="PutAttachment")`), so a request carrying one without the other names no target
//!   at all and is refused with the operation's modelled `InvalidInputException` stating that
//!   rule about the pair;
//! * an `IterableFormName` outside the set this catalog supports names no iterable form at all,
//!   so the request is refused as invalid input naming the supported set, while inside a
//!   SUPPORTED form what is resolved is the ITEM — an identifier that form holds no item under is
//!   the modelled `EntityNotFoundException` naming that item, the refusal that mis-signals
//!   nothing, because such an item could be written later;
//! * an attachment's content is held to the schema of a form type, so a write naming none is
//!   refused rather than stored unchecked.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.
//!
//! The rows differ along what each rule generalises over: the operation (the attachment write
//! and the attachment delete), which half of the target pair the request carries, and the form
//! name (each supported name, an unknown one, a namespace-qualified one, one at the published
//! length bound and one past it).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{call, emulator, error_code, error_message, ok, written_as_reported};

/// The published maximum of `IterableFormName`: "len 1..256"
/// (`smithy_query(query="shape",shape="IterableFormName")`).
const MAX_ITERABLE_FORM_NAME_LENGTH: usize = 256;

/// The asset type every asset below is an instance of: a definition of the catalog's own.
const CATALOG_ASSET_TYPE: &str = "catalog::Table";

/// A form type of the catalog's own namespace, which needs no registration.
const CATALOG_FORM_TYPE: &str = "catalog::Resource";

/// The sentence this surface refuses a request carrying one half of the target pair with.
const PAIRING_RULE: &str = "Both iterableFormName and itemIdentifier must be present to target \
                            an item within an iterable form, or both be absent to target the \
                            asset.";

/// The iterable forms this catalog supports, as the refusal of an unsupported name lists them
/// (`crate::state::SUPPORTED_ITERABLE_FORMS`).
const SUPPORTED: [&str; 3] = ["columns", "fields", "tags"];

/// The sentence a name outside [`SUPPORTED`] is refused with.
fn unknown_iterable_form(name: &str) -> String {
    format!("Unknown iterable form: {name}. Supported: columns, fields, tags")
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

/// The attachment write and the attachment delete, each as a request naming `members` beside the
/// asset it addresses.
fn targeting(asset: &str, members: &Value) -> Vec<(&'static str, &'static str, Value)> {
    let mut put = json!({
        "AssetIdentifier": asset,
        "AttachmentName": "audit",
        "Content": "{}",
        "FormTypeId": CATALOG_FORM_TYPE,
    });
    let mut delete = json!({ "AssetIdentifier": asset, "AttachmentName": "audit" });
    for request in [&mut put, &mut delete] {
        for (member, value) in members.as_object().expect("the row's members are an object") {
            request
                .as_object_mut()
                .expect("the request is an object")
                .insert(member.clone(), value.clone());
        }
    }
    vec![
        ("the attachment write", "PutAttachment", put),
        ("the attachment delete", "DeleteAttachment", delete),
    ]
}

/// RULE: one half of the target pair without the other names no target, so the request is
/// refused as invalid input stating the rule about the pair, and nothing is written.
#[tokio::test]
async fn one_half_of_the_iterable_form_target_is_refused_with_the_pairing_rule() {
    let router = emulator();
    let asset = given_asset(&router, "pairing-asset").await;

    // (case, the half the request carries)
    let halves: Vec<(&str, Value)> = vec![
        ("a supported form name with no item", json!({ "IterableFormName": "columns" })),
        ("another supported form name with no item", json!({ "IterableFormName": "tags" })),
        ("an unknown form name with no item", json!({ "IterableFormName": "Lineitems" })),
        ("an item with no form name", json!({ "ItemIdentifier": "column_1" })),
        (
            "an item identifier at its published bound with no form name",
            json!({ "ItemIdentifier": "i".repeat(1087) }),
        ),
    ];

    for (half_case, members) in &halves {
        for (operation_case, operation, request) in targeting(&asset, members) {
            let case = format!("{half_case}, {operation_case}");
            let (status, body) = call(&router, operation, &written_as_reported(&request)).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected 400, got {status} with {body}"
            );
            assert!(
                error_code(&body).contains("InvalidInputException"),
                "case {case:?}: expected InvalidInputException, got {}",
                error_code(&body)
            );
            assert_eq!(
                error_message(&body),
                PAIRING_RULE,
                "case {case:?}: unexpected refusal wording, got {body}"
            );
        }
    }

    // Nothing any of those requests named was written: the asset still carries no attachment.
    let read = ok(&router, "GetAsset", &json!({ "Identifier": &asset })).await;
    assert_eq!(
        read.get("Attachments"),
        Some(&json!({})),
        "a refused request must write nothing, got {read}"
    );
}

/// RULE: an `IterableFormName` outside the supported set is a bad REQUEST and names the set,
/// while inside a supported form the resolution is of the ITEM, so an identifier that form holds
/// no item under is the surface's own miss, naming that item.
#[tokio::test]
async fn an_iterable_form_outside_the_supported_set_is_refused_as_invalid_input() {
    let router = emulator();
    let asset = given_asset(&router, "iterable-form-asset").await;

    // (case, the form name, whether this catalog supports it)
    let mut rows: Vec<(String, String, bool)> = SUPPORTED
        .iter()
        .map(|name| (format!("the supported form {name:?}"), (*name).to_string(), true))
        .collect();
    rows.extend([
        (
            "an unknown name".to_string(),
            "Lineitems".to_string(),
            false,
        ),
        (
            "a supported name under another case".to_string(),
            "Columns".to_string(),
            false,
        ),
        (
            "a namespace-qualified name".to_string(),
            "Orders::Lineitems".to_string(),
            false,
        ),
        (
            "an unknown name at the published length bound".to_string(),
            format!("c{}", "o".repeat(MAX_ITERABLE_FORM_NAME_LENGTH - 1)),
            false,
        ),
    ]);

    for (case, form_name, supported) in &rows {
        let members = json!({ "IterableFormName": form_name, "ItemIdentifier": "column_1" });
        for (operation_case, operation, request) in targeting(&asset, &members) {
            let case = format!("{case}, {operation_case}");
            let (status, body) = call(&router, operation, &written_as_reported(&request)).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected 400, got {status} with {body}"
            );
            if *supported {
                assert!(
                    error_code(&body).contains("EntityNotFoundException"),
                    "case {case:?}: an item a supported form holds nothing under is a miss, got \
                     {body}"
                );
                assert_eq!(
                    error_message(&body),
                    "Item 'column_1' not found",
                    "case {case:?}: unexpected miss wording, got {body}"
                );
            } else {
                assert!(
                    error_code(&body).contains("InvalidInputException"),
                    "case {case:?}: an unsupported form name is a bad request, got {body}"
                );
                assert_eq!(
                    error_message(&body),
                    unknown_iterable_form(form_name),
                    "case {case:?}: unexpected refusal wording, got {body}"
                );
            }
        }
    }

    // A name PAST the published bound breaks the member's own constraint, which is refused
    // before the handler reads it at all: the clause names the member and the requirement.
    let past_bound = format!("c{}", "o".repeat(MAX_ITERABLE_FORM_NAME_LENGTH));
    let members = json!({ "IterableFormName": past_bound, "ItemIdentifier": "column_1" });
    for (operation_case, operation, request) in targeting(&asset, &members) {
        let (status, body) = call(&router, operation, &written_as_reported(&request)).await;
        assert_eq!(
            status, 400,
            "case a form name past the bound, {operation_case}: expected 400, got {status} with \
             {body}"
        );
        assert_eq!(
            error_message(&body),
            format!(
                "1 validation error detected: Value at 'iterableFormName' failed to satisfy \
                 constraint: Member must have length less than or equal to \
                 {MAX_ITERABLE_FORM_NAME_LENGTH}"
            ),
            "case a form name past the bound, {operation_case}: expected the validator's own \
             clause, got {body}"
        );
    }
}

/// RULE: an attachment's content is held to the schema of a form type, so a write that names
/// none is refused and nothing is stored.
#[tokio::test]
async fn an_attachment_write_without_a_form_type_is_refused() {
    let router = emulator();
    let asset = given_asset(&router, "form-typed-asset").await;

    // (case, the request, whether it must be served)
    let rows: Vec<(&str, Value, bool)> = vec![
        (
            "no form type member at all",
            json!({
                "AssetIdentifier": &asset,
                "AttachmentName": "auditNote",
                "Content": "{\"note\":\"n\"}",
            }),
            false,
        ),
        (
            "no form type beside a client token",
            json!({
                "AssetIdentifier": &asset,
                "AttachmentName": "auditNote",
                "Content": "{\"note\":\"n\"}",
                "ClientToken": "a-token",
            }),
            false,
        ),
        (
            "a form type of the catalog's own namespace",
            json!({
                "AssetIdentifier": &asset,
                "AttachmentName": "auditNote",
                "Content": "{\"note\":\"n\"}",
                "FormTypeIdentifier": CATALOG_FORM_TYPE,
            }),
            true,
        ),
        (
            "the same form type under the member name the CLI spells",
            json!({
                "AssetIdentifier": &asset,
                "AttachmentName": "auditNote",
                "Content": "{\"note\":\"n\"}",
                "FormTypeId": CATALOG_FORM_TYPE,
            }),
            true,
        ),
    ];

    for (case, request, served) in &rows {
        let (status, body) = call(&router, "PutAttachment", request).await;
        if *served {
            assert_eq!(
                status, 200,
                "case {case:?}: the write must be served, got {status} with {body}"
            );
            continue;
        }
        assert_eq!(
            status, 400,
            "case {case:?}: the write must be refused, got {status} with {body}"
        );
        assert!(
            error_code(&body).contains("InvalidInputException"),
            "case {case:?}: expected InvalidInputException, got {body}"
        );
        assert_eq!(
            error_message(&body),
            "formTypeIdentifier is required",
            "case {case:?}: unexpected refusal wording, got {body}"
        );
    }
}

/// RULE: an asset holds at most the number of glossary terms the association's own list is
/// bounded by ("len 1..10" on `AssociateGlossaryTermsRequest$GlossaryTermIdentifiers`), and an
/// association that would take it past that ceiling is refused stating the limit.
#[tokio::test]
async fn an_association_past_the_ceiling_states_the_limit() {
    let router = emulator();
    let asset = given_asset(&router, "term-limited-asset").await;
    let glossary = ok(&router, "CreateGlossary", &json!({ "Name": "LimitGlossary" })).await;
    let glossary_id = glossary["Id"]
        .as_str()
        .expect("the create must mint an Id")
        .to_string();

    let mut held: Vec<String> = Vec::new();
    for index in 0..10 {
        let term = ok(
            &router,
            "CreateGlossaryTerm",
            &json!({ "GlossaryIdentifier": &glossary_id, "Name": format!("Held{index}") }),
        )
        .await;
        held.push(
            term["Id"]
                .as_str()
                .expect("the create must mint an Id")
                .to_string(),
        );
    }
    ok(
        &router,
        "AssociateGlossaryTerms",
        &json!({ "AssetIdentifier": &asset, "GlossaryTermIdentifiers": &held }),
    )
    .await;

    // One more term, asked for in each of the ways a request can ask: alone, and beside terms
    // the asset already carries.
    let extra = ok(
        &router,
        "CreateGlossaryTerm",
        &json!({ "GlossaryIdentifier": &glossary_id, "Name": "OneMore" }),
    )
    .await;
    let extra_id = extra["Id"].as_str().expect("the create must mint an Id");

    let rows: Vec<(&str, Vec<String>)> = vec![
        ("the eleventh term alone", vec![extra_id.to_string()]),
        (
            "the eleventh term beside two the asset holds",
            vec![held[0].clone(), held[1].clone(), extra_id.to_string()],
        ),
    ];
    for (case, identifiers) in &rows {
        let (status, body) = call(
            &router,
            "AssociateGlossaryTerms",
            &json!({ "AssetIdentifier": &asset, "GlossaryTermIdentifiers": identifiers }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status} with {body}"
        );
        assert!(
            error_code(&body).contains("InvalidInputException"),
            "case {case:?}: expected InvalidInputException, got {body}"
        );
        assert_eq!(
            error_message(&body),
            "Cannot exceed 10 associated glossary terms per asset",
            "case {case:?}: unexpected refusal wording, got {body}"
        );
    }

    // The ceiling is on the UNION, so re-associating terms the asset already carries is still
    // served however full it is.
    let served = ok(
        &router,
        "AssociateGlossaryTerms",
        &json!({ "AssetIdentifier": &asset, "GlossaryTermIdentifiers": [&held[0]] }),
    )
    .await;
    assert_eq!(
        served.get("GlossaryTerms").and_then(Value::as_array).map(Vec::len),
        Some(held.len()),
        "re-associating a held term must leave the set as it is, got {served}"
    );
}
