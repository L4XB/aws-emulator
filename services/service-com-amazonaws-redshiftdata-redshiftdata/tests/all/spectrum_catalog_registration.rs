// SPDX-License-Identifier: CC0-1.0

//! Amazon Redshift SPECTRUM: what `CREATE EXTERNAL SCHEMA` and `CREATE EXTERNAL
//! TABLE` REGISTER in the AWS Glue Data Catalog.
//!
//! The rule under test: **a statement that defines a Spectrum external schema or
//! external table writes that definition into the Data Catalog, not into the
//! cluster's own database — the external database the schema names, and in it a
//! table carrying the columns, the serialization and the Amazon S3 location the
//! statement declared — so the catalog's own `GetTable` reports it, the
//! warehouse's `SVV_EXTERNAL_TABLES` projects it, the query over it answers from
//! the objects at that location, and the database itself holds no relation for
//! it.**
//!
//! Sources. The SQL surface is Amazon Redshift's: "CREATE EXTERNAL TABLE …
//! registers [the table] as a new external table. The metadata is stored in your
//! external data catalog", and the data is read "directly from Amazon S3 … You
//! don't need to load the data into Amazon Redshift tables"
//! (*Amazon Redshift Database Developer Guide*, "Using Amazon Redshift
//! Spectrum"); `CREATE EXTERNAL DATABASE IF NOT EXISTS` on the schema statement
//! is what creates the catalog database when it is not already there. What the
//! catalog then holds is the Glue model's:
//! `smithy_query(query="shape", shape="StorageDescriptor")` — `Columns` are "the
//! Columns in the table", `Location` "the physical location of the table" and
//! `SerdeInfo` "the serialization/deserialization (SerDe) information" — beside
//! `Table$TableType`, which Glue records as `EXTERNAL_TABLE` for a table whose
//! data lives outside the catalog, and `GetTable`, which answers
//! `EntityNotFoundException` for a table no definition was written for.
//!
//! The rows below span what the rule generalises over: which side created the
//! catalog database (the statement itself, or the caller through Glue's own
//! `CreateDatabase`), the schema, table and database names, the number of
//! columns and their declared types, the serialization (Hive's delimited reader
//! with two different field delimiters, a defaulted one with a header line
//! skipped, and the CSV SerDe with a quoted field), the location, and the shape
//! of the query that reads it. Every assertion is made through a wire call: the
//! Data API for the statements, Glue for the catalog and Amazon S3 for the
//! objects.

use serde_json::{json, Value};

use crate::warehouse_data_plane::{allow_policy, create_role, field_text, Harness};

/// The bucket every case's objects are staged in. One bucket, one role: what
/// each case varies is its own prefix under it.
const BUCKET: &str = "spectrum-registration";

/// The cluster every statement here is submitted against.
const CLUSTER: &str = "spectrum-registration";

/// The table type Glue records for a table whose data lives outside the catalog.
const EXTERNAL_TABLE: &str = "EXTERNAL_TABLE";

