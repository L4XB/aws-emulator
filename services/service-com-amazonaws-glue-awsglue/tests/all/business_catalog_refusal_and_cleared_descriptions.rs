// SPDX-License-Identifier: CC0-1.0

//! Two rules of the Data Catalog's business-metadata surface, over every operation that
//! states them.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.
//!
//! RULE 1 — a refusal this surface words about an ENTITY (`EntityNotFoundException`, an
//! identifier that resolves to nothing, and `AlreadyExistsException`, a name already taken)
//! carries the CATALOG's own answer in the modelled `Message`: the one-member DOCUMENT stating
//! the SENTENCE that refusal states, because the
//! business-metadata resources are served by a catalog behind this API's front end and that
//! front end carries the catalog's answer out as the text of that member. RECORDED: the
//! recorded 400 of the glossary, glossary-term, form-type, asset and asset-type misses, of
//! the taken glossary name and of the asset association all carry
//! `$.Message` = that document. A refusal the front end
//! words ITSELF — `InvalidInputException` over a reference the request named — carries its
//! sentence the same way. The operations of the same catalog whose recorded 400 carries the
//! bare sentence in that member instead — the glossary update, the glossary-term update and
//! the asset's glossary-term disassociation — are `catalog_update_refusal_sentences`'s.
//!
//! RULE 2 — a description an update names as the EMPTY STRING is CLEARED, and every later
//! read omits the member: the business-glossary update takes a description under a member
//! that admits the empty string and reports it under one that does not
//! (`UpdateGlossaryDescription` `length 0..2048` against `MetadataDescription`
//! `length 1..2048`, `UpdateGlossaryTermShortDescription` `length 0..1024` against
//! `GlossaryTermShortDescription` `length 1..1024`, and
//! `UpdateGlossaryTermLongDescription` `length 0..4096` against
//! `GlossaryTermLongDescription` `length 1..4096`, from
//! `smithy_query(query="operation", operation="UpdateGlossary,GetGlossary,
//! UpdateGlossaryTerm,GetGlossaryTerm")`), so the empty value is not a description the record
//! can hold: it is the request to hold none. Where BOTH members are the same shape — an
//! asset's `Description` is `AssetDescription` (`length 0..2048`) on the write and on the read
//! — the empty string is a value this surface stores and reports, which is the row that shows
//! the rule is keyed on the shapes and not on the empty string alone.
//!
//! The suites are tables whose rows differ along what the rules generalise over: the
//! operation stating the refusal and the kind of entity it is about (rule 1), and which
//! description member is cleared, what the record held before and what the update sends
//! (rule 2).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{call, carried_catalog_document, emulator, error_code, ok, stated_message};

/// The `Id` of a created record, which every row addresses the record by afterwards.
fn id_of(operation: &str, body: &Value) -> String {
    body.get("Id")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("{operation} must report an Id, got {body}"))
        .to_string()
}

/// Create one glossary and return the `GlossaryId` the catalog minted.
async fn glossary(router: &MultiServiceRouter, name: &str, description: Option<&str>) -> String {
    let mut request = json!({ "Name": name });
    if let Some(text) = description {
        request["Description"] = json!(text);
    }
    id_of("CreateGlossary", &ok(router, "CreateGlossary", &request).await)
}

/// Create one glossary term under `glossary_id` and return the `GlossaryTermId`.
async fn glossary_term(
    router: &MultiServiceRouter,
    glossary_id: &str,
    name: &str,
    short_description: Option<&str>,
    long_description: Option<&str>,
) -> String {
    let mut request = json!({ "GlossaryIdentifier": glossary_id, "Name": name });
    if let Some(text) = short_description {
        request["ShortDescription"] = json!(text);
    }
    if let Some(text) = long_description {
        request["LongDescription"] = json!(text);
    }
    id_of(
        "CreateGlossaryTerm",
        &ok(router, "CreateGlossaryTerm", &request).await,
    )
}

// ---------------------------------------------------------------------------
// Rule 1: the refusal's Message is the catalog's own body around the sentence
// ---------------------------------------------------------------------------

/// One refusal row: the operation, the request that earns the refusal, the modelled error it
/// must be answered with, and the SENTENCE that refusal states.
struct RefusalRow {
    case: &'static str,
    operation: &'static str,
    request: Value,
    error: &'static str,
    sentence: String,
}

