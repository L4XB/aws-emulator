// SPDX-License-Identifier: CC0-1.0

//! What Athena's HIVE DDL takes, what it takes back, and what a column's declared WIDTH means
//! to the values read under it.
//!
//! Four rules are under test here, each over the wire the production front door uses — Athena
//! through its own `restJson1` routes, Glue through `POST /` with `X-Amz-Target`, Amazon S3
//! through its own REST data plane — on one `MultiServiceRouter` over ONE shared engine, so
//! what a statement wrote is read back exactly as a client reads it.
//!
//! * A Hive DDL statement declares a column's type in HIVE's own type names. The catalog holds
//!   a column's type as text and a query reads every spelling Athena has a name for, but a DDL
//!   statement writes only the DDL side of each pair, so a declaration naming the SQL-only
//!   spelling of a type (`real` for Hive's `float`, `varbinary` for its `binary`) is no
//!   declaration that grammar reads: the execution ends FAILED and the catalog holds no entry
//!   for what the statement would have defined.
//! * `ALTER TABLE … DROP PARTITION` takes a registration back: the partition record goes, so a
//!   later read no longer scans it and the catalog's own reads no longer report it, while the
//!   table's other partitions, its partition INDEXES and the objects at the partition's
//!   location stay exactly as they were.
//! * A column declared at the SINGLE-PRECISION approximate type holds the nearest 32-bit value
//!   of what the object stores, so a decimal fraction with no exact 32-bit representation no
//!   longer equals the literal it was written as — while the same value under the 64-bit type
//!   does.
//! * A catalog entry that declares NO COLUMN AT ALL describes nothing a statement can read, and
//!   a read of it fails in Athena's malformed-metadata class rather than the generic
//!   user-error one.
//!
//! Each suite is a TABLE whose rows differ along what its rule generalises over: the type each
//! declaration is written with, which partition a statement drops and whether the table holds
//! it, and the value a column of each width carries.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_athena_amazonathena::state::catalog_sql::{
    ERROR_CATEGORY_USER, ERROR_TYPE_CATALOG_LAYER, ERROR_TYPE_MALFORMED_METADATA,
};
use service_com_amazonaws_athena_amazonathena::state::{
    QUERY_STATE_FAILED, QUERY_STATE_SUCCEEDED,
};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request here is signed for.
const REGION: &str = "us-east-1";

/// The bucket every table below keeps its data in.
const BUCKET: &str = "athena-hive-ddl-vocabulary";

/// Where the queries write their results.
const OUTPUT_LOCATION: &str = "s3://athena-hive-ddl-vocabulary/results/";

/// The database every table below is registered in.
const DATABASE: &str = "hive_vocabulary";

/// How long a poll waits for a started query to settle. Generous: what is asserted is the
/// state the execution reaches, never how fast the host reached it.
const SETTLE_DEADLINE: Duration = Duration::from_secs(120);

/// How long one poll sleeps before looking again.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The rows a result set reports, each a row of values where `None` is the SQL NULL.
type Rows = Vec<Vec<Option<String>>>;

/// A SigV4 `Authorization` header naming `service` in its credential scope — the routing key
/// the router claims a request by. Nothing is verified: this harness turns request
/// authentication off.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{service}/aws4_request, \
         SignedHeaders=host;x-amz-target, Signature=not-verified"
    )
}

/// Athena, Glue and Amazon S3 mounted on ONE shared engine, the way the router mounts every
/// service.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_athena_amazonathena::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(service_com_amazonaws_glue_awsglue::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        engine,
    ));
    router
}