/// One case: the external schema and table a pair of statements defines, the
/// objects its rows come from, and what the catalog, the catalog view and the
/// query must then answer for it.
struct Case {
    /// What the case is, named in every assertion.
    case: &'static str,
    /// The Data Catalog database the external schema is bound to.
    catalog_database: &'static str,
    /// Whether the external-schema statement is the one that CREATES that
    /// database (`CREATE EXTERNAL DATABASE IF NOT EXISTS`); the other rows bind
    /// a database the caller created through Glue itself.
    statement_creates_database: bool,
    /// The external schema the statement binds.
    schema: &'static str,
    /// The external table defined in it.
    table: &'static str,
    /// Its columns, as the statement declares them: the name and the declared
    /// type.
    columns: &'static [(&'static str, &'static str)],
    /// The serialization clause the `CREATE EXTERNAL TABLE` carries, verbatim,
    /// or the empty string for a statement that names none.
    row_format: &'static str,
    /// The `TABLE PROPERTIES` clause it carries, verbatim, or the empty string.
    table_properties: &'static str,
    /// The serialization library the catalog must report for it, when the
    /// statement named one.
    serde_library: Option<&'static str>,
    /// The SerDe parameters the catalog must hold for it.
    serde_parameters: &'static [(&'static str, &'static str)],
    /// The objects staged under its location: the name each is written under in
    /// that prefix, and its bytes.
    objects: &'static [(&'static str, &'static str)],
    /// The query made over the external table.
    read: &'static str,
    /// The rows that query must answer.
    expected: &'static [&'static [&'static str]],
}

/// The cases, each one a different shape of definition over a different shape of
/// data.
const CASES: &[Case] = &[
    Case {
        case: "comma-separated rows in a catalog database the statement creates",
        catalog_database: "lake_created_here",
        statement_creates_database: true,
        schema: "spectrum_one",
        table: "visits",
        columns: &[("id", "INT"), ("grp", "VARCHAR(16)")],
        row_format: "ROW FORMAT DELIMITED FIELDS TERMINATED BY ','",
        table_properties: "",
        serde_library: None,
        serde_parameters: &[("field.delim", ",")],
        objects: &[
            (
                "part-1.csv",
                "1,keep\n2,drop\n3,keep\n4,drop\n5,keep\n6,drop\n7,keep\n8,drop\n9,keep\n10,drop\n",
            ),
            (
                "part-2.csv",
                "11,keep\n12,drop\n13,keep\n14,drop\n15,drop\n16,drop\n17,drop\n18,drop\n19,drop\n\
                 20,drop\n",
            ),
        ],
        read: "SELECT id, grp FROM spectrum_one.visits WHERE grp = 'keep' ORDER BY id",
        expected: &[
            &["1", "keep"],
            &["3", "keep"],
            &["5", "keep"],
            &["7", "keep"],
            &["9", "keep"],
            &["11", "keep"],
            &["13", "keep"],
        ],
    },
    Case {
        case: "pipe-separated rows in a catalog database the caller created in Glue",
        catalog_database: "lake_made_in_glue",
        statement_creates_database: false,
        schema: "spectrum_two",
        table: "ledger",
        columns: &[
            ("entry", "BIGINT"),
            ("note", "VARCHAR(32)"),
            ("amount", "DECIMAL(10,2)"),
        ],
        row_format: "ROW FORMAT DELIMITED FIELDS TERMINATED BY '|'",
        table_properties: "",
        serde_library: None,
        serde_parameters: &[("field.delim", "|")],
        objects: &[("rows.psv", "7|kept|10.50\n8|other|2.25\n")],
        // The amount is compared as a NUMBER, which is what the type the catalog
        // declares for the column makes it.
        read: "SELECT entry, note FROM spectrum_two.ledger WHERE amount > 5 ORDER BY entry",
        expected: &[&["7", "kept"]],
    },
    Case {
        case: "a one-column table whose objects carry a header line to skip",
        catalog_database: "lake_headers",
        statement_creates_database: true,
        schema: "spectrum_three",
        table: "counters",
        columns: &[("id", "INT")],
        row_format: "",
        table_properties: " TABLE PROPERTIES ('skip.header.line.count'='1')",
        serde_library: None,
        serde_parameters: &[("skip.header.line.count", "1")],
        objects: &[("with-header.txt", "id\n5\n6\n")],
        read: "SELECT sum(id) FROM spectrum_three.counters",
        expected: &[&["11"]],
    },
    Case {
        case: "the CSV SerDe, whose quoted field carries the delimiter",
        catalog_database: "lake_made_in_glue",
        statement_creates_database: false,
        schema: "spectrum_four",
        table: "quoted",
        columns: &[("id", "INT"), ("label", "VARCHAR(32)")],
        row_format: "ROW FORMAT SERDE 'org.apache.hadoop.hive.serde2.OpenCSVSerde' WITH \
                     SERDEPROPERTIES ('separatorChar' = ',')",
        table_properties: "",
        serde_library: Some("org.apache.hadoop.hive.serde2.OpenCSVSerde"),
        serde_parameters: &[("separatorChar", ",")],
        objects: &[("quoted.csv", "1,\"north, east\"\n2,plain\n")],
        read: "SELECT label FROM spectrum_four.quoted ORDER BY id",
        expected: &[&["north, east"], &["plain"]],
    },
];

impl Case {
    /// The Amazon S3 prefix this case's data lives under, which is the LOCATION
    /// its definition names.
    fn location(&self) -> String {
        format!("s3://{BUCKET}/{}/{}/", self.schema, self.table)
    }

    /// The `CREATE EXTERNAL SCHEMA` that binds its schema.
    fn create_schema(&self, role: &str) -> String {
        let created = if self.statement_creates_database {
            " CREATE EXTERNAL DATABASE IF NOT EXISTS"
        } else {
            ""
        };
        format!(
            "CREATE EXTERNAL SCHEMA {} FROM DATA CATALOG DATABASE '{}' IAM_ROLE '{role}'{created}",
            self.schema, self.catalog_database
        )
    }

    /// The `CREATE EXTERNAL TABLE` that defines its table.
    fn create_table(&self) -> String {
        let declared: Vec<String> = self
            .columns
            .iter()
            .map(|(name, declared)| format!("{name} {declared}"))
            .collect();
        format!(
            "CREATE EXTERNAL TABLE {}.{} ({}) {} STORED AS TEXTFILE LOCATION '{}'{}",
            self.schema,
            self.table,
            declared.join(", "),
            self.row_format,
            self.location(),
            self.table_properties
        )
    }

