// SPDX-License-Identifier: CC0-1.0

//! The bounds this service states as RULES of its own rather than as the generic constraint
//! clause, and the one refusal whose clause quotes the value the request carried.
//!
//! THE RULES UNDER TEST:
//!
//! * a page of a query's RESULTS larger than that read returns is refused with the service's
//!   own sentence for it, naming the member as the model spells it and the maximum — while a
//!   page size bounded by any other shape of this model keeps AWS's validation wording, naming
//!   that shape's own number, and so does a page size below the minimum;
//! * the refusal of a code block LONGER than a calculation may carry quotes the code block
//!   back, which is the value the caller has to shorten — while every other clause of this
//!   service names the member and the requirement alone.
//!
//! The rows differ along what each rule generalises over: how far past the bound the value is,
//! which operation and which shape bound it, which side of the range the value falls on, and
//! the values each bound admits.
//!
//! Nothing here waits on the wall clock: every assertion is about what one call answers.

use serde_json::{json, Value};
use service_com_amazonaws_athena_amazonathena::state::ERROR_CODE_INVALID_INPUT;

use crate::harness::{assert_refusal, call, message, router};

/// The modelled maximum of `MaxQueryResults`
/// (`smithy_query(query="shape",shape="MaxQueryResults")`, range 1..1000), the shape
/// `GetQueryResults$MaxResults` targets. Written out here rather than read off the
/// implementation, so a sentence naming another number fails the row.
const MAX_QUERY_RESULTS: i64 = 1_000;

/// The modelled maximum of `CodeBlock`
/// (`smithy_query(query="shape",shape="CodeBlock")`, length 0..68000).
const MAX_CODE_BLOCK: usize = 68_000;

/// An execution id of the form `QueryExecutionId` admits, naming no execution this account
/// holds: what a refused request carries, since the refusal is about the page size and the
/// walk never reaches the id.
const SOME_EXECUTION_ID: &str = "c7a1f6a2-0000-4000-8000-0f1e2d3c4b5a";

/// A session id of the form the service admits, naming no session this account holds.
const SOME_SESSION_ID: &str = "s-0f1e2d3c4b5a";

