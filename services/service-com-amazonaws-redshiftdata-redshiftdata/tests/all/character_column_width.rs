// SPDX-License-Identifier: CC0-1.0

//! The WIDTH a character column declares, driven end-to-end over the wire: every
//! statement below is a real Data API submission against a provisioned cluster.
//!
//! The RULE under test: **a `CHAR`/`VARCHAR` column's declared width is a number
//! of BYTES, and it constrains what the column holds — a value whose UTF-8
//! encoding is wider than the width is refused, with the warehouse's
//! value-too-long sentence naming that column's type and width, unless every
//! byte past the width is a blank, in which case the value is stored cut to the
//! width.**
//!
//! It is asserted over a TABLE spanning the class rather than one recorded
//! statement: the rows differ along the declared type (both character families,
//! their aliases, a declaration naming no length at all), the width, and how the
//! value stands to it (inside it, exactly on it, one byte past it in a multibyte
//! character, past it in blanks alone, and past it in blanks with something
//! else). The same rule is then driven over every path that WRITES into such a
//! column — an insert of literals, an insert of a query's rows, an update, and a
//! `COPY` out of Amazon S3 — because the constraint belongs to the column and
//! not to one statement.
//!
//! The harness is the one [`super::warehouse_data_plane`] owns, so these suites
//! drive the same emulator every other suite of this crate does.

use crate::warehouse_data_plane::{allow_policy, create_role, field_text, Harness};

/// The bucket the loads of this suite read.
const BUCKET: &str = "character-width";

/// One value written into one declared column, and what that column then holds.
struct WidthRow {
    case: String,
    /// The column's declaration, as the `CREATE TABLE` writes it.
    declared: String,
    /// The value written into it, as the statement writes it between quotes.
    value: String,
    /// What the column must hold afterwards, or `None` for a value it cannot
    /// hold at all.
    stored: Option<String>,
    /// The sentence the statement must fail with, for a value it cannot hold.
    refusal: String,
}

impl WidthRow {
    /// A row whose value the column HOLDS, whole or cut to the width.
    fn held(case: &str, declared: &str, value: &str, stored: &str) -> Self {
        Self {
            case: case.to_string(),
            declared: declared.to_string(),
            value: value.to_string(),
            stored: Some(stored.to_string()),
            refusal: String::new(),
        }
    }

    /// A row whose value no column of that declaration can hold.
    fn refused(case: &str, declared: &str, value: &str, refusal: &str) -> Self {
        Self {
            case: case.to_string(),
            declared: declared.to_string(),
            value: value.to_string(),
            stored: None,
            refusal: refusal.to_string(),
        }
    }
}

