// SPDX-License-Identifier: CC0-1.0

//! The envelope a refusal of this service's business-metadata CATALOG about an ENTITY carries
//! its wording in, over the whole catalog surface in ONE table: its assets with their
//! attachments, its asset types, its metadata form types, its business glossaries and their
//! terms.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.
//!
//! RULE: the assets, attachments, asset types, metadata form types, glossaries and glossary
//! terms of this API are served by one CATALOG behind the API's front end, and a refusal of
//! that catalog about an entity — an identifier that resolves to nothing, a name already taken
//! — is answered at HTTP 400 with the operation's own modelled `EntityNotFoundException` or
//! `AlreadyExistsException` (`smithy_query(query="operation", operation="GetAsset,
//! PutAttachment,DeleteAttachment,GetGlossary,GetGlossaryTerm,CreateGlossary,
//! CreateGlossaryTerm,GetAssetType,GetFormType")`: every one of those errors is client-kind at
//! httpError 400) whose modelled `Message` reports the DOCUMENT that catalog answered in —
//! `{"Message":"<sentence>"}`, the one-member document stating the refusal's sentence — for
//! every operation of the surface. That sentence itself is carried out beside it, under the
//! lowercase `message` an SDK reads a JSON error's text from.
//!
//! Each sentence is fixed text over the one identifier or name the REQUEST carried, so the
//! rows below differ along what the rule generalises over: the operation stating the refusal
//! (five reads, two creates, a write and a delete), the kind of entity it is
//! about (an asset, an attachment's target asset, an asset
//! type, a metadata form type, a glossary, a glossary term), the class of refusal (an entity
//! that does not exist, a name already taken) and the FORM of the identifier the request
//! carried (a plain name, one punctuated the way an asset identifier may be, one at the
//! modelled maximum length, and one outside the spelling the modelled identifier declares) —
//! and, in the second suite, along what the identifier the sentence names CARRIES, which is
//! what the document stating it has to escape.
//!
//! The operations of the same catalog whose refusals are recorded stating the bare SENTENCE in
//! that member instead — the glossary update, the glossary-term update and the asset's
//! glossary-term disassociation — are the sibling suite `catalog_update_refusal_sentences`'s.
//!
//! The sibling suites `asset_surface_refusal_sentences` and
//! `metadata_front_door_refusal_documents` assert the neighbouring rules — which member a
//! client is told the message in, and what a refusal the front end words ITSELF carries — over
//! one half of the catalog each; this suite is the envelope rule alone, over both halves and
//! over the attachment writes, whose refusal of an absent target no other suite reads.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{
    call, carried_catalog_answer, carried_catalog_document, constraint_message, emulator,
    error_code, ok, stated_message,
};

/// The modelled member a refusal of this catalog reports its document in, which is also the one
/// member that document states its sentence under.
const DETAIL_MEMBER: &str = "Message";

/// The asset type the asset below is stored under: a definition of the catalog's own, which
/// needs no registration.
const CATALOG_ASSET_TYPE: &str = "catalog::Table";

/// `GlossaryId`'s modelled maximum (`smithy_query(query="operation", operation="GetGlossary")`:
/// `@length 1..36`), which one row addresses a glossary at.
const GLOSSARY_ID_MAX_CHARS: usize = 36;

/// One refusal row: the operation, the request that earns the refusal, the modelled error it
/// must be answered with, and the SENTENCE that refusal states.
struct RefusalRow {
    case: &'static str,
    operation: &'static str,
    request: Value,
    error: &'static str,
    sentence: String,
}

/// Create one glossary and return the `GlossaryId` the catalog minted for it.
async fn glossary(router: &MultiServiceRouter, name: &str) -> String {
    ok(router, "CreateGlossary", &json!({ "Name": name }))
        .await
        .get("Id")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("CreateGlossary must report the Id it minted for {name}"))
        .to_string()
}

