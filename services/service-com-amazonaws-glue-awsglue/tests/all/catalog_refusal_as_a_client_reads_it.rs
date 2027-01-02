// SPDX-License-Identifier: CC0-1.0

//! The ONE message a CLIENT is told when the business-metadata catalog refuses a call, read
//! the way an SDK reads a JSON error's text — lowercase `message` first, the modelled `Message`
//! only where there is none (botocore fills `Error.Message` from `body.get("message",
//! body.get("Message", ""))`).
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is the HTTP behaviour a client sees and not a direct call into a handler.
//!
//! RULE: the business glossaries, glossary terms, metadata form types, assets, asset types and
//! attachments of this API are served by one CATALOG behind the API's front end, and a refusal
//! that catalog answers reaches a client as the SENTENCE it states
//! ([`crate::wire::carried_catalog_answer`]) — the text itself, with nothing wrapping it, and
//! `{}` — the catalog's document stating nothing —
//! where the refusal's class is the whole statement and it states no sentence at all. So a
//! client is told prose and not a document it would have to decode, for every refusal of that
//! catalog and whatever its class: an identifier that resolves to nothing, a name already
//! taken, a name outside what the surface admits, a required value the request omitted.
//!
//! A refusal the FRONT END answers itself — a value outside a bound it holds the request to
//! before the catalog is reached — never travelled through that catalog, so it is the one the
//! client is told in the words its own renderer wrote; the last rows hold that boundary.
//!
//! The rows differ along what the rule generalises over: the operation stating the refusal
//! (reads, creates, updates, a write and a delete), the kind of entity it is about (a
//! glossary, a glossary term, a metadata form type, an asset, an asset type, an attachment),
//! the class of the refusal, what the sentence carries (a quote, a backslash), and
//! whether there is a sentence at all.
//!
//! The sibling suites `metadata_front_door_refusal_documents`, `asset_surface_refusal_sentences`
//! and `catalog_entity_refusal_envelope` assert what each of the two members of such a body
//! carries; this one asserts the single text a client ends up with, which is what the two
//! members together decide.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{
    as_an_sdk_reports_it as as_a_client_is_told, call, carried_catalog_answer,
    carried_catalog_document, emulator, error_code, ok, stated_message,
};

/// The `Id` a create of the catalog minted, which the rows address the record by afterwards.
fn id_of(operation: &str, body: &Value) -> String {
    body.get("Id")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("{operation} must report an Id, got {body}"))
        .to_string()
}

/// One refusal row: the request that earns it, the modelled class it must be answered with,
/// and the sentence the catalog states for it — `None` where its class is the whole statement.
struct Row {
    case: &'static str,
    operation: &'static str,
    request: Value,
    error: &'static str,
    sentence: Option<String>,
}

/// `FormTypeName`'s modelled expression (`smithy_query(query="shape",shape="FormTypeName")`:
/// pattern `^[A-Z]\w*$`, `length 1..128`), quoted in a refusal of a name outside it exactly as
/// the model declares it.
const FORM_TYPE_NAME_PATTERN: &str = r"^[A-Z]\w*$";

/// The clause the form type surface refuses a name outside that expression with: the member
/// and the requirement, with no part of the rejected value quoted.
fn form_type_name_pattern_clause() -> String {
    format!(
        "1 validation error detected: Value at 'name' failed to satisfy constraint: Member \
         must satisfy regular expression pattern: {FORM_TYPE_NAME_PATTERN}"
    )
}

/// The clause it refuses a name past that length with, over the same member.
fn form_type_name_length_clause() -> String {
    "1 validation error detected: Value at 'name' failed to satisfy constraint: Member must \
     have length less than or equal to 128"
        .to_string()
}