/// The rows the rule is asserted over, spanning the class the rule generalises
/// over rather than the one case a recording carried.
fn rows() -> Vec<WidthRow> {
    // A value of exactly the default width a declaration naming no length takes,
    // and one byte past it. Source for the defaults: the *Character types*
    // chapter — 256 bytes for the variable-length family, one for the
    // fixed-length one.
    let at_default = "x".repeat(256);
    let past_default = "x".repeat(257);
    vec![
        // Inside the width, and exactly on it.
        WidthRow::held("a value well inside the width", "VARCHAR(4)", "ab", "ab"),
        WidthRow::held("a value exactly the width", "VARCHAR(4)", "abcd", "abcd"),
        WidthRow::held("no value at all", "VARCHAR(4)", "", ""),
        // Multibyte: the width counts BYTES, so four characters of five bytes do
        // not fit four of them.
        WidthRow::refused(
            "four characters of five bytes",
            "VARCHAR(4)",
            "abcé",
            "ERROR: value too long for type character varying(4)",
        ),
        WidthRow::refused(
            "one character of two bytes in a one-byte column",
            "VARCHAR(1)",
            "é",
            "ERROR: value too long for type character varying(1)",
        ),
        WidthRow::held(
            "the same character where two bytes fit",
            "VARCHAR(2)",
            "é",
            "é",
        ),
        WidthRow::held(
            "a value of several multibyte characters that fits",
            "VARCHAR(8)",
            "日本",
            "日本",
        ),
        WidthRow::refused(
            "one multibyte character too many",
            "VARCHAR(8)",
            "日本語",
            "ERROR: value too long for type character varying(8)",
        ),
        // A blanks-only overflow is cut to the width; a value that fits is kept
        // whole.
        WidthRow::held("a blank overflow cut to two", "VARCHAR(2)", "ab    ", "ab"),
        WidthRow::held(
            "the same value cut to four",
            "VARCHAR(4)",
            "ab    ",
            "ab  ",
        ),
        WidthRow::held(
            "the same value where all of it fits",
            "VARCHAR(6)",
            "ab    ",
            "ab    ",
        ),
        WidthRow::held(
            "a multibyte value with a blank tail",
            "VARCHAR(2)",
            "é   ",
            "é",
        ),
        // An overflow is only blanks when it is blanks ALONE.
        WidthRow::refused(
            "an overflow of blanks and one other character",
            "VARCHAR(2)",
            "ab   c",
            "ERROR: value too long for type character varying(2)",
        ),
        // The fixed-length family, whose refusal names its own type.
        WidthRow::held("a fixed-length value that fits", "CHAR(3)", "abc", "abc"),
        WidthRow::refused(
            "a fixed-length value one byte too wide",
            "CHAR(3)",
            "abcd",
            "ERROR: value too long for type character(3)",
        ),
        WidthRow::held(
            "a fixed-length blank overflow cut to the width",
            "CHAR(3)",
            "abc  ",
            "abc",
        ),
        // Declarations naming no length at all take their documented defaults.
        WidthRow::refused(
            "two bytes in a CHAR declaring no length",
            "CHAR",
            "ab",
            "ERROR: value too long for type character(1)",
        ),
        WidthRow::held("one byte in that column", "CHAR", "a", "a"),
        WidthRow::held(
            "a value exactly the default VARCHAR width",
            "VARCHAR",
            &at_default,
            &at_default,
        ),
        WidthRow::refused(
            "one byte past that default",
            "VARCHAR",
            &past_default,
            "ERROR: value too long for type character varying(256)",
        ),
        WidthRow::refused(
            "the same past the default of the TEXT alias",
            "TEXT",
            &past_default,
            "ERROR: value too long for type character varying(256)",
        ),
        // The aliases the dialect publishes for each family, none of which the
        // issue's own statements named.
        WidthRow::refused(
            "an alias of the variable-length family",
            "NVARCHAR(3)",
            "abcd",
            "ERROR: value too long for type character varying(3)",
        ),
        WidthRow::refused(
            "the standard spelling of that family",
            "CHARACTER VARYING(3)",
            "abcd",
            "ERROR: value too long for type character varying(3)",
        ),
        WidthRow::refused(
            "an alias of the fixed-length family",
            "NCHAR(2)",
            "abc",
            "ERROR: value too long for type character(2)",
        ),
        // A column of a type that declares no character width is untouched by
        // this rule.
        WidthRow::held(
            "a numeric column, which this constraint says nothing about",
            "INTEGER",
            "123456789",
            "123456789",
        ),
    ]
}

/// RULE: a character column holds a value that fits its width in BYTES, holds a
/// blanks-only overflow cut to that width, and refuses anything else with the
/// warehouse's own sentence for a value too long.
#[tokio::test]
async fn a_character_column_enforces_its_declared_width_in_bytes() {
    let harness = Harness::new();
    let cluster = "character-width";
    harness.create_cluster(cluster).await;

    for (index, row) in rows().iter().enumerate() {
        let table = format!("width_{index}");
        harness
            .run_ok(
                &row.case,
                cluster,
                &format!("CREATE TABLE {table} (v {})", row.declared),
            )
            .await;
        let insert = format!("INSERT INTO {table} (v) VALUES ('{}')", row.value);
        match &row.stored {
            Some(stored) => {
                harness.run_ok(&row.case, cluster, &insert).await;
                let read = harness
                    .one_value(&row.case, cluster, &format!("SELECT v FROM {table}"))
                    .await;
                assert_eq!(
                    &read, stored,
                    "case {:?}: a {} column must hold {stored:?}, got {read:?}",
                    row.case, row.declared
                );
            }
            None => {
                let error = harness.run_failing(&row.case, cluster, &insert).await;
                assert_eq!(
                    error, row.refusal,
                    "case {:?}: a {} column must refuse the value in the warehouse's own words",
                    row.case, row.declared
                );
                let count = harness
                    .one_value(
                        &row.case,
                        cluster,
                        &format!("SELECT count(*) FROM {table}"),
                    )
                    .await;
                assert_eq!(
                    count, "0",
                    "case {:?}: a refused value must not be in the table",
                    row.case
                );
            }
        }
    }
}

