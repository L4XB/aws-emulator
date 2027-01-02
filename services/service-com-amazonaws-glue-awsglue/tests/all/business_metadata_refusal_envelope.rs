// SPDX-License-Identifier: CC0-1.0

//! The two members a refusal of this service's business-metadata CATALOG carries its text in, as
//! they reach the wire.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is asserted
//! is HTTP behaviour and not a direct call into a handler.
//!
//! RULE — the catalog behind the front end serving that surface answers a refusal in a DOCUMENT of
//! its own whose one member states the refusal's sentence, and the front end reports that whole
//! document in the one `Message` member every error shape of this API declares:
//! `{"Message":"<sentence>"}` ([`crate::wire::carried_catalog_document`]). The SENTENCE that
//! document states is reported beside it under the lowercase `message` member — the member an SDK
//! reads a JSON error's text out of first (botocore fills `Error.Message` from
//! `body.get("message", body.get("Message", ""))`) — so the text every client surfaces for one of
//! these refusals is the sentence while the modelled member states the catalog's document. A
//! refusal whose class is the WHOLE statement, which states no sentence at all, reports the
//! document stating nothing, `{}`, in both members.
//!
//! The suite is a table whose rows differ along what the rule generalises over: the operation
//! stating the refusal (a read, a create, a write and a delete), the kind of entity it is about
//! (an asset, a business glossary, a glossary term, a metadata form type, an attachment), the
//! modelled class it is answered under (`EntityNotFoundException`, `AlreadyExistsException`,
//! `InvalidInputException`) and whether the refusal states a sentence at all.
//!
//! A refusal of ANOTHER surface of this service states its sentence in the modelled member
//! directly, with no document around it and no lowercase member beside it, which is what shows the
//! document belongs to this one catalog's front end — as do the operations of this catalog
//! recorded stating that sentence themselves (`catalog_update_refusal_sentences`).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{call, carried_catalog_document, emulator, error_code, ok};

/// The member the model declares a refusal's text in, which carries the catalog's document.
const MODELLED_DETAIL_MEMBER: &str = "Message";

/// The member the front end states the sentence in, which an SDK reads first.
const CARRIED_DETAIL_MEMBER: &str = "message";

/// The text `member` of `body`, or `None` where the body does not carry it.
fn member_of<'a>(body: &'a Value, member: &str) -> Option<&'a str> {
    body.get(member).and_then(Value::as_str)
}

/// Create one glossary and return the `GlossaryId` the catalog minted.
async fn glossary(router: &MultiServiceRouter, name: &str) -> String {
    ok(router, "CreateGlossary", &json!({ "Name": name }))
        .await
        .get("Id")
        .and_then(Value::as_str)
        .expect("CreateGlossary reports an Id")
        .to_string()
}

/// One row: the operation, the request that earns the refusal, the modelled class it is answered
/// under, and the sentence the catalog states — `None` for a refusal that states none.
struct Row {
    case: &'static str,
    operation: &'static str,
    request: Value,
    error: &'static str,
    sentence: Option<String>,
}