/// Store the asset and the attachment the attachment rows address.
async fn given_attachment(router: &MultiServiceRouter, asset: &str, attachment: &str) {
    ok(
        router,
        "PutFormType",
        &json!({ "Name": "NoteForm", "Schema": "structure NoteForm { note: String }" }),
    )
    .await;
    ok(
        router,
        "PutAsset",
        &json!({
            "Identifier": asset,
            "Name": "AttachedAsset",
            "AssetTypeIdentifier": "catalog::Table",
            "Forms": {},
        }),
    )
    .await;
    ok(
        router,
        "PutAttachment",
        &json!({
            "AssetIdentifier": asset,
            "AttachmentName": attachment,
            "FormTypeIdentifier": "NoteForm",
            "Content": "{}",
        }),
    )
    .await;
    // Taken off once, so the row below is the SECOND delete of that name.
    ok(
        router,
        "DeleteAttachment",
        &json!({ "AssetIdentifier": asset, "AttachmentName": attachment }),
    )
    .await;
}

/// RULE: every refusal the catalog answers tells a client the document that catalog wrote,
/// and the document stating nothing where the refusal states no sentence.
#[tokio::test]
async fn a_catalog_refusal_tells_a_client_the_document_it_wrote() {
    let router = emulator();

    // The records the collision rows collide with.
    let taken_glossary = id_of(
        "CreateGlossary",
        &ok(&router, "CreateGlossary", &json!({ "Name": "TakenGlossary" })).await,
    );
    let taken_term = id_of(
        "CreateGlossaryTerm",
        &ok(
            &router,
            "CreateGlossaryTerm",
            &json!({ "GlossaryIdentifier": &taken_glossary, "Name": "TakenTerm" }),
        )
        .await,
    );
    assert!(
        !taken_term.is_empty(),
        "the collision rows need a stored term"
    );
    let attached_asset = "documented-asset";
    let dropped_attachment = "dropMe";
    given_attachment(&router, attached_asset, dropped_attachment).await;

    let absent_glossary = "nosuchglossary";
    let absent_term = "nosuchglossaryterm";
    let absent_form_type = "NoSuchFormType";
    let absent_asset = "no-such-asset";
    let absent_asset_type = "NoSuchAssetType";
    let over_long_name = "N".repeat(129);

    let rows: Vec<Row> = vec![
        Row {
            case: "a glossary a read addresses that does not exist",
            operation: "GetGlossary",
            request: json!({ "Identifier": absent_glossary }),
            error: "EntityNotFoundException",
            sentence: Some(format!("Business glossary {absent_glossary} not found.")),
        },
        Row {
            case: "a glossary term a read addresses that does not exist",
            operation: "GetGlossaryTerm",
            request: json!({ "Identifier": absent_term }),
            error: "EntityNotFoundException",
            sentence: Some(format!("Business glossary term {absent_term} not found.")),
        },
        Row {
            case: "a form type a read addresses that does not exist",
            operation: "GetFormType",
            request: json!({ "Identifier": absent_form_type }),
            error: "EntityNotFoundException",
            sentence: Some(format!("Metadata form type {absent_form_type} not found.")),
        },
        Row {
            case: "an asset a read addresses that does not exist",
            operation: "GetAsset",
            request: json!({ "Identifier": absent_asset }),
            error: "EntityNotFoundException",
            sentence: Some(format!("Asset not found: {absent_asset}")),
        },
        Row {
            case: "an asset type a read addresses that does not exist",
            operation: "GetAssetType",
            request: json!({ "Identifier": absent_asset_type }),
            error: "EntityNotFoundException",
            sentence: Some(format!("Asset type {absent_asset_type} not found.")),
        },
        Row {
            case: "a glossary an update addresses that does not exist",
            operation: "UpdateGlossary",
            request: json!({ "Identifier": absent_glossary, "Name": "Renamed" }),
            error: "EntityNotFoundException",
            sentence: Some(format!("Business glossary {absent_glossary} not found.")),
        },
        Row {
            case: "a glossary term an update addresses that does not exist",
            operation: "UpdateGlossaryTerm",
            request: json!({ "Identifier": absent_term, "Name": "Renamed" }),
            error: "EntityNotFoundException",
            sentence: Some(format!("Business glossary term {absent_term} not found.")),
        },
        Row {
            case: "a glossary a term create addresses that does not exist",
            operation: "CreateGlossaryTerm",
            request: json!({ "GlossaryIdentifier": absent_glossary, "Name": "Orphan" }),
            error: "EntityNotFoundException",
            sentence: Some(format!("Business glossary {absent_glossary} not found.")),
        },
        Row {
            case: "a glossary name this account already holds, which the sentence quotes",
            operation: "CreateGlossary",
            request: json!({ "Name": "TakenGlossary" }),
            error: "AlreadyExistsException",
            sentence: Some("A glossary with name 'TakenGlossary' already exists.".to_string()),
        },
        Row {
            case: "a term name the addressed glossary already holds",
            operation: "CreateGlossaryTerm",
            request: json!({ "GlossaryIdentifier": &taken_glossary, "Name": "TakenTerm" }),
            error: "AlreadyExistsException",
            sentence: Some(format!(
                "A glossary term with name 'TakenTerm' already exists in glossary \
                 '{taken_glossary}'."
            )),
        },
        Row {
            case: "a form type name outside the expression the surface admits",
            operation: "PutFormType",
            request: json!({ "Name": "lowercase", "Schema": "structure S { a: String }" }),
            error: "InvalidInputException",
            sentence: Some(form_type_name_pattern_clause()),
        },
        Row {
            case: "a form type name one character past its maximum",
            operation: "PutFormType",
            request: json!({
                "Name": &over_long_name,
                "Schema": "structure S { a: String }",
            }),
            error: "InvalidInputException",
            sentence: Some(form_type_name_length_clause()),
        },
        Row {
            case: "a put stating no asset type at all",
            operation: "PutAsset",
            request: json!({
                "Identifier": "asset-without-a-type",
                "Name": "AssetWithoutAType",
                "Forms": {},
            }),
            error: "InvalidInputException",
            sentence: Some(crate::wire::ASSET_TYPE_IDENTIFIER_REQUIRED.to_string()),
        },
        Row {
            case: "an attachment name the asset holds nothing under",
            operation: "DeleteAttachment",
            request: json!({
                "AssetIdentifier": attached_asset,
                "AttachmentName": dropped_attachment,
            }),
            error: "EntityNotFoundException",
            sentence: None,
        },
    ];

    for row in &rows {
        let (status, body) = call(&router, row.operation, &row.request).await;
        assert_eq!(
            status, 400,
            "case {:?}: expected 400 from {}, got {status} with {body}",
            row.case, row.operation
        );
        assert!(
            error_code(&body).ends_with(row.error),
            "case {:?}: expected {}, got {} in {body}",
            row.case,
            row.error,
            error_code(&body)
        );
        let told = as_a_client_is_told(&body);
        let expected = carried_catalog_answer(row.sentence.as_deref());
        assert_eq!(
            told, expected,
            "case {:?}: expected the client to be told {expected:?}, got {told:?} in {body}",
            row.case
        );
        // It is the SENTENCE itself, so a client reads prose rather than a document it would
        // have to decode — and reads the document stating nothing where it states none.
        if row.sentence.is_some() {
            assert!(
                serde_json::from_str::<Value>(&told)
                    .ok()
                    .filter(Value::is_object)
                    .is_none(),
                "case {:?}: the message a client is told must be the sentence itself, \
                 got {told:?}",
                row.case
            );
        }
    }

    // A SERVED call of the same surface carries no wording at all: a message is a refusal's.
    let served = ok(&router, "GetGlossary", &json!({ "Identifier": &taken_glossary })).await;
    assert_eq!(
        as_a_client_is_told(&served),
        String::new(),
        "a served read carries no refusal wording, got {served}"
    );
}