/// RULE, over the paths that WRITE into such a column: the constraint belongs to
/// the column, so an insert of a query's rows, an update and a value the engine
/// COMPUTED are each held to it exactly as an inserted literal is.
#[tokio::test]
async fn every_write_into_a_character_column_is_held_to_its_width() {
    let harness = Harness::new();
    let cluster = "character-width-writes";
    harness.create_cluster(cluster).await;
    let case = "writes into a narrow column";

    harness
        .run_ok(case, cluster, "CREATE TABLE wide (v VARCHAR(16))")
        .await;
    harness
        .run_ok(case, cluster, "CREATE TABLE narrow (v VARCHAR(4))")
        .await;
    harness
        .run_ok(
            case,
            cluster,
            "INSERT INTO wide (v) VALUES ('abcdefgh'), ('ab      ')",
        )
        .await;

    // An insert whose rows come from a QUERY, not from literals.
    let error = harness
        .run_failing(
            case,
            cluster,
            "INSERT INTO narrow (v) SELECT v FROM wide WHERE v = 'abcdefgh'",
        )
        .await;
    assert_eq!(
        error, "ERROR: value too long for type character varying(4)",
        "case {case}: an insert of a query's rows is held to the target's width"
    );

    // And the same insert of a row whose overflow is blanks alone, which the
    // column holds cut to its width.
    harness
        .run_ok(
            case,
            cluster,
            "INSERT INTO narrow (v) SELECT v FROM wide WHERE v = 'ab      '",
        )
        .await;
    let read = harness
        .one_value(case, cluster, "SELECT v FROM narrow")
        .await;
    assert_eq!(
        read, "ab  ",
        "case {case}: a blank overflow read out of another table is cut to the width"
    );

    // A value the ENGINE computed rather than one the statement spelled.
    let error = harness
        .run_failing(
            case,
            cluster,
            "INSERT INTO narrow (v) VALUES (REPEAT('ab', 3))",
        )
        .await;
    assert_eq!(
        error, "ERROR: value too long for type character varying(4)",
        "case {case}: a computed value is held to the width too"
    );

    // An UPDATE, which writes into the same column.
    let error = harness
        .run_failing(case, cluster, "UPDATE narrow SET v = 'abcdé'")
        .await;
    assert_eq!(
        error, "ERROR: value too long for type character varying(4)",
        "case {case}: an update is held to the column's width"
    );
    harness
        .run_ok(case, cluster, "UPDATE narrow SET v = 'xy    '")
        .await;
    let read = harness
        .one_value(case, cluster, "SELECT v FROM narrow")
        .await;
    assert_eq!(
        read, "xy  ",
        "case {case}: an update whose overflow is blanks is cut to the width"
    );

    // A column the statement does not NAME is still the column the value goes
    // into: an insert without a column list maps its values positionally.
    let error = harness
        .run_failing(case, cluster, "INSERT INTO narrow VALUES ('abcdefgh')")
        .await;
    assert_eq!(
        error, "ERROR: value too long for type character varying(4)",
        "case {case}: an insert naming no columns is held to the width all the same"
    );
}

/// One load: the field it carries, and what the load must do with it.
struct LoadRow {
    case: &'static str,
    /// The columns the target declares.
    declared: &'static str,
    /// The object's body.
    body: &'static str,
    /// The options the `COPY` carries after its `IAM_ROLE`.
    options: &'static str,
    /// What the second column must hold after the load, or `None` for a load
    /// that must fail.
    stored: Option<&'static str>,
}

