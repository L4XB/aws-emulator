// SPDX-License-Identifier: CC0-1.0

//! WHERE the SQL text of a submission is reported, driven over the wire through
//! the shared harness in [`super::emulator`].
//!
//! The rule under test: **a submission's text is reported per RECORD KIND — a
//! record that carries per-statement records of its own reports no text of its
//! own, and one that carries none reports the whole text the submission sent.**
//! So `DescribeStatement` answers a batch with `SubStatements`, each entry
//! carrying one submitted text in submission order and the record itself no
//! `QueryString`, while a `ListStatements` entry — `StatementData` models no
//! per-statement records — reports the submission's whole text as `QueryString`:
//! for a batch, its statements' texts in submission order concatenated with no
//! separator, beside the same texts one by one in `QueryStrings`. A single
//! submission sent one statement, so that text is its `QueryString` in either
//! record and it carries neither `QueryStrings` nor `SubStatements`. The members
//! are the modelled ones: `DescribeStatementResponse$QueryString` is "the SQL
//! statement text" and `SubStatementData$QueryString` is "the SQL statement
//! text", while `StatementData$QueryString` is "the SQL statement" and
//! `StatementData$QueryStrings` is "one or more SQL statements[,] each query
//! string in the array corresponds to one of the queries in a batch query
//! request" (smithy_query query=shape
//! shape=DescribeStatementResponse,SubStatementData,StatementData).
//!
//! The table spans what the rule generalises over: HOW MANY statements the batch
//! submitted (the modelled minimum of one, two, three, and more), WHAT they are
//! (DDL, DML, queries, statements that read an earlier one's work), and whether
//! two of them carry the SAME text — none of which changes where a text is
//! reported. Each row is checked through every address a client reaches the
//! batch by: the batch's own `Id`, each `<batch id>:<n>` position, and the
//! listing.

use serde_json::{json, Value};

use super::emulator::{id_of, list, Emulator};

/// One row: the statements a batch submits.
struct Row {
    /// What the row is, for every assertion message.
    case: &'static str,
    /// The statements submitted, in submission order.
    sqls: &'static [&'static str],
}

/// The rows, spanning batch size and statement kind.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "one statement, the modelled minimum of Sqls",
            sqls: &["SELECT 1"],
        },
        Row {
            case: "two queries",
            sqls: &["SELECT 'a' AS letter", "SELECT 2 AS n"],
        },
        Row {
            case: "DDL, then DML, then a query over what it wrote",
            sqls: &[
                "CREATE TABLE batch_text_t (id INT, val VARCHAR(16))",
                "INSERT INTO batch_text_t VALUES (1, 'first')",
                "SELECT id + 1, 'second' FROM batch_text_t WHERE val = 'first'",
            ],
        },
        Row {
            case: "four statements, two of them carrying the same text",
            sqls: &[
                "CREATE TABLE batch_text_s (n INT)",
                "INSERT INTO batch_text_s VALUES (1)",
                "INSERT INTO batch_text_s VALUES (1)",
                "SELECT n FROM batch_text_s ORDER BY n",
            ],
        },
    ]
}

/// The `QueryString` of `record`, or `None` when the record carries none.
fn query_string(record: &Value) -> Option<&str> {
    record.get("QueryString").and_then(Value::as_str)
}

/// The texts of a record's `SubStatements`, in the order the list reports them.
fn sub_statement_texts(record: &Value) -> Vec<String> {
    list(record, "SubStatements")
        .iter()
        .map(|sub| sub["QueryString"].as_str().unwrap_or("<none>").to_string())
        .collect()
}

