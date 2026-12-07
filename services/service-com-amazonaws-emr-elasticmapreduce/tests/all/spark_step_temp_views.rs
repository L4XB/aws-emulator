// SPDX-License-Identifier: CC0-1.0

//! A submitted Spark application NAMES a dataset for SQL, end to end over the wire.
//!
//! THE RULE every row below asserts: a dataset a program registers as a temporary view is a
//! relation of the SESSION it registered it in — so a statement that session runs resolves that
//! name to the registered dataset's own rows, ahead of any table the metastore holds under the
//! same name, until the view is dropped; a registration under a name the session already holds a
//! view under replaces it, while one that may not replace one is refused; and a view registered
//! as GLOBAL belongs to the application and is addressed in the database such views are tied to.
//! A name no view answers for and no metastore table holds fails the statement in the driver with
//! Spark's own analysis failure, which fails the step carrying that error.
//!
//! The rows differ along what the rule generalises over: where the registered dataset came from
//! (values the program named, a span of numbers it computed over, a partitioned dataset read back
//! out of Amazon S3), what the statement does with the view (a grouped aggregate, a filter on one
//! of its columns, a join with a metastore table, a whole read through `table`), the scope the
//! view was registered in (the session's own, the application's global), the casing the statement
//! spells the name with, whether the name is also a table of the metastore, and whether the view
//! is still registered at all.
//!
//! Every row drives the real HTTP path through one emulator carrying Amazon EMR, the Glue Data
//! Catalog and Amazon S3 over one engine: the catalog is written through
//! `CreateDatabase`/`CreateTable`, the table's data and each application through Amazon S3's own
//! `PutObject`, each answer read back through `GetObject`, and a step only ever read through
//! `DescribeStep`. Nothing reaches into any service's state struct.

use serde_json::{json, Value};
use service_com_amazonaws_emr_elasticmapreduce::state::APPLICATION_FAILED_REASON;

use crate::glue_metastore_steps::Pairing;
use crate::job_flow_lifecycle::at;
use crate::spark_step_application::s3;

/// The Glue database and table a row that mixes the session's own relations with the
/// metastore's resolves in.
const DATABASE: &str = "temp_view_db";
const TABLE: &str = "takings";

/// The bucket the table's data, the applications and their answers live in.
const BUCKET: &str = "spark-temp-views";

/// The prefix the table's location names, and the object its rows live in.
const DATA_PREFIX: &str = "takings";
const DATA_OBJECT: &str = "takings/rows.csv";

/// The rows that object holds: the table declares `id bigint, region string`, and the object is
/// comma-separated data, which is what the table's `classification` records.
const DATA_ROWS: &str = "1,west\n2,east\n3,west\n";

