// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHICH symbol a `StartQuery` compile refusal names when the query's
//! pipeline holds a stage the compiler cannot read at all.
//!
//! RULE: the diagnostic names the token the parse STOPPED on. A stage separator the parse
//! crosses out of a command the language defines carries it into the stage that separator
//! opens, so the symbol it stops on there is that stage's own opening word; a separator it
//! reaches while still INSIDE a stage it cannot read is itself that symbol, because the parse
//! never got through that stage and so never got past the `|` closing it — the word behind
//! that separator is a word the parse never reached. It is the same placement a separator
//! standing where an operand was owed is given.
//!
//! The rows span what the rule generalises over: how many unreadable stages the pipeline
//! holds, whether a readable command stands in front of them, whether blank space, a newline
//! or nothing at all follows the separator, where in the string the separator sits — which is
//! what the reported position has to track — and whether the request names its log groups as
//! parameters (so the compiled query opens with the clause they stand for) or the query string
//! selects its own. The counterpart placements — the opening word of the stage a separator
//! opens, the separator standing where an operand was owed, and the end of input — are rows of
//! the same suite, so the rule places what it must and nothing more.
//!
//! The diagnostic is stated inside the SDK envelope every refusal of this service closes its
//! message with, and the refused call mints no `queryId` and leaves nothing behind.
//!
//! The counterpart suites: [`crate::dangling_query_commands`] for a command left without its
//! operand, [`crate::compiled_query_refusal_places`] for the place a diagnostic states, and
//! [`crate::query_compilation`] for the strings that compile.

use serde_json::{json, Value};

use crate::harness::{now_ms, Logs};

/// The operations under test.
const START: &str = "StartQuery";
const DESCRIBE: &str = "DescribeQueries";

/// The status, and the error code, a query that does not compile is refused under
/// (`smithy_query(query="operation",operation="StartQuery")` -> `MalformedQueryException`,
/// errorKind client, httpError 400).
const REFUSAL_STATUS: u16 = 400;
/// See [`REFUSAL_STATUS`].
const MALFORMED_QUERY: &str = "MalformedQueryException";

/// What the diagnostic names as the symbol when the compiler ran out of query string.
const END_OF_INPUT: &str = "<EOF>";

/// A window in the unit `StartQuery` documents its range in ("epoch time, the number of
/// seconds since January 1, 1970"), an hour wide and ending now.
fn window() -> (i64, i64) {
    let now_secs = now_ms() / 1_000 + 1;
    (now_secs - 60 * 60, now_secs)
}

/// Start `query_string` over the log groups `groups` names as parameters — none of them when it
/// is empty, which is a query string that selects its own.
async fn start(
    logs: &Logs,
    groups: &[&str],
    window: (i64, i64),
    query_string: &str,
) -> (u16, Value) {
    let mut request = json!({
        "startTime": window.0,
        "endTime": window.1,
        "queryString": query_string,
    });
    if let [group] = groups {
        request["logGroupName"] = json!(group);
    }
    logs.call(START, &request).await
}

/// The diagnostic a refusal states: the SENTENCE of its message, with the SDK envelope this
/// service closes a refusal with stripped off, having asserted that envelope reports the
/// status, the code and the request id of this very response.
fn diagnostic(case: &str, body: &Value) -> String {
    let said = body
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case}: a refusal carries a message, got {body}"));
    crate::harness::without_sdk_envelope(case, said, REFUSAL_STATUS, MALFORMED_QUERY)
}

/// One row: the query string, the symbol the parse stops on and that symbol's character offset
/// in the SUBMITTED string — the offset the compiled query moves along by whatever clause the
/// request's parameters stand for.
#[derive(Clone, Copy)]
struct Row {
    case: &'static str,
    query_string: &'static str,
    symbol: &'static str,
    at: usize,
}

