// SPDX-License-Identifier: CC0-1.0

//! WHAT a code diagnostic reports as the length of the error, end to end over HTTP — the one
//! member `CodeErrorLocation` carries beside the position, over both classes of APPSYNC_JS
//! diagnostic and every operation that reads `code`.
//!
//! The rule, stated one level above the two modules that exposed it:
//!
//! > A finding of the APPSYNC_JS RULE SET states a POSITION and leaves the length of the
//! > error UNKNOWN: `CodeErrorLocation$span` is "The span/length of the error. Defaults to -1
//! > if unknown" (`smithy_query(query="shape", shape="CodeErrorLocation")`), and a rule names
//! > a construct the runtime will not run rather than a stretch of text that could not be
//! > read, so every such finding reports -1 — whatever construct it is about, however long
//! > that construct is, wherever it sits and however many rules one module breaks. A COMPILE
//! > diagnostic is the other class: the text the compiler could not read IS the stretch it is
//! > about, so it reports that text's length rather than the unknown-length default. The
//! > CLASS of the diagnostic is the only input to the member, so every operation that reads
//! > `code` reports one finding the same way — the four that would STORE a definition
//! > (`CreateFunction`, `UpdateFunction`, `CreateResolver`, `UpdateResolver`), which refuse
//! > the call and carry the findings in `detail.codeErrors`, and the one that EVALUATES a
//! > definition (`EvaluateCode`), which serves them as its own `error.codeErrors`.
//!
//! The rows span what the rule generalises over: the KIND of construct a rule is about (a
//! statement, a declaration, an expression, an operator), its SIZE (three characters up to a
//! whole multi-line statement), where it SITS (the first line, a later line, indented inside a
//! handler) and how MANY rules one module breaks at once. The position a row expects is read
//! out of its own code rather than counted by hand, so a diagnostic that drifts off its
//! construct fails the row.
//!
//! The neighbouring suites assert the rest of each refusal: `crate::appsync_js_code_rules`
//! walks the whole rule set and what a refused call stores, and
//! `crate::code_definition_refusals` the compile class. This one is about the span member
//! alone, across both classes and every reader.
//!
//! Every assertion goes through the router the production emulator mounts. The harness
//! (`call`, `create_api`, `router`, `Answer`) is the error-contract suite's and the data
//! source is created through the function suite's own helper.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::error_contract::{call, create_api, router, Answer};
use super::evaluate_code::position_of;
use super::functions::{create_data_source, RUNTIME};

/// The data source the definitions under test resolve against.
const DATA_SOURCE: &str = "ds_span";

/// The type the resolvers under test are attached to.
const TYPE: &str = "Query";

/// `EvaluateCode`'s own path: `POST /v1/dataplane-evaluatecode`
/// (`smithy_query(query="operation", operation="EvaluateCode")`).
const EVALUATE_PATH: &str = "/v1/dataplane-evaluatecode";

/// The span a diagnostic that measured NO stretch reports: `CodeErrorLocation$span` is "The
/// span/length of the error. Defaults to -1 if unknown", which is what a finding of the rule
/// set carries.
const UNKNOWN_SPAN: i64 = -1;

/// One row of the rule-set table: the code a definition would be written with, and, per rule
/// it breaks, the rule's name and the construct in that code the finding is about.
struct Row {
    /// What the row is about, named in every assertion it makes.
    case: &'static str,
    /// The definition's `code`.
    code: &'static str,
    /// The rules the code breaks: `(rule, the construct the rule is about)`, in the order the
    /// constructs sit in the code.
    broken: &'static [(&'static str, &'static str)],
}

/// The rule-set table, spanning the construct kinds, sizes and positions the rule is stated
/// over. The rules are the APPSYNC_JS set's own names, as `state::RULE_SET` declares them.
const ROWS: &[Row] = &[
    Row {
        // Three characters, on the first line: the smallest construct a rule is about.
        case: "an increment operator on the first line",
        code: "export function request(ctx) { let n = 0; n++; return { n }; }",
        broken: &[("@aws-appsync/no-disallowed-unary-operators", "n++")],
    },
    Row {
        // A whole statement spanning several lines, indented inside a handler.
        case: "a try statement spanning three lines inside a handler",
        code: "export function request(ctx) {\n  try {\n    return { payload: ctx.args };\n  \
               } catch (error) {\n    return {};\n  }\n}\n",
        broken: &[(
            "@aws-appsync/no-try",
            "try {\n    return { payload: ctx.args };\n  } catch (error) {\n    return {};\n  }",
        )],
    },
    Row {
        // A declaration rather than a statement, and one that sits before the handler.
        case: "a class declaration before the handler",
        code: "class Key {\n  id() { return 1; }\n}\nexport function request(ctx) { return {}; }\n",
        broken: &[("@aws-appsync/no-classes", "class Key {\n  id() { return 1; }\n}")],
    },
    Row {
        // An expression, on a later line.
        case: "a promise in a handler's return",
        code: "export function request(ctx) {\n  return Promise.resolve(ctx.args);\n}\n",
        broken: &[("@aws-appsync/no-promise", "Promise.resolve(ctx.args)")],
    },
    Row {
        // TWO rules at once, of different sizes, on one line: the whole loop and the operator
        // inside it.
        case: "a for loop using an increment operator",
        code: "export function request(ctx) {\n  for (let i = 0; i < 3; i++) {}\n  return {};\n}\n",
        broken: &[
            ("@aws-appsync/no-for", "for (let i = 0; i < 3; i++) {}"),
            ("@aws-appsync/no-disallowed-unary-operators", "i++"),
        ],
    },
];