/// Every refusal of this surface reports the catalog's own DOCUMENT stating its SENTENCE as the
/// whole value of the modelled `Message`, whether the catalog behind the front end worded it or
/// the front end itself did.
///
/// The rows differ along the operation that states the refusal (a read, an association and two
/// creates), along the kind of entity the refusal is about (a glossary, a
/// glossary term, an asset, an asset type, a metadata form type) and along the class of
/// refusal (an entity that does not exist, a name already taken, a reference that resolves to
/// nothing).
#[tokio::test]
async fn every_business_catalog_refusal_carries_its_sentence_as_the_message() {
    let router = emulator();

    // The records the collision rows below collide with, and the asset the association rows
    // address.
    let taken_glossary = glossary(&router, "TakenGlossary", Some("as created")).await;
    let taken_term = glossary_term(&router, &taken_glossary, "TakenTerm", None, None).await;
    ok(
        &router,
        "PutAsset",
        &json!({
            "Identifier": "stored-asset",
            "Name": "StoredAsset",
            "AssetTypeIdentifier": "catalog::Table",
            "Forms": {},
        }),
    )
    .await;

    let absent_glossary = "nosuchglossary";
    let absent_term = "nosuchglossaryterm";
    let absent_asset = "no-such-asset";

    let rows: Vec<RefusalRow> = vec![
        RefusalRow {
            case: "a glossary term a read addresses that does not exist",
            operation: "GetGlossaryTerm",
            request: json!({ "Identifier": absent_term }),
            error: "EntityNotFoundException",
            sentence: format!("Business glossary term {absent_term} not found."),
        },
        RefusalRow {
            case: "a glossary a read addresses that does not exist",
            operation: "GetGlossary",
            request: json!({ "Identifier": absent_glossary }),
            error: "EntityNotFoundException",
            sentence: format!("Business glossary {absent_glossary} not found."),
        },
        RefusalRow {
            case: "an asset an association addresses that does not exist",
            operation: "AssociateGlossaryTerms",
            request: json!({
                "AssetIdentifier": absent_asset,
                "GlossaryTermIdentifiers": [&taken_term],
            }),
            error: "EntityNotFoundException",
            sentence: format!("Asset not found: {absent_asset}"),
        },
        RefusalRow {
            case: "an asset a read addresses that does not exist",
            operation: "GetAsset",
            request: json!({ "Identifier": absent_asset }),
            error: "EntityNotFoundException",
            sentence: format!("Asset not found: {absent_asset}"),
        },
        RefusalRow {
            case: "a glossary term an association names that resolves to nothing",
            operation: "AssociateGlossaryTerms",
            request: json!({
                "AssetIdentifier": "stored-asset",
                "GlossaryTermIdentifiers": [absent_term],
            }),
            error: "InvalidInputException",
            sentence: format!("Glossary term not found: {absent_term}"),
        },
        RefusalRow {
            case: "a metadata form type a read addresses that is not registered",
            operation: "GetFormType",
            request: json!({ "Identifier": "NoSuchFormType" }),
            error: "EntityNotFoundException",
            sentence: "Metadata form type NoSuchFormType not found.".to_string(),
        },
        RefusalRow {
            case: "an asset type a read addresses that the catalog does not define",
            operation: "GetAssetType",
            request: json!({ "Identifier": "NoSuchAssetType" }),
            error: "EntityNotFoundException",
            sentence: "Asset type NoSuchAssetType not found.".to_string(),
        },
        RefusalRow {
            case: "a glossary name this account already holds a glossary under",
            operation: "CreateGlossary",
            request: json!({ "Name": "TakenGlossary" }),
            error: "AlreadyExistsException",
            sentence: "A glossary with name 'TakenGlossary' already exists.".to_string(),
        },
        RefusalRow {
            case: "a term name the addressed glossary already holds a term under",
            operation: "CreateGlossaryTerm",
            request: json!({ "GlossaryIdentifier": &taken_glossary, "Name": "TakenTerm" }),
            error: "AlreadyExistsException",
            sentence: format!(
                "A glossary term with name 'TakenTerm' already exists in glossary \
                 '{taken_glossary}'."
            ),
        },
    ];

    for row in &rows {
        let RefusalRow {
            case,
            operation,
            request,
            error,
            sentence,
        } = row;
        let (status, body) = call(&router, operation, request).await;
        assert_eq!(
            status, 400,
            "case {case:?}: {operation} must be refused with 400, got {status} with {body}"
        );
        assert!(
            error_code(&body).ends_with(error),
            "case {case:?}: expected {error}, got {} in {body}",
            error_code(&body)
        );
        // Every class of refusal reports the catalog's own document stating its SENTENCE in
        // the modelled member, whether the catalog behind the front end worded it or the front
        // end itself did.
        let stated = carried_catalog_document(Some(sentence));
        assert_eq!(
            stated_message(&body),
            stated,
            "case {case:?}: expected Message {stated:?}, got {:?}",
            stated_message(&body)
        );
        // The document states the sentence and nothing else, so the sentence a client reads
        // off it is the one this surface worded.
        assert_eq!(
            serde_json::from_str::<Value>(&stated_message(&body))
                .ok()
                .as_ref()
                .and_then(|document| document.get("Message"))
                .and_then(Value::as_str),
            Some(sentence.as_str()),
            "case {case:?}: expected the document to state the sentence {sentence:?}, got {body}"
        );
    }
}

