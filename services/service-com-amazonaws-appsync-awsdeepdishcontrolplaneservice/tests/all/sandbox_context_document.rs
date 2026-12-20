// SPDX-License-Identifier: CC0-1.0

//! The `context` DOCUMENT both halves of the sandbox are handed, end to end over HTTP.
//!
//! `EvaluateMappingTemplate$context` and `EvaluateCode$context` are the same member — "the map
//! that holds all of the contextual information for your resolver invocation", `@length`
//! 2..28000 with `@pattern` `^[\s\S]*$`
//! (`smithy_query(query="shape", shape="Context")`) — a caller writes by hand, and that
//! pattern admits every character, exotic whitespace and line separators included. The rule
//! these suites hold both operations to:
//!
//! 1. the document is read as ONE JSON value: whitespace of any kind framing it is no part of
//!    the value, and whatever follows that value is ignored, so a document that states a
//!    resolver context states it however it is framed and whatever trails it;
//! 2. a document that states NO value at all — every character of it whitespace — states no
//!    resolver context, so the ROOT property of the mock is the one that failed validation and
//!    the call is SERVED (HTTP 200) with that report in the response's own `error` member,
//!    naming the root path and nothing under it;
//! 3. a document that states a value that is no map is still the 400 `BadRequestException` the
//!    member's modelled form takes — the REQUEST is what is malformed, not the mock.
//!
//! The rows differ along what the rule generalises over: which whitespace frames the document
//! (a line separator, a paragraph separator, a next line, a form feed, a no-break space, an
//! ideographic space, an ordinary blank line), what follows the value it states (nothing, a
//! second document, plain text), and — for a document stating nothing — which whitespace it is
//! made of and how many lines it spans.
//!
//! Every assertion goes through the router the production emulator mounts, so these exercise
//! routing, restJson1 (de)serialization and both handlers together.

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

// The router, the request helper and the APPSYNC_JS module completion are the crate's shared
// test harness, reused rather than copied.
use super::error_contract::{call, router, Answer};
use super::evaluate_code::mapping;

/// `EvaluateMappingTemplate`'s own path
/// (`smithy_query(query="operation", operation="EvaluateMappingTemplate")`).
const TEMPLATE_PATH: &str = "/v1/dataplane-evaluatetemplate";

/// `EvaluateCode`'s own path (`smithy_query(query="operation", operation="EvaluateCode")`).
const CODE_PATH: &str = "/v1/dataplane-evaluatecode";

/// The only runtime AppSync supports, both members as `AppSyncRuntime` requires them.
const RUNTIME: (&str, &str) = ("APPSYNC_JS", "1.0.0");

/// The sentence a mock context's failed properties are reported with, ending in the ROOT path:
/// the whole document is what failed validation, so there is no property under it to name.
const ROOT_FAILED: &str =
    "The following properties in your mock context object failed validation: ctx.";

/// The context document every "a context IS stated" row states, around whatever framing and
/// trailing text the row adds.
const STATED: &str = r#"{"arguments":{"id":"7"}}"#;

/// Render a template over `context` through `EvaluateMappingTemplate`.
async fn evaluate_template(router: &MultiServiceRouter, template: &str, context: &str) -> Answer {
    call(
        router,
        "POST",
        TEMPLATE_PATH,
        Some(json!({"template": template, "context": context})),
    )
    .await
}

/// Run an APPSYNC_JS mapping over `context` through `EvaluateCode`.
async fn evaluate_code(router: &MultiServiceRouter, code: &str, context: &str) -> Answer {
    call(
        router,
        "POST",
        CODE_PATH,
        Some(json!({
            "runtime": {"name": RUNTIME.0, "runtimeVersion": RUNTIME.1},
            "code": mapping(code),
            "context": context,
            "function": "request",
        })),
    )
    .await
}

/// The `error.message` of an answer, or the empty string where it carries none.
fn reported(answer: &Answer) -> &str {
    answer.body["error"]["message"].as_str().unwrap_or_default()
}

/// The `evaluationResult` of an answer, or `None` where the response carries none.
fn result(answer: &Answer) -> Option<&str> {
    answer.body["evaluationResult"].as_str()
}

