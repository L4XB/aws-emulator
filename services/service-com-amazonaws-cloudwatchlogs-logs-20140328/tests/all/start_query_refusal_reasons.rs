// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the REASON text three `StartQuery` refusals state, each inside the
//! ` (Service: AWSLogs; Status Code: <status>; Error Code: <code>; Request ID: <id>; Proxy: null)`
//! clause this service closes a refusal with.
//!
//! Three rules, one per class of refusal:
//!
//! * a `stats` command that RANKS a field's values and also groups its records does not compile,
//!   and the diagnostic states the rule the command broke together with the pipeline that answers
//!   the same question instead, then the offending call's name and the span the ITEM it opens
//!   occupies in the compiled query — the call and the clause naming the column it is reported
//!   under;
//! * a query string invoking names no query definition of the account is saved under is refused
//!   stating EVERY such name, separated by `, `;
//! * an invocation that leaves a parameter the definition declares without a value and without a
//!   default is refused stating the DEFINITION whose arguments are incomplete.
//!
//! The tables span what each rule generalises over rather than one query: where the offending
//! ranking stands in the query and therefore what span it occupies, whether the command names a
//! column for it, how the call cased its name and which order it wrote its arguments, how many
//! names went unresolved, which of a definition's parameters was left unfilled, and a definition
//! whose name is path-shaped.
//!
//! Every case drives the service the way a client does — `POST /` with
//! `X-Amz-Target: Logs_20140328.<Operation>` through the router that mounts it.

use serde_json::{json, Value};

use crate::harness::{compiled_offset, now_ms, without_sdk_envelope, Logs};

/// The operation under test.
const START: &str = "StartQuery";

/// The status every one of these refusals is answered with, and the two codes they carry
/// (`smithy_query(query="operation",operation="StartQuery")` -> `MalformedQueryException` and
/// `InvalidParameterException`, both errorKind client, httpError 400).
const REFUSAL_STATUS: u16 = 400;
/// See [`REFUSAL_STATUS`].
const MALFORMED_QUERY: &str = "MalformedQueryException";
/// See [`REFUSAL_STATUS`].
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// The log group every case names.
const GROUP: &str = "/start-query/refusal-reasons";

/// The rule a grouped ranking is refused with, written out here rather than read from the crate
/// so a service that words it differently fails: the remediation pipeline is part of the FIXED
/// text — it is a form a caller writes, not a rewriting of the submitted query — so its
/// `<field>`, `<group_field>` and `<k>` stand as written.
const GROUPED_RANKING_RULE: &str = "topk does not support group-by. Use: stats count(*) as cnt \
                                    by <field>, <group_field> | sort cnt desc | head <k>";

/// What a refusal for invoked names nothing is saved under opens with, the names following it
/// separated by `, `.
const UNDEFINED_DEFINITIONS: &str = "Undefined query definition(s): ";

/// What a refusal for an invocation that left a declared parameter unfilled opens with, the
/// invoked definition's name following it.
const MISSING_ARGUMENTS: &str = "Missing required argument(s) in parameterized query definition: ";

/// The saved query the invocation cases name, with the parameters it declares: one with no
/// default and one with a default.
const SAVED: &str = "by-level";

/// A second saved query, whose name is the folder-shaped form `PutQueryDefinition$name` admits,
/// so the name a refusal states is read off the request rather than assumed to be one word.
const SAVED_PATH: &str = "team/errors";

/// The log group every case reads, and a window in the unit `StartQuery` documents its range in
/// ("epoch time, the number of seconds since January 1, 1970").
async fn group(logs: &Logs) -> (i64, i64) {
    logs.ok("CreateLogGroup", &json!({"logGroupName": GROUP}))
        .await;
    let now_secs = now_ms() / 1_000;
    (now_secs - 3_600, now_secs + 60)
}

/// The two saved queries the invocation cases name, each declaring a parameter with no default.
async fn saved_definitions(logs: &Logs) {
    logs.ok(
        "PutQueryDefinition",
        &json!({
            "name": SAVED,
            "queryString": "fields level, page | filter level = '{{logLevel}}' | limit {{rows}}",
            "parameters": [
                {"name": "logLevel"},
                {"name": "rows", "defaultValue": "10"},
            ],
        }),
    )
    .await;
    logs.ok(
        "PutQueryDefinition",
        &json!({
            "name": SAVED_PATH,
            "queryString": "fields @message | filter kind = {{kind}}",
            "parameters": [{"name": "kind", "description": "kind of record to keep"}],
        }),
    )
    .await;
}

/// The request one case starts.
fn request(window: (i64, i64), query_string: &str) -> Value {
    json!({
        "logGroupName": GROUP,
        "startTime": window.0,
        "endTime": window.1,
        "queryString": query_string,
    })
}

/// How many queries this account holds for the group — nothing a refused start may add to.
async fn started_queries(logs: &Logs) -> usize {
    let described = logs.ok("DescribeQueries", &json!({"logGroupName": GROUP})).await;
    described["queries"].as_array().map_or(0, Vec::len)
}