/// What `row` is expected to be reported as: one `(rule, line, column, span)` per rule it
/// breaks, the span being the unknown-length default for every one of them. The position is
/// where the construct begins in the row's own code, read with the harness's own reader
/// ([`position_of`]).
fn expected(row: &Row) -> Vec<(String, i64, i64, i64)> {
    row.broken
        .iter()
        .map(|(rule, construct)| {
            let (line, column) = position_of(row.code, construct);
            (
                (*rule).to_string(),
                i64::try_from(line).unwrap_or(-1),
                i64::try_from(column).unwrap_or(-1),
                UNKNOWN_SPAN,
            )
        })
        .collect()
}

/// The `(rule, line, column, span)` of every diagnostic `errors` carries, the rule read off
/// the diagnostic's own sentence — `code.js(<line>,<column>): error <rule>: <sentence>`.
fn reported(case: &str, errors: &[Value]) -> Vec<(String, i64, i64, i64)> {
    errors
        .iter()
        .map(|fault| {
            assert_eq!(
                fault["errorType"].as_str(),
                Some("LINT_ERROR"),
                "case {case:?}: expected a rule-set finding, got {fault:?}"
            );
            let value = fault["value"].as_str().unwrap_or_default();
            let rule = value
                .split_whitespace()
                .nth(2)
                .unwrap_or_default()
                .trim_end_matches(':')
                .to_string();
            let at = |member: &str| fault["location"][member].as_i64().unwrap_or_default();
            assert!(
                value.starts_with(&format!("code.js({},{}): error ", at("line"), at("column"))),
                "case {case:?}: expected the diagnostic to state its own position, got {fault:?}"
            );
            (rule, at("line"), at("column"), at("span"))
        })
        .collect()
}

