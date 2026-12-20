// SPDX-License-Identifier: CC0-1.0

//! `CreateCustomEntityType` over the LENGTH of its `RegexString`.
//!
//! RULE: a request member's value is admitted whenever the member's own modelled constraints
//! admit it, so every `RegexString` inside `NameString`'s `@length` (1..255) that IS a regular
//! expression is stored and read back — no ceiling of this emulator's own may refuse one.
//! `GetCustomEntityType` then reports the stored pattern verbatim and
//! `DeleteCustomEntityType` removes it, so the record a create accepted is reachable from
//! both ends.
//!
//! Source of the bound: `CreateCustomEntityType$RegexString` targets `NameString`, `@length`
//! min 1 / max 255 (`smithy_query(query="operation", operation="CreateCustomEntityType")`).
//!
//! The rows differ along what the rule generalises over: the LENGTH of the expression (the
//! modelled minimum, a mid-range value, and the modelled maximum itself) and the construct the
//! expression repeats to reach that length — an escape class, a bracketed class, an
//! alternation, a quantified group — because what a long expression costs to read depends on
//! the construct it is built from.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.

use serde_json::json;

use crate::wire::{call, emulator, error_code, error_message, ok};

/// The `@length` maximum of the type `RegexString` targets (`NameString`), as the model
/// declares it.
const REGEX_STRING_MAX_CHARS: usize = 255;

/// The `@length` minimum of that same type.
const REGEX_STRING_MIN_CHARS: usize = 1;

/// `Message` `GetCustomEntityType` and `DeleteCustomEntityType` answer for a name this
/// account holds no pattern under.
fn not_found(name: &str) -> String {
    format!(
        "An existing Custom Entity Type: {name} cannot be found for Account Id {}",
        crate::wire::ACCOUNT_ID
    )
}

/// `unit` repeated `copies` times followed by `tail`: a row states the construct it repeats
/// and the literal it ends on, so the expression stays a well-formed one at any length.
fn run_of(unit: &str, copies: usize, tail: &str) -> String {
    format!("{}{tail}", unit.repeat(copies))
}

/// The rows: a case name and the expression it sends, spanning the modelled length range and
/// the constructs a long custom pattern is written from.
fn rows() -> Vec<(String, String)> {
    vec![
        (
            "one character, the modelled minimum".to_string(),
            run_of("7", REGEX_STRING_MIN_CHARS, ""),
        ),
        (
            // The classic digit-run classifier: an escape class repeated to half the bound.
            "a digit-class run of 128 characters".to_string(),
            run_of(r"\d", 64, ""),
        ),
        (
            "a digit-class run filling the modelled maximum".to_string(),
            run_of(r"\d", 127, "7"),
        ),
        (
            "a word-class run filling the modelled maximum".to_string(),
            run_of(r"\w", 127, "x"),
        ),
        (
            "a bracketed digit class repeated to the modelled maximum".to_string(),
            run_of("[0-9]", 51, ""),
        ),
        (
            "an alternation of literals at the modelled maximum".to_string(),
            format!("({})", run_of("ab|", 83, "zzzz")),
        ),
        (
            "quantified groups repeated to the modelled maximum".to_string(),
            run_of(r"(\d{2}-)", 31, "ABCDEFG"),
        ),
        (
            "a literal run at the modelled maximum".to_string(),
            run_of("EMPLOYEE-", 28, "ABC"),
        ),
    ]
}

/// Every expression inside the member's modelled length is accepted, reported back verbatim
/// and deletable.
#[tokio::test]
async fn every_regex_string_inside_the_modelled_length_round_trips() {
    let router = emulator();
    for (index, (case, regex_string)) in rows().into_iter().enumerate() {
        let length = regex_string.chars().count();
        assert!(
            (REGEX_STRING_MIN_CHARS..=REGEX_STRING_MAX_CHARS).contains(&length),
            "case {case}: the row itself must sit inside the modelled length, got {length}"
        );
        let name = format!("length-bound-{index}");

        let created = ok(
            &router,
            "CreateCustomEntityType",
            &json!({
                "Name": name,
                "RegexString": regex_string,
                "ContextWords": ["ssn"],
            }),
        )
        .await;
        assert_eq!(
            created["Name"].as_str().unwrap_or_default(),
            name,
            "case {case}: the create must answer the name it stored, got {created}"
        );

        let read = ok(&router, "GetCustomEntityType", &json!({ "Name": name })).await;
        assert_eq!(
            read["Name"].as_str().unwrap_or_default(),
            name,
            "case {case}: the read must report the name it was asked for, got {read}"
        );
        assert_eq!(
            read["RegexString"].as_str().unwrap_or_default(),
            regex_string,
            "case {case}: the read must report the {length}-character expression as sent, got \
             {read}"
        );
        assert_eq!(
            read["ContextWords"],
            json!(["ssn"]),
            "case {case}: the read must report the context words as sent, got {read}"
        );

        let deleted = ok(
            &router,
            "DeleteCustomEntityType",
            &json!({ "Name": name }),
        )
        .await;
        assert_eq!(
            deleted["Name"].as_str().unwrap_or_default(),
            name,
            "case {case}: the delete must answer the name it removed, got {deleted}"
        );

        let (status, missing) = call(&router, "GetCustomEntityType", &json!({ "Name": name })).await;
        assert_eq!(
            status, 400,
            "case {case}: the deleted pattern must be gone, got {status} with {missing}"
        );
        assert!(
            error_code(&missing).ends_with("EntityNotFoundException"),
            "case {case}: expected EntityNotFoundException, got {} in {missing}",
            error_code(&missing)
        );
        assert_eq!(
            error_message(&missing),
            not_found(&name),
            "case {case}: expected the absent-pattern wording, got {:?}",
            error_message(&missing)
        );
    }
}

/// One character past the modelled maximum is the only length this member refuses, and it is
/// refused by the request boundary rather than served.
#[tokio::test]
async fn one_character_past_the_modelled_maximum_is_refused() {
    let router = emulator();
    let too_long = run_of(r"\d", 127, "77");
    let (status, refused) = call(
        &router,
        "CreateCustomEntityType",
        &json!({ "Name": "past-the-bound", "RegexString": too_long }),
    )
    .await;
    assert_eq!(
        status, 400,
        "case one past the maximum: expected 400, got {status} with {refused}"
    );

    // Nothing was stored for the refused create.
    let (status, missing) = call(
        &router,
        "GetCustomEntityType",
        &json!({ "Name": "past-the-bound" }),
    )
    .await;
    assert_eq!(
        status, 400,
        "case one past the maximum: the refused create must have stored nothing, got {status} \
         with {missing}"
    );
    assert!(
        error_code(&missing).ends_with("EntityNotFoundException"),
        "case one past the maximum: expected EntityNotFoundException, got {} in {missing}",
        error_code(&missing)
    );
}
