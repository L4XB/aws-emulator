// SPDX-License-Identifier: CC0-1.0

//! Two rules of the front end that serves this service's business-metadata surface
//! (business glossaries, glossary terms, metadata form types and the attachments of an
//! asset), over every operation that states them.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.
//!
//! RULE 1 — a refusal the CATALOG behind that front end answered reaches a client as the
//! SENTENCE that catalog stated, and reaches the WIRE as the catalog's own refusal DOCUMENT.
//! The modelled `Message` reports that document — `{"Message":"<sentence>"}`, and `{}` for a
//! refusal whose class is the whole statement and which states no sentence at all (the
//! attachment delete that resolves to nothing) ([`crate::wire::carried_catalog_document`] holds
//! both forms) — while the lowercase `message` the front end adds beside it carries the
//! sentence itself ([`crate::wire::carried_catalog_answer`]). An SDK reads a JSON error's text
//! out of the lowercase member first (botocore fills `Error.Message` from `body.get("message",
//! body.get("Message", ""))`), so whatever that member holds is the message every client is
//! told this refusal states — which is why it holds the sentence and not a document around it.
//! The modelled `Message` beside it states that sentence inside the catalog's own one-member
//! DOCUMENT, for every operation of the surface this front end serves, which is what
//! [`crate::wire::error_message`] reads the sentence back out of; the wire form of both members
//! is pinned by `crate::business_metadata_refusal_envelope`, and the operations of the same
//! catalog recorded stating the bare sentence in that member by
//! `crate::catalog_update_refusal_sentences`. A refusal the front end words
//! ITSELF (a value outside a modelled bound) carries its sentence in the member that renderer
//! wrote it in.
//!
//! RULE 2 — a value outside a member's modelled bound is the FRONT END's own refusal, and it
//! answers one in the operation's own modelled `InvalidInputException` (HTTP 400) whose
//! clause names the member and the requirement and quotes NO value: `GetAssetType.Identifier`
//! is `AssetTypeId` `@length 1..256` and `GetFormType.Identifier` is `FormTypeId`
//! `@length 1..256` (`smithy_query(query="operation", operation="GetAssetType,GetFormType")`),
//! and neither operation models a `ValidationException` at all — their error sets are
//! `AccessDeniedException`, `EntityNotFoundException`, `InternalServiceException`,
//! `InvalidInputException` and `ThrottlingException`. Being the front end's own answer, that
//! refusal is left in the words that renderer wrote.
//!
//! The suites are tables whose rows differ along what the rules generalise over: the
//! operation stating the refusal, the kind of entity it is about and the class of refusal
//! (rule 1), and the length of the identifier against each published bound (rule 2).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{
    call, carried_catalog_answer, constraint_message, emulator, error_code, error_message, ok,
};

/// The member the front end carries the sentence the catalog stated in.
const CARRIED_DETAIL_MEMBER: &str = "message";

/// The `Id` of a created record, which every row addresses the record by afterwards.
fn id_of(operation: &str, body: &Value) -> String {
    body.get("Id")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("{operation} must report an Id, got {body}"))
        .to_string()
}

/// Create one glossary and return the `GlossaryId` the catalog minted.
async fn glossary(router: &MultiServiceRouter, name: &str) -> String {
    id_of(
        "CreateGlossary",
        &ok(router, "CreateGlossary", &json!({ "Name": name })).await,
    )
}

/// One refusal row: the operation, the request that earns the refusal, the modelled error it
/// must be answered with, and the sentence that refusal states — `None` for a refusal whose
/// class is the whole statement.
struct RefusalRow {
    case: &'static str,
    operation: &'static str,
    request: Value,
    error: &'static str,
    sentence: Option<String>,
}

