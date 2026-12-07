// SPDX-License-Identifier: CC0-1.0

//! What this service READS of a submitted statement is bounded by the SHAPE of
//! the text as well as by its length.
//!
//! One rule, over a table of statements: a submission whose single expression is
//! longer than this service reads is handed to the engine as submitted — the
//! engine answers it under its own limits and the service keeps serving — while a
//! submission built of many SHORT expressions is read, rewritten and run as
//! usual, however large the text is.
//!
//! Why the rule is about one expression rather than about the text: the parsed
//! form of a statement is walked, re-rendered and dropped one call per node, and
//! an operator chain (`1+1+1+…`) parses into one node per operator, so the work
//! those passes do is the length of the deepest chain and not the nesting of the
//! text. A submission is a caller's input, so that length is bounded before
//! anything is parsed.
//!
//! The rows differ along what the rule generalises over: the number of operators
//! in one chain (from a short one to one far past the bound), whether the terms of
//! the chain are parenthesised (the shape a per-text bound would miss), and the
//! kind of long-but-FLAT statement that must keep working (a wide projection, a
//! long `IN` list, a long `VALUES` list) — and every row is driven over the wire
//! through `ExecuteStatement`.

use serde_json::{json, Value};

use super::emulator::{id_of, Emulator, TERMINAL_STATUSES, WAIT_SECONDS};

/// How many terms the chains below carry. The bound this suite is about is this
/// service's own, which no response publishes, so the rows bracket it: one chain
/// short enough for the engine's own expression-depth limit to admit it, and two
/// far past this service's bound — far enough that the recursive passes the bound
/// protects would be tens of thousands of calls deep.
const SHORT_CHAIN_TERMS: usize = 50;
const LONG_CHAIN_TERMS: usize = 50_000;

/// How many nesting levels and terms per level the NESTED row below carries: the
/// chain of an expression is joined by the chains of the expressions it sits
/// inside, so a bound applied one level at a time would admit the product of
/// these two as the depth of the parsed tree. Both stay inside what the parser
/// accepts (it refuses a deeper nesting itself).
const NESTED_LEVELS: usize = 40;
const NESTED_TERMS_PER_LEVEL: usize = 1_000;

/// How many items each FLAT row carries. The `IN` list alone carries more tokens
/// than one expression is allowed to, so a bound read off the TEXT rather than
/// off one expression would refuse it; the projection stays inside the engine's
/// own limit on how many columns a row may have, and the write inside its limit
/// on the terms of one `VALUES` clause.
const FLAT_PROJECTION_ITEMS: usize = 400;
const FLAT_IN_ITEMS: usize = 2_000;
const FLAT_VALUES_ROWS: usize = 40;

/// Submit `sql` against one database, wait for its terminal state and answer the
/// record the service reports for it.
async fn submitted(emulator: &Emulator, sql: &str) -> Value {
    emulator
        .execute_and_wait(&json!({
            "ClusterIdentifier": "my-cluster",
            "Database": "dev",
            "DbUser": "awsuser",
            "Sql": sql,
            "WaitTimeSeconds": WAIT_SECONDS,
        }))
        .await
}

/// The one cell of the one row a finished statement produced.
async fn one_cell(emulator: &Emulator, case: &str, sql: &str) -> Value {
    let described = submitted(emulator, sql).await;
    assert_eq!(
        described["Status"], "FINISHED",
        "case {case:?}: the statement must run, got {described}"
    );
    let fetched = emulator
        .ok("GetStatementResult", &json!({"Id": id_of(&described)}))
        .await;
    fetched["Records"][0][0].clone()
}

/// `SELECT <term> <op> <term> …` with `terms` terms: one expression whose parsed
/// form is one node per operator.
fn chain(term: &str, operator: &str, terms: usize) -> String {
    let mut sql = String::from("SELECT ");
    for index in 0..terms {
        if index > 0 {
            sql.push_str(operator);
        }
        sql.push_str(term);
    }
    sql
}

/// `SELECT (…(1 + 1 + … ) + 1 + 1 + …)`: `levels` nested expressions, each
/// carrying a chain of `terms` operators, so the parsed tree is as deep as the
/// chains of every open level together.
fn nested_chains(levels: usize, terms: usize) -> String {
    let mut inner = String::from("1");
    for _ in 0..levels {
        inner = format!("({inner}{})", " + 1".repeat(terms));
    }
    format!("SELECT {inner}")
}