/// `AssetTypeId` and `FormTypeId`'s modelled maximum (`smithy_query(query="operation",
/// operation="GetAssetType,GetFormType")`: both `@length 1..256`), the bound the front end
/// holds an identifier to before the catalog behind it is reached.
const IDENTIFIER_MAX_CHARS: usize = 256;

/// RULE (the boundary of the one above): a refusal the FRONT END answers itself never
/// travelled through the catalog, so the client is told the words its own renderer wrote —
/// the constraint clause, which names no resource the catalog holds.
///
/// The rows differ along the operation whose identifier is judged and along the length of that
/// identifier: the published maximum itself, which the read resolves, and one character past
/// it, which it refuses.
#[tokio::test]
async fn a_refusal_the_front_end_answers_itself_is_told_in_its_own_words() {
    let router = emulator();

    // (case, the operation, the character its identifier must open with)
    for (case, operation, opening) in [
        ("the asset type read", "GetAssetType", 'A'),
        ("the form type read", "GetFormType", 'Q'),
    ] {
        for characters in [IDENTIFIER_MAX_CHARS, IDENTIFIER_MAX_CHARS + 1] {
            let identifier: String = std::iter::once(opening)
                .chain(std::iter::repeat_n('q', characters - 1))
                .collect();
            let (status, body) =
                call(&router, operation, &json!({ "Identifier": identifier })).await;
            assert_eq!(
                status, 400,
                "case {case} at {characters} characters: expected 400, got {status} with {body}"
            );
            let told = as_a_client_is_told(&body);
            if characters <= IDENTIFIER_MAX_CHARS {
                // A value the member admits is RESOLVED, so the answer is the catalog's own and
                // reaches the client as the sentence that catalog states for a miss.
                assert!(
                    told.ends_with(" not found."),
                    "case {case} at {characters} characters: a resolved identifier misses in the \
                     catalog, whose answer is its miss sentence, got {told:?}"
                );
                continue;
            }
            assert_eq!(
                told,
                format!(
                    "1 validation error detected: Value at 'identifier' failed to satisfy \
                     constraint: Member must have length less than or equal to \
                     {IDENTIFIER_MAX_CHARS}"
                ),
                "case {case} at {characters} characters: the front end's own refusal is told in \
                 its own words, got {body}"
            );
        }
    }
}