/// The `codeErrors` a refusal carries, after holding `answer` to the refusal a definition the
/// rule set rejects takes.
fn refused_errors(case: &str, answer: &Answer) -> Vec<Value> {
    assert_eq!(
        answer.status, 400,
        "case {case:?}: expected the definition to be refused, got {answer:?}"
    );
    answer.body["detail"]["codeErrors"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// A `CreateFunction` / `UpdateFunction` body defining the function `name` by `code`.
fn function_body(name: &str, code: &str) -> Value {
    json!({
        "name": name,
        "dataSourceName": DATA_SOURCE,
        "code": code,
        "runtime": {"name": RUNTIME.0, "runtimeVersion": RUNTIME.1},
    })
}

/// A `CreateResolver` / `UpdateResolver` body defining the resolver on `field` by `code`.
fn resolver_body(field: &str, code: &str) -> Value {
    json!({
        "fieldName": field,
        "dataSourceName": DATA_SOURCE,
        "code": code,
        "runtime": {"name": RUNTIME.0, "runtimeVersion": RUNTIME.1},
    })
}

/// Evaluate `code` verbatim, the way a client asks `EvaluateCode` about a module.
async fn evaluate(router: &MultiServiceRouter, code: &str) -> Answer {
    call(
        router,
        "POST",
        EVALUATE_PATH,
        Some(json!({
            "runtime": {"name": RUNTIME.0, "runtimeVersion": RUNTIME.1},
            "code": code,
            "context": "{}",
            "function": "request",
        })),
    )
    .await
}

/// The rule over the whole table, on the path a definition is WRITTEN by: every finding of
/// the rule set reports the unknown-length span at the position its construct begins.
#[tokio::test]
async fn every_rule_set_finding_reports_the_unknown_length_span() {
    let router = router();
    let api_id = create_api(&router, "span-rule-set").await;
    create_data_source(&router, &api_id, DATA_SOURCE).await;

    for row in ROWS {
        let case = format!("CreateResolver with {}", row.case);
        let answer = call(
            &router,
            "POST",
            &format!("/v1/apis/{api_id}/types/{TYPE}/resolvers"),
            Some(resolver_body("spanned", row.code)),
        )
        .await;
        let errors = refused_errors(&case, &answer);
        assert_eq!(
            reported(&case, &errors),
            expected(row),
            "case {case:?}: expected every finding at its construct with no length reported \
             for it, got {answer:?}"
        );
    }
}

/// The same rule over every operation that READS `code`: one module's findings are reported
/// with the same positions and the same unknown-length span whichever call read it, whether
/// the call refuses the definition or evaluates it.
#[tokio::test]
async fn every_operation_that_reads_code_reports_one_finding_the_same_way() {
    let router = router();
    let api_id = create_api(&router, "span-every-reader").await;
    create_data_source(&router, &api_id, DATA_SOURCE).await;

    // A definition that compiles and breaks no rule, so there is something for the two
    // updates to be refused against.
    let good = "export function request(ctx) { return { payload: ctx.args }; }";
    let created = call(
        &router,
        "POST",
        &format!("/v1/apis/{api_id}/functions"),
        Some(function_body("fn_span", good)),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "case create the function the updates are refused against: expected 200, got {created:?}"
    );
    let function_id = created.body["functionConfiguration"]["functionId"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let field = "spannedReader";
    let attached = call(
        &router,
        "POST",
        &format!("/v1/apis/{api_id}/types/{TYPE}/resolvers"),
        Some(resolver_body(field, good)),
    )
    .await;
    assert_eq!(
        attached.status, 200,
        "case attach the resolver the updates are refused against: expected 200, got {attached:?}"
    );

    for row in ROWS {
        let want = expected(row);
        let writes: [(&str, String, Value); 4] = [
            (
                "CreateFunction",
                format!("/v1/apis/{api_id}/functions"),
                function_body("fn_refused", row.code),
            ),
            (
                "UpdateFunction",
                format!("/v1/apis/{api_id}/functions/{function_id}"),
                function_body("fn_span", row.code),
            ),
            (
                "CreateResolver",
                format!("/v1/apis/{api_id}/types/{TYPE}/resolvers"),
                resolver_body("spannedCreate", row.code),
            ),
            (
                "UpdateResolver",
                format!("/v1/apis/{api_id}/types/{TYPE}/resolvers/{field}"),
                resolver_body(field, row.code),
            ),
        ];
        for (operation, path, body) in writes {
            let case = format!("{operation} with {}", row.case);
            let answer = call(&router, "POST", &path, Some(body)).await;
            let errors = refused_errors(&case, &answer);
            assert_eq!(
                reported(&case, &errors),
                want,
                "case {case:?}: expected the same findings as every other reader, got {answer:?}"
            );
        }

        let case = format!("EvaluateCode with {}", row.case);
        let answer = evaluate(&router, row.code).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected the evaluation itself to be served, got {answer:?}"
        );
        let errors = answer.body["error"]["codeErrors"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            reported(&case, &errors),
            want,
            "case {case:?}: expected the same findings as the calls that would store it, got \
             {answer:?}"
        );
    }
}

/// The OTHER class, so the unknown-length default is not a blanket answer: a COMPILE
/// diagnostic reports the stretch of text the compiler could not read, never the
/// unknown-length default.
///
/// What is asserted is the CLASS boundary rather than the front end's own token extents: a
/// diagnostic about text the compiler read and could not place reports a length of its own,
/// one about the position a read ran out of input at covers no text, and neither is -1. The
/// rows span both of those, over the ways a definition fails to compile.
#[tokio::test]
async fn a_compile_diagnostic_reports_the_stretch_it_could_not_read() {
    let router = router();
    let api_id = create_api(&router, "span-compile").await;
    create_data_source(&router, &api_id, DATA_SOURCE).await;

    // (case, code, whether the first diagnostic is about TEXT rather than about the position
    // the read ran out of input at)
    let cases: &[(&str, &str, bool)] = &[
        (
            "an unterminated string literal",
            "export function request(ctx) { return { payload: 'unterminated }; }",
            true,
        ),
        (
            "a statement that is not JavaScript",
            "this is not javascript at all",
            true,
        ),
        (
            "a handler body that never closes",
            "export function request(ctx) {\n  return {};\n",
            false,
        ),
    ];

    for (case, code, covers_text) in cases {
        let answer = call(
            &router,
            "POST",
            &format!("/v1/apis/{api_id}/types/{TYPE}/resolvers"),
            Some(resolver_body("compiled", code)),
        )
        .await;
        let errors = refused_errors(case, &answer);
        let first = errors
            .first()
            .unwrap_or_else(|| panic!("case {case:?}: expected a diagnostic, got {answer:?}"));
        let span = first["location"]["span"].as_i64().unwrap_or_default();
        let about = if *covers_text {
            "the length of the text it could not read"
        } else {
            "no length for a position it ran out of input at"
        };
        assert_eq!(
            (first["errorType"].as_str(), span > 0),
            (Some("PARSE_ERROR"), *covers_text),
            "case {case:?}: expected the compile class to report {about}, got span {span} in \
             {answer:?}"
        );
        assert!(
            span >= 0,
            "case {case:?}: a compile diagnostic measures its own stretch rather than leaving \
             it unknown, got span {span} in {answer:?}"
        );
    }
}