/// RULE: every refusal of the business-metadata catalog about an entity reports that catalog's
/// own refusal DOCUMENT as the modelled `Message` — the one-member document stating the
/// refusal's sentence, for every operation of the surface — with that sentence itself reported
/// beside it.
#[tokio::test]
async fn a_catalog_entity_refusal_carries_the_catalogs_own_answer() {
    let router = emulator();

    // The record the collision row collides with, and one stored asset, so the rows run
    // against a catalog that holds something.
    glossary(&router, "TakenGlossary").await;
    ok(
        &router,
        "PutAsset",
        &json!({
            "Identifier": "stored-asset",
            "Name": "StoredAsset",
            "AssetTypeIdentifier": CATALOG_ASSET_TYPE,
            "Forms": {},
        }),
    )
    .await;

    // The identifiers nothing is held under, each a different FORM of the one a request may
    // carry: a plain name, an asset identifier punctuated the way its modelled type admits,
    // an identifier at the glossary identifier's modelled maximum, and a name-shaped
    // identifier outside the spelling that type declares.
    let absent_asset = "no-such-asset";
    let punctuated_asset = "catalog/analytics.db:orders_v2-*";
    let longest_glossary: String = "g".repeat(GLOSSARY_ID_MAX_CHARS);
    let named_glossary = "no-such-glossary-0000";
    let absent_term = "nosuchglossaryterm";
    let absent_asset_type = "NoSuchAssetType";
    let absent_form_type = "NoSuchFormType";

    let rows: Vec<RefusalRow> = vec![
        RefusalRow {
            case: "an asset a read addresses that does not exist",
            operation: "GetAsset",
            request: json!({ "Identifier": absent_asset }),
            error: "EntityNotFoundException",
            sentence: format!("Asset not found: {absent_asset}"),
        },
        RefusalRow {
            case: "an asset read whose identifier is punctuated",
            operation: "GetAsset",
            request: json!({ "Identifier": punctuated_asset }),
            error: "EntityNotFoundException",
            sentence: format!("Asset not found: {punctuated_asset}"),
        },
        RefusalRow {
            case: "an attachment write whose target asset does not exist",
            operation: "PutAttachment",
            request: json!({
                "AssetIdentifier": absent_asset,
                "AttachmentName": "dropMe",
                "Content": "{}",
            }),
            error: "EntityNotFoundException",
            sentence: format!("Asset not found: {absent_asset}"),
        },
        RefusalRow {
            case: "an attachment delete whose target asset does not exist",
            operation: "DeleteAttachment",
            request: json!({ "AssetIdentifier": absent_asset, "AttachmentName": "dropMe" }),
            error: "EntityNotFoundException",
            sentence: format!("Asset not found: {absent_asset}"),
        },
        RefusalRow {
            case: "an asset type a read addresses that the catalog does not define",
            operation: "GetAssetType",
            request: json!({ "Identifier": absent_asset_type }),
            error: "EntityNotFoundException",
            sentence: format!("Asset type {absent_asset_type} not found."),
        },
        RefusalRow {
            case: "a metadata form type a read addresses that is not registered",
            operation: "GetFormType",
            request: json!({ "Identifier": absent_form_type }),
            error: "EntityNotFoundException",
            sentence: format!("Metadata form type {absent_form_type} not found."),
        },
        RefusalRow {
            case: "a glossary a read addresses at the identifier's modelled maximum",
            operation: "GetGlossary",
            request: json!({ "Identifier": &longest_glossary }),
            error: "EntityNotFoundException",
            sentence: format!("Business glossary {longest_glossary} not found."),
        },
        RefusalRow {
            case: "a glossary term a read addresses that does not exist",
            operation: "GetGlossaryTerm",
            request: json!({ "Identifier": absent_term }),
            error: "EntityNotFoundException",
            sentence: format!("Business glossary term {absent_term} not found."),
        },
        RefusalRow {
            case: "a term create whose parent glossary is addressed by a name nothing holds",
            operation: "CreateGlossaryTerm",
            request: json!({ "GlossaryIdentifier": named_glossary, "Name": "Orphan" }),
            error: "EntityNotFoundException",
            sentence: format!("Business glossary {named_glossary} not found."),
        },
        RefusalRow {
            case: "a glossary name this account already holds a glossary under",
            operation: "CreateGlossary",
            request: json!({ "Name": "TakenGlossary" }),
            error: "AlreadyExistsException",
            sentence: "A glossary with name 'TakenGlossary' already exists.".to_string(),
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

        // The modelled member reports the catalog's own answer: the document stating the
        // sentence that refusal states, for every operation of this surface.
        let stated = carried_catalog_document(Some(sentence));
        assert_eq!(
            stated_message(&body),
            stated,
            "case {case:?}: expected the modelled {DETAIL_MEMBER} to report {stated:?}, \
             got {body}"
        );

        // The document states the sentence and nothing else, so a client that decodes the
        // member reads the sentence back whole.
        assert_eq!(
            stated_in_the_document(&body).as_deref(),
            Some(sentence.as_str()),
            "case {case:?}: expected the document to state {sentence:?}, got {body}"
        );

        // What every client is told is that same SENTENCE.
        let carried = carried_catalog_answer(Some(sentence));
        assert_eq!(
            constraint_message(&body),
            carried,
            "case {case:?}: expected the stated sentence {carried:?}, got {body}"
        );
    }
}

/// The SENTENCE a refusal of this catalog states, read back out of the document the modelled
/// member reports it in.
fn stated_in_the_document(body: &Value) -> Option<String> {
    serde_json::from_str::<Value>(&stated_message(body))
        .ok()?
        .get(DETAIL_MEMBER)?
        .as_str()
        .map(ToString::to_string)
}

/// RULE: the document the modelled member reports STATES the sentence — it is the catalog's
/// answer serialized, so whatever the identifier the sentence names carries, the sentence comes
/// back out of that document whole and the member stays one decodable document.
///
/// The glossary surface resolves the identifier it is given whatever its spelling
/// (`crate::glossary_identifier_resolution`), so the rows differ along what the rule
/// generalises over: what the identifier CARRIES — the characters a JSON string has to escape
/// (a double quote, a backslash, braces spelling a document of their own, a newline) and
/// non-ASCII text — and along the class of refusal the sentence belongs to (an identifier that
/// resolves to nothing, on two kinds of entity, and a name already taken).
#[tokio::test]
async fn the_refusal_document_states_the_sentence_whatever_the_identifier_carries() {
    let router = emulator();

    // (case, the identifier or name the request carries)
    let carried_identifiers: [(&str, &str); 6] = [
        ("plain text", "nosuchglossary"),
        ("a double quote", "no\"such\"glossary"),
        ("a backslash", r"no\such\glossary"),
        ("braces spelling a document", r#"{"Message":"nested"}"#),
        ("a newline", "no\nsuch\nglossary"),
        ("non-ASCII text", "ümlaut-名前"),
    ];

    for (case, identifier) in carried_identifiers {
        // The name below is taken by a glossary of its own, so the second create of it is the
        // collision row; the two reads address records nothing holds.
        ok(&router, "CreateGlossary", &json!({ "Name": identifier })).await;

        // (which refusal, the operation, the request, the class, the sentence it states)
        let rows: Vec<(&str, &str, Value, &str, String)> = vec![
            (
                "a glossary that does not exist",
                "GetGlossary",
                json!({ "Identifier": identifier }),
                "EntityNotFoundException",
                format!("Business glossary {identifier} not found."),
            ),
            (
                "a glossary term that does not exist",
                "GetGlossaryTerm",
                json!({ "Identifier": identifier }),
                "EntityNotFoundException",
                format!("Business glossary term {identifier} not found."),
            ),
            (
                "a glossary name this account already holds",
                "CreateGlossary",
                json!({ "Name": identifier }),
                "AlreadyExistsException",
                format!("A glossary with name '{identifier}' already exists."),
            ),
        ];

        for (refusal, operation, request, error, sentence) in rows {
            let case = format!("{refusal} ({case})");
            let (status, body) = call(&router, operation, &request).await;
            assert_eq!(
                status, 400,
                "case {case:?}: {operation} must be refused with 400, got {status} with {body}"
            );
            assert!(
                error_code(&body).ends_with(error),
                "case {case:?}: expected {error}, got {} in {body}",
                error_code(&body)
            );
            let stated = carried_catalog_document(Some(&sentence));
            assert_eq!(
                stated_message(&body),
                stated,
                "case {case:?}: expected the modelled {DETAIL_MEMBER} to report {stated:?}, \
                 got {body}"
            );
            // The sentence comes back out of the document whole: nothing the identifier
            // carries is dropped, doubled or left to a second decode.
            assert_eq!(
                stated_in_the_document(&body),
                Some(sentence.clone()),
                "case {case:?}: expected the document to state {sentence:?}, got {body}"
            );
            assert_eq!(
                constraint_message(&body),
                carried_catalog_answer(Some(&sentence)),
                "case {case:?}: expected the sentence {sentence:?} carried out, got {body}"
            );
        }
    }
}