    /// The rows it expects, as plain text.
    fn expected_rows(&self) -> Vec<Vec<String>> {
        self.expected
            .iter()
            .map(|row| row.iter().map(|cell| (*cell).to_string()).collect())
            .collect()
    }
}

/// The rows a Data API result carries, as plain text.
fn rendered(rows: &[Vec<Value>]) -> Vec<Vec<String>> {
    rows.iter()
        .map(|row| row.iter().map(field_text).collect())
        .collect()
}

/// The `(name, type)` pairs a catalog storage descriptor declares, with the type
/// lower-cased: a Hive type is held in lower case whichever case the statement
/// wrote it in.
fn catalog_columns(table: &Value) -> Vec<(String, String)> {
    table["StorageDescriptor"]["Columns"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|column| {
            (
                column["Name"].as_str().unwrap_or_default().to_string(),
                column["Type"]
                    .as_str()
                    .unwrap_or_default()
                    .to_ascii_lowercase(),
            )
        })
        .collect()
}

/// The emulator every case here is driven through, with the cluster, the bucket
/// and the role its statements name already there.
async fn harness_with_data() -> (Harness, String) {
    let harness = Harness::new();
    harness.create_cluster(CLUSTER).await;
    harness.create_bucket(BUCKET).await;
    for case in CASES {
        for (name, body) in case.objects {
            harness
                .put_object(
                    BUCKET,
                    &format!("{}/{}/{name}", case.schema, case.table),
                    body,
                )
                .await;
        }
    }
    let role = create_role(
        &harness,
        "spectrum-registration-role",
        Some(&allow_policy(
            &["s3:GetObject", "s3:ListBucket"],
            &[
                &format!("arn:aws:s3:::{BUCKET}"),
                &format!("arn:aws:s3:::{BUCKET}/*"),
            ],
        )),
    )
    .await;
    (harness, role)
}

/// RULE: an external schema and an external table are DEFINED in the Data
/// Catalog — the catalog's own read reports the table with the columns, the
/// serialization and the location the statement declared — and the cluster's
/// database holds no relation for it, while the query over it answers from the
/// objects at that location.
#[tokio::test]
async fn an_external_table_is_registered_in_the_data_catalog_and_stored_nowhere_else() {
    let (harness, role) = harness_with_data().await;

    for case in CASES {
        let name = case.case;
        // A database the STATEMENT is not asked to create is the caller's to
        // create where it lives: in the catalog, through Glue's own operation.
        if !case.statement_creates_database {
            let (status, answered) = harness
                .json(
                    "glue",
                    "AWSGlue",
                    "CreateDatabase",
                    &json!({"DatabaseInput": {"Name": case.catalog_database}}),
                )
                .await;
            assert!(
                status == 200 || status == 400,
                "case {name:?}: CreateDatabase {} answered {status} {answered}",
                case.catalog_database
            );
        }
        harness
            .run_ok(name, CLUSTER, &case.create_schema(&role))
            .await;

        // Before the table is defined, the catalog holds no such table: its own
        // read says so, which is what makes the registration below observable.
        let (status, absent) = harness
            .json(
                "glue",
                "AWSGlue",
                "GetTable",
                &json!({"DatabaseName": case.catalog_database, "Name": case.table}),
            )
            .await;
        let code = absent["__type"].as_str().unwrap_or_default().to_string();
        assert!(
            status == 400 && code.ends_with("EntityNotFoundException"),
            "case {name:?}: expected GetTable to report the table is not in the catalog yet, got \
             {status} {absent}"
        );

        harness
            .run_ok(name, CLUSTER, &case.create_table())
            .await;

        // 1. The catalog holds the definition the statement described.
        let catalogued = harness
            .glue_ok(
                "GetTable",
                &json!({"DatabaseName": case.catalog_database, "Name": case.table}),
            )
            .await;
        let held = &catalogued["Table"];
        assert_eq!(
            (
                held["Name"].as_str().unwrap_or_default(),
                held["DatabaseName"].as_str().unwrap_or_default(),
                held["TableType"].as_str().unwrap_or_default(),
                held["StorageDescriptor"]["Location"]
                    .as_str()
                    .unwrap_or_default(),
            ),
            (
                case.table,
                case.catalog_database,
                EXTERNAL_TABLE,
                case.location().as_str(),
            ),
            "case {name:?}: expected the catalog to hold the table the statement defined, got \
             {catalogued}"
        );
        let expected_columns: Vec<(String, String)> = case
            .columns
            .iter()
            .map(|(column, declared)| {
                ((*column).to_string(), declared.to_ascii_lowercase())
            })
            .collect();
        assert_eq!(
            catalog_columns(held),
            expected_columns,
            "case {name:?}: expected the declared columns on the storage descriptor, got \
             {catalogued}"
        );
        let serde = &held["StorageDescriptor"]["SerdeInfo"];
        assert_eq!(
            serde["SerializationLibrary"].as_str(),
            case.serde_library,
            "case {name:?}: expected the serialization library the statement named, got \
             {catalogued}"
        );
        for (parameter, value) in case.serde_parameters {
            assert_eq!(
                serde["Parameters"][*parameter].as_str(),
                Some(*value),
                "case {name:?}: expected the SerDe parameter {parameter} to be {value:?}, got \
                 {catalogued}"
            );
        }

        // 2. The warehouse's own catalog view projects it from that catalog
        //    state. The view reports every table of the external database a
        //    schema is bound to, so two schemas bound to one database each
        //    report its tables: the row this case owns is the pair of its own
        //    schema and its own table.
        let listed = harness
            .query_rows(
                name,
                CLUSTER,
                &format!(
                    "SELECT schemaname, tablename, location FROM svv_external_tables WHERE \
                     schemaname = '{}' AND tablename = '{}'",
                    case.schema, case.table
                ),
            )
            .await;
        assert_eq!(
            rendered(&listed),
            vec![vec![
                case.schema.to_string(),
                case.table.to_string(),
                case.location(),
            ]],
            "case {name:?}: expected the external catalog view to report the bound schema's \
             table, got {listed:?}"
        );

        // 3. Nothing was loaded: the database's own catalogue holds no relation
        //    of that name, so neither the storage view nor the table catalog
        //    reports one.
        for view in [
            format!(
                "SELECT count(*) FROM svv_table_info WHERE \"table\" = '{}'",
                case.table
            ),
            format!(
                "SELECT count(*) FROM pg_tables WHERE tablename = '{}'",
                case.table
            ),
        ] {
            let counted = harness.one_value(name, CLUSTER, &view).await;
            assert_eq!(
                counted, "0",
                "case {name:?}: an external table's rows live in Amazon S3, so {view} must \
                 count none, got {counted}"
            );
        }

        // 4. And the query over it answers from the objects at its location.
        let answered = harness.query_rows(name, CLUSTER, case.read).await;
        assert_eq!(
            rendered(&answered),
            case.expected_rows(),
            "case {name:?}: expected {:?} for {:?}, got {answered:?}",
            case.expected_rows(),
            case.read
        );
    }
}

/// RULE: `IF NOT EXISTS` makes no change — a schema already bound and a table
/// already defined are left exactly as the catalog holds them, whatever the
/// repeated statement names.
#[tokio::test]
async fn repeating_a_definition_if_not_exists_leaves_the_catalog_as_it_was() {
    let (harness, role) = harness_with_data().await;
    let case = &CASES[0];
    let name = "repeated definitions";
    harness
        .run_ok(name, CLUSTER, &case.create_schema(&role))
        .await;
    harness
        .run_ok(name, CLUSTER, &case.create_table())
        .await;

    // The same schema again, bound to a DIFFERENT catalog database, and the same
    // table again at a different location: both say `IF NOT EXISTS`, so both
    // make no change.
    harness
        .run_ok(
            name,
            CLUSTER,
            &format!(
                "CREATE EXTERNAL SCHEMA IF NOT EXISTS {} FROM DATA CATALOG DATABASE \
                 'lake_elsewhere' IAM_ROLE '{role}' CREATE EXTERNAL DATABASE IF NOT EXISTS",
                case.schema
            ),
        )
        .await;
    harness
        .run_ok(
            name,
            CLUSTER,
            &format!(
                "CREATE EXTERNAL TABLE IF NOT EXISTS {}.{} (id INT) ROW FORMAT DELIMITED FIELDS \
                 TERMINATED BY ',' STORED AS TEXTFILE LOCATION 's3://{BUCKET}/elsewhere/'",
                case.schema, case.table
            ),
        )
        .await;

    let catalogued = harness
        .glue_ok(
            "GetTable",
            &json!({"DatabaseName": case.catalog_database, "Name": case.table}),
        )
        .await;
    assert_eq!(
        (
            catalogued["Table"]["StorageDescriptor"]["Location"]
                .as_str()
                .unwrap_or_default(),
            catalog_columns(&catalogued["Table"]).len(),
        ),
        (case.location().as_str(), case.columns.len()),
        "case {name:?}: a repeated definition that says IF NOT EXISTS must leave the catalog's \
         own definition alone, got {catalogued}"
    );

    // The schema is still bound to the database it was bound to, which is what
    // the external-schema view reports.
    let bound = harness
        .query_rows(
            name,
            CLUSTER,
            &format!(
                "SELECT schemaname, databasename FROM svv_external_schemas WHERE schemaname = '{}'",
                case.schema
            ),
        )
        .await;
    assert_eq!(
        rendered(&bound),
        vec![vec![
            case.schema.to_string(),
            case.catalog_database.to_string(),
        ]],
        "case {name:?}: expected the binding the first statement made, got {bound:?}"
    );
}