// ---------------------------------------------------------------------------
// Rule 2: an empty description clears the member
// ---------------------------------------------------------------------------

/// One glossary-description row: what the create stored, what the update sends, and the
/// `Description` the update and every later read must report.
struct GlossaryDescriptionRow {
    case: &'static str,
    created_with: Option<&'static str>,
    sent: Value,
    expected: Option<&'static str>,
}

/// An `UpdateGlossary` that names `Description` as the empty string CLEARS it, so the update's
/// own answer and every later `GetGlossary` omit the member; one that names a non-empty value
/// stores it, and one that names no description at all leaves the stored one where it was.
///
/// The rows differ along what the record held before the update (a description, none), along
/// what the update sends (the empty string, one character — the published minimum of the
/// member the answer reports — a longer value, nothing at all) and along whether the update
/// also renames the glossary.
#[tokio::test]
async fn an_empty_glossary_description_clears_it_and_later_reads_omit_it() {
    let router = emulator();

    let rows: Vec<GlossaryDescriptionRow> = vec![
        GlossaryDescriptionRow {
            case: "the empty string over a stored description",
            created_with: Some("as created"),
            sent: json!({ "Description": "" }),
            expected: None,
        },
        GlossaryDescriptionRow {
            case: "the empty string over a record that held none",
            created_with: None,
            sent: json!({ "Description": "" }),
            expected: None,
        },
        GlossaryDescriptionRow {
            case: "the empty string beside a rename",
            created_with: Some("as created"),
            sent: json!({ "Description": "", "Name": "RenamedGlossary" }),
            expected: None,
        },
        GlossaryDescriptionRow {
            // One character is the minimum `MetadataDescription` admits, so this is the
            // shortest description the answer can report.
            case: "a one-character description, the shortest the answer reports",
            created_with: Some("as created"),
            sent: json!({ "Description": "x" }),
            expected: Some("x"),
        },
        GlossaryDescriptionRow {
            case: "a longer description over a stored one",
            created_with: Some("as created"),
            sent: json!({ "Description": "the finance domain's own concepts" }),
            expected: Some("the finance domain's own concepts"),
        },
        GlossaryDescriptionRow {
            case: "no description at all, leaving the stored one",
            created_with: Some("as created"),
            sent: json!({ "Name": "KeptDescription" }),
            expected: Some("as created"),
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let GlossaryDescriptionRow {
            case,
            created_with,
            sent,
            expected,
        } = row;
        let identifier = glossary(&router, &format!("Glossary{index}"), *created_with).await;
        let mut request = sent.clone();
        request["Identifier"] = json!(&identifier);
        let updated = ok(&router, "UpdateGlossary", &request).await;
        assert_eq!(
            updated.get("Description").and_then(Value::as_str),
            *expected,
            "case {case:?}: UpdateGlossary must report {expected:?}, got {updated}"
        );
        let read = ok(
            &router,
            "GetGlossary",
            &json!({ "Identifier": &identifier }),
        )
        .await;
        assert_eq!(
            read.get("Description").and_then(Value::as_str),
            *expected,
            "case {case:?}: GetGlossary must report {expected:?}, got {read}"
        );
    }
}

/// One glossary-term row: what the create stored for each description, what the update sends,
/// and the two descriptions the update and every later read must report.
struct TermDescriptionRow {
    case: &'static str,
    created_short: Option<&'static str>,
    created_long: Option<&'static str>,
    sent: Value,
    expected_short: Option<&'static str>,
    expected_long: Option<&'static str>,
}

/// The same rule over BOTH of a glossary term's descriptions: an `UpdateGlossaryTerm` that
/// names one as the empty string clears that one and leaves the other where it was, and every
/// later `GetGlossaryTerm` omits the cleared member.
///
/// The rows differ along which member the update names (the short one, the long one, both,
/// neither), along what the term held before and along what the update sends (the empty
/// string, one character, a longer value).
#[tokio::test]
async fn an_empty_glossary_term_description_clears_that_member_alone() {
    let router = emulator();
    let glossary_id = glossary(&router, "TermDescriptions", None).await;

    let rows: Vec<TermDescriptionRow> = vec![
        TermDescriptionRow {
            case: "the long description cleared, the short one left alone",
            created_short: Some("short as created"),
            created_long: Some("long as created"),
            sent: json!({ "LongDescription": "" }),
            expected_short: Some("short as created"),
            expected_long: None,
        },
        TermDescriptionRow {
            case: "the short description cleared, the long one left alone",
            created_short: Some("short as created"),
            created_long: Some("long as created"),
            sent: json!({ "ShortDescription": "" }),
            expected_short: None,
            expected_long: Some("long as created"),
        },
        TermDescriptionRow {
            case: "both cleared at once",
            created_short: Some("short as created"),
            created_long: Some("long as created"),
            sent: json!({ "ShortDescription": "", "LongDescription": "" }),
            expected_short: None,
            expected_long: None,
        },
        TermDescriptionRow {
            case: "the long one cleared over a term that held none",
            created_short: None,
            created_long: None,
            sent: json!({ "LongDescription": "" }),
            expected_short: None,
            expected_long: None,
        },
        TermDescriptionRow {
            case: "one cleared and the other written in the same update",
            created_short: Some("short as created"),
            created_long: Some("long as created"),
            sent: json!({ "ShortDescription": "", "LongDescription": "rewritten" }),
            expected_short: None,
            expected_long: Some("rewritten"),
        },
        TermDescriptionRow {
            // One character is the minimum `GlossaryTermShortDescription` and
            // `GlossaryTermLongDescription` admit.
            case: "one-character descriptions, the shortest the answer reports",
            created_short: Some("short as created"),
            created_long: Some("long as created"),
            sent: json!({ "ShortDescription": "s", "LongDescription": "l" }),
            expected_short: Some("s"),
            expected_long: Some("l"),
        },
        TermDescriptionRow {
            case: "neither named, leaving both as created",
            created_short: Some("short as created"),
            created_long: Some("long as created"),
            sent: json!({ "Name": "RenamedTerm" }),
            expected_short: Some("short as created"),
            expected_long: Some("long as created"),
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let TermDescriptionRow {
            case,
            created_short,
            created_long,
            sent,
            expected_short,
            expected_long,
        } = row;
        let identifier = glossary_term(
            &router,
            &glossary_id,
            &format!("Term{index}"),
            *created_short,
            *created_long,
        )
        .await;
        let mut request = sent.clone();
        request["Identifier"] = json!(&identifier);
        let updated = ok(&router, "UpdateGlossaryTerm", &request).await;
        let read = ok(
            &router,
            "GetGlossaryTerm",
            &json!({ "Identifier": &identifier }),
        )
        .await;
        for (label, body) in [("UpdateGlossaryTerm", &updated), ("GetGlossaryTerm", &read)] {
            assert_eq!(
                body.get("ShortDescription").and_then(Value::as_str),
                *expected_short,
                "case {case:?}: {label} must report ShortDescription {expected_short:?}, \
                 got {body}"
            );
            assert_eq!(
                body.get("LongDescription").and_then(Value::as_str),
                *expected_long,
                "case {case:?}: {label} must report LongDescription {expected_long:?}, got {body}"
            );
        }
    }
}

/// The other side of the rule: where the member a write takes a description in and the member
/// a read reports it in are the SAME shape, the empty string is a description this surface
/// stores and reports rather than a request to hold none.
///
/// An asset's `Description` is `AssetDescription` (`length 0..2048`) on `UpdateAsset`'s input
/// and on `GetAsset`'s output alike, so an update naming it empty leaves the asset carrying
/// the empty description. The rows differ along what the put stored and what the update sends.
#[tokio::test]
async fn an_empty_asset_description_is_stored_because_the_read_reports_one() {
    let router = emulator();

    // (case, the description the put stored, the description the update sends, what is read)
    let rows: Vec<(&str, Option<&str>, &str, &str)> = vec![
        ("the empty string over a stored description", Some("as put"), "", ""),
        ("the empty string over an asset that held none", None, "", ""),
        ("a value over the empty string", Some(""), "described", "described"),
    ];

    for (index, (case, stored, sent, expected)) in rows.iter().enumerate() {
        let identifier = format!("asset-{index}");
        let mut put = json!({
            "Identifier": &identifier,
            "Name": "DescribedAsset",
            "AssetTypeIdentifier": "catalog::Table",
            "Forms": {},
        });
        if let Some(description) = stored {
            put["Description"] = json!(description);
        }
        ok(&router, "PutAsset", &put).await;
        let updated = ok(
            &router,
            "UpdateAsset",
            &json!({ "Identifier": &identifier, "Description": sent }),
        )
        .await;
        assert_eq!(
            updated.get("Description").and_then(Value::as_str),
            Some(*expected),
            "case {case:?}: UpdateAsset must report {expected:?}, got {updated}"
        );
        let read = ok(&router, "GetAsset", &json!({ "Identifier": &identifier })).await;
        assert_eq!(
            read.get("Description").and_then(Value::as_str),
            Some(*expected),
            "case {case:?}: GetAsset must report {expected:?}, got {read}"
        );
    }
}