/// Assert one row end to end: the refusal, its diagnostic, the located range beside it, and
/// that nothing of the refused query was kept.
async fn assert_row(logs: &Logs, groups: &[&str], window: (i64, i64), row: &Row) {
    let Row {
        case,
        query_string,
        symbol,
        at,
    } = *row;
    let (status, body) = start(logs, groups, window, query_string).await;
    assert_eq!(
        status, REFUSAL_STATUS,
        "case {case}: expected HTTP {REFUSAL_STATUS}, got {status} with {body}"
    );
    let code = crate::harness::error_code(&body);
    assert_eq!(
        code, MALFORMED_QUERY,
        "case {case}: expected {MALFORMED_QUERY}, got {code} with {body}"
    );
    assert!(
        body.get("queryId").is_none(),
        "case {case}: a refused query mints no queryId, got {body}"
    );

    // The place is a place in the query the service COMPILED — the clause the parameters stand
    // for and then the submitted text — stated the way a parser states one: the line the symbol
    // is on, counted from one, and its position within that line, counted from zero.
    let compiled = crate::harness::compiled_query(groups, window.0, window.1, query_string);
    let offset = crate::harness::compiled_offset(groups, window.0, window.1, query_string);
    let symbol_at = if symbol == END_OF_INPUT {
        compiled.chars().count()
    } else {
        offset + at
    };
    let (line, position) = crate::harness::compiled_place(&compiled, symbol_at);
    assert_eq!(
        diagnostic(case, &body),
        format!("unexpected symbol found {symbol} at line {line} and position {position}"),
        "case {case}: expected the diagnostic for {query_string:?}, got {body}"
    );

    // "Details about this error are displayed in a QueryCompileError object": the detail locates
    // the same text, as the character range that symbol occupies in the compiled query.
    let location = &body["queryCompileError"]["location"];
    let first = i64::try_from(symbol_at).unwrap_or(i64::MAX);
    let span = if symbol == END_OF_INPUT {
        0
    } else {
        i64::try_from(symbol.chars().count()).unwrap_or(i64::MAX)
    };
    assert_eq!(
        (
            location["startCharOffset"].as_i64(),
            location["endCharOffset"].as_i64(),
        ),
        (Some(first), Some(first + span)),
        "case {case}: the compile error locates the symbol it stopped on, got {body}"
    );
    assert!(
        !body["queryCompileError"]["message"]
            .as_str()
            .unwrap_or_default()
            .is_empty(),
        "case {case}: the compile error says what is wrong, got {body}"
    );
}

/// A separator reached from inside a stage the compiler cannot read is the symbol the
/// diagnostic names — never the word behind it, which the parse never reached.
#[tokio::test]
async fn a_separator_closing_an_unreadable_stage_is_the_symbol_the_parse_stopped_on() {
    let logs = Logs::new();
    const GROUP: &str = "/unreadable/stages";
    logs.ok("CreateLogGroup", &json!({"logGroupName": GROUP}))
        .await;
    let window = window();

    // Each row's `at` is the offset of the separator in the SUBMITTED string, counted from
    // zero: the last separator the parse reached from inside a stage it could not read.
    let rows = [
        Row {
            // "this is not " is twelve characters, so the separator closing that unreadable
            // stage stands at twelve.
            case: "a query of words that are no commands at all",
            query_string: "this is not | valid @@ Insights >>> syntax {{{",
            symbol: "|",
            at: 12,
        },
        Row {
            case: "one word per unreadable stage",
            query_string: "bogus | nope",
            symbol: "|",
            at: 6,
        },
        Row {
            // Three unreadable stages: the parse stops at every separator it reaches from
            // inside one, and the refusal states the last of them.
            case: "three unreadable stages",
            query_string: "one two | three four | five six",
            symbol: "|",
            at: 21,
        },
        Row {
            // One character is one token, so a separator written against the next word is named
            // as the character it is.
            case: "a separator with no blank space around it",
            query_string: "bogus stage|still bogus",
            symbol: "|",
            at: 11,
        },
        Row {
            // The second stage on a line of its own: the place is the line the separator is on
            // and its position within that line.
            case: "the unreadable stages on separate lines",
            query_string: "bogus stage\n| still bogus",
            symbol: "|",
            at: 12,
        },
        Row {
            // Nothing follows the separator, and the parse still stopped ON it: it never read
            // the stage the separator closes, so it never reached the end of the string.
            case: "nothing after the separator",
            query_string: "bogus stage | ",
            symbol: "|",
            at: 12,
        },
        Row {
            // A READABLE command first: the parse crosses that stage's separator and stops on
            // the word the next stage opens with — and then, that stage being unreadable too,
            // on the separator closing it, which is the fault the refusal states.
            case: "a readable command, then two unreadable stages",
            query_string: "fields @message | nope one | nope two",
            symbol: "|",
            at: 27,
        },
    ];
    for row in &rows {
        assert_row(&logs, &[GROUP], window, row).await;
    }

    // Nothing of a refused query is left behind, so none of the refused strings can be
    // reported.
    let page = logs.ok(DESCRIBE, &json!({"logGroupName": GROUP})).await;
    let reported: Vec<String> = page["queries"]
        .as_array()
        .unwrap_or_else(|| panic!("DescribeQueries reports a queries list, got {page}"))
        .iter()
        .map(|query| query["queryString"].as_str().unwrap_or_default().to_string())
        .collect();
    for row in &rows {
        assert!(
            !reported.contains(&row.query_string.to_string()),
            "case {}: a refused query is not reported, got {reported:?}",
            row.case
        );
    }
}