/// Every row: the batch's own record carries no `QueryString` at any address and
/// reports each submitted text as its own statement's, while the listing reports
/// the whole text the batch submitted.
#[tokio::test]
async fn a_batch_reports_each_submitted_text_as_its_own_statements() {
    let emulator = Emulator::new();

    for row in rows() {
        let submitted = emulator
            .batch_and_wait(&json!({
                "ClusterIdentifier": "my-cluster",
                "Database": "dev",
                "DbUser": "awsuser",
                "Sqls": row.sqls,
            }))
            .await;
        let id = id_of(&submitted);

        // The batch's own record: no single statement text, and one
        // `SubStatements` entry per submitted statement carrying its own.
        let described = emulator.ok("DescribeStatement", &json!({"Id": id})).await;
        assert_eq!(
            query_string(&described),
            None,
            "case {}: a batch submitted {} statements and none of them is the submission's own \
             text, so its record carries no QueryString, got {:?} in {described}",
            row.case,
            row.sqls.len(),
            query_string(&described)
        );
        assert_eq!(
            sub_statement_texts(&described),
            row.sqls
                .iter()
                .map(|sql| (*sql).to_string())
                .collect::<Vec<String>>(),
            "case {}: expected each submitted text reported as its own statement's QueryString in \
             submission order, got {:?} in {described}",
            row.case,
            sub_statement_texts(&described)
        );

        // Each position of the batch, addressed by the `:<n>` suffix: the same
        // batch record, narrowed to that statement, which is where that
        // statement's text is read — and still with no `QueryString` of its own.
        for (index, sql) in row.sqls.iter().enumerate() {
            let position = index + 1;
            let addressed = emulator
                .ok(
                    "DescribeStatement",
                    &json!({"Id": format!("{id}:{position}")}),
                )
                .await;
            assert_eq!(
                query_string(&addressed),
                None,
                "case {}: the record at ':{position}' is the batch's, which carries no \
                 QueryString, got {:?} in {addressed}",
                row.case,
                query_string(&addressed)
            );
            assert_eq!(
                sub_statement_texts(&addressed),
                vec![(*sql).to_string()],
                "case {}: expected ':{position}' narrowed to the text submitted at that \
                 position, got {:?} in {addressed}",
                row.case,
                sub_statement_texts(&addressed)
            );
        }

        // The listing reports the same submission: the whole text it sent, and
        // the texts one by one as `QueryStrings`.
        let page = emulator.ok("ListStatements", &json!({})).await;
        let listed = list(&page, "Statements")
            .into_iter()
            .find(|statement| statement["Id"] == json!(id))
            .unwrap_or_else(|| panic!("case {}: the batch must be listed, got {page}", row.case));
        assert_eq!(
            query_string(&listed),
            Some(row.sqls.concat().as_str()),
            "case {}: expected the listed batch to report the whole text it submitted — its {} \
             statements in submission order, concatenated — got {:?} in {listed}",
            row.case,
            row.sqls.len(),
            query_string(&listed)
        );
        assert_eq!(
            listed["QueryStrings"],
            json!(row.sqls),
            "case {}: expected the listed batch to carry its statements' texts in submission \
             order, got {listed}",
            row.case
        );
        assert_eq!(
            listed["IsBatchStatement"],
            json!(true),
            "case {}: the listed submission is a batch query request, got {listed}",
            row.case
        );
    }
}

/// The ORDER the listing joins a batch's texts in is submission order, not any
/// other: a batch whose statements differ only in their position reports them
/// concatenated in the order they were submitted, so a reversed submission of the
/// same texts reports the reversed join.
#[tokio::test]
async fn a_listed_batch_joins_its_texts_in_submission_order() {
    let emulator = Emulator::new();

    // The same three texts in two orders: the join is the only thing that can
    // tell the two submissions apart.
    let orders: [[&str; 3]; 2] = [
        ["SELECT 1 AS a", "SELECT 2 AS b", "SELECT 3 AS c"],
        ["SELECT 3 AS c", "SELECT 2 AS b", "SELECT 1 AS a"],
    ];

    for sqls in orders {
        let submitted = emulator
            .batch_and_wait(&json!({
                "ClusterIdentifier": "my-cluster",
                "Database": "dev",
                "DbUser": "awsuser",
                "Sqls": sqls,
            }))
            .await;
        let id = id_of(&submitted);

        let page = emulator.ok("ListStatements", &json!({})).await;
        let listed = list(&page, "Statements")
            .into_iter()
            .find(|statement| statement["Id"] == json!(id))
            .unwrap_or_else(|| panic!("case {sqls:?}: the batch must be listed, got {page}"));
        assert_eq!(
            query_string(&listed),
            Some(sqls.concat().as_str()),
            "case {sqls:?}: expected the texts joined in submission order, got {:?} in {listed}",
            query_string(&listed)
        );
        assert_eq!(
            listed["QueryStrings"],
            json!(sqls),
            "case {sqls:?}: expected QueryStrings in submission order, got {listed}"
        );
    }
}

/// A SINGLE submission is the other side of the rule: it submitted one statement,
/// so it reports that text as its `QueryString` and carries neither `QueryStrings`
/// nor `SubStatements`.
#[tokio::test]
async fn a_single_statement_reports_its_own_text_as_the_query_string() {
    let emulator = Emulator::new();

    for sql in [
        "SELECT 1",
        "CREATE TABLE single_text_t (id INT)",
        "INSERT INTO single_text_t VALUES (1)",
    ] {
        let id = emulator.run(sql).await;
        let described = emulator.ok("DescribeStatement", &json!({"Id": id})).await;
        assert_eq!(
            query_string(&described),
            Some(sql),
            "case {sql}: expected the one submitted text as QueryString, got {:?} in {described}",
            query_string(&described)
        );
        assert!(
            described.get("SubStatements").is_none(),
            "case {sql}: a single statement is not a multiple-statement run, so it carries no \
             SubStatements, got {described}"
        );

        let page = emulator.ok("ListStatements", &json!({})).await;
        let listed = list(&page, "Statements")
            .into_iter()
            .find(|statement| statement["Id"] == json!(id))
            .unwrap_or_else(|| panic!("case {sql}: the statement must be listed, got {page}"));
        assert_eq!(
            query_string(&listed),
            Some(sql),
            "case {sql}: expected the listed statement to carry its text, got {listed}"
        );
        assert!(
            listed.get("QueryStrings").is_none(),
            "case {sql}: a single statement carries no QueryStrings, got {listed}"
        );
    }
}