/// Every way a row frames or trails the one context document it states.
///
/// The whitespace characters are the ones outside JSON's own four that a caller's editor or
/// language writes: `\u{2028}` LINE SEPARATOR, `\u{2029}` PARAGRAPH SEPARATOR, `\u{85}` NEXT
/// LINE, `\u{c}` FORM FEED, `\u{b}` LINE TABULATION, `\u{a0}` NO-BREAK SPACE and `\u{3000}`
/// IDEOGRAPHIC SPACE — every one of them inside `^[\s\S]*$`.
fn documents_stating_a_context() -> Vec<(String, String)> {
    let framings: &[(&str, &str, &str)] = &[
        ("no framing at all", "", ""),
        ("an ordinary blank line on each side", "\n  ", "\n"),
        ("a trailing line separator", "", "\u{2028}"),
        ("a leading line separator", "\u{2028}", ""),
        ("a trailing paragraph separator", "", "\u{2029}"),
        ("a trailing next line", "", "\u{85}"),
        ("a trailing form feed", "", "\u{c}"),
        ("a trailing line tabulation", "", "\u{b}"),
        ("no-break spaces on each side", "\u{a0}", "\u{a0}"),
        ("ideographic spaces on each side", "\u{3000}", "\u{3000}"),
    ];
    let trailers: &[(&str, &str)] = &[
        ("nothing after it", ""),
        ("a second document after it", "\n{\"arguments\":{\"id\":\"ignored\"}}"),
        ("plain text after it", "\nnot a document at all"),
        ("a line separator and text after it", "\u{2028}trailing"),
    ];
    let mut rows = Vec::new();
    for (framing, before, after) in framings {
        for (trailer, trailing) in trailers {
            rows.push((
                format!("a context with {framing} and {trailer}"),
                format!("{before}{STATED}{after}{trailing}"),
            ));
        }
    }
    rows
}

/// Every way a row states a document carrying NO value at all: whitespace from end to end,
/// each row at least the two characters `Context`'s `@length` requires.
fn documents_stating_nothing() -> &'static [(&'static str, &'static str)] {
    &[
        ("two spaces", "  "),
        ("two newlines", "\n\n"),
        ("a tab and a newline", "\t\n"),
        ("blank lines spanning three lines", "\n \n "),
        ("a carriage return and a newline", "\r\n"),
        ("two line separators", "\u{2028}\u{2028}"),
        ("a paragraph separator and a newline", "\u{2029}\n"),
        ("two no-break spaces", "\u{a0}\u{a0}"),
        ("a form feed and a space", "\u{c} "),
        ("two ideographic spaces", "\u{3000}\u{3000}"),
    ]
}

/// Rule 1, through the VELOCITY half: a document stating a resolver context is rendered over,
/// however it is framed and whatever trails it.
#[tokio::test]
async fn a_framed_context_document_is_rendered_over_by_the_template_half() {
    let router = router();

    for (case, context) in documents_stating_a_context() {
        let answer = evaluate_template(&router, "$ctx.arguments.id", &context).await;
        assert_eq!(
            (answer.status, result(&answer)),
            (200, Some("7")),
            "case {case:?}: expected the render of the context the document states, got {} {:?}",
            answer.status,
            answer.body
        );
        assert_eq!(
            (
                answer.body["stash"].as_str(),
                answer.body["outErrors"].as_str(),
                reported(&answer)
            ),
            (Some("{}"), Some("[]"), ""),
            "case {case:?}: expected the members of a run that rendered, got {:?}",
            answer.body
        );
    }
}