/// Assert that `operation` refuses `request` with `error`, tells a client `sentence` itself and
/// keeps that same sentence in the member the model declares, so the two members cannot tell a
/// client two different things.
async fn assert_told_the_sentence(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    request: &Value,
    error: &str,
    sentence: &str,
) {
    let (status, body) = call(router, operation, request).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected 400 from {operation}, got {status} with {body}"
    );
    assert!(
        error_code(&body).ends_with(error),
        "case {case:?}: expected {error}, got {} in {body}",
        error_code(&body)
    );
    let told = as_a_client_is_told(&body);
    assert_eq!(
        told, sentence,
        "case {case:?}: expected the client to be told {sentence:?}, got {told:?} in {body}"
    );
    assert!(
        serde_json::from_str::<Value>(&told)
            .ok()
            .filter(Value::is_object)
            .is_none(),
        "case {case:?}: the client must be told prose and not a document, got {told:?}"
    );
    let stated = carried_catalog_document(Some(sentence));
    assert_eq!(
        stated_message(&body),
        stated,
        "case {case:?}: the modelled Message must report {stated:?}, got {body}"
    );
}

/// RULE: whatever a request did to earn a refusal of this catalog, the one text it is told is
/// the SENTENCE that refusal states, which is also the sentence the document the modelled
/// `Message` reports states — so the two members cannot tell a client two different things.
///
/// The rows differ along what the rule generalises over and along what the rows of the table
/// above do NOT: how the request earned the refusal (a client token resent under the name it
/// took, a name freed and taken by a rename, an identifier that was never issued, a list that
/// repeats one of its own entries), the class of the refusal (a name already held, an entity
/// that does not exist, a request whose own shape is wrong), the resource it is about (a
/// glossary, a glossary term, an asset, an iterable form) and the punctuation the identifier
/// carries.
#[tokio::test]
async fn a_catalog_refusal_states_its_sentence_however_the_request_earned_it() {
    let router = emulator();

    // A name this account already holds, resent under the SAME client token the create that
    // took it carried.
    let held = "HeldGlossary";
    let glossary_token = "catalog-refusal-glossary-token";
    let held_id = id_of(
        "CreateGlossary",
        &ok(
            &router,
            "CreateGlossary",
            &json!({ "Name": held, "ClientToken": glossary_token }),
        )
        .await,
    );
    let held_sentence = format!("A glossary with name '{held}' already exists.");
    assert_told_the_sentence(
        &router,
        "a create resent under the client token that took the name",
        "CreateGlossary",
        &json!({ "Name": held, "ClientToken": glossary_token }),
        "AlreadyExistsException",
        &held_sentence,
    )
    .await;

    // A name no glossary held until a RENAME moved one onto it.
    let renamed_to = "RenamedOntoThisName";
    let renamable = id_of(
        "CreateGlossary",
        &ok(&router, "CreateGlossary", &json!({ "Name": "RenamableGlossary" })).await,
    );
    ok(
        &router,
        "UpdateGlossary",
        &json!({ "Identifier": &renamable, "Name": renamed_to }),
    )
    .await;
    let renamed_sentence = format!("A glossary with name '{renamed_to}' already exists.");
    assert_told_the_sentence(
        &router,
        "a create onto the name a rename moved a glossary onto",
        "CreateGlossary",
        &json!({ "Name": renamed_to }),
        "AlreadyExistsException",
        &renamed_sentence,
    )
    .await;

    // A term name the addressed glossary already holds, resent under the token that took it.
    let term_name = "ShipmentWeight";
    let term_token = "catalog-refusal-term-token";
    ok(
        &router,
        "CreateGlossaryTerm",
        &json!({
            "GlossaryIdentifier": &held_id,
            "Name": term_name,
            "ClientToken": term_token,
        }),
    )
    .await;
    let term_sentence = format!(
        "A glossary term with name '{term_name}' already exists in glossary '{held_id}'."
    );
    assert_told_the_sentence(
        &router,
        "a term create resent under the client token that took the name",
        "CreateGlossaryTerm",
        &json!({
            "GlossaryIdentifier": &held_id,
            "Name": term_name,
            "ClientToken": term_token,
        }),
        "AlreadyExistsException",
        &term_sentence,
    )
    .await;

    // An asset identifier carrying the punctuation `AssetId`'s pattern admits, which this
    // catalog holds nothing under.
    let punctuated = "proj:docs/guide.v2_final";
    let asset_sentence = format!("Asset not found: {punctuated}");
    assert_told_the_sentence(
        &router,
        "a punctuated asset identifier the catalog holds nothing under",
        "GetAsset",
        &json!({ "Identifier": punctuated }),
        "EntityNotFoundException",
        &asset_sentence,
    )
    .await;

    // An update addressing an asset identifier this catalog never held.
    let never_held = "never-held-asset";
    let miss_sentence = format!("Asset not found: {never_held}");
    assert_told_the_sentence(
        &router,
        "an update addressing an identifier the catalog never held",
        "UpdateAsset",
        &json!({ "Identifier": never_held, "Name": "StillRenamed" }),
        "EntityNotFoundException",
        &miss_sentence,
    )
    .await;

    // A batch read whose own list repeats one of its entries: the request's shape is wrong,
    // so the sentence names nothing it addresses.
    let duplicates = "Duplicate identifiers are not allowed";
    assert_told_the_sentence(
        &router,
        "a batch read repeating one of its item identifiers",
        "BatchGetIterableForms",
        &json!({
            "AssetIdentifier": "batch-read-with-a-repeat",
            "IterableFormName": "columns",
            "ItemIdentifiers": ["order_id", "order_id"],
        }),
        "InvalidInputException",
        duplicates,
    )
    .await;
}