/// RULE 1: every refusal of this surface reaches a client as the SENTENCE the catalog
/// behind the front end stated — carried in the lowercase `message` that front end adds,
/// because that member is the one an SDK reports as the error's message — while the modelled
/// `Message` states that sentence inside the catalog's own document
/// ([`crate::wire::error_message`] reads the sentence back out of it).
///
/// The rows differ along the operation that states the refusal (reads, creates, a write and a
/// delete), along the kind of entity it is about (a glossary, a glossary term, a
/// metadata form type, an attachment), and along the class of refusal (an entity that does
/// not exist, a name already taken, a name outside what the surface admits, and a refusal
/// that states nothing at all).
#[tokio::test]
async fn every_business_metadata_refusal_is_carried_out_as_the_stated_sentence() {
    let router = emulator();

    // The records the collision rows below collide with, and the asset the attachment row
    // addresses.
    let taken_glossary = glossary(&router, "TakenGlossary").await;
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

    let absent_glossary = "nosuchglossary";
    let absent_term = "nosuchglossaryterm";
    let absent_form_type = "NoSuchFormType";

    let rows: Vec<RefusalRow> = vec![
        RefusalRow {
            case: "a glossary a read addresses that does not exist",
            operation: "GetGlossary",
            request: json!({ "Identifier": absent_glossary }),
            error: "EntityNotFoundException",
            sentence: Some(format!("Business glossary {absent_glossary} not found.")),
        },
        RefusalRow {
            case: "a glossary a term create addresses that does not exist",
            operation: "CreateGlossaryTerm",
            request: json!({ "GlossaryIdentifier": absent_glossary, "Name": "Orphan" }),
            error: "EntityNotFoundException",
            sentence: Some(format!("Business glossary {absent_glossary} not found.")),
        },
        RefusalRow {
            case: "a glossary term a read addresses that does not exist",
            operation: "GetGlossaryTerm",
            request: json!({ "Identifier": absent_term }),
            error: "EntityNotFoundException",
            sentence: Some(format!("Business glossary term {absent_term} not found.")),
        },
        RefusalRow {
            case: "a form type a read addresses that does not exist",
            operation: "GetFormType",
            request: json!({ "Identifier": absent_form_type }),
            error: "EntityNotFoundException",
            sentence: Some(format!("Metadata form type {absent_form_type} not found.")),
        },
        RefusalRow {
            case: "a glossary name this account already holds",
            operation: "CreateGlossary",
            request: json!({ "Name": "TakenGlossary" }),
            error: "AlreadyExistsException",
            sentence: Some("A glossary with name 'TakenGlossary' already exists.".to_string()),
        },
        RefusalRow {
            case: "a term name the addressed glossary already holds",
            operation: "CreateGlossaryTerm",
            request: json!({ "GlossaryIdentifier": &taken_glossary, "Name": "TakenTerm" }),
            error: "AlreadyExistsException",
            sentence: Some(format!(
                "A glossary term with name 'TakenTerm' already exists in glossary \
                 '{taken_glossary}'."
            )),
        },
        RefusalRow {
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
        RefusalRow {
            case: "an attachment name the asset holds nothing under",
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
        let expected_answer = match &row.sentence {
            Some(sentence) => {
                // Whichever class the refusal is — the catalog's own answer or the front end's
                // own wording — the sentence a client reads is the one the catalog stated.
                assert_eq!(
                    error_message(&body),
                    *sentence,
                    "case {}: expected the refusal to state {sentence:?}, got {body}",
                    row.case
                );
                carried_catalog_answer(Some(sentence))
            }
            None => {
                assert_eq!(
                    error_message(&body),
                    "<no Message>",
                    "case {}: this refusal states no sentence at all, got {body}",
                    row.case
                );
                // There is no sentence to state, so what is carried out is the document
                // stating nothing.
                carried_catalog_answer(None)
            }
        };
        assert_eq!(
            constraint_message(&body),
            expected_answer,
            "case {}: expected the carried text {expected_answer:?}, got {body}",
            row.case
        );
    }

    // A SUCCESS of the same surface carries neither member: a wording is a refusal's.
    let served = ok(&router, "GetGlossary", &json!({ "Identifier": &taken_glossary })).await;
    assert!(
        served.get(CARRIED_DETAIL_MEMBER).is_none() && served.get("Message").is_none(),
        "a served read carries no refusal wording, got {served}"
    );
}

/// `AssetTypeId` and `FormTypeId`'s modelled maximum
/// (`smithy_query(query="operation", operation="GetAssetType,GetFormType")`: both
/// `@length 1..256`), which the two reads below hold their identifier to.
const IDENTIFIER_MAX_CHARS: usize = 256;

/// The clause the front end refuses an identifier past that maximum with: the member and the
/// requirement, with no value quoted.
fn over_long_identifier_clause() -> String {
    format!(
        "1 validation error detected: Value at 'identifier' failed to satisfy constraint: \
         Member must have length less than or equal to {IDENTIFIER_MAX_CHARS}"
    )
}

/// RULE 2: an identifier past the modelled maximum is refused with the operation's own
/// modelled `InvalidInputException`, whose clause quotes no value — while an identifier AT
/// that maximum is a value the read resolves, and so earns the surface's miss instead.
///
/// The rows differ along the operation whose identifier is judged and along the length of the
/// identifier: one below the bound, the bound itself, and one past it.
#[tokio::test]
async fn an_identifier_past_the_modelled_maximum_is_the_operations_own_refusal() {
    let router = emulator();

    // (case, the operation, the first character its identifier must open with)
    let reads: [(&str, &str, char); 2] = [
        ("the asset type read", "GetAssetType", 'A'),
        ("the form type read", "GetFormType", 'Q'),
    ];

    for (case, operation, opening) in reads {
        // (how long the identifier is, the class the read is refused with, the sentence)
        let rows: Vec<(usize, &str, String)> = vec![
            (
                IDENTIFIER_MAX_CHARS - 1,
                "EntityNotFoundException",
                String::new(),
            ),
            (IDENTIFIER_MAX_CHARS, "EntityNotFoundException", String::new()),
            (
                IDENTIFIER_MAX_CHARS + 1,
                "InvalidInputException",
                over_long_identifier_clause(),
            ),
        ];

        for (characters, error, clause) in rows {
            let identifier: String = std::iter::once(opening)
                .chain(std::iter::repeat_n('q', characters - 1))
                .collect();
            assert_eq!(
                identifier.chars().count(),
                characters,
                "case {case} at {characters} characters: the row must send that many"
            );
            let (status, body) = call(&router, operation, &json!({ "Identifier": identifier })).await;
            assert_eq!(
                status, 400,
                "case {case} at {characters} characters: expected 400, got {status} with {body}"
            );
            assert!(
                error_code(&body).ends_with(error),
                "case {case} at {characters} characters: expected {error}, got {} in {body}",
                error_code(&body)
            );
            if clause.is_empty() {
                continue;
            }
            assert_eq!(
                error_message(&body),
                clause,
                "case {case} at {characters} characters: expected the clause {clause:?}, \
                 got {body}"
            );
            assert!(
                !error_message(&body).contains(&identifier),
                "case {case} at {characters} characters: the rejected value must not be quoted \
                 back, got {body}"
            );
            // The front end's OWN refusal is left in the words that renderer wrote: the
            // clause is the modelled member's, and the front end reports no sentence of the
            // service behind it, because nothing behind it answered this request.
            assert_eq!(
                constraint_message(&body),
                "<no message>",
                "case {case} at {characters} characters: the front end's own refusal reports \
                 nothing of a service behind it, got {body}"
            );
        }
    }
}