/// Rule: a statement whose one expression is far longer than this service reads
/// is still answered — the service hands it to the engine as submitted and keeps
/// serving every statement after it.
#[tokio::test]
async fn an_oversized_expression_is_answered_and_the_service_keeps_serving() {
    let emulator = Emulator::new();

    // (case, the statement)
    let rows = [
        (
            "an unparenthesised operator chain far past the bound",
            chain("1", "+", LONG_CHAIN_TERMS),
        ),
        (
            // The terms are parenthesised, so every term closes the nesting it
            // opened while the CHAIN between them keeps growing: a bound read off
            // the text's nesting alone would not see this one.
            "a parenthesised operator chain far past the bound",
            chain("(1)", "+", LONG_CHAIN_TERMS),
        ),
        (
            "a long chain of logical operators",
            format!(
                "SELECT 1 WHERE {}",
                chain("1=1", " AND ", LONG_CHAIN_TERMS)
                    .strip_prefix("SELECT ")
                    .unwrap_or_default()
            ),
        ),
        (
            // A chain at EVERY open nesting level: no one level is long, and the
            // tree their chains build together is deeper than any of them.
            "chains at every nesting level the parser admits",
            nested_chains(NESTED_LEVELS, NESTED_TERMS_PER_LEVEL),
        ),
    ];

    for (case, sql) in &rows {
        let described = submitted(&emulator, sql).await;
        let status = described["Status"].as_str().unwrap_or_default();
        assert!(
            TERMINAL_STATUSES.contains(&status),
            "case {case:?}: the submission must reach a terminal state, got {described}"
        );

        // … and the service is still there, answering the next statement
        // correctly: the oversized submission cost it nothing.
        let cell = one_cell(&emulator, case, "SELECT 1 + 1").await;
        assert_eq!(
            cell,
            json!({"longValue": 2}),
            "case {case:?}: the service must keep serving, got {cell}"
        );
    }
}

/// Rule, the other side: a statement made of MANY short expressions is read and
/// run as usual, however many tokens its text carries — the bound is on one
/// expression, not on the submission.
#[tokio::test]
async fn a_long_flat_statement_is_still_read_and_run() {
    let emulator = Emulator::new();

    let in_list = (1..=FLAT_IN_ITEMS)
        .map(|item| item.to_string())
        .collect::<Vec<String>>()
        .join(", ");
    let values = (1..=FLAT_VALUES_ROWS)
        .map(|item| format!("({item})"))
        .collect::<Vec<String>>()
        .join(", ");

    // (case, the statement, the one cell it must produce)
    let rows = [
        (
            "a chain of operators well under the bound",
            chain("1", "+", SHORT_CHAIN_TERMS),
            json!({"longValue": i64::try_from(SHORT_CHAIN_TERMS).unwrap_or_default()}),
        ),
        (
            "a wide projection of short expressions",
            format!(
                "SELECT {}",
                (1..=FLAT_PROJECTION_ITEMS)
                    .map(|item| format!("{item} + 0"))
                    .collect::<Vec<String>>()
                    .join(", ")
            ),
            json!({"longValue": 1}),
        ),
        (
            "a long IN list",
            format!("SELECT {FLAT_IN_ITEMS} WHERE {FLAT_IN_ITEMS} IN ({in_list})"),
            json!({"longValue": i64::try_from(FLAT_IN_ITEMS).unwrap_or_default()}),
        ),
    ];

    for (case, sql, expected) in &rows {
        let cell = one_cell(&emulator, case, sql).await;
        assert_eq!(
            &cell, expected,
            "case {case:?}: expected {expected}, got {cell}"
        );
    }

    // A long flat WRITE is read too: the rows it carries reach a relation this
    // connection can read back, which is what proves the statement was rewritten
    // and run rather than handed on unread.
    let described = submitted(&emulator, "CREATE TABLE flat_rows (n INTEGER)").await;
    assert_eq!(
        described["Status"], "FINISHED",
        "case \"a long VALUES list\": the relation must be created, got {described}"
    );
    let inserted = submitted(
        &emulator,
        &format!("INSERT INTO flat_rows (n) VALUES {values}"),
    )
    .await;
    assert_eq!(
        inserted["Status"], "FINISHED",
        "case \"a long VALUES list\": the write must run, got {inserted}"
    );
    let counted = one_cell(
        &emulator,
        "a long VALUES list",
        "SELECT COUNT(*) FROM flat_rows",
    )
    .await;
    assert_eq!(
        counted,
        json!({"longValue": i64::try_from(FLAT_VALUES_ROWS).unwrap_or_default()}),
        "case \"a long VALUES list\": every row must have been written, got {counted}"
    );
}