/// What a row expects its step to end as.
enum Ends {
    /// The application ran to its end: the step completed, and this is the answer it wrote.
    Completed(String),
    /// The run was refused: the step failed with this reason, and its message carries every one
    /// of these fragments.
    Failed(&'static str, Vec<String>),
}

/// One row: the body its application runs, and the end its step must reach.
struct Case {
    label: &'static str,
    /// Python that binds `frame` to the dataset the row's own work answered.
    body: String,
    ends: Ends,
}

/// The application a row submits: it runs the row's own body and writes the dataset that body
/// bound, row per line and value per comma, through the Hadoop filesystem — so what the answer
/// holds is what the engine really computed, read back as a stored object.
fn application(body: &str) -> String {
    format!(
        r#"
import sys
from pyspark.sql import SparkSession

spark = SparkSession.builder.appName("temporary views").enableHiveSupport().getOrCreate()
{body}
lines = []
for row in frame.collect():
    lines.append(",".join("" if value is None else str(value) for value in row))
text = "\n".join(lines)
path = spark._jvm.org.apache.hadoop.fs.Path(sys.argv[1])
out = path.getFileSystem(spark._jsc.hadoopConfiguration()).create(path, True)
out.write(bytearray(text.encode("utf-8")))
out.close()
spark.stop()
"#
    )
}

/// What this suite's OWN arithmetic says the grouped aggregate over `spark.range(1, 7)` laid out
/// by `id % 3` comes to: one line per part, the rows it holds and the sum of their ids.
fn expected_groups() -> String {
    let mut lines: Vec<String> = Vec::new();
    for part in 0..3u64 {
        let held: Vec<u64> = (1..7u64).filter(|id| id % 3 == part).collect();
        lines.push(format!(
            "p{part},{},{}",
            held.len(),
            held.iter().sum::<u64>()
        ));
    }
    lines.join("\n")
}

fn cases() -> Vec<Case> {
    vec![
        Case {
            label: "a grouped aggregate over a view registered from a computed dataset",
            body: "spark.range(1, 7).selectExpr(\"id as id\", \"concat('p', cast(id % 3 as \
                   string)) as part\").createOrReplaceTempView(\"rows\")\n\
                   frame = spark.sql(\"select part, count(1) as n, sum(id) as s from rows \
                   group by part order by part\")"
                .to_string(),
            ends: Ends::Completed(expected_groups()),
        },
        Case {
            label: "a filter on a partition column of a view read back out of the object store",
            body: format!(
                "spark.createDataFrame([(1, \"p1\"), (2, \"p2\"), (3, \"p1\")], \"id bigint, \
                 part string\").write.mode(\"overwrite\").partitionBy(\"part\")\
                 .parquet(\"s3://{BUCKET}/datasets/pruned\")\n\
                 root = spark.read.parquet(\"s3://{BUCKET}/datasets/pruned\")\n\
                 root.createOrReplaceTempView(\"rows\")\n\
                 frame = spark.sql(\"select count(1) as n, sum(id) as s from rows where part = \
                 'p1'\")"
            ),
            // The two rows laid under `part=p1` hold the ids 1 and 3.
            ends: Ends::Completed("2,4".to_string()),
        },
        Case {
            label: "a view replaced under the name it was registered under",
            body: "spark.createDataFrame([(1,)], \"id bigint\")\
                   .createOrReplaceTempView(\"rows\")\n\
                   spark.createDataFrame([(5,), (7,)], \"id bigint\")\
                   .createOrReplaceTempView(\"rows\")\n\
                   frame = spark.sql(\"select count(1) as n, sum(id) as s from rows\")"
                .to_string(),
            ends: Ends::Completed("2,12".to_string()),
        },
        Case {
            label: "a view shadowing the metastore table of the same name",
            body: format!(
                "spark.catalog.setCurrentDatabase(\"{DATABASE}\")\n\
                 spark.createDataFrame([(10,), (20,), (30,), (40,)], \"id bigint\")\
                 .createOrReplaceTempView(\"{TABLE}\")\n\
                 frame = spark.sql(\"select count(1) as n, sum(id) as s from {TABLE}\")"
            ),
            // The catalog's own table under that name holds three rows whose ids are 1, 2 and 3.
            ends: Ends::Completed("4,100".to_string()),
        },
        Case {
            label: "a view joined with a table of the metastore",
            body: format!(
                "spark.createDataFrame([(\"west\", \"W\"), (\"east\", \"E\")], \"region \
                 string, code string\").createOrReplaceTempView(\"codes\")\n\
                 frame = spark.sql(\"select c.code as code, count(1) as n from \
                 {DATABASE}.{TABLE} t join codes c on t.region = c.region group by c.code \
                 order by code\")"
            ),
            // One eastern row and two western ones, by the codes the view holds for them.
            ends: Ends::Completed("E,1\nW,2".to_string()),
        },
        Case {
            label: "a global view, addressed in the database such views are tied to",
            body: "spark.createDataFrame([(2,), (3,)], \"id bigint\")\
                   .createOrReplaceGlobalTempView(\"shared\")\n\
                   frame = spark.sql(\"select sum(id) as s from global_temp.shared\")"
                .to_string(),
            ends: Ends::Completed("5".to_string()),
        },
        Case {
            label: "the whole view read by name through table, spelled in another casing",
            body: "spark.createDataFrame([(6,), (4,)], \"id bigint\")\
                   .createOrReplaceTempView(\"rows\")\n\
                   frame = spark.table(\"ROWS\").orderBy(\"id\")"
                .to_string(),
            ends: Ends::Completed("4\n6".to_string()),
        },
        Case {
            label: "what dropping a view answers about the view it dropped",
            body: "absent = spark.catalog.dropTempView(\"never_registered\")\n\
                   spark.createDataFrame([(1,)], \"id bigint\")\
                   .createOrReplaceTempView(\"held\")\n\
                   dropped = spark.catalog.dropTempView(\"held\")\n\
                   frame = spark.createDataFrame([(str(absent), str(dropped))], \"absent \
                   string, dropped string\")"
                .to_string(),
            ends: Ends::Completed("False,True".to_string()),
        },
        Case {
            label: "a statement over a name whose view the session dropped",
            body: "spark.createDataFrame([(1,)], \"id bigint\")\
                   .createOrReplaceTempView(\"gone\")\n\
                   spark.catalog.dropTempView(\"gone\")\n\
                   frame = spark.sql(\"select count(1) as n from gone\")"
                .to_string(),
            ends: Ends::Failed(
                APPLICATION_FAILED_REASON,
                vec![
                    "AnalysisException".to_string(),
                    "Table or view not found".to_string(),
                    "gone".to_string(),
                ],
            ),
        },
        Case {
            label: "a registration that may not replace the view already held under its name",
            body: "spark.createDataFrame([(1,)], \"id bigint\")\
                   .createOrReplaceTempView(\"taken\")\n\
                   spark.createDataFrame([(2,)], \"id bigint\").createTempView(\"taken\")\n\
                   frame = spark.sql(\"select count(1) as n from taken\")"
                .to_string(),
            ends: Ends::Failed(
                APPLICATION_FAILED_REASON,
                vec![
                    "AnalysisException".to_string(),
                    "Cannot create the temporary view taken because it already exists."
                        .to_string(),
                ],
            ),
        },
    ]
}

/// The key one row's application is stored under.
fn application_key(ordinal: usize) -> String {
    format!("applications/view-{ordinal}.py")
}

/// The key one row's answer is written to.
fn answer_key(ordinal: usize) -> String {
    format!("answers/view-{ordinal}.csv")
}

/// Every row: the name a session registered a dataset under is the relation its statements
/// resolve, and the step ends in what that run answered.
#[tokio::test]
async fn a_registered_dataset_is_the_relation_its_sessions_statements_resolve() {
    let pairing = Pairing::new();
    let cases = cases();

    // The bucket, the metastore table's own data and one application per row.
    for (case, uri, body) in [
        ("CreateBucket", format!("/{BUCKET}"), String::new()),
        (
            "PutObject",
            format!("/{BUCKET}/{DATA_OBJECT}"),
            DATA_ROWS.to_string(),
        ),
    ] {
        let (status, answered) = s3(pairing.router(), "PUT", &uri, body.as_bytes()).await;
        assert!(
            (200..300).contains(&status),
            "case {case:?}: must succeed, got {status} {}",
            String::from_utf8_lossy(&answered)
        );
    }
    for (ordinal, case) in cases.iter().enumerate() {
        let source = application(&case.body);
        let (status, answered) = s3(
            pairing.router(),
            "PUT",
            &format!("/{BUCKET}/{}", application_key(ordinal)),
            source.as_bytes(),
        )
        .await;
        assert!(
            (200..300).contains(&status),
            "case {:?}: the application must be stored, got {status} {}",
            case.label,
            String::from_utf8_lossy(&answered)
        );
    }

    // The catalog the sessions resolve a metastore name in: one database with one table over
    // the location the data was just put at.
    pairing
        .glue(
            "CreateDatabase",
            json!({ "DatabaseInput": { "Name": DATABASE } }),
        )
        .await;
    pairing
        .glue(
            "CreateTable",
            json!({
                "DatabaseName": DATABASE,
                "TableInput": {
                    "Name": TABLE,
                    "Parameters": { "classification": "csv" },
                    "StorageDescriptor": {
                        "Location": format!("s3://{BUCKET}/{DATA_PREFIX}/"),
                        "Columns": [
                            { "Name": "id", "Type": "bigint" },
                            { "Name": "region", "Type": "string" },
                        ],
                    },
                },
            }),
        )
        .await;

    // One Glue-metastore cluster, with every row's step submitted at once so the suite waits
    // through one cluster bring-up rather than one per row.
    let cluster_id = pairing
        .glue_metastore_cluster("temporary views", cases.len() as i32)
        .await;
    let steps: Vec<Value> = cases
        .iter()
        .enumerate()
        .map(|(ordinal, case)| {
            json!({
                "Name": case.label,
                "ActionOnFailure": "CONTINUE",
                "HadoopJarStep": {
                    "Jar": "command-runner.jar",
                    "Args": [
                        "spark-submit",
                        "--deploy-mode",
                        "client",
                        format!("s3://{BUCKET}/{}", application_key(ordinal)),
                        format!("s3://{BUCKET}/{}", answer_key(ordinal)),
                    ],
                },
            })
        })
        .collect();
    let step_ids = pairing.add_steps(&cluster_id, steps).await;

    for (ordinal, case) in cases.iter().enumerate() {
        let step = pairing
            .await_terminal_step(case.label, &cluster_id, &step_ids[ordinal])
            .await;
        let state = at(&step, &["Status", "State"])
            .as_str()
            .unwrap_or_default()
            .to_string();
        let failure = at(&step, &["Status", "FailureDetails"]).clone();
        match &case.ends {
            Ends::Completed(expected) => {
                assert_eq!(
                    state, "COMPLETED",
                    "case {:?}: expected COMPLETED, got {state:?} with {failure}",
                    case.label
                );
                let (status, answered) = s3(
                    pairing.router(),
                    "GET",
                    &format!("/{BUCKET}/{}", answer_key(ordinal)),
                    &[],
                )
                .await;
                assert!(
                    (200..300).contains(&status),
                    "case {:?}: the answer the application wrote must be stored, got {status}",
                    case.label
                );
                let written = String::from_utf8_lossy(&answered).to_string();
                assert_eq!(
                    &written, expected,
                    "case {:?}: expected the answer {expected:?}, got {written:?}",
                    case.label
                );
            }
            Ends::Failed(reason, fragments) => {
                assert_eq!(
                    state, "FAILED",
                    "case {:?}: expected FAILED, got {state:?} with {failure}",
                    case.label
                );
                let answered_reason = failure["Reason"].as_str().unwrap_or_default().to_string();
                assert_eq!(
                    &answered_reason, reason,
                    "case {:?}: expected the reason {reason:?}, got {answered_reason:?}",
                    case.label
                );
                let message = failure["Message"].as_str().unwrap_or_default().to_string();
                for fragment in fragments {
                    assert!(
                        message.contains(fragment.as_str()),
                        "case {:?}: expected the message to carry {fragment:?}, got {message:?}",
                        case.label
                    );
                }
            }
        }
    }
}