/// RULE: every refusal of the business-metadata catalog reports the catalog's one-member DOCUMENT
/// in the modelled `Message` and the SENTENCE that document states in the lowercase `message`
/// beside it.
#[tokio::test]
async fn a_catalog_refusal_states_its_document_in_the_modelled_member() {
    let router = emulator();

    // The records the collision row collides with, and the asset the attachment row addresses.
    let taken_glossary = glossary(&router, "TakenGlossary").await;
    ok(
        &router,
        "PutFormType",
        &json!({ "Name": "DropMeForm", "Schema": "structure S { a: String }" }),
    )
    .await;
    ok(
        &router,
        "PutAsset",
        &json!({
            "Identifier": "documented-asset",
            "Name": "DocumentedAsset",
            "AssetTypeIdentifier": "catalog::Table",
            "Forms": {},
        }),
    )
    .await;
    ok(
        &router,
        "PutAttachment",
        &json!({
            "AssetIdentifier": "documented-asset",
            "AttachmentName": "dropMe",
            "FormTypeIdentifier": "DropMeForm",
            "Content": "{}",
        }),
    )
    .await;
    // The attachment is taken off once, so the row below is the SECOND delete of that name.
    ok(
        &router,
        "DeleteAttachment",
        &json!({ "AssetIdentifier": "documented-asset", "AttachmentName": "dropMe" }),
    )
    .await;

    let absent_asset = "no-such-asset";
    let absent_glossary = "nosuchglossary";
    let absent_term = "nosuchglossaryterm";
    let absent_form_type = "NoSuchFormType";

    let rows: Vec<Row> = vec![
        Row {
            case: "an asset a read addresses that the catalog does not hold",
            operation: "GetAsset",
            request: json!({ "Identifier": absent_asset }),
            error: "EntityNotFoundException",
            sentence: Some(format!("Asset not found: {absent_asset}")),
        },
        Row {
            case: "an asset an attachment write addresses that the catalog does not hold",
            operation: "PutAttachment",
            request: json!({
                "AssetIdentifier": absent_asset,
                "AttachmentName": "a",
                "FormTypeIdentifier": "DropMeForm",
                "Content": "{}",
            }),
            error: "EntityNotFoundException",
            sentence: Some(format!("Asset not found: {absent_asset}")),
        },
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
            case: "a glossary name this account already holds",
            operation: "CreateGlossary",
            request: json!({ "Name": "TakenGlossary" }),
            error: "AlreadyExistsException",
            sentence: Some("A glossary with name 'TakenGlossary' already exists.".to_string()),
        },
        Row {
            case: "a term create addressing a glossary that does not exist",
            operation: "CreateGlossaryTerm",
            request: json!({ "GlossaryIdentifier": absent_glossary, "Name": "Orphan" }),
            error: "EntityNotFoundException",
            sentence: Some(format!("Business glossary {absent_glossary} not found.")),
        },
        Row {
            case: "a form type name outside what the surface admits",
            operation: "PutFormType",
            request: json!({ "Name": "lowercase", "Schema": "structure S { a: String }" }),
            error: "InvalidInputException",
            sentence: Some(
                "1 validation error detected: Value at 'name' failed to satisfy constraint: \
                 Member must satisfy regular expression pattern: ^[A-Z]\\w*$"
                    .to_string(),
            ),
        },
        Row {
            case: "an attachment name the asset holds nothing under, which states no sentence",
            operation: "DeleteAttachment",
            request: json!({ "AssetIdentifier": "documented-asset", "AttachmentName": "dropMe" }),
            error: "EntityNotFoundException",
            sentence: None,
        },
    ];

    for row in &rows {
        let (status, body) = call(&router, row.operation, &row.request).await;
        assert_eq!(
            status, 400,
            "case {}: expected 400 from {}, got {status} with {body}",
            row.case, row.operation
        );
        assert!(
            error_code(&body).ends_with(row.error),
            "case {}: expected {}, got {} in {body}",
            row.case,
            row.error,
            error_code(&body)
        );
        let document = carried_catalog_document(row.sentence.as_deref());
        assert_eq!(
            member_of(&body, MODELLED_DETAIL_MEMBER),
            Some(document.as_str()),
            "case {}: expected the modelled member to state {document:?}, got {body}",
            row.case
        );
        // What a client is told is the sentence inside that document — `{}` where the refusal
        // states no sentence at all, which is the whole document in that case.
        let surfaced = row.sentence.clone().unwrap_or(document);
        assert_eq!(
            member_of(&body, CARRIED_DETAIL_MEMBER),
            Some(surfaced.as_str()),
            "case {}: expected the carried member to state {surfaced:?}, got {body}",
            row.case
        );
    }

    // A SUCCESS of the same surface carries neither member: a wording is a refusal's.
    let served = ok(&router, "GetGlossary", &json!({ "Identifier": &taken_glossary })).await;
    assert!(
        member_of(&served, CARRIED_DETAIL_MEMBER).is_none()
            && member_of(&served, MODELLED_DETAIL_MEMBER).is_none(),
        "a served read carries no refusal wording, got {served}"
    );
}

/// RULE: a refusal of ANOTHER surface of this service states its sentence in the modelled member
/// directly — no document around it and no lowercase member beside it — which is what shows the
/// document is the business-metadata catalog's front end and not this service's error renderer.
#[tokio::test]
async fn a_refusal_of_another_surface_states_its_sentence_in_the_modelled_member() {
    let router = emulator();

    // (case, the operation, the request, the sentence it states)
    let rows: Vec<(&str, &str, Value, String)> = vec![
        (
            "a database a read addresses that the catalog does not hold",
            "GetDatabase",
            json!({ "Name": "no_such_database" }),
            "Database no_such_database not found.".to_string(),
        ),
        (
            "a job a read addresses that the catalog does not hold",
            "GetJob",
            json!({ "JobName": "no-such-job" }),
            "Job not found.".to_string(),
        ),
    ];

    for (case, operation, request, sentence) in rows {
        let (status, body) = call(&router, operation, &request).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400 from {operation}, got {status} with {body}"
        );
        assert_eq!(
            member_of(&body, MODELLED_DETAIL_MEMBER),
            Some(sentence.as_str()),
            "case {case:?}: expected the sentence {sentence:?} in the modelled member, got {body}"
        );
        assert!(
            member_of(&body, CARRIED_DETAIL_MEMBER).is_none(),
            "case {case:?}: another surface carries no lowercase member, got {body}"
        );
    }
}
