// SPDX-License-Identifier: CC0-1.0

//! What a business-glossary write that addressed a record the account does not hold leaves
//! behind: NOTHING.
//!
//! RULE: an identifier a glossary operation is given is RESOLVED against the glossaries and
//! terms the account holds — whatever its spelling, so a value the modelled `GlossaryId` /
//! `GlossaryTermId` type would rule out is an identifier that resolves to nothing and not a
//! malformed one — and a write whose identifier resolves to nothing is refused with the
//! modelled `EntityNotFoundException` (HTTP 400) WITHOUT recording anything: no glossary and
//! no term comes into existence under that identifier, and the records the account does hold
//! are left exactly as they were.
//!
//! The modelled constraints the identifiers below sit outside are `GlossaryId` and
//! `GlossaryTermId`: `@length(1..36)`, `@pattern("^[a-z0-9]+$")`
//! (`smithy_query(query="operation", operation="CreateGlossaryTerm,UpdateGlossaryTerm")`).
//! The error sets these operations bind carry `EntityNotFoundException` and no
//! `ValidationException` at all, so the refusal of an unresolvable identifier is the miss.
//!
//! The rows differ along what the rule generalises over: HOW the identifier falls outside the
//! modelled type — a hyphenated form, a value longer than the published maximum, upper case,
//! characters the expression admits none of — and one value the modelled type ADMITS, which is
//! the row showing the answer comes from the lookup either way.
//!
//! The ORDER is what this suite adds to its sibling `glossary_identifier_resolution.rs`, which
//! pins the refusal itself and the exact document it is worded in: here the refused write comes
//! FIRST and every read follows it, so what is asserted is that the refusal recorded nothing.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{call, emulator, error_code, error_message, ok};

/// The published maximum of `GlossaryId`/`GlossaryTermId`: `@length(min: 1, max: 36)`
/// (`smithy_query(query="operation", operation="GetGlossary")`).
const PUBLISHED_MAXIMUM: usize = 36;