/// RULE: a `stats` command that ranks a field's values and also groups its records is refused with
/// the rule it broke and the remediation pipeline, then the call's own name and the span that call
/// occupies in the compiled query.
#[tokio::test]
async fn a_grouped_ranking_states_the_rule_and_the_span_of_its_call() {
    let logs = Logs::new();
    let window = group(&logs).await;

    // (case, the query string, the offending ITEM exactly as the query wrote it — the call and
    // the clause naming the column it is reported under)
    let cases: [(&str, &str, &str); 7] = [
        (
            "a ranking grouped by another field",
            "stats topk(2, page) as top by grp",
            "topk(2, page) as top",
        ),
        (
            // The span is the item's place in the query, so a stage in front of it moves it.
            "the same ranking after a filter stage",
            "filter ispresent(page) | stats topk(2, page) as top by grp",
            "topk(2, page) as top",
        ),
        (
            "a ranking standing beside another aggregate",
            "stats count(*) as n, topk(3, page) as top by grp",
            "topk(3, page) as top",
        ),
        (
            "the field written before the count",
            "stats topk(page, 2) as top by grp",
            "topk(page, 2) as top",
        ),
        (
            // An item written without an alias is the call alone: there is nothing else of it.
            "a ranking the command names no column for",
            "stats topk(2, page) by grp",
            "topk(2, page)",
        ),
        (
            "an alias written with the blanks a caller may write around it",
            "stats topk(2, page)   as   longer_alias by grp",
            "topk(2, page)   as   longer_alias",
        ),
        (
            // The name is the variable part of the sentence: it is stated as the call CASED it.
            "a ranking whose call cased its name differently, on a second line",
            "filter ispresent(page)\n| stats TopK(10, page) as top by grp",
            "TopK(10, page) as top",
        ),
    ];

    for (case, query_string, clause) in cases {
        let (code, said) = logs.refusal(START, &request(window, query_string)).await;
        assert_eq!(
            code, MALFORMED_QUERY,
            "case {case:?}: expected {MALFORMED_QUERY}, got {code} {said:?}"
        );
        // The span is the offending item's place in the query the service COMPILED: the clause
        // this request's log-group and range parameters stand for, and then the submitted text.
        let at = query_string
            .find(clause)
            .unwrap_or_else(|| panic!("case {case:?}: the row's query carries {clause:?}"));
        let start = compiled_offset(&[GROUP], window.0, window.1, query_string)
            + query_string[..at].chars().count();
        let end = start + clause.chars().count() - 1;
        let name = clause
            .split_once('(')
            .expect("the row's clause is a call")
            .0;
        assert_eq!(
            without_sdk_envelope(case, &said, REFUSAL_STATUS, MALFORMED_QUERY),
            format!("{GROUPED_RANKING_RULE}: {name} ([{start},{end}])"),
            "case {case:?}: expected the rule and the span of {clause:?}, got {said:?}"
        );
    }

    assert_eq!(
        started_queries(&logs).await,
        0,
        "case \"a refused query starts nothing\": expected no query to have been started"
    );
}

/// RULE: an invocation of names nothing is saved under states every one of them, and an
/// invocation that leaves a declared parameter without a value and without a default states the
/// definition whose arguments are incomplete.
#[tokio::test]
async fn an_unexpandable_invocation_states_the_names_it_could_not_resolve_or_fill() {
    let logs = Logs::new();
    let window = group(&logs).await;
    saved_definitions(&logs).await;

    // (case, the query string, the sentence the refusal states)
    let cases: [(&str, String, String); 7] = [
        (
            "a name no saved query carries",
            "$never-saved()".to_string(),
            format!("{UNDEFINED_DEFINITIONS}never-saved"),
        ),
        (
            "the same name, with values supplied for it",
            "$never-saved(logLevel=ERROR)".to_string(),
            format!("{UNDEFINED_DEFINITIONS}never-saved"),
        ),
        (
            "two names no saved query carries, in the order they stand",
            "$absent-one() | $absent-two()".to_string(),
            format!("{UNDEFINED_DEFINITIONS}absent-one, absent-two"),
        ),
        (
            "one such name beside a saved query that does resolve",
            format!("${SAVED}(logLevel=ERROR) | $absent-one()"),
            format!("{UNDEFINED_DEFINITIONS}absent-one"),
        ),
        (
            "a declared parameter left without a value and without a default",
            format!("${SAVED}()"),
            format!("{MISSING_ARGUMENTS}{SAVED}"),
        ),
        (
            "the same, with a value supplied only for the parameter that has a default",
            format!("${SAVED}(rows=1)"),
            format!("{MISSING_ARGUMENTS}{SAVED}"),
        ),
        (
            "the same, for a definition whose name is folder-shaped",
            format!("${SAVED_PATH}()"),
            format!("{MISSING_ARGUMENTS}{SAVED_PATH}"),
        ),
    ];

    for (case, query_string, want) in cases {
        let (code, said) = logs.refusal(START, &request(window, &query_string)).await;
        assert_eq!(
            code, INVALID_PARAMETER,
            "case {case:?}: expected {INVALID_PARAMETER}, got {code} {said:?}"
        );
        assert_eq!(
            without_sdk_envelope(case, &said, REFUSAL_STATUS, INVALID_PARAMETER),
            want,
            "case {case:?}: expected {want:?} from {query_string:?}, got {said:?}"
        );
    }

    assert_eq!(
        started_queries(&logs).await,
        0,
        "case \"a refused invocation starts nothing\": expected no query to have been started"
    );
}
