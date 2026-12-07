// SPDX-License-Identifier: CC0-1.0

//! How the business GLOSSARY surface reads the identifier a request addresses a glossary or a
//! glossary term by, whatever that identifier's spelling.
//!
//! RULE: the surface does not hold a `GlossaryId`/`GlossaryTermId` identifier to the
//! `@pattern` or the `@length` its modelled type declares — it RESOLVES the value it was given
//! against the glossaries and terms this account holds and answers the operation's own outcome:
//! the reads and the writes that address a record it holds nothing for answer the modelled
//! `EntityNotFoundException` (HTTP 400) carrying that surface's miss document, and the deletes
//! and the listing, which model no miss at all, answer the modelled success — a 200 with an
//! empty body, or an empty page. The identifier appears in a refusal only as the one variable
//! part of the miss document, taken from the request exactly as sent.
//!
//! The modelled constraints this suite sends values outside are `GlossaryId` and
//! `GlossaryTermId`: `@length(1..36)`, `@pattern("^[a-z0-9]+$")`
//! (`smithy_query(query="operation", operation="GetGlossary,GetGlossaryTerm")`). What shows
//! the service does not enforce them is that such a value reaches the lookup and is answered
//! by it.
//!
//! The rows differ along what the rule generalises over: HOW an identifier falls outside the
//! modelled type — a hyphenated UUID form, a value longer than the published maximum, upper
//! case, characters the expression admits none of, a value of one character past the maximum,
//! and one the expression DOES admit (the row that shows the answer is the lookup's either
//! way) — and along WHICH operation of the surface resolves it.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.

use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{call, emulator, error_code, error_message, ok};

/// The published maximum of `GlossaryId`/`GlossaryTermId`, which two rows below sit outside:
/// `@length(min: 1, max: 36)` (`smithy_query(query="operation", operation="GetGlossary")`).
const PUBLISHED_MAXIMUM: usize = 36;

/// The identifiers every table below is driven with, each spelled so the modelled type would
/// rule it out — plus the last row, which the modelled type admits.
fn identifiers() -> Vec<(&'static str, String)> {
    vec![
        (
            "a hyphenated UUID form, which the expression admits no hyphen of",
            "5717528f-b8c0-4dc5-ba4c-4a3bc7ad0a29".to_string(),
        ),
        (
            "longer than the published maximum and carrying hyphens",
            "probe-glue-no-such-glossary-0a1b2c3d4e5f".to_string(),
        ),
        (
            "one character past the published maximum",
            "a".repeat(PUBLISHED_MAXIMUM + 1),
        ),
        ("upper case", "NOSUCHGLOSSARY".to_string()),
        (
            "characters the expression admits none of",
            "no.such_glossary!".to_string(),
        ),
        (
            "a value the expression and the length both admit",
            "nosuchglossary".to_string(),
        ),
    ]
}

/// The miss document the surface words a GLOSSARY it holds nothing for with: the sentence
/// inside the JSON object this surface carries a refusal in, with the identifier from the
/// request as its one variable part.
fn glossary_miss(identifier: &str) -> String {
    json!({ "Message": format!("Business glossary {identifier} not found.") }).to_string()
}

/// The same for a glossary TERM.
fn term_miss(identifier: &str) -> String {
    json!({ "Message": format!("Business glossary term {identifier} not found.") }).to_string()
}

/// Assert that `operation` answered the modelled miss for `identifier`, carrying `expected` as
/// its whole `Message`.
async fn assert_misses(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    request: &Value,
    expected: &str,
) {
    let (status, body) = call(router, operation, request).await;
    assert_eq!(
        status, 400,
        "case {case:?}: {operation} must answer the miss, got {status} with {body}"
    );
    assert!(
        error_code(&body).ends_with("EntityNotFoundException"),
        "case {case:?}: {operation} must answer EntityNotFoundException, got {} in {body}",
        error_code(&body)
    );
    assert_eq!(
        error_message(&body),
        expected,
        "case {case:?}: {operation} must word the miss {expected:?}, got {:?}",
        error_message(&body)
    );
}

/// Assert that `operation` served `request` with the modelled empty body.
async fn assert_served_empty(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    request: &Value,
) {
    let (status, body) = call(router, operation, request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: {operation} must answer 200, got {status} with {body}"
    );
    assert!(
        body.is_null() || body.as_object().is_some_and(Map::is_empty),
        "case {case:?}: {operation} models no members, got {body}"
    );
}