/// RULE: a page of a query's results above the maximum that read returns is refused with this
/// service's own sentence for the bound; every other page bound of this service, and the
/// minimum of this one, keep AWS's validation wording.
#[tokio::test]
async fn a_results_page_above_the_maximum_is_refused_with_the_services_own_sentence() {
    let router = router();

    /// The sentence a page size above the maximum is refused with: fixed text naming the
    /// member as the model spells it and the maximum.
    fn above_the_maximum() -> String {
        format!("MaxResults is more than maximum allowed length {MAX_QUERY_RESULTS}")
    }

    /// AWS's validation envelope over one clause about `member` and `requirement`.
    fn validation_clause(member: &str, requirement: &str) -> String {
        format!(
            "1 validation error detected: Value at '{member}' failed to satisfy constraint: \
             Member must have value {requirement}"
        )
    }

    // (case, the operation, the request, the sentence it must be refused with)
    let rows: Vec<(&str, &str, Value, String)> = vec![
        (
            "one past the maximum of a results page",
            "GetQueryResults",
            json!({
                "QueryExecutionId": SOME_EXECUTION_ID,
                "MaxResults": MAX_QUERY_RESULTS + 1,
            }),
            above_the_maximum(),
        ),
        (
            "far past that maximum, which states the same bound",
            "GetQueryResults",
            json!({ "QueryExecutionId": SOME_EXECUTION_ID, "MaxResults": 100_000 }),
            above_the_maximum(),
        ),
        (
            // The minimum of the same member is a numeric bound and nothing else, so it keeps
            // the validation wording.
            "below the minimum of a results page",
            "GetQueryResults",
            json!({ "QueryExecutionId": SOME_EXECUTION_ID, "MaxResults": 0 }),
            validation_clause("maxResults", "greater than or equal to 1"),
        ),
        (
            // A page bounded by another shape of this model keeps the validation wording,
            // naming that shape's own maximum.
            "above the maximum of a table-metadata page",
            "ListTableMetadata",
            json!({
                "CatalogName": "AwsDataCatalog",
                "DatabaseName": "sales",
                "MaxResults": 51,
            }),
            validation_clause("maxResults", "less than or equal to 50"),
        ),
        (
            "above the maximum of a query-history page",
            "ListQueryExecutions",
            json!({ "MaxResults": 51 }),
            validation_clause("maxResults", "less than or equal to 50"),
        ),
    ];

    for (case, operation, body, expected) in &rows {
        let (status, refused) = call(&router, operation, body).await;
        assert_refusal(case, status, &refused, ERROR_CODE_INVALID_INPUT, expected);
    }

    // A page size the bound ADMITS is not refused for it at all: the request goes on to be
    // answered about the execution it names, which this account does not hold.
    for size in [1, MAX_QUERY_RESULTS] {
        let case = format!("a page size of {size}, which the bound admits");
        let (status, answered) = call(
            &router,
            "GetQueryResults",
            &json!({ "QueryExecutionId": SOME_EXECUTION_ID, "MaxResults": size }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: the id names no execution, got {status} with {answered:?}"
        );
        assert!(
            !message(&answered).contains("MaxResults")
                && !message(&answered).contains("maxResults"),
            "case {case:?}: the page size must not be refused at all, got {answered:?}"
        );
    }
}

/// RULE: the refusal of a code block longer than a calculation may carry quotes the code block
/// the request sent — in full, however long it is — while the length refusal of every other
/// member of this service names the member and the requirement alone.
#[tokio::test]
async fn an_over_long_code_block_is_quoted_back_in_the_clause_that_refuses_it() {
    let router = router();

    /// The clause a code block of `code` is refused with: AWS's validation envelope, quoting
    /// the value, naming the member and the maximum it broke.
    fn expected_clause(code: &str) -> String {
        format!(
            "1 validation error detected: Value '{code}' at 'codeBlock' failed to satisfy \
             constraint: Member must have length less than or equal to {MAX_CODE_BLOCK}"
        )
    }

    // The rows differ along how far past the maximum the block is and what it is made of, so
    // the clause cannot be carrying one recorded block.
    let blocks: Vec<(&str, String)> = vec![
        (
            "one character past the maximum",
            "x".repeat(MAX_CODE_BLOCK + 1),
        ),
        (
            "the same length made of other code",
            "print('hello')\n"
                .repeat(MAX_CODE_BLOCK / 10)
                .chars()
                .take(MAX_CODE_BLOCK + 1)
                .collect(),
        ),
    ];

    for (case, code) in &blocks {
        assert!(
            code.chars().count() > MAX_CODE_BLOCK,
            "case {case:?}: the row must break the modelled maximum, got {} characters",
            code.chars().count()
        );
        let (status, refused) = call(
            &router,
            "StartCalculationExecution",
            &json!({ "SessionId": SOME_SESSION_ID, "CodeBlock": code }),
        )
        .await;
        assert_refusal(
            case,
            status,
            &refused,
            ERROR_CODE_INVALID_INPUT,
            &expected_clause(code),
        );
    }

    // A block past the ceiling ONE clause of this service quotes within is reported with the
    // shortened rendering instead — the prefix and the marker naming the bytes the request
    // carried — so no response is sized by the request.
    let beyond = "z".repeat(MAX_CODE_BLOCK * 4);
    let (status, refused) = call(
        &router,
        "StartCalculationExecution",
        &json!({ "SessionId": SOME_SESSION_ID, "CodeBlock": beyond }),
    )
    .await;
    let reported = message(&refused);
    assert_eq!(
        status, 400,
        "case a block past the quoting ceiling: expected HTTP 400, got {status}"
    );
    assert!(
        reported.contains(&format!("[{} bytes]", beyond.len()))
            && !reported.contains(&beyond)
            && reported.ends_with(&format!(
                "at 'codeBlock' failed to satisfy constraint: Member must have length less \
                 than or equal to {MAX_CODE_BLOCK}"
            )),
        "case a block past the quoting ceiling: expected the shortened rendering and the \
         requirement, got a message of {} characters",
        reported.chars().count()
    );

    // The longest block the model admits is not refused for its length at all: the request
    // goes on to be judged on the session it names, which this account does not hold.
    let admitted = "y".repeat(MAX_CODE_BLOCK);
    let (status, answered) = call(
        &router,
        "StartCalculationExecution",
        &json!({ "SessionId": SOME_SESSION_ID, "CodeBlock": admitted }),
    )
    .await;
    assert_eq!(
        status, 400,
        "case the longest admitted block: the session is not there, got {status} with \
         {answered:?}"
    );
    assert!(
        !message(&answered).contains("codeBlock"),
        "case the longest admitted block: the block must be admitted rather than refused for \
         its length, got {answered:?}"
    );

    // Another member's length refusal still names the member and the requirement alone: what
    // a clause quotes belongs to the member's own shape.
    let (status, refused) = call(
        &router,
        "CreatePreparedStatement",
        &json!({
            "WorkGroup": "primary",
            "StatementName": format!("s{}", "x".repeat(256)),
            "QueryStatement": "SELECT 1",
        }),
    )
    .await;
    assert_refusal(
        "another member outside its length",
        status,
        &refused,
        ERROR_CODE_INVALID_INPUT,
        "1 validation error detected: Value at 'statementName' failed to satisfy constraint: \
         Member must have length less than or equal to 256",
    );
}
