// SPDX-License-Identifier: CC0-1.0

//! The INVARIANCE of the refusal `DescribeConnectionType` answers for a name the service
//! holds no connection type under.
//!
//! RULE: a read of one connection type that resolves to no connection type is refused with
//! the operation's modelled `InvalidInputException` at HTTP 400 and ONE fixed sentence per
//! NAMESPACE — a name in the `REST-` prefixed namespace this account registers in is refused
//! as a record that does not exist, and a name outside it, resolved against the connectors the
//! service ships, as a connection type that is not available — each sentence naming nothing of
//! the request and nothing of this account's state, however the name is spelled and whatever
//! the registry holds beside it.
//!
//! `DescribeConnectionTypeRequest$ConnectionType` is `@required` and targets `NameString`
//! (length 1..255), and the operation models `AccessDeniedException`,
//! `InternalServiceException`, `InvalidInputException` and `ValidationException` — from
//! `smithy_query(query="operation", operation="DescribeConnectionType")`. The model documents
//! no message text for any of them, so the sentence itself is recorded behaviour.
//!
//! What this suite adds to the two suites that table the refusal itself
//! (`crate::connection_type_namespace_absence`, which pairs each namespace with the lifecycle
//! of a registration, and `crate::connection_type_description`, which tables it beside the
//! document a served type is answered with) is the INVARIANCE of each sentence: that every
//! name of one namespace is refused in BYTE-IDENTICAL words across the whole space the rule
//! generalises over — the length floor and ceiling the member publishes, the character sets a
//! name can be built from, and every state of a registration's lifecycle — that the two
//! namespaces never answer each other's sentence, and that repeating the read neither changes
//! the answer nor creates the absence it reports. The harness it asserts through is the one
//! those suites use, so no suite can come to hold its own reading of this refusal.

use serde_json::json;

use crate::connection_type_namespace_absence::{
    assert_described, assert_refused, describe, registration, DOES_NOT_EXIST, NOT_AVAILABLE,
    PREFIX, SHIPPED,
};
use crate::wire::{emulator, error_message, ok};