/// Every READ and WRITE of the surface that models a miss resolves the identifier it was given
/// and answers that miss — never a refusal of the identifier's spelling.
#[tokio::test]
async fn an_identifier_outside_the_modelled_type_is_resolved_and_answered_with_the_miss() {
    let router = emulator();

    for (case, identifier) in identifiers() {
        // The glossary's own reader and its update, which word the glossary miss.
        for operation in ["GetGlossary", "UpdateGlossary"] {
            assert_misses(
                &router,
                case,
                operation,
                &json!({ "Identifier": &identifier }),
                &glossary_miss(&identifier),
            )
            .await;
        }

        // The term's reader and update, which word the term miss.
        for operation in ["GetGlossaryTerm", "UpdateGlossaryTerm"] {
            assert_misses(
                &router,
                case,
                operation,
                &json!({ "Identifier": &identifier }),
                &term_miss(&identifier),
            )
            .await;
        }

        // The create of a term under a glossary: the PARENT it names is resolved, so the miss
        // it words is the glossary's and names the parent the request asked for.
        assert_misses(
            &router,
            case,
            "CreateGlossaryTerm",
            &json!({ "GlossaryIdentifier": &identifier, "Name": "Orphan" }),
            &glossary_miss(&identifier),
        )
        .await;
    }
}

/// The operations of the surface that model NO miss serve such an identifier: the deletes are
/// idempotent — an identifier that resolves to nothing removes nothing and is still answered
/// 200 with an empty body — and the term listing of a glossary that is not there is an empty
/// page naming the identifier it was asked about.
#[tokio::test]
async fn an_operation_that_models_no_miss_serves_such_an_identifier() {
    let router = emulator();

    for (case, identifier) in identifiers() {
        for operation in ["DeleteGlossary", "DeleteGlossaryTerm"] {
            assert_served_empty(
                &router,
                case,
                operation,
                &json!({ "Identifier": &identifier }),
            )
            .await;
            // Repeating the delete answers the same way: nothing was recorded by the first.
            assert_served_empty(
                &router,
                case,
                operation,
                &json!({ "Identifier": &identifier }),
            )
            .await;
        }

        let page = ok(
            &router,
            "ListGlossaryTerms",
            &json!({ "GlossaryIdentifier": &identifier }),
        )
        .await;
        assert_eq!(
            page.get("Items").and_then(Value::as_array).map(Vec::len),
            Some(0),
            "case {case:?}: the listing of a glossary that is not there is an empty page, got \
             {page}"
        );
        assert_eq!(
            page.get("GlossaryId").and_then(Value::as_str),
            Some(identifier.as_str()),
            "case {case:?}: the page names the identifier it was asked about, got {page}"
        );
    }
}

/// The lookup is a lookup and not a blanket miss: a glossary and a term the account HOLDS are
/// still read back under the identifiers their creates minted, and a delete of one still
/// removes it — so the misses above are about the records and not about the identifiers.
#[tokio::test]
async fn a_held_glossary_and_term_still_resolve() {
    let router = emulator();

    let created = ok(&router, "CreateGlossary", &json!({ "Name": "StoredGlossary" })).await;
    let glossary = created
        .get("Id")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("CreateGlossary must mint an Id, got {created}"))
        .to_string();
    let created_term = ok(
        &router,
        "CreateGlossaryTerm",
        &json!({ "GlossaryIdentifier": &glossary, "Name": "StoredTerm" }),
    )
    .await;
    let term = created_term
        .get("Id")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("CreateGlossaryTerm must mint an Id, got {created_term}"))
        .to_string();

    let read = ok(&router, "GetGlossary", &json!({ "Identifier": &glossary })).await;
    assert_eq!(
        read.get("Name").and_then(Value::as_str),
        Some("StoredGlossary"),
        "the stored glossary must be read back, got {read}"
    );
    let read_term = ok(&router, "GetGlossaryTerm", &json!({ "Identifier": &term })).await;
    assert_eq!(
        read_term.get("Name").and_then(Value::as_str),
        Some("StoredTerm"),
        "the stored term must be read back, got {read_term}"
    );
    let page = ok(
        &router,
        "ListGlossaryTerms",
        &json!({ "GlossaryIdentifier": &glossary }),
    )
    .await;
    assert_eq!(
        page.get("Items").and_then(Value::as_array).map(Vec::len),
        Some(1),
        "the glossary's own terms must be listed, got {page}"
    );

    // And the delete removes the record it addresses, which the read that follows reports as
    // the miss.
    assert_served_empty(
        &router,
        "the stored glossary",
        "DeleteGlossary",
        &json!({ "Identifier": &glossary }),
    )
    .await;
    assert_misses(
        &router,
        "the stored glossary",
        "GetGlossary",
        &json!({ "Identifier": &glossary }),
        &glossary_miss(&glossary),
    )
    .await;
}
