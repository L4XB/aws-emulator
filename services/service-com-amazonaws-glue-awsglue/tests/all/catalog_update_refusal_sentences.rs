// SPDX-License-Identifier: CC0-1.0

//! The member a refusal of the business-metadata catalog's record UPDATES states its text in,
//! end to end over HTTP.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.
//!
//! RULE: which member a refusal of this catalog states its SENTENCE in belongs to the OPERATION
//! that answered, not to the catalog as a whole: the operations recorded carrying the catalog's
//! own refusal DOCUMENT report `{"Message":"<sentence>"}` in the modelled `Message` (the reads,
//! the creates and the attachment writes — `crate::catalog_entity_refusal_envelope` and
//! `crate::metadata_front_door_refusal_documents` hold those), while the glossary update, the
//! glossary-term update and the disassociation of an asset's glossary terms state the SENTENCE
//! in that member itself, with nothing wrapping it and no lowercase `message` beside it —
//! exactly as every other surface of this service states a refusal. RECORDED, per operation:
//! the recorded 400 of each of those three carries `$.Message` = the bare sentence. No class of
//! call separates the two sets — the attachment write and delete change a stored asset as the
//! disassociation does and are recorded carrying the document — so the set is read off the
//! recordings alone.
//!
//! Each sentence is fixed text over the one identifier the REQUEST carried
//! (`smithy_query(query="operation", operation="UpdateGlossary,UpdateGlossaryTerm,
//! DisassociateGlossaryTerms")`: `Identifier` is a `GlossaryId`/`GlossaryTermId` and
//! `AssetIdentifier` an `AssetId`, each `@required`), and every one of the three models
//! `EntityNotFoundException` (errorKind client, httpError 400).
//!
//! The rows differ along what the rule generalises over: which operation states the refusal,
//! which kind of record it is about (a glossary, a glossary term, an asset), the FORM of the
//! identifier that resolved to nothing (a plain one, one at the modelled maximum length, one
//! carrying the characters a JSON string has to escape, one punctuated the way an asset
//! identifier may be, and one this catalog itself MINTED and then dropped) and which members the
//! request carried beside it (a rename, a description cleared, a partial update, a term list).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{
    as_an_sdk_reports_it, call, carried_catalog_document, constraint_message, emulator,
    error_code, ok, stated_message,
};

/// `GlossaryId`'s and `GlossaryTermId`'s modelled maximum
/// (`smithy_query(query="operation", operation="UpdateGlossary")`: `@length 1..36`), which one
/// row addresses a glossary at.
const GLOSSARY_ID_MAX_CHARS: usize = 36;

/// The asset type every asset below is stored under: a definition of the catalog's own, which
/// needs no registration.
const CATALOG_ASSET_TYPE: &str = "catalog::Table";

/// What [`constraint_message`] answers for a body carrying no lowercase `message` at all, which
/// is what a refusal of one of these operations carries.
const NO_CARRIED_MESSAGE: &str = "<no message>";

/// One refusal row: the operation, the request that earns the refusal, the modelled class it
/// must be answered with, and the SENTENCE that refusal states.
struct RefusalRow {
    case: &'static str,
    operation: &'static str,
    request: Value,
    error: &'static str,
    sentence: String,
}

/// The `Id` a create of the catalog minted, which the rows address the record by afterwards.
fn id_of(operation: &str, body: &Value) -> String {
    body.get("Id")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("{operation} must report an Id, got {body}"))
        .to_string()
}

/// Create one glossary and answer the `GlossaryId` the catalog minted.
async fn glossary(router: &MultiServiceRouter, name: &str) -> String {
    id_of(
        "CreateGlossary",
        &ok(router, "CreateGlossary", &json!({ "Name": name })).await,
    )
}

/// Create one glossary term under `glossary_id` and answer the `GlossaryTermId`.
async fn glossary_term(router: &MultiServiceRouter, glossary_id: &str, name: &str) -> String {
    id_of(
        "CreateGlossaryTerm",
        &ok(
            router,
            "CreateGlossaryTerm",
            &json!({ "GlossaryIdentifier": glossary_id, "Name": name }),
        )
        .await,
    )
}

/// Store one asset, so the rows that address one run against a catalog that holds it.
async fn put_asset(router: &MultiServiceRouter, identifier: &str) {
    ok(
        router,
        "PutAsset",
        &json!({
            "Identifier": identifier,
            "Name": "StoredAsset",
            "AssetTypeIdentifier": CATALOG_ASSET_TYPE,
            "Forms": {},
        }),
    )
    .await;
}