/// RULE, over `COPY`: a load reads its values out of Amazon S3 and writes them
/// into the same columns, so a field wider in BYTES than the column it loads
/// into fails the whole load — in the warehouse's own load-failure words — while
/// a blanks-only overflow is cut to the width like any other write.
#[tokio::test]
async fn a_load_is_held_to_the_targets_character_widths() {
    let harness = Harness::new();
    let cluster = "character-width-load";
    harness.create_cluster(cluster).await;
    harness.create_bucket(BUCKET).await;
    let role = create_role(
        &harness,
        "character-width-role",
        Some(&allow_policy(
            &["s3:GetObject", "s3:ListBucket"],
            &[
                &format!("arn:aws:s3:::{BUCKET}"),
                &format!("arn:aws:s3:::{BUCKET}/*"),
            ],
        )),
    )
    .await;

    let rows = [
        LoadRow {
            case: "a field that fits the column",
            declared: "id INTEGER, v VARCHAR(8)",
            body: "1,abcdefgh\n",
            options: "CSV",
            stored: Some("abcdefgh"),
        },
        LoadRow {
            // Five characters, nine bytes: wider than eight BYTES.
            case: "a five-character field of nine bytes",
            declared: "id INTEGER, v VARCHAR(8)",
            body: "1,aéééé\n",
            options: "CSV",
            stored: None,
        },
        LoadRow {
            case: "a field one byte too wide",
            declared: "id INTEGER, v VARCHAR(4)",
            body: "1,abcde\n",
            options: "CSV",
            stored: None,
        },
        LoadRow {
            case: "a field whose overflow is blanks alone",
            declared: "id INTEGER, v VARCHAR(4)",
            body: "1,\"ab    \"\n",
            options: "CSV",
            stored: Some("ab  "),
        },
        LoadRow {
            case: "an over-wide field a load is asked to truncate",
            declared: "id INTEGER, v VARCHAR(4)",
            body: "1,abcdefgh\n",
            options: "CSV TRUNCATECOLUMNS",
            stored: Some("abcd"),
        },
        LoadRow {
            // The cut a truncating load makes never splits a character, so a
            // four-byte column takes the two-byte character and stops.
            case: "a multibyte field a load is asked to truncate",
            declared: "id INTEGER, v VARCHAR(4)",
            body: "1,ééé\n",
            options: "CSV TRUNCATECOLUMNS",
            stored: Some("éé"),
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let table = format!("load_{index}");
        let key = format!("load-{index}.csv");
        harness.put_object(BUCKET, &key, row.body).await;
        harness
            .run_ok(
                row.case,
                cluster,
                &format!("CREATE TABLE {table} ({})", row.declared),
            )
            .await;
        let load = format!(
            "COPY {table} (id, v) FROM 's3://{BUCKET}/{key}' IAM_ROLE '{role}' {}",
            row.options
        );
        match row.stored {
            Some(stored) => {
                harness.run_ok(row.case, cluster, &load).await;
                let read = harness
                    .one_value(row.case, cluster, &format!("SELECT v FROM {table}"))
                    .await;
                assert_eq!(
                    read, stored,
                    "case {:?}: the load must store {stored:?}, got {read:?}",
                    row.case
                );
            }
            None => {
                let error = harness.run_failing(row.case, cluster, &load).await;
                assert_eq!(
                    error,
                    format!(
                        "ERROR: Load into table '{table}' failed.  Check 'stl_load_errors' system \
                         table for details."
                    ),
                    "case {:?}: an over-wide load fails in the warehouse's own words",
                    row.case
                );
                let count = harness
                    .one_value(
                        row.case,
                        cluster,
                        &format!("SELECT count(*) FROM {table}"),
                    )
                    .await;
                assert_eq!(
                    count, "0",
                    "case {:?}: a failed load commits none of its rows",
                    row.case
                );
                let recorded = harness
                    .query_rows(
                        row.case,
                        cluster,
                        &format!(
                            "SELECT colname, err_code, err_reason FROM stl_load_errors \
                             WHERE filename LIKE '%{key}%'"
                        ),
                    )
                    .await;
                let reported: Vec<Vec<String>> = recorded
                    .iter()
                    .map(|cells| cells.iter().map(field_text).collect())
                    .collect();
                assert_eq!(
                    reported,
                    vec![vec![
                        "v".to_string(),
                        "1204".to_string(),
                        "String length exceeds DDL length".to_string(),
                    ]],
                    "case {:?}: the rejected row names the column, the published code for a value \
                     outside the column's range, and the loader's reason for a field the \
                     column's declaration is too narrow for",
                    row.case
                );
            }
        }
    }
}