/// One call to `service`, and its HTTP status and parsed body: Athena over its own
/// `restJson1` routes, and every other service over the awsJson1_1 front door it speaks.
async fn call(
    router: &MultiServiceRouter,
    service: &str,
    target: &str,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    let request = if service == "athena" {
        crate::harness::athena_request(crate::harness::ACCOUNT_ACCESS_KEY_ID, operation, body)
    } else {
        crate::harness::aws_json_request(service, target, operation, body)
    };
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// One Glue call, and what it answered.
async fn glue(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    call(router, "glue", "AWSGlue", operation, body).await
}

/// One Glue call that must succeed.
async fn glue_ok(router: &MultiServiceRouter, case: &str, operation: &str, body: &Value) -> Value {
    let (status, answer) = glue(router, operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: Glue {operation} must answer 200, got {status} with {answer}"
    );
    answer
}

/// Write one object at `path`, which for a bare bucket name creates the bucket.
async fn s3_put(router: &MultiServiceRouter, case: &str, path: &str, body: &str) {
    let request = http::Request::builder()
        .method("PUT")
        .uri(path)
        .header("host", format!("s3.{REGION}.amazonaws.com"))
        .header("authorization", authorization("s3"))
        .body(bytes::Bytes::from(body.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    assert!(
        response.status().is_success(),
        "case {case:?}: writing s3://{path} must succeed, got {}",
        response.status()
    );
}

/// The bucket the data lives in and the database the statements run in.
async fn given_bucket_and_database(router: &MultiServiceRouter, case: &str) {
    s3_put(router, case, &format!("/{BUCKET}"), "").await;
    glue_ok(
        router,
        case,
        "CreateDatabase",
        &json!({ "DatabaseInput": { "Name": DATABASE } }),
    )
    .await;
}

/// Start one statement in the suite's database and answer the `QueryExecutionId` it minted.
async fn start(router: &MultiServiceRouter, case: &str, sql: &str) -> String {
    let (status, answer) = call(
        router,
        "athena",
        "AmazonAthena",
        "StartQueryExecution",
        &json!({
            "QueryString": sql,
            "QueryExecutionContext": { "Database": DATABASE },
            "ResultConfiguration": { "OutputLocation": OUTPUT_LOCATION },
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: StartQueryExecution({sql}) must be accepted, got {status} with {answer}"
    );
    answer["QueryExecutionId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a query execution id, got {answer}"))
        .to_string()
}

/// The `Status` of `id` once the execution is TERMINAL, polled until it is or
/// [`SETTLE_DEADLINE`] passes — the completion is owed a span after the submit, so what is
/// waited for is the condition and never a fixed time.
async fn settled_status(router: &MultiServiceRouter, case: &str, id: &str) -> Value {
    let started = Instant::now();
    loop {
        let (status, body) = call(
            router,
            "athena",
            "AmazonAthena",
            "GetQueryExecution",
            &json!({ "QueryExecutionId": id }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetQueryExecution must answer 200, got {status} with {body}"
        );
        let reported = body["QueryExecution"]["Status"].clone();
        let state = reported["State"].as_str().unwrap_or_default().to_string();
        if state == QUERY_STATE_SUCCEEDED || state == QUERY_STATE_FAILED {
            return reported;
        }
        assert!(
            started.elapsed() < SETTLE_DEADLINE,
            "case {case:?}: the execution never reached a terminal state, last saw {reported}"
        );
        ::tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Run `sql` and answer the terminal `Status` it settled in.
async fn ran(router: &MultiServiceRouter, case: &str, sql: &str) -> Value {
    let id = start(router, case, sql).await;
    settled_status(router, case, &id).await
}

/// Run `sql`, assert it SUCCEEDED, and answer nothing else.
async fn performed(router: &MultiServiceRouter, case: &str, sql: &str) {
    let status = ran(router, case, sql).await;
    assert_eq!(
        status["State"].as_str(),
        Some(QUERY_STATE_SUCCEEDED),
        "case {case:?}: {sql} must succeed, got {status}"
    );
}

/// The data rows of `id`'s result set, with the label row a DML result set opens with
/// dropped.
async fn result_rows(router: &MultiServiceRouter, case: &str, id: &str) -> Rows {
    let (status, body) = call(
        router,
        "athena",
        "AmazonAthena",
        "GetQueryResults",
        &json!({ "QueryExecutionId": id, "MaxResults": 100 }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetQueryResults must answer 200, got {status} with {body}"
    );
    body["ResultSet"]["Rows"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected a result set, got {body}"))
        .iter()
        .skip(1)
        .map(|row| {
            row["Data"]
                .as_array()
                .unwrap_or_else(|| panic!("case {case:?}: expected a row of data, got {row}"))
                .iter()
                .map(|datum| datum["VarCharValue"].as_str().map(str::to_string))
                .collect()
        })
        .collect()
}

/// Run the DML statement `sql`, assert it SUCCEEDED and answer its data rows.
async fn rows_of(router: &MultiServiceRouter, case: &str, sql: &str) -> Rows {
    let id = start(router, case, sql).await;
    let status = settled_status(router, case, &id).await;
    assert_eq!(
        status["State"].as_str(),
        Some(QUERY_STATE_SUCCEEDED),
        "case {case:?}: the query {sql} must succeed, got {status}"
    );
    result_rows(router, case, &id).await
}

/// Run the DDL statement `sql`, assert it SUCCEEDED and answer the rows it reported — a
/// statement the DDL engine answers carries no label row.
async fn ddl_rows_of(router: &MultiServiceRouter, case: &str, sql: &str) -> Rows {
    let id = start(router, case, sql).await;
    let status = settled_status(router, case, &id).await;
    assert_eq!(
        status["State"].as_str(),
        Some(QUERY_STATE_SUCCEEDED),
        "case {case:?}: the statement {sql} must succeed, got {status}"
    );
    let (status, body) = call(
        router,
        "athena",
        "AmazonAthena",
        "GetQueryResults",
        &json!({ "QueryExecutionId": id, "MaxResults": 100 }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetQueryResults must answer 200, got {status} with {body}"
    );
    body["ResultSet"]["Rows"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected a result set, got {body}"))
        .iter()
        .map(|row| {
            row["Data"]
                .as_array()
                .unwrap_or_else(|| panic!("case {case:?}: expected a row of data, got {row}"))
                .iter()
                .map(|datum| datum["VarCharValue"].as_str().map(str::to_string))
                .collect()
        })
        .collect()
}

/// The stored Glue table `DATABASE`.`table` as `GetTable` reports it, or `None` when the
/// catalog holds none.
async fn glue_table(router: &MultiServiceRouter, table: &str) -> Option<Value> {
    let (status, answer) = glue(
        router,
        "GetTable",
        &json!({ "DatabaseName": DATABASE, "Name": table }),
    )
    .await;
    (status == 200).then(|| answer["Table"].clone())
}

/// One row of the declaration table: the type one column is declared with, and whether Hive's
/// DDL grammar declares a column with that text.
struct DeclarationCase {
    /// What this row is about.
    case: &'static str,
    /// The table the statement defines, which is also its own directory under the bucket.
    table: &'static str,
    /// The column list the statement declares, as it writes it.
    columns: &'static str,
    /// The type text the catalog must then hold for the LAST column of that list, or `None`
    /// where the statement registers nothing at all.
    recorded: Option<&'static str>,
}

/// A Hive DDL statement declares a column's type in HIVE's own type names: a declaration
/// written in that vocabulary registers the table with the type text it wrote, and one naming
/// the SQL-only spelling of a type is refused as a parse of the statement — FAILED, in the
/// user category, with the DDL engine's own diagnostic, and no catalog entry at all.
///
/// The rows differ along the type declared (the two approximate widths, the exact-integer and
/// character types, a parameterised type, a collection type, the SQL-only spellings and a
/// collection whose ELEMENT is written in that vocabulary), and whether the declaration sits
/// among the table's columns or among its partition keys.
#[tokio::test]
async fn a_hive_ddl_column_is_declared_in_hives_own_type_names() {
    let router = emulator();
    given_bucket_and_database(&router, "the declaration vocabulary").await;

    let cases: Vec<DeclarationCase> = vec![
        DeclarationCase {
            case: "the DDL name of the single-precision type",
            table: "single_precision",
            columns: "(v FLOAT)",
            recorded: Some("float"),
        },
        DeclarationCase {
            case: "the 64-bit approximate type",
            table: "double_precision",
            columns: "(v DOUBLE)",
            recorded: Some("double"),
        },
        DeclarationCase {
            case: "the DDL name of the 32-bit integer type beside a character column",
            table: "whole_numbers",
            columns: "(id INT, label STRING)",
            recorded: Some("string"),
        },
        DeclarationCase {
            case: "a parameterised fixed-point type",
            table: "exact_numbers",
            columns: "(price DECIMAL(10,2))",
            recorded: Some("decimal(10,2)"),
        },
        DeclarationCase {
            case: "a collection type",
            table: "collections",
            columns: "(tags ARRAY<STRING>)",
            recorded: Some("array<string>"),
        },
        DeclarationCase {
            case: "the SQL-only spelling of the single-precision type",
            table: "sql_only_real",
            columns: "(v REAL)",
            recorded: None,
        },
        DeclarationCase {
            case: "the SQL-only spelling of the binary type",
            table: "sql_only_varbinary",
            columns: "(payload VARBINARY)",
            recorded: None,
        },
        DeclarationCase {
            case: "a collection whose element is the SQL-only spelling",
            table: "sql_only_element",
            columns: "(rates ARRAY<REAL>)",
            recorded: None,
        },
        DeclarationCase {
            case: "a partition key declared with the SQL-only spelling",
            table: "sql_only_key",
            columns: "(id INT) PARTITIONED BY (rate REAL)",
            recorded: None,
        },
    ];

    // Every statement is started before any of them is waited on, so the suite waits once for
    // the span a completion is owed rather than once per row.
    let mut started: Vec<(&DeclarationCase, String)> = Vec::new();
    for case in &cases {
        let sql = format!(
            "CREATE EXTERNAL TABLE {} {} LOCATION 's3://{BUCKET}/{}/'",
            case.table, case.columns, case.table
        );
        started.push((case, start(&router, case.case, &sql).await));
    }

    for (case, id) in started {
        let status = settled_status(&router, case.case, &id).await;
        let state = status["State"].as_str();
        let held = glue_table(&router, case.table).await;
        let Some(recorded) = case.recorded else {
            assert_eq!(
                state,
                Some(QUERY_STATE_FAILED),
                "case {:?}: a declaration outside the DDL vocabulary registers nothing, got \
                 {status}",
                case.case
            );
            assert_eq!(
                status["AthenaError"]["ErrorCategory"].as_i64(),
                Some(i64::from(ERROR_CATEGORY_USER)),
                "case {:?}: the caller's declaration is the cause, got {status}",
                case.case
            );
            assert_eq!(
                status["AthenaError"]["ErrorType"].as_i64(),
                Some(i64::from(ERROR_TYPE_CATALOG_LAYER)),
                "case {:?}: the DDL engine is the layer that refused it, got {status}",
                case.case
            );
            let message = status["AthenaError"]["ErrorMessage"]
                .as_str()
                .unwrap_or_default();
            assert!(
                message.starts_with("FAILED: ParseException")
                    && message.ends_with("in column type"),
                "case {:?}: expected the DDL parser's own diagnostic, got {message:?}",
                case.case
            );
            assert!(
                held.is_none(),
                "case {:?}: the refused statement must leave no table, got {held:?}",
                case.case
            );
            continue;
        };
        assert_eq!(
            state,
            Some(QUERY_STATE_SUCCEEDED),
            "case {:?}: a declaration of the DDL's own vocabulary registers the table, got \
             {status}",
            case.case
        );
        let held = held.unwrap_or_else(|| {
            panic!(
                "case {:?}: the catalog must hold {DATABASE}.{} after the DDL",
                case.case, case.table
            )
        });
        let declared: Vec<String> = held["StorageDescriptor"]["Columns"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .chain(
                held["PartitionKeys"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default()
                    .iter(),
            )
            .map(|column| column["Type"].as_str().unwrap_or_default().to_string())
            .collect();
        assert_eq!(
            declared.last().map(String::as_str),
            Some(recorded),
            "case {:?}: expected the declared type {recorded:?} on the entry, got {declared:?}",
            case.case
        );
    }
}

/// The table the partition suite drops partitions of.
const EVENTS: &str = "events";

/// The partition index the catalog holds for that table, whose records a drop of a partition
/// leaves exactly as they are.
const EVENTS_INDEX: &str = "by_day";

/// `ALTER TABLE … DROP PARTITION` removes the partitions it states: the catalog's own reads no
/// longer report them, a read of the table no longer scans their objects, and everything else
/// about the table — its other partitions, its partition indexes and the objects at the dropped
/// partition's location — is left as it was. A spec the table holds no partition for is nothing
/// to remove, so the statement succeeds and changes nothing.
#[tokio::test]
async fn dropping_a_partition_removes_it_from_the_catalog_and_from_every_read() {
    let case = "a dropped partition";
    let router = emulator();
    given_bucket_and_database(&router, case).await;
    performed(
        &router,
        case,
        &format!(
            "CREATE EXTERNAL TABLE {EVENTS} (id int, label string) \
             PARTITIONED BY (dt string) \
             ROW FORMAT DELIMITED FIELDS TERMINATED BY ',' \
             LOCATION 's3://{BUCKET}/{EVENTS}/'"
        ),
    )
    .await;
    for (day, id) in [("2023-01-05", 1), ("2023-01-06", 2)] {
        s3_put(
            &router,
            case,
            &format!("/{BUCKET}/{EVENTS}/dt={day}/part-0.csv"),
            &format!("{id},event-{id}\n"),
        )
        .await;
        performed(
            &router,
            case,
            &format!("ALTER TABLE {EVENTS} ADD PARTITION (dt='{day}')"),
        )
        .await;
    }
    // An index over the partition key, which is a record OF the table rather than of any one
    // partition.
    glue_ok(
        &router,
        case,
        "CreatePartitionIndex",
        &json!({
            "DatabaseName": DATABASE,
            "TableName": EVENTS,
            "PartitionIndex": { "IndexName": EVENTS_INDEX, "Keys": ["dt"] },
        }),
    )
    .await;

    let before = rows_of(
        &router,
        "both partitions read",
        &format!("SELECT id, dt FROM {EVENTS} ORDER BY id"),
    )
    .await;
    assert_eq!(
        before,
        vec![
            vec![Some("1".to_string()), Some("2023-01-05".to_string())],
            vec![Some("2".to_string()), Some("2023-01-06".to_string())],
        ],
        "case {case:?}: both partitions must be readable before the drop, got {before:?}"
    );
    let indexed_before = glue_ok(
        &router,
        case,
        "GetPartitionIndexes",
        &json!({ "DatabaseName": DATABASE, "TableName": EVENTS }),
    )
    .await;

    performed(
        &router,
        case,
        &format!("ALTER TABLE {EVENTS} DROP PARTITION (dt='2023-01-05')"),
    )
    .await;

    // The catalog's own reads no longer report the partition.
    let reported = ddl_rows_of(
        &router,
        "the partitions after the drop",
        &format!("SHOW PARTITIONS {EVENTS}"),
    )
    .await;
    let specs: Vec<Option<String>> = reported.into_iter().flatten().collect();
    assert_eq!(
        specs,
        vec![Some("dt=2023-01-06".to_string())],
        "case {case:?}: expected only the partition that was kept, got {specs:?}"
    );
    let held = glue_ok(
        &router,
        case,
        "GetPartitions",
        &json!({ "DatabaseName": DATABASE, "TableName": EVENTS }),
    )
    .await;
    let values: Vec<Value> = held["Partitions"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|partition| partition["Values"].clone())
        .collect();
    assert_eq!(
        values,
        vec![json!(["2023-01-06"])],
        "case {case:?}: the catalog must hold only the kept partition, got {held}"
    );
    let (status, missing) = glue(
        &router,
        "GetPartition",
        &json!({
            "DatabaseName": DATABASE,
            "TableName": EVENTS,
            "PartitionValues": ["2023-01-05"],
        }),
    )
    .await;
    assert_eq!(
        status, 400,
        "case {case:?}: the dropped partition must be gone from the catalog, got {status} with \
         {missing}"
    );

    // And a read of the table no longer scans the dropped partition's object, which is still
    // there.
    let after = rows_of(
        &router,
        "the rows after the drop",
        &format!("SELECT id, dt FROM {EVENTS} ORDER BY id"),
    )
    .await;
    assert_eq!(
        after,
        vec![vec![Some("2".to_string()), Some("2023-01-06".to_string())]],
        "case {case:?}: only the kept partition's rows may be read, got {after:?}"
    );

    // The partition INDEX is a record of the table and is untouched by the drop.
    let indexed_after = glue_ok(
        &router,
        case,
        "GetPartitionIndexes",
        &json!({ "DatabaseName": DATABASE, "TableName": EVENTS }),
    )
    .await;
    let names = |answer: &Value| -> Vec<String> {
        answer["PartitionIndexDescriptorList"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|index| index["IndexName"].as_str().unwrap_or_default().to_string())
            .collect()
    };
    assert_eq!(
        names(&indexed_after),
        names(&indexed_before),
        "case {case:?}: the drop must leave the table's indexes, got {indexed_after}"
    );
    assert_eq!(
        names(&indexed_after),
        vec![EVENTS_INDEX.to_string()],
        "case {case:?}: the index the catalog holds must still be reported, got \
         {indexed_after}"
    );

    // A spec the table holds no partition for is nothing to remove, so the statement succeeds
    // and leaves the partitions the table does hold as they are — with the tolerating clause
    // written and without it.
    for (row, sql) in [
        (
            "a drop of a partition that is not there",
            format!("ALTER TABLE {EVENTS} DROP PARTITION (dt='2023-01-05')"),
        ),
        (
            "a tolerated drop of a partition that is not there",
            format!("ALTER TABLE {EVENTS} DROP IF EXISTS PARTITION (dt='2023-01-05')"),
        ),
    ] {
        performed(&router, row, &sql).await;
        let kept = ddl_rows_of(
            &router,
            row,
            &format!("SHOW PARTITIONS {EVENTS}"),
        )
        .await;
        let kept: Vec<Option<String>> = kept.into_iter().flatten().collect();
        assert_eq!(
            kept,
            vec![Some("dt=2023-01-06".to_string())],
            "case {row:?}: a drop of a partition that is not there must change nothing, got \
             {kept:?}"
        );
    }
}

/// One row of the precision table: a value one record of the object carries, and whether a
/// column of each width still equals the literal it was written as.
struct PrecisionCase {
    /// What this row is about.
    case: &'static str,
    /// The key the record carries, which addresses it.
    key: i64,
    /// The value, as the object writes it — which is also the literal it is compared with.
    value: &'static str,
    /// Whether a column declared at the SINGLE-PRECISION type still equals that literal: a
    /// value with no exact 32-bit representation does not.
    single_precision_equals: bool,
}

/// A column's declared WIDTH is what a value read under it is held at: under the 64-bit type
/// every value keeps the digits the object wrote, and under the single-precision type it is
/// the nearest 32-bit value — so a decimal fraction with no exact 32-bit representation no
/// longer equals the literal it was written as, while one that has an exact representation
/// does.
///
/// The rows differ along the value: fractions a 32-bit number cannot hold exactly, fractions it
/// can (the negative powers of two and their sums), and a whole number.
#[tokio::test]
async fn a_single_precision_column_holds_the_nearest_32_bit_value() {
    let case = "the two approximate widths";
    let router = emulator();
    given_bucket_and_database(&router, case).await;

    let cases: Vec<PrecisionCase> = vec![
        PrecisionCase {
            case: "a tenth, which no binary fraction holds exactly",
            key: 1,
            value: "0.1",
            single_precision_equals: false,
        },
        PrecisionCase {
            case: "a half, which both widths hold exactly",
            key: 2,
            value: "0.5",
            single_precision_equals: true,
        },
        PrecisionCase {
            case: "a sum of negative powers of two",
            key: 3,
            value: "2.75",
            single_precision_equals: true,
        },
        PrecisionCase {
            case: "another fraction no binary fraction holds exactly",
            key: 4,
            value: "1.1",
            single_precision_equals: false,
        },
        PrecisionCase {
            case: "a whole number both widths hold exactly",
            key: 5,
            value: "3",
            single_precision_equals: true,
        },
    ];

    // ONE object, read through two tables: the same bytes under a 64-bit declaration and under
    // a single-precision one.
    let record: String = cases
        .iter()
        .map(|row| format!("{},{}\n", row.key, row.value))
        .collect();
    s3_put(&router, case, &format!("/{BUCKET}/widths/rows.csv"), &record).await;
    for (table, declared) in [("wide_values", "double"), ("narrow_values", "float")] {
        performed(
            &router,
            case,
            &format!(
                "CREATE EXTERNAL TABLE {table} (k int, v {declared}) \
                 ROW FORMAT DELIMITED FIELDS TERMINATED BY ',' \
                 LOCATION 's3://{BUCKET}/widths/'"
            ),
        )
        .await;
    }

    for row in &cases {
        // Each width is read through its own statement, so what the result reports is the
        // comparison itself: the projection of a truth value, which is reported as one.
        let mut answered: Vec<Option<String>> = Vec::new();
        for table in ["wide_values", "narrow_values"] {
            let sql = format!(
                "SELECT v = {} FROM {table} WHERE k = {}",
                row.value, row.key
            );
            let rows = rows_of(&router, row.case, &sql).await;
            answered.push(rows.first().and_then(|first| first.first().cloned()).flatten());
        }
        let expected = vec![
            Some("true".to_string()),
            Some(row.single_precision_equals.to_string()),
        ];
        assert_eq!(
            answered, expected,
            "case {:?}: expected the 64-bit column to equal {} and the single-precision one \
             {}, got {answered:?}",
            row.case, row.value, row.single_precision_equals
        );
    }
}

/// The table whose stored definition the metadata suite leaves without a column list.
const ZONES: &str = "zones";

/// A catalog entry that declares NO COLUMN describes nothing a statement can read: a read of it
/// fails in Athena's MALFORMED-METADATA class — the user category and the error type published
/// for a metadata defect — rather than in the generic user-error class.
#[tokio::test]
async fn a_read_of_an_entry_without_columns_fails_as_malformed_metadata() {
    let case = "an entry whose storage descriptor was dropped";
    let router = emulator();
    given_bucket_and_database(&router, case).await;
    performed(
        &router,
        case,
        &format!(
            "CREATE EXTERNAL TABLE {ZONES} (id int, name string) \
             ROW FORMAT DELIMITED FIELDS TERMINATED BY ',' \
             LOCATION 's3://{BUCKET}/{ZONES}/'"
        ),
    )
    .await;
    s3_put(
        &router,
        case,
        &format!("/{BUCKET}/{ZONES}/rows.csv"),
        "1,north\n",
    )
    .await;
    // The entry a client writes through the catalog's own update: a definition carrying only a
    // name and properties, which leaves the table with no storage descriptor and so no columns.
    glue_ok(
        &router,
        case,
        "UpdateTable",
        &json!({
            "DatabaseName": DATABASE,
            "TableInput": { "Name": ZONES, "Parameters": { "classification": "csv" } },
        }),
    )
    .await;

    // The rows differ along how the statement names what it reads: every column of the table,
    // and one column by name.
    for (row, sql) in [
        ("every column", format!("SELECT * FROM {ZONES}")),
        ("one column by name", format!("SELECT id FROM {ZONES}")),
    ] {
        let status = ran(&router, row, &sql).await;
        assert_eq!(
            status["State"].as_str(),
            Some(QUERY_STATE_FAILED),
            "case {row:?}: a read of an entry without columns must fail, got {status}"
        );
        assert_eq!(
            status["AthenaError"]["ErrorCategory"].as_i64(),
            Some(i64::from(ERROR_CATEGORY_USER)),
            "case {row:?}: the caller's catalog entry is the cause, got {status}"
        );
        assert_eq!(
            status["AthenaError"]["ErrorType"].as_i64(),
            Some(i64::from(ERROR_TYPE_MALFORMED_METADATA)),
            "case {row:?}: expected the malformed-metadata class, got {status}"
        );
        assert_eq!(
            status["AthenaError"]["ErrorMessage"].as_str(),
            Some(
                format!("Table '{DATABASE}.{ZONES}' has no columns, so nothing can be read from it")
                    .as_str()
            ),
            "case {row:?}: unexpected message in {status}"
        );
    }
}