/// RULE: a refusal of one of the catalog's record updates states its SENTENCE in the modelled
/// `Message` itself — not a document re-encoding it — and carries no lowercase `message`
/// beside it, so the one text a client is told is that sentence whichever member it reads.
#[tokio::test]
async fn a_catalog_update_refusal_states_its_sentence_in_the_modelled_member() {
    let router = emulator();

    // The glossary term the disassociation rows name, which exists: what those rows address
    // that does NOT is the asset.
    let held_glossary = glossary(&router, "HeldGlossary").await;
    let held_term = glossary_term(&router, &held_glossary, "HeldTerm").await;

    // A glossary and a term the catalog MINTED identifiers for and then dropped, so two rows
    // address a record this catalog itself issued rather than one it never held.
    let gone_glossary = glossary(&router, "DroppedGlossary").await;
    let gone_term = glossary_term(&router, &gone_glossary, "DroppedTerm").await;
    ok(
        &router,
        "DeleteGlossaryTerm",
        &json!({ "Identifier": &gone_term }),
    )
    .await;
    ok(
        &router,
        "DeleteGlossary",
        &json!({ "Identifier": &gone_glossary }),
    )
    .await;

    // The identifiers nothing is held under, each a different FORM of the one a request may
    // carry: a plain one, one at the glossary identifier's modelled maximum, one carrying the
    // characters a JSON string has to escape, and an asset identifier punctuated the way its
    // modelled type admits.
    let absent_glossary = "nosuchglossary";
    let longest_glossary: String = "g".repeat(GLOSSARY_ID_MAX_CHARS);
    let absent_term = "nosuchglossaryterm";
    let escaping_term = r#"no"such\term{"Message":"nested"}"#;
    let absent_asset = "no-such-asset";
    let punctuated_asset = "proj:docs/guide.v2_final";

    let rows: Vec<RefusalRow> = vec![
        RefusalRow {
            case: "a rename addressing a glossary that does not exist",
            operation: "UpdateGlossary",
            request: json!({ "Identifier": absent_glossary, "Name": "Renamed" }),
            error: "EntityNotFoundException",
            sentence: format!("Business glossary {absent_glossary} not found."),
        },
        RefusalRow {
            case: "an update addressing a glossary at the identifier's modelled maximum",
            operation: "UpdateGlossary",
            request: json!({ "Identifier": &longest_glossary, "Name": "Renamed" }),
            error: "EntityNotFoundException",
            sentence: format!("Business glossary {longest_glossary} not found."),
        },
        RefusalRow {
            case: "an update clearing the description of a glossary that does not exist",
            operation: "UpdateGlossary",
            request: json!({ "Identifier": absent_glossary, "Description": "" }),
            error: "EntityNotFoundException",
            sentence: format!("Business glossary {absent_glossary} not found."),
        },
        RefusalRow {
            case: "a rename addressing the glossary identifier the catalog minted and dropped",
            operation: "UpdateGlossary",
            request: json!({ "Identifier": &gone_glossary, "Name": "Renamed" }),
            error: "EntityNotFoundException",
            sentence: format!("Business glossary {gone_glossary} not found."),
        },
        RefusalRow {
            case: "a rename addressing a glossary term that does not exist",
            operation: "UpdateGlossaryTerm",
            request: json!({ "Identifier": absent_term, "Name": "Renamed" }),
            error: "EntityNotFoundException",
            sentence: format!("Business glossary term {absent_term} not found."),
        },
        RefusalRow {
            case: "a partial update addressing a glossary term that does not exist",
            operation: "UpdateGlossaryTerm",
            request: json!({ "Identifier": absent_term, "ShortDescription": "only this" }),
            error: "EntityNotFoundException",
            sentence: format!("Business glossary term {absent_term} not found."),
        },
        RefusalRow {
            case: "an update addressing a term identifier carrying what a JSON string escapes",
            operation: "UpdateGlossaryTerm",
            request: json!({ "Identifier": escaping_term, "Name": "Renamed" }),
            error: "EntityNotFoundException",
            sentence: format!("Business glossary term {escaping_term} not found."),
        },
        RefusalRow {
            case: "an update addressing the term identifier the catalog minted and dropped",
            operation: "UpdateGlossaryTerm",
            request: json!({ "Identifier": &gone_term, "LongDescription": "" }),
            error: "EntityNotFoundException",
            sentence: format!("Business glossary term {gone_term} not found."),
        },
        RefusalRow {
            case: "a disassociation addressing an asset that does not exist",
            operation: "DisassociateGlossaryTerms",
            request: json!({
                "AssetIdentifier": absent_asset,
                "GlossaryTermIdentifiers": [&held_term],
            }),
            error: "EntityNotFoundException",
            sentence: format!("Asset not found: {absent_asset}"),
        },
        RefusalRow {
            case: "a disassociation addressing a punctuated asset identifier nothing is held \
                   under",
            operation: "DisassociateGlossaryTerms",
            request: json!({
                "AssetIdentifier": punctuated_asset,
                "GlossaryTermIdentifiers": [&held_term],
            }),
            error: "EntityNotFoundException",
            sentence: format!("Asset not found: {punctuated_asset}"),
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
        // The modelled member states the sentence, whole and unwrapped.
        assert_eq!(
            stated_message(&body),
            *sentence,
            "case {case:?}: expected the modelled Message to state {sentence:?}, got {body}"
        );
        // It is prose, not a document a client would have to decode a second time.
        assert!(
            serde_json::from_str::<Value>(&stated_message(&body))
                .ok()
                .filter(Value::is_object)
                .is_none(),
            "case {case:?}: expected prose, got the document {:?}",
            stated_message(&body)
        );
        // Nothing is stated beside it, so the one text a client is told is that sentence.
        assert_eq!(
            constraint_message(&body),
            NO_CARRIED_MESSAGE,
            "case {case:?}: this refusal carries no lowercase message, got {body}"
        );
        assert_eq!(
            as_an_sdk_reports_it(&body),
            *sentence,
            "case {case:?}: expected every SDK to report {sentence:?}, got {body}"
        );
    }
}

/// RULE (the other side of the one above): the operations of the SAME catalog recorded carrying
/// its refusal document still report that document, so the rule is keyed on the operation and
/// the change is not a flip of the whole surface.
///
/// The rows differ along the operation and along the kind of record the refusal is about.
#[tokio::test]
async fn the_catalogs_other_operations_still_report_its_refusal_document() {
    let router = emulator();

    let absent_glossary = "nosuchglossary";
    let absent_term = "nosuchglossaryterm";
    let absent_asset = "no-such-asset";

    // (case, the operation, the request, the sentence the catalog states)
    let rows: Vec<(&str, &str, Value, String)> = vec![
        (
            "a glossary a read addresses that does not exist",
            "GetGlossary",
            json!({ "Identifier": absent_glossary }),
            format!("Business glossary {absent_glossary} not found."),
        ),
        (
            "a glossary term a read addresses that does not exist",
            "GetGlossaryTerm",
            json!({ "Identifier": absent_term }),
            format!("Business glossary term {absent_term} not found."),
        ),
        (
            "an asset a read addresses that does not exist",
            "GetAsset",
            json!({ "Identifier": absent_asset }),
            format!("Asset not found: {absent_asset}"),
        ),
        (
            "an attachment write whose target asset does not exist",
            "PutAttachment",
            json!({
                "AssetIdentifier": absent_asset,
                "AttachmentName": "audit",
                "FormTypeIdentifier": "NoteForm",
                "Content": "{}",
            }),
            format!("Asset not found: {absent_asset}"),
        ),
    ];

    ok(
        &router,
        "PutFormType",
        &json!({ "Name": "NoteForm", "Schema": "structure NoteForm { note: String }" }),
    )
    .await;

    for (case, operation, request, sentence) in rows {
        let (status, body) = call(&router, operation, &request).await;
        assert_eq!(
            status, 400,
            "case {case:?}: {operation} must be refused with 400, got {status} with {body}"
        );
        let stated = carried_catalog_document(Some(&sentence));
        assert_eq!(
            stated_message(&body),
            stated,
            "case {case:?}: expected the modelled Message to report {stated:?}, got {body}"
        );
    }
}

/// RULE (the control for both tables): the three operations above SERVE a record the catalog
/// holds, so the refusals they state are about the identifier the request carried and not about
/// the call — and what they wrote reads back through the catalog's own reads.
#[tokio::test]
async fn the_catalogs_record_updates_serve_a_record_it_holds() {
    let router = emulator();

    let held_glossary = glossary(&router, "ServedGlossary").await;
    let held_term = glossary_term(&router, &held_glossary, "ServedTerm").await;
    let asset = "served-update-asset";
    put_asset(&router, asset).await;

    // The glossary update renames the glossary it addresses, and the read reports the new name.
    let updated = ok(
        &router,
        "UpdateGlossary",
        &json!({ "Identifier": &held_glossary, "Name": "RenamedGlossary" }),
    )
    .await;
    assert_eq!(
        updated.get("Name").and_then(Value::as_str),
        Some("RenamedGlossary"),
        "the update must report the name it stored, got {updated}"
    );
    let read = ok(
        &router,
        "GetGlossary",
        &json!({ "Identifier": &held_glossary }),
    )
    .await;
    assert_eq!(
        read.get("Name").and_then(Value::as_str),
        Some("RenamedGlossary"),
        "the read must report the name the update stored, got {read}"
    );

    // The term update does the same for the term it addresses.
    ok(
        &router,
        "UpdateGlossaryTerm",
        &json!({ "Identifier": &held_term, "Name": "RenamedTerm" }),
    )
    .await;
    let read_term = ok(
        &router,
        "GetGlossaryTerm",
        &json!({ "Identifier": &held_term }),
    )
    .await;
    assert_eq!(
        read_term.get("Name").and_then(Value::as_str),
        Some("RenamedTerm"),
        "the read must report the name the term update stored, got {read_term}"
    );

    // The association and the disassociation both serve the asset the catalog holds, and the
    // disassociation reports the term list it was left with.
    ok(
        &router,
        "AssociateGlossaryTerms",
        &json!({ "AssetIdentifier": asset, "GlossaryTermIdentifiers": [&held_term] }),
    )
    .await;
    let disassociated = ok(
        &router,
        "DisassociateGlossaryTerms",
        &json!({ "AssetIdentifier": asset, "GlossaryTermIdentifiers": [&held_term] }),
    )
    .await;
    assert_eq!(
        disassociated
            .get("GlossaryTerms")
            .and_then(Value::as_array)
            .map(Vec::len),
        Some(0),
        "the disassociation must report the terms the asset was left holding, got \
         {disassociated}"
    );
}
