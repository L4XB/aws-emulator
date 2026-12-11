// SPDX-License-Identifier: CC0-1.0

//! The rows a statement REPORTS as affected are the rows that statement itself
//! changed, driven end-to-end over the wire — every call below is a real `POST /`
//! with `X-Amz-Target: RedshiftData.<Operation>` dispatched through the router.
//!
//! The rule under test: `ResultRows` is "either the number of rows returned from
//! the SQL statement or the number of rows affected", so the count a statement
//! reports belongs to THAT statement — a statement which changes no row of a
//! table (a DDL statement, a schema or view definition, an `ALTER`) affected
//! none and reports the member's modelled 0, however many rows the statement
//! before it on the same connection changed.
//!
//! Which is why every case below runs the statements of ONE submission, on one
//! connection, in order: that is where a count left over from an earlier
//! statement would be read. The rows vary in the KIND of statement that reports
//! no rows (`CREATE TABLE`, `CREATE SCHEMA`, `CREATE VIEW`, `ALTER TABLE`, `DROP
//! TABLE`), in the kind and size of the data-modifying statement before it
//! (`INSERT` of three, four and five rows, an `UPDATE`, a `DELETE`), and in what
//! follows it (another write, a query), so what is asserted is the rule and not
//! one recorded batch.

use serde_json::{json, Value};

use super::emulator::{id_of, list, number, wait_for_terminal, Emulator};

/// One submission: the statements it carries, and the `ResultRows` each of them
/// must report.
struct Submission {
    label: &'static str,
    sqls: &'static [&'static str],
    /// `ResultRows` per statement, in submission order.
    rows: &'static [i64],
}

/// The table: one row per shape the rule generalises over.
const SUBMISSIONS: &[Submission] = &[
    Submission {
        label: "a table created after an insert of three rows",
        sqls: &[
            "CREATE TABLE t (id INTEGER)",
            "INSERT INTO t (id) VALUES (1), (2), (3)",
            "CREATE TABLE u (id INTEGER)",
        ],
        rows: &[0, 3, 0],
    },
    Submission {
        label: "a table dropped after an update of two rows",
        sqls: &[
            "CREATE TABLE t (id INTEGER)",
            "INSERT INTO t (id) VALUES (1), (2)",
            "UPDATE t SET id = id + 10",
            "DROP TABLE t",
        ],
        rows: &[0, 2, 2, 0],
    },
    Submission {
        label: "a schema created after a delete of three rows",
        sqls: &[
            "CREATE TABLE t (id INTEGER)",
            "INSERT INTO t (id) VALUES (1), (2), (3), (4), (5)",
            "DELETE FROM t WHERE id > 2",
            "CREATE SCHEMA staging",
        ],
        rows: &[0, 5, 3, 0],
    },
    Submission {
        label: "a column added after an insert of four rows",
        sqls: &[
            "CREATE TABLE t (id INTEGER)",
            "INSERT INTO t (id) VALUES (1), (2), (3), (4)",
            "ALTER TABLE t ADD COLUMN note VARCHAR(8)",
        ],
        rows: &[0, 4, 0],
    },
    Submission {
        label: "a view defined over the rows an insert wrote",
        sqls: &[
            "CREATE TABLE t (id INTEGER)",
            "INSERT INTO t (id) VALUES (1), (2), (3)",
            "CREATE VIEW v AS SELECT id FROM t",
        ],
        rows: &[0, 3, 0],
    },
    Submission {
        label: "a write after a definition, and a query between them",
        sqls: &[
            "CREATE TABLE t (id INTEGER)",
            "INSERT INTO t (id) VALUES (1), (2), (3)",
            "SELECT id FROM t ORDER BY id",
            "CREATE TABLE u (id INTEGER)",
            "INSERT INTO u (id) VALUES (9)",
        ],
        rows: &[0, 3, 3, 0, 1],
    },
];

/// Every statement of a submission reports the rows IT returned or affected.
#[tokio::test]
async fn each_statement_reports_the_rows_its_own_execution_changed() {
    for case in SUBMISSIONS {
        let emulator = Emulator::new();
        let submitted = emulator
            .batch_and_wait(&json!({
                "ClusterIdentifier": "my-cluster",
                "Database": "dev",
                "DbUser": "awsuser",
                "Sqls": case.sqls,
            }))
            .await;
        let id = id_of(&submitted);
        let described = wait_for_terminal(&emulator, case.label, &id).await;
        assert_eq!(
            described["Status"], "FINISHED",
            "case {:?}: every statement of the batch must finish, got {described}",
            case.label
        );

        let reported: Vec<i64> = list(&described, "SubStatements")
            .iter()
            .map(|sub| number(sub, "ResultRows"))
            .collect();
        assert_eq!(
            reported,
            case.rows.to_vec(),
            "case {:?}: expected ResultRows {:?} in submission order, got {described}",
            case.label,
            case.rows
        );
    }
}

/// The same rule for a submission whose ONE text carries several statements: the
/// submission reports the last statement it ran, so a text that ends in a
/// definition reports no rows however many the writes before it changed.
#[tokio::test]
async fn a_text_of_several_statements_reports_the_rows_of_the_last_one() {
    /// Each case is one submitted text and the `ResultRows` it must report.
    const TEXTS: &[(&str, &str, i64)] = &[
        (
            "a text ending in a definition",
            "CREATE TABLE t (id INTEGER); INSERT INTO t (id) VALUES (1), (2), (3); \
             CREATE TABLE u (id INTEGER)",
            0,
        ),
        (
            "a text ending in a write",
            "CREATE TABLE t (id INTEGER); CREATE TABLE u (id INTEGER); \
             INSERT INTO t (id) VALUES (1), (2)",
            2,
        ),
        (
            "a text ending in a query over what it wrote",
            "CREATE TABLE t (id INTEGER); INSERT INTO t (id) VALUES (1), (2), (3), (4); \
             SELECT id FROM t ORDER BY id",
            4,
        ),
    ];

    for (label, sql, rows) in TEXTS {
        let emulator = Emulator::new();
        let submitted = emulator
            .execute_and_wait(&json!({
                "ClusterIdentifier": "my-cluster",
                "Database": "dev",
                "DbUser": "awsuser",
                "Sql": sql,
            }))
            .await;
        assert_eq!(
            submitted["Status"], "FINISHED",
            "case {label:?}: the submission must finish, got {submitted}"
        );
        let described: Value = emulator
            .ok("DescribeStatement", &json!({"Id": id_of(&submitted)}))
            .await;
        assert_eq!(
            number(&described, "ResultRows"),
            *rows,
            "case {label:?}: expected ResultRows {rows}, got {described}"
        );
    }
}