/// The identifiers the table below is driven with: five the modelled type would rule out, each
/// in a different way, and one it admits.
fn identifiers() -> Vec<(&'static str, String)> {
    vec![
        (
            "a hyphenated form the expression admits no hyphen of",
            "gl-nonexistent-9f2c4a".to_string(),
        ),
        (
            "longer than the published maximum",
            "a".repeat(PUBLISHED_MAXIMUM + 1),
        ),
        (
            "exactly the published maximum, which the length admits",
            "b".repeat(PUBLISHED_MAXIMUM),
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

/// The sentence the surface words a GLOSSARY it holds nothing for with, whose one variable part
/// is the identifier the request carried. The JSON document the sentence travels in is pinned
/// by `tests/all/glossary_identifier_resolution.rs`, so this suite asserts the sentence alone.
fn glossary_miss(identifier: &str) -> String {
    format!("Business glossary {identifier} not found.")
}

/// The same for a glossary TERM.
fn term_miss(identifier: &str) -> String {
    format!("Business glossary term {identifier} not found.")
}

/// Assert that `operation` refused `request` with the surface's miss for `identifier`, and
/// return nothing: what the refusal did to the store is asserted by the caller's own reads.
async fn assert_missed(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    request: &Value,
    sentence: &str,
) {
    let (status, body) = call(router, operation, request).await;
    assert_eq!(
        status, 400,
        "case {case:?}: {operation} must answer the miss with HTTP 400, got {status} with {body}"
    );
    assert!(
        error_code(&body).ends_with("EntityNotFoundException"),
        "case {case:?}: {operation} must answer EntityNotFoundException, got {} in {body}",
        error_code(&body)
    );
    assert!(
        error_message(&body).contains(sentence),
        "case {case:?}: {operation} must word the miss with {sentence:?}, got {:?}",
        error_message(&body)
    );
}

/// The `Name` of every entry of a listing answer, in the order the service reported them.
fn listed_names(page: &Value) -> Vec<String> {
    page["Items"]
        .as_array()
        .unwrap_or_else(|| panic!("Items must be a list, got {page}"))
        .iter()
        .map(|item| {
            item["Name"]
                .as_str()
                .unwrap_or_else(|| panic!("every entry carries a Name, got {item}"))
                .to_string()
        })
        .collect()
}

/// RULE: a refused `CreateGlossaryTerm` records nothing — the glossary it named still resolves
/// to nothing, holds no terms, and is in no listing — and the glossary the account DOES hold is
/// untouched.
#[tokio::test]
async fn a_refused_term_create_records_no_glossary_under_the_identifier_it_named() {
    for (case, identifier) in identifiers() {
        let (router, held, held_term) = emulator_with_a_held_glossary().await;
        let listed_before = listed_names(&ok(&router, "ListGlossaries", &json!({})).await);

        assert_missed(
            &router,
            case,
            "CreateGlossaryTerm",
            &json!({ "GlossaryIdentifier": &identifier, "Name": "OrphanTerm" }),
            &glossary_miss(&identifier),
        )
        .await;

        // Nothing was vivified under the identifier the refused create named: its own reader
        // still misses, its term listing is empty, and the account's glossaries are the ones
        // that were there before.
        assert_missed(
            &router,
            case,
            "GetGlossary",
            &json!({ "Identifier": &identifier }),
            &glossary_miss(&identifier),
        )
        .await;
        let orphans = ok(
            &router,
            "ListGlossaryTerms",
            &json!({ "GlossaryIdentifier": &identifier }),
        )
        .await;
        assert_eq!(
            listed_names(&orphans),
            Vec::<String>::new(),
            "case {case:?}: a refused create must leave no term under the identifier, got \
             {orphans}"
        );
        assert_eq!(
            listed_names(&ok(&router, "ListGlossaries", &json!({})).await),
            listed_before,
            "case {case:?}: a refused create must leave the account's glossaries as they were"
        );

        // And the glossary the account holds still reads back with its own term.
        let read = ok(&router, "GetGlossary", &json!({ "Identifier": &held })).await;
        assert_eq!(
            read["Name"],
            json!("HeldGlossary"),
            "case {case:?}: the held glossary must be untouched, got {read}"
        );
        let read_term = ok(&router, "GetGlossaryTerm", &json!({ "Identifier": &held_term })).await;
        assert_eq!(
            read_term["Name"],
            json!("HeldTerm"),
            "case {case:?}: the held term must be untouched, got {read_term}"
        );
    }
}

/// RULE: a refused `UpdateGlossaryTerm` records nothing — the term it named still resolves to
/// nothing, and the term the account DOES hold keeps the name its create gave it, so the
/// refused update applied to no record at all.
#[tokio::test]
async fn a_refused_term_update_records_no_term_under_the_identifier_it_named() {
    for (case, identifier) in identifiers() {
        let (router, held, held_term) = emulator_with_a_held_glossary().await;

        assert_missed(
            &router,
            case,
            "UpdateGlossaryTerm",
            &json!({ "Identifier": &identifier, "Name": "ShouldNotApply" }),
            &term_miss(&identifier),
        )
        .await;

        assert_missed(
            &router,
            case,
            "GetGlossaryTerm",
            &json!({ "Identifier": &identifier }),
            &term_miss(&identifier),
        )
        .await;
        let page = ok(
            &router,
            "ListGlossaryTerms",
            &json!({ "GlossaryIdentifier": &held }),
        )
        .await;
        assert_eq!(
            listed_names(&page),
            vec!["HeldTerm".to_string()],
            "case {case:?}: a refused update must leave the held glossary's terms, got {page}"
        );

        // The update the account's own term DOES take still applies, so the refusals above are
        // about the records and not about the operation.
        let updated = ok(
            &router,
            "UpdateGlossaryTerm",
            &json!({ "Identifier": &held_term, "Name": "RenamedTerm" }),
        )
        .await;
        assert_eq!(
            updated["Name"],
            json!("RenamedTerm"),
            "case {case:?}: the held term's own update must apply, got {updated}"
        );
        let read_term = ok(&router, "GetGlossaryTerm", &json!({ "Identifier": &held_term })).await;
        assert_eq!(
            read_term["Name"],
            json!("RenamedTerm"),
            "case {case:?}: the applied update must be read back, got {read_term}"
        );
    }
}

/// An emulator holding one glossary with one term in it, with the two identifiers their
/// creates minted: the records every row above asserts were left alone.
async fn emulator_with_a_held_glossary() -> (MultiServiceRouter, String, String) {
    let router = emulator();
    let created = ok(&router, "CreateGlossary", &json!({ "Name": "HeldGlossary" })).await;
    let glossary = created["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateGlossary must mint an Id, got {created}"))
        .to_string();
    let created_term = ok(
        &router,
        "CreateGlossaryTerm",
        &json!({ "GlossaryIdentifier": &glossary, "Name": "HeldTerm" }),
    )
    .await;
    let term = created_term["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateGlossaryTerm must mint an Id, got {created_term}"))
        .to_string();
    (router, glossary, term)
}
