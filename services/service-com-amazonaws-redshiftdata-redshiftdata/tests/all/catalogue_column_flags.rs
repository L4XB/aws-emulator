// SPDX-License-Identifier: CC0-1.0

//! The two VALUE flags of a described column — `isSigned` and
//! `isCaseSensitive` — across the two surfaces that report a column, driven
//! end-to-end over the wire: every call below is a real `POST /` with
//! `X-Amz-Target: RedshiftData.<Operation>` dispatched through the router.
//!
//! The rule under test: `ColumnMetadata.isSigned` ("a value that indicates
//! whether an integer column is signed") and `ColumnMetadata.isCaseSensitive`
//! ("a value that indicates whether the column is case-sensitive") are facts of
//! the VALUES a read returned, so the result-set surface
//! (`GetStatementResult`) reports them from the column's type, and the
//! CATALOGUE surface (`DescribeTable`), which returns no value at all, reports
//! both at their modelled default of `false` — whatever type the column
//! declares.
//!
//! Every row of the table below is one declared type, spanning the families the
//! rule generalises over: the integers, the exact and the approximate numerics,
//! the character types, the semi-structured one, the datetime ones, and the
//! binary and boolean ones — so the two surfaces are compared over the class of
//! columns rather than over one declaration.

use serde_json::{json, Value};

use super::emulator::{flag, list, Emulator};

/// One row of the flag table: how the column is declared, and what the
/// RESULT-SET surface reports for it.
struct FlagRow {
    declared: &'static str,
    /// `isSigned` on the result-set surface: every Redshift numeric type is
    /// signed.
    signed: bool,
    /// `isCaseSensitive` on the result-set surface: Redshift compares the
    /// character types case-sensitively.
    case_sensitive: bool,
}

/// The table, over the type families of the Amazon Redshift *Data types*
/// documentation
/// (<https://docs.aws.amazon.com/redshift/latest/dg/c_Supported_data_types.html>).
const FLAGS: &[FlagRow] = &[
    FlagRow { declared: "SMALLINT", signed: true, case_sensitive: false },
    FlagRow { declared: "INTEGER", signed: true, case_sensitive: false },
    FlagRow { declared: "BIGINT", signed: true, case_sensitive: false },
    FlagRow { declared: "DECIMAL(9,2)", signed: true, case_sensitive: false },
    FlagRow { declared: "REAL", signed: true, case_sensitive: false },
    FlagRow { declared: "DOUBLE PRECISION", signed: true, case_sensitive: false },
    FlagRow { declared: "CHAR(8)", signed: false, case_sensitive: true },
    FlagRow { declared: "VARCHAR(24)", signed: false, case_sensitive: true },
    FlagRow { declared: "SUPER", signed: false, case_sensitive: true },
    FlagRow { declared: "DATE", signed: false, case_sensitive: false },
    FlagRow { declared: "TIMESTAMP", signed: false, case_sensitive: false },
    FlagRow { declared: "BOOLEAN", signed: false, case_sensitive: false },
    FlagRow { declared: "VARBYTE", signed: false, case_sensitive: false },
];

/// The connection every statement in this suite runs through.
fn cluster() -> Value {
    json!({"ClusterIdentifier": "my-cluster", "Database": "dev", "DbUser": "awsuser"})
}

/// The one described column of a response's `member` list.
fn only_column(case: &str, response: &Value, member: &str) -> Value {
    let columns = list(response, member);
    assert_eq!(
        columns.len(),
        1,
        "case {case}: expected one described column in {member}, got {response}"
    );
    columns[0].clone()
}

/// A catalogue read leaves both flags at their modelled default, while the
/// result-set read reports them from the column's type.
#[tokio::test]
async fn a_catalogue_read_leaves_the_value_flags_at_their_default() {
    for row in FLAGS {
        let case = row.declared;
        let emulator = Emulator::new();
        emulator
            .run(&format!("CREATE TABLE t (col {case})"))
            .await;

        let id = emulator.run("SELECT col FROM t").await;
        let fetched = emulator.ok("GetStatementResult", &json!({"Id": id})).await;
        let described = only_column(case, &fetched, "ColumnMetadata");
        assert_eq!(
            flag(&described, "isSigned"),
            row.signed,
            "case {case}: a result-set column reports isSigned {}, got {described}",
            row.signed
        );
        assert_eq!(
            flag(&described, "isCaseSensitive"),
            row.case_sensitive,
            "case {case}: a result-set column reports isCaseSensitive {}, got {described}",
            row.case_sensitive
        );

        let mut request = cluster();
        request["Table"] = json!("t");
        let catalogued = emulator.ok("DescribeTable", &request).await;
        let column = only_column(case, &catalogued, "ColumnList");
        for member in ["isSigned", "isCaseSensitive"] {
            assert!(
                !flag(&column, member),
                "case {case}: a catalogued column reports {member} at its modelled default of \
                 false, got {column}"
            );
        }
        // The rest of the catalogue entry is the column the statement read: the
        // flags are the only type facts the two surfaces answer differently.
        assert_eq!(
            column["typeName"], described["typeName"],
            "case {case}: both surfaces name the column's type, got {column}"
        );
    }
}