/// Every name of ONE namespace that the service holds no connection type under is refused in
/// the SAME words, and that sentence is byte-identical across the whole space of names in that
/// namespace: the message every row answers is compared to the message every other row of its
/// namespace answers, not only to the expected constant — and the two namespaces' sentences
/// differ from each other.
///
/// The rows differ along what the rule generalises over: which namespace the name is in (one
/// the account registers under, one the service ships in), whether a registration under it
/// never existed or was deleted, the name's length (the floor and the ceiling of
/// `NameString`, 1..255, inside and outside the custom namespace), its case, its suffix
/// against a registration the store holds, and the character set it is built from.
#[tokio::test]
async fn the_absence_sentence_is_byte_identical_across_each_namespace() {
    let router = emulator();

    // One registration the store holds throughout, and one it held and lost — so a row's
    // refusal is about its own name and not about an empty registry.
    let held = format!("{PREFIX}HELD");
    let removed = format!("{PREFIX}REMOVED");
    ok(&router, "RegisterConnectionType", &registration(&held)).await;
    ok(&router, "RegisterConnectionType", &registration(&removed)).await;
    ok(
        &router,
        "DeleteConnectionType",
        &json!({ "ConnectionType": &removed }),
    )
    .await;

    // The longest name the member admits (`NameString`, length 1..255), in each namespace, so
    // the ceiling is read on both sides of the prefix.
    let longest_custom = format!("{PREFIX}{}", "N".repeat(255 - PREFIX.len()));
    // (case, the name read, the sentence its namespace words an absence in)
    let rows: Vec<(&str, String, &str)> = vec![
        ("a custom name a delete removed", removed.clone(), DOES_NOT_EXIST),
        (
            "a custom name differing from a held one only in its suffix",
            format!("{held}-2"),
            DOES_NOT_EXIST,
        ),
        (
            "a custom name at the 255 ceiling",
            longest_custom,
            DOES_NOT_EXIST,
        ),
        (
            "a custom name of one character past the prefix",
            format!("{PREFIX}Q"),
            DOES_NOT_EXIST,
        ),
        (
            "a name no namespace holds",
            "NOT-A-CONNECTION-TYPE".to_string(),
            NOT_AVAILABLE,
        ),
        (
            "a shipped connector in mixed case",
            "Salesforce".to_string(),
            NOT_AVAILABLE,
        ),
        (
            "a shipped connector with a trailing space",
            format!("{SHIPPED} "),
            NOT_AVAILABLE,
        ),
        ("a name of one character", "Q".to_string(), NOT_AVAILABLE),
        ("a name at the 255 ceiling", "N".repeat(255), NOT_AVAILABLE),
        ("a name of punctuation alone", "-.-".to_string(), NOT_AVAILABLE),
        (
            "a name of digits alone",
            "1234567890".to_string(),
            NOT_AVAILABLE,
        ),
    ];

    // The messages answered, grouped by the sentence the row's namespace words an absence in.
    let mut answered: Vec<(&str, &str, String)> = Vec::new();
    for (case, name, expected) in &rows {
        assert_refused(&router, case, name, expected).await;
        // The read reports an absence; it does not create one. Asking again answers exactly
        // the same refusal, so nothing was recorded by the first read.
        let (_, body) = describe(&router, name).await;
        assert_refused(&router, case, name, expected).await;
        answered.push((case, expected, error_message(&body)));
    }

    // Within one namespace the sentence varies with nothing: every row answered the same bytes
    // as the first row of its own namespace, and never the other namespace's bytes.
    for expected in [DOES_NOT_EXIST, NOT_AVAILABLE] {
        let group: Vec<&(&str, &str, String)> = answered
            .iter()
            .filter(|(_, sentence, _)| *sentence == expected)
            .collect();
        let (first_case, _, first) = group[0];
        for (case, _, message) in &group[1..] {
            assert_eq!(
                message, first,
                "case {case:?}: the refusal must be the same sentence as case {first_case:?} \
                 ({first:?}), got {message:?}"
            );
        }
        let other = if expected == DOES_NOT_EXIST {
            NOT_AVAILABLE
        } else {
            DOES_NOT_EXIST
        };
        assert_ne!(
            first.as_str(), other,
            "case {first_case:?}: the two namespaces word an absence differently, got \
             {first:?} for both"
        );
    }

    // The registration still held, and the connector the service ships, are both answered —
    // so every refusal above is about the name asked for and the reads changed nothing.
    assert_described(&router, "the registration still held", &held).await;
    assert_described(&router, "a connector the service ships", SHIPPED).await;
}

/// The sentence does not vary across the LIFECYCLE either: a custom name is refused in the
/// same words before any registration exists and after one is deleted, and a name outside the
/// custom namespace read at each of those moments is refused in its own namespace's words at
/// every one of them.
#[tokio::test]
async fn the_absence_sentence_does_not_vary_across_the_lifecycle() {
    let router = emulator();

    // A name outside the custom namespace that names no shipped connector, read alongside
    // every lifecycle step below: the yardstick the custom namespace's refusal is compared to.
    let outside = "NO-SUCH-CONNECTION-TYPE";
    // (case, the name registered and then deleted)
    let rows: Vec<(&str, String)> = vec![
        ("the shortest name past the prefix", format!("{PREFIX}A")),
        (
            "a name carrying digits and separators",
            format!("{PREFIX}ORDERS-API-2"),
        ),
    ];

    for (case, name) in &rows {
        // Before anything is registered under it.
        assert_refused(&router, case, name, DOES_NOT_EXIST).await;
        assert_refused(&router, "outside the custom namespace", outside, NOT_AVAILABLE).await;

        ok(&router, "RegisterConnectionType", &registration(name)).await;
        assert_described(&router, case, name).await;
        // A name the registry does hold changes nothing about a name it does not.
        assert_refused(&router, "outside the custom namespace", outside, NOT_AVAILABLE).await;

        ok(
            &router,
            "DeleteConnectionType",
            &json!({ "ConnectionType": name }),
        )
        .await;
        // After the delete: the same words as before the registration ever existed.
        assert_refused(&router, case, name, DOES_NOT_EXIST).await;
        assert_refused(&router, "outside the custom namespace", outside, NOT_AVAILABLE).await;
    }
}
