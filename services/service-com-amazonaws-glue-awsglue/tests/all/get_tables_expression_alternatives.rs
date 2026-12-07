// SPDX-License-Identifier: CC0-1.0

//! The ALTERNATIVES one `GetTables` `Expression` is a list of, and how a value one of them is
//! no pattern is refused.
//!
//! RULE: the `Expression` a catalog listing narrows by is a list of name patterns separated by
//! `|`, and each alternative is a pattern in its OWN right: the listing compiles every
//! alternative by itself and selects the tables whose whole name matches ANY of them, so a
//! value one of whose alternatives is no regular expression is refused with the operation's
//! modelled `InvalidInputException` (HTTP 400) — even where the whole value would compile as
//! one expression — and the refusal RELAYS what the engine compiling it said about THAT
//! alternative: the fault, the index into the alternative the parse stopped at, the
//! alternative on a line of its own and a caret under that index.
//!
//! `GetTablesRequest$Expression` targets `FilterString` (length 0..2048) and the operation
//! declares `InvalidInputException`
//! (`smithy_query(query="operation", operation="GetTables")`); the pattern language and the
//! relayed diagnostic are recorded behaviour, pinned here.
//!
//! The rows differ along what the rule generalises over: WHICH alternative is no pattern (the
//! first, a middle one, the last), how many alternatives the value carries, the CLASS of the
//! fault (an unclosed group, an unmatched closing parenthesis, an unclosed class, an
//! impossible range, a dangling quantifier), where in its alternative the fault sits (its
//! first character, inside it, past its last), whether a wildcard the catalog expands sits
//! before it, and whether the characters before it are single- or multi-byte. The SELECTION
//! rows differ along how many alternatives select, whether they overlap, and whether an
//! alternative carries a wildcard.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{call, emulator, error_code, error_message, ok, table_names};

/// The database the listings in this suite are served from.
const DATABASE: &str = "expression_alternatives_db";

/// The tables it holds, so a listing that is not refused has something to select from.
const TABLES: [&str; 4] = ["andes_3_0_data", "events", "events_raw", "orders"];

/// A database holding [`TABLES`].
async fn catalog(router: &MultiServiceRouter) {
    ok(
        router,
        "CreateDatabase",
        &json!({ "DatabaseInput": { "Name": DATABASE } }),
    )
    .await;
    for table in TABLES {
        ok(
            router,
            "CreateTable",
            &json!({ "DatabaseName": DATABASE, "TableInput": { "Name": table } }),
        )
        .await;
    }
}

/// One `GetTables` call narrowed by `expression`.
async fn listed(router: &MultiServiceRouter, expression: &str) -> (u16, Value) {
    call(
        router,
        "GetTables",
        &json!({ "DatabaseName": DATABASE, "Expression": expression }),
    )
    .await
}

/// A value one of whose alternatives is no pattern is refused, and the statement is about THAT
/// alternative: its own text, with the index counted in its own characters.
#[tokio::test]
async fn an_alternative_that_is_no_pattern_is_refused_with_the_fault_placed_in_it() {
    let router = emulator();
    catalog(&router).await;

    // (case, the Expression sent, the whole Message the refusal carries)
    let cases: [(&str, &str, &str); 9] = [
        (
            // A group a caller opened meaning to group two alternatives: the whole value is
            // one expression, each alternative of it is not.
            "a group the first alternative never closes",
            "andes_3_0_(data|parquet)",
            "Unclosed group near index 15\nandes_3_0_(data",
        ),
        (
            "the second alternative never closes its group",
            "events|(orders",
            "Unclosed group near index 7\n(orders",
        ),
        (
            "the last of three alternatives never closes its group",
            "events|orders|(andes",
            "Unclosed group near index 6\n(andes",
        ),
        (
            // The leftmost alternative that is no pattern is the one stated: the parenthesis
            // nothing opened sits in a LATER alternative than the unclosed group.
            "two alternatives are no pattern",
            "(events|orders)",
            "Unclosed group near index 7\n(events",
        ),
        (
            "an alternative closing a group nothing opened",
            "events|orders)",
            "Unmatched closing ')' near index 6\norders)\n      ^",
        ),
        (
            "an alternative that never closes its character class",
            "events|ev[",
            "Unclosed character class near index 2\nev[\n  ^",
        ),
        (
            "an alternative whose character range runs backwards",
            "events|t[b-a]",
            "Illegal character range near index 4\nt[b-a]\n    ^",
        ),
        (
            "an alternative opening with a quantifier with nothing to repeat",
            "events|+orders",
            "Dangling meta character '+' near index 0\n+orders\n^",
        ),
        (
            // The wildcard the catalog expands and a multi-byte character before the fault:
            // the index still counts the characters of the alternative the caller wrote.
            "a wildcard and a multi-byte character before the fault",
            "orders|*é[b-a]",
            "Illegal character range near index 5\n*é[b-a]\n     ^",
        ),
    ];

    for (case, expression, expected) in cases {
        let (status, body) = listed(&router, expression).await;
        assert_eq!(
            status, 400,
            "case {case:?}: {expression:?} carries an alternative that is no pattern and must \
             be refused, got {status} with {body}"
        );
        assert!(
            error_code(&body).ends_with("InvalidInputException"),
            "case {case:?}: expected InvalidInputException, got {} in {body}",
            error_code(&body)
        );
        let message = error_message(&body);
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
        // The statement is about the alternative and nothing else: the whole value, with its
        // separator, is never written out.
        assert!(
            !message.contains('|'),
            "case {case:?}: the refusal states one alternative, not the whole value, got \
             {message:?}"
        );
    }
}

/// A value every alternative of which is a pattern selects the tables any alternative matches
/// as a WHOLE — which is what the list means.
#[tokio::test]
async fn every_alternative_selects_the_tables_it_matches() {
    let router = emulator();
    catalog(&router).await;

    // (case, the Expression sent, the names it selects)
    let cases: [(&str, &str, Vec<&str>); 6] = [
        ("one alternative", "events", vec!["events"]),
        (
            "two alternatives, each selecting one table",
            "events|orders",
            vec!["events", "orders"],
        ),
        (
            "three alternatives, one of which selects nothing",
            "events|orders|nosuchtable",
            vec!["events", "orders"],
        ),
        (
            "two alternatives whose selections overlap",
            "events*|events_raw",
            vec!["events", "events_raw"],
        ),
        (
            "one alternative repeated, which selects its table once",
            "orders|orders",
            vec!["orders"],
        ),
        (
            "an alternative carrying a wildcard beside a literal one",
            "andes_3_0_*|orders",
            vec!["andes_3_0_data", "orders"],
        ),
    ];

    for (case, expression, expected) in cases {
        let (status, page) = listed(&router, expression).await;
        assert_eq!(
            status, 200,
            "case {case:?}: {expression:?} is a list of patterns and must be served, got \
             {status} with {page}"
        );
        assert_eq!(
            table_names(&page),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            table_names(&page)
        );
    }
}