/// The same rule for a query string that selects its OWN log groups, which the service compiles
/// alone: the parse is inside an unreadable stage from the very first word, so the first
/// separator it reaches is the symbol it stopped on.
#[tokio::test]
async fn an_unreadable_opening_stage_stops_the_parse_at_its_own_separator() {
    let logs = Logs::new();
    const GROUP: &str = "/unreadable/own-sources";
    logs.ok("CreateLogGroup", &json!({"logGroupName": GROUP}))
        .await;
    let window = window();

    let rows = [
        Row {
            // "bogus thing " is twelve characters, and the stage after the separator is no
            // command either, so the separator the parse stopped on is that one.
            case: "two unreadable stages in front of the selecting command",
            query_string: "bogus thing | also bogus | SOURCE logGroups(namePrefix: [\"/unreadable/\"])",
            symbol: "|",
            at: 12,
        },
        Row {
            case: "one unreadable stage in front of the selecting command",
            query_string: "bogus thing | SOURCE logGroups(namePrefix: [\"/unreadable/\"])",
            symbol: "bogus",
            at: 0,
        },
    ];
    for row in &rows {
        // No member names the log groups: the query string names them itself, so the service
        // compiles the submitted text alone.
        assert_row(&logs, &[], window, row).await;
    }
}

/// What the rule does NOT change: a separator the parse crosses out of a readable command, the
/// separator standing where an operand was owed, the end of input — and the strings that
/// compile.
#[tokio::test]
async fn a_separator_crossed_out_of_a_readable_command_names_the_stage_it_opens() {
    let logs = Logs::new();
    const GROUP: &str = "/unreadable/boundary";
    logs.ok("CreateLogGroup", &json!({"logGroupName": GROUP}))
        .await;
    let window = window();

    let rows = [
        Row {
            // The parse read `fields @message`, crossed the separator and stopped on the word
            // the stage it opens is written with.
            case: "one unreadable stage after a readable command",
            query_string: "fields @message | abc",
            symbol: "abc",
            at: 18,
        },
        Row {
            case: "the same, further along a longer pipeline",
            query_string: "fields @timestamp, @message | limit 10 | abc",
            symbol: "abc",
            at: 41,
        },
        Row {
            case: "the same on the second line of the query string",
            query_string: "fields @message\n| shuffle @message",
            symbol: "shuffle",
            at: 18,
        },
        Row {
            // The other way a stage is left unreadable: the command owed an operand, and the
            // separator opening the next stage stands where that operand was owed.
            case: "a separator where an operand was owed",
            query_string: "fields |sort @timestamp",
            symbol: "|",
            at: 7,
        },
        Row {
            case: "the query ran out where an operand was owed",
            query_string: "fields @message | sort",
            symbol: END_OF_INPUT,
            at: 0,
        },
    ];
    for row in &rows {
        assert_row(&logs, &[GROUP], window, row).await;
    }

    // And the strings that compile still do: a pipeline every stage of which is a command the
    // language defines is accepted, whatever stands around its separators.
    for query_string in [
        "fields @message | sort @timestamp desc",
        "fields @timestamp, @message | filter @message like /ERROR/ | limit 10",
        "fields @message|sort @timestamp",
    ] {
        let (status, body) = start(&logs, &[GROUP], window, query_string).await;
        assert_eq!(
            status, 200,
            "case {query_string:?}: expected the query to compile, got {status} with {body}"
        );
        assert!(
            body["queryId"].as_str().is_some_and(|id| !id.is_empty()),
            "case {query_string:?}: an accepted start answers a queryId, got {body}"
        );
    }
}