/// Rule 1, through the APPSYNC_JS half: the same documents bind the same context for code.
#[tokio::test]
async fn a_framed_context_document_is_bound_for_the_code_half() {
    let router = router();

    for (case, context) in documents_stating_a_context() {
        let answer = evaluate_code(
            &router,
            "export function request(ctx) { return {id: ctx.args.id} }",
            &context,
        )
        .await;
        assert_eq!(
            (answer.status, result(&answer)),
            (200, Some(r#"{"id":"7"}"#)),
            "case {case:?}: expected the run over the context the document states, got {} {:?}",
            answer.status,
            answer.body
        );
        assert_eq!(
            reported(&answer),
            "",
            "case {case:?}: a document stating a context is no error, got {:?}",
            answer.body
        );
    }
}

/// Rule 2: a document stating no value at all states no resolver context, so both halves serve
/// the mock-context report naming the ROOT property and evaluate nothing.
#[tokio::test]
async fn a_document_stating_nothing_is_the_root_property_failing_validation() {
    let router = router();

    for (case, context) in documents_stating_nothing() {
        let rendered = evaluate_template(&router, "$ctx.arguments.id", context).await;
        assert_eq!(
            (rendered.status, reported(&rendered), result(&rendered)),
            (200, ROOT_FAILED, None),
            "case {case:?} through the template half: expected the served root report, got {} {:?}",
            rendered.status,
            rendered.body
        );

        let ran = evaluate_code(
            &router,
            "export function request(ctx) { return {id: ctx.args.id} }",
            context,
        )
        .await;
        assert_eq!(
            (ran.status, reported(&ran), result(&ran)),
            (200, ROOT_FAILED, None),
            "case {case:?} through the code half: expected the served root report, got {} {:?}",
            ran.status,
            ran.body
        );
    }
}

/// Rule 3: a document that states a value which is no map is still the modelled refusal — the
/// reading above widens what a document may be FRAMED by and FOLLOWED by, not what the one
/// value it states may be.
#[tokio::test]
async fn a_document_stating_a_value_that_is_no_map_is_still_refused() {
    let router = router();

    // The rows differ along the kind of value the document states, and each is framed and
    // trailed the way rule 1's rows are, so the refusal does not depend on the framing.
    let values: &[(&str, &str)] = &[
        ("a list", "[1]"),
        ("a number", "12"),
        ("a quoted string", "\"text\""),
        ("a literal", "null"),
    ];
    for (case, value) in values {
        for framed in [
            value.to_string(),
            format!("\u{2028}{value}\u{2028}"),
            format!("{value}\ntrailing"),
        ] {
            let refused = evaluate_template(&router, "rendered", &framed).await;
            assert_eq!(
                (
                    refused.status,
                    refused.error_type.as_str(),
                    refused.message.as_str()
                ),
                (400, "BadRequestException", "Invalid context given."),
                "case {case:?} framed as {framed:?}: expected the refusal, got {} {:?}",
                refused.status,
                refused.body
            );

            let code_refused = evaluate_code(
                &router,
                "export function request(ctx) { return {} }",
                &framed,
            )
            .await;
            assert_eq!(
                (
                    code_refused.status,
                    code_refused.error_type.as_str(),
                    code_refused.message.as_str()
                ),
                (400, "BadRequestException", "Invalid context given."),
                "case {case:?} framed as {framed:?} through the code half: expected the \
                 refusal, got {} {:?}",
                code_refused.status,
                code_refused.body
            );
        }
    }
}

/// Rule 2's boundary with the parse diagnosis: a document whose one value is MALFORMED is
/// still diagnosed by the parse, in the half that serves that diagnosis — a document that
/// states nothing is not a malformed value, and a malformed value is not a missing context.
#[tokio::test]
async fn a_malformed_value_is_still_diagnosed_by_the_parse() {
    let router = router();

    // The rows differ along the fault the parse stops on and where it sits.
    let malformed: &[(&str, &str, &str)] = &[
        ("a bare word", "not json", "Unrecognized token 'not'"),
        (
            "a word where a member name belongs",
            "{\n  oops\n}",
            "Unexpected character ('o' (code 111))",
        ),
        (
            "a member name without its value",
            "{\"arguments\":}",
            "Unexpected character ('}' (code 125))",
        ),
    ];
    for (case, context, opening) in malformed {
        let answer = evaluate_code(
            &router,
            "export function request(ctx) { return {} }",
            context,
        )
        .await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: a context the parse refused is a served call, got {:?}",
            answer.body
        );
        let message = reported(&answer);
        assert!(
            message.starts_with(opening),
            "case {case:?}: expected the parse's own diagnosis {opening:?}, got {message:?}"
        );
    }
}

/// The documents above are read and nothing else: reading one changes nothing a later caller
/// sees, so the identical call answers identically whichever document preceded it.
#[tokio::test]
async fn reading_a_context_document_leaves_nothing_behind() {
    let router = router();

    let first = evaluate_template(&router, "$ctx.arguments.id", STATED).await;
    let _ = evaluate_template(&router, "$ctx.arguments.id", "\n\n").await;
    let again = evaluate_template(&router, "$ctx.arguments.id", STATED).await;
    assert_eq!(
        (again.status, result(&again)),
        (first.status, result(&first)),
        "case the identical call after a document stating nothing: expected the same answer, \
         got {} {:?}",
        again.status,
        again.body
    );
}
