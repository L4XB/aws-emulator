// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the DATA QUALITY transform a Glue ETL job evaluates a ruleset with:
//! `from awsgluedq.transforms import EvaluateDataQuality`.
//!
//! The rules under test:
//!
//! * A Glue Spark job's environment ships the data quality transform, so a script that imports
//!   it runs, and what the transform answers is COMPUTED over the records the frame really
//!   holds: one record per rule of the ruleset, carrying the rule as its author wrote it, the
//!   outcome the records give it and the metric the check measured.
//! * `enableDataQualityResultsPublishing` decides whether that result reaches the data quality
//!   result store: a run that turns it OFF withholds the result — the store holds nothing for
//!   it — while the run itself SUCCEEDS and the script still has the outcome as its frame.
//!
//! The rows are a TABLE over what the rules generalise over: the rule types the ruleset
//! states, how many rules it holds, and whether the records satisfy them — the same data under
//! different rules gives different outcomes, which is what a computed answer means.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, the script and the
//! data it reads are staged through Amazon S3's own `PutObject`, and the due instant a run's
//! terminal state falls at is moved THROUGH THE STORE rather than slept for, with every run
//! read back until it has come to rest ([`crate::job_runs::run_at_rest`]) — so no outcome here
//! depends on how fast the host runs.

use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::state::JOB_RUN_STATE_SUCCEEDED;

use crate::job_script_execution::{
    create_bucket, emulator_with_s3, object_body, run_to_rest, stage_script, BUCKET, ROLE_ARN,
    SCRIPTS,
};
use crate::wire::ok;

/// The `GlueVersion` every job here runs under.
const GLUE_VERSION: &str = "4.0";

/// The source every row evaluates its ruleset over: three records, one of which carries no
/// city at all — a JSON record is self-describing, so a record that names no field holds no
/// value for it.
const SOURCE: &str = "{\"id\": 1, \"city\": \"Berlin\", \"amount\": 10}\n\
                     {\"id\": 2, \"amount\": 20}\n\
                     {\"id\": 3, \"city\": \"Oslo\", \"amount\": 30}\n";

/// The script every row runs: it reads the source, evaluates the ruleset its arguments name
/// with results publishing TURNED OFF, and writes what the transform answered to an object the
/// test reads back.
const EVALUATES_A_RULESET: &str = r#"
import json
import sys

import boto3
from awsglue.context import GlueContext
from awsglue.job import Job
from awsglue.utils import getResolvedOptions
from awsgluedq.transforms import EvaluateDataQuality
from pyspark.context import SparkContext

args = getResolvedOptions(
    sys.argv,
    ["JOB_NAME", "SOURCE_PATH", "RULESET", "BUCKET", "OUTPUT", "CONTEXT", "PUBLISH"],
)
glue_context = GlueContext(SparkContext.getOrCreate())
job = Job(glue_context)
job.init(args["JOB_NAME"], args)
frame = glue_context.create_dynamic_frame.from_options(
    connection_type="s3",
    connection_options={"paths": [args["SOURCE_PATH"]]},
    format="json",
)
outcomes = EvaluateDataQuality.apply(
    frame=frame,
    ruleset=args["RULESET"],
    publishing_options={
        "dataQualityEvaluationContext": args["CONTEXT"],
        "enableDataQualityResultsPublishing": args["PUBLISH"] == "true",
    },
)
report = {
    "columns": [name for name, declared in outcomes._columns],
    "results": [
        {
            "Rule": record["Rule"],
            "Outcome": record["Outcome"],
            "FailureReason": record["FailureReason"],
            "EvaluatedMetrics": record["EvaluatedMetrics"],
        }
        for record in outcomes.records
    ],
}
boto3.client("s3").put_object(
    Bucket=args["BUCKET"],
    Key=args["OUTPUT"],
    Body=json.dumps(report, sort_keys=True).encode("utf-8"),
)
job.commit()
"#;

/// One row of the ruleset table: the ruleset a run evaluates, and the outcome each of its rules
/// must be given over [`SOURCE`].
struct Ruleset {
    /// What every assertion of the row reports, and the path segment its objects live under.
    case: &'static str,
    /// The DQDL the run evaluates.
    ruleset: &'static str,
    /// `(the rule as written, the outcome it must be given)`, in the order the ruleset states
    /// them.
    outcomes: Vec<(&'static str, &'static str)>,
    /// A metric the result must report, as `(the rule's position, the metric's name, its
    /// value)` — the measurement the check made over the records.
    metrics: Vec<(usize, &'static str, f64)>,
}

/// The ruleset rows: the rule types this evaluation decides, over records that satisfy some of
/// them and not others.
fn rulesets() -> Vec<Ruleset> {
    vec![
        Ruleset {
            case: "a row count the records satisfy",
            ruleset: "Rules = [ RowCount > 0 ]",
            outcomes: vec![("RowCount > 0", "Passed")],
            metrics: vec![(0, "Dataset.*.RowCount", 3.0)],
        },
        Ruleset {
            case: "a row count the records do not satisfy",
            ruleset: "Rules = [ RowCount > 10 ]",
            outcomes: vec![("RowCount > 10", "Failed")],
            metrics: vec![(0, "Dataset.*.RowCount", 3.0)],
        },
        Ruleset {
            case: "a ruleset over the columns and their completeness",
            ruleset: "Rules = [ ColumnCount = 3, ColumnExists \"city\", IsComplete \"id\", \
                      IsComplete \"city\", Completeness \"city\" >= 0.5 ]",
            outcomes: vec![
                ("ColumnCount = 3", "Passed"),
                ("ColumnExists \"city\"", "Passed"),
                ("IsComplete \"id\"", "Passed"),
                ("IsComplete \"city\"", "Failed"),
                ("Completeness \"city\" >= 0.5", "Passed"),
            ],
            metrics: vec![
                (0, "Dataset.*.ColumnCount", 3.0),
                (2, "Column.id.Completeness", 1.0),
                (4, "Column.city.Completeness", 2.0 / 3.0),
            ],
        },
        Ruleset {
            case: "a ruleset over the values a column holds",
            ruleset: "Rules = [ IsUnique \"id\", DistinctValuesCount \"city\" > 1, \
                      ColumnValues \"amount\" <= 30, ColumnValues \"amount\" > 25 ]",
            outcomes: vec![
                ("IsUnique \"id\"", "Passed"),
                ("DistinctValuesCount \"city\" > 1", "Passed"),
                ("ColumnValues \"amount\" <= 30", "Passed"),
                ("ColumnValues \"amount\" > 25", "Failed"),
            ],
            metrics: vec![
                (0, "Column.id.Uniqueness", 1.0),
                (1, "Column.city.DistinctValuesCount", 2.0),
                (2, "Column.amount.Maximum", 30.0),
                (3, "Column.amount.Minimum", 10.0),
            ],
        },
        Ruleset {
            // A comment declares no rule, and a rule's own commas belong to the rule: the
            // ruleset below states exactly two.
            case: "a ruleset carrying a comment and a rule with a list of its own",
            ruleset: "Rules = [\n    # the identifiers the source is allowed to hold\n    \
                      ColumnValues \"id\" in [\"1\", \"2\", \"3\"],\n    \
                      RowCount between 1 and 10\n]",
            outcomes: vec![
                ("ColumnValues \"id\" in [\"1\", \"2\", \"3\"]", "Passed"),
                ("RowCount between 1 and 10", "Passed"),
            ],
            metrics: vec![(1, "Dataset.*.RowCount", 3.0)],
        },
    ]
}

/// The `CreateJob` body of the job whose script evaluates a ruleset.
fn job_body(name: &str, location: &str) -> Value {
    json!({
        "Name": name,
        "Role": ROLE_ARN,
        "GlueVersion": GLUE_VERSION,
        "WorkerType": "G.1X",
        "NumberOfWorkers": 2,
        "Command": { "Name": "glueetl", "ScriptLocation": location, "PythonVersion": "3" },
    })
}

/// A Glue ETL run evaluates the ruleset its script states OVER THE RECORDS the frame holds, and
/// a run that turns results publishing off withholds the result from the data quality result
/// store while itself succeeding.
#[tokio::test]
async fn an_etl_run_evaluates_its_ruleset_and_withholds_the_result_when_publishing_is_off() {
    let (router, engine) = emulator_with_s3();
    create_bucket(&router).await;
    stage_script(&router, "dq/source/input.json", SOURCE).await;
    let location = stage_script(&router, &format!("{SCRIPTS}evaluate_dq.py"), EVALUATES_A_RULESET)
        .await;

    for (ordinal, row) in rulesets().iter().enumerate() {
        let case = row.case;
        let job_name = format!("dq-job-{ordinal}");
        let output = format!("dq/report/{ordinal}.json");
        ok(&router, "CreateJob", &job_body(&job_name, &location)).await;
        let run = run_to_rest(
            &router,
            &engine,
            &job_name,
            &json!({
                "--SOURCE_PATH": format!("s3://{BUCKET}/dq/source/"),
                "--RULESET": row.ruleset,
                "--BUCKET": BUCKET,
                "--OUTPUT": output,
                "--CONTEXT": format!("context_{ordinal}"),
                "--PUBLISH": "false",
            }),
        )
        .await;
        assert_eq!(
            run.get("JobRunState").and_then(Value::as_str),
            Some(JOB_RUN_STATE_SUCCEEDED),
            "case {case:?}: expected the run to come to rest in {JOB_RUN_STATE_SUCCEEDED}, got \
             {run}"
        );

        let written = object_body(&router, &output)
            .await
            .unwrap_or_else(|| panic!("case {case:?}: the script must have written {output:?}"));
        let report: Value = serde_json::from_str(&written)
            .unwrap_or_else(|_| panic!("case {case:?}: the report is JSON, got {written:?}"));
        assert_eq!(
            report["columns"],
            json!(["Rule", "Outcome", "FailureReason", "EvaluatedMetrics"]),
            "case {case:?}: the result frame declares the columns a data quality result has, got \
             {report}"
        );
        let results = report["results"].as_array().cloned().unwrap_or_default();
        assert_eq!(
            results.len(),
            row.outcomes.len(),
            "case {case:?}: expected one result per rule, got {report}"
        );
        for (position, (rule, outcome)) in row.outcomes.iter().enumerate() {
            assert_eq!(
                results[position]["Rule"].as_str(),
                Some(*rule),
                "case {case:?}: the result reports the rule as its author wrote it, got {report}"
            );
            assert_eq!(
                results[position]["Outcome"].as_str(),
                Some(*outcome),
                "case {case:?}: expected rule {rule:?} to be {outcome}, got {report}"
            );
            let reason = results[position]["FailureReason"].as_str();
            if *outcome == "Failed" {
                assert!(
                    reason.is_some_and(|reason| reason.contains("does not meet the constraint")),
                    "case {case:?}: a failed rule reports why, got {report}"
                );
            } else {
                assert_eq!(
                    reason, None,
                    "case {case:?}: a rule the records satisfy reports no reason, got {report}"
                );
            }
        }
        for (position, metric, measured) in &row.metrics {
            let reported = results[*position]["EvaluatedMetrics"][metric].as_f64();
            assert!(
                reported.is_some_and(|reported| (reported - measured).abs() < 1e-9),
                "case {case:?}: expected {metric} to measure {measured}, got {report}"
            );
        }

        // Publishing turned OFF withholds the result: the data quality result store holds
        // nothing the run published, under either of the surfaces a published result is read
        // through.
        let published = ok(&router, "ListDataQualityResults", &json!({})).await;
        assert_eq!(
            published["Results"],
            json!([]),
            "case {case:?}: a run that publishes nothing leaves the result store empty, got \
             {published}"
        );
        let published_v2 = ok(&router, "ListDataQualityResultsV2", &json!({})).await;
        assert_eq!(
            published_v2["Results"],
            json!([]),
            "case {case:?}: a run that publishes nothing publishes no result at all, got \
             {published_v2}"
        );
    }
}

/// The other half of the publishing rule: a run that leaves results publishing ON publishes the
/// result it computed, so the data quality result store reports what that run evaluated.
#[tokio::test]
async fn an_etl_run_that_leaves_publishing_on_publishes_what_it_evaluated() {
    let case = "a run publishing its result";
    let context = "published_context";
    let (router, engine) = emulator_with_s3();
    create_bucket(&router).await;
    stage_script(&router, "dq/source/input.json", SOURCE).await;
    let location = stage_script(
        &router,
        &format!("{SCRIPTS}publish_dq.py"),
        EVALUATES_A_RULESET,
    )
    .await;
    ok(&router, "CreateJob", &job_body("dq-publishing", &location)).await;

    let run = run_to_rest(
        &router,
        &engine,
        "dq-publishing",
        &json!({
            "--SOURCE_PATH": format!("s3://{BUCKET}/dq/source/"),
            "--RULESET": "Rules = [ RowCount > 0, IsComplete \"city\" ]",
            "--BUCKET": BUCKET,
            "--OUTPUT": "dq/report/published.json",
            "--CONTEXT": context,
            "--PUBLISH": "true",
        }),
    )
    .await;
    assert_eq!(
        run.get("JobRunState").and_then(Value::as_str),
        Some(JOB_RUN_STATE_SUCCEEDED),
        "case {case:?}: expected the run to come to rest in {JOB_RUN_STATE_SUCCEEDED}, got {run}"
    );

    let listed = ok(&router, "ListDataQualityResultsV2", &json!({})).await;
    let results = listed["Results"].as_array().cloned().unwrap_or_default();
    assert_eq!(
        results.len(),
        1,
        "case {case:?}: the run publishes exactly one result, got {listed}"
    );
    let result_id = results[0]["ResultId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a published result carries a ResultId, got {listed}"))
        .to_string();
    let read = ok(
        &router,
        "GetDataQualityResultV2",
        &json!({ "ResultId": result_id }),
    )
    .await;
    assert_eq!(
        read["EvaluationContext"].as_str(),
        Some(context),
        "case {case:?}: the published result is the one the run named, got {read}"
    );
    // One rule of the two passed over these records, which is the score the run measured and
    // published: the rules it evaluated decide it, not a constant.
    assert_eq!(
        read["Score"].as_f64(),
        Some(0.5),
        "case {case:?}: the published score is the fraction of rules the records satisfied, got \
         {read}"
    );
    let rule_results = read["RuleResults"].as_array().cloned().unwrap_or_default();
    assert_eq!(
        rule_results
            .iter()
            .map(|rule| (
                rule["Description"].as_str().unwrap_or_default().to_string(),
                rule["Result"].as_str().unwrap_or_default().to_string()
            ))
            .collect::<Vec<(String, String)>>(),
        vec![
            ("RowCount > 0".to_string(), "PASS".to_string()),
            ("IsComplete \"city\"".to_string(), "FAIL".to_string()),
        ],
        "case {case:?}: the published result reports each rule the run evaluated, got {read}"
    );
}

/// A ruleset this reading cannot read is REFUSED rather than evaluated: the run fails carrying
/// the reason, and nothing is published.
///
/// A ruleset is text a caller wrote, so what reading one costs is bounded and what it cannot
/// read it says so about: the rows are malformed text, truncated text, text nested past the
/// depth the reading follows, text past the size it reads, and a rule type the evaluation
/// cannot decide from the records.
#[tokio::test]
async fn a_ruleset_this_evaluation_cannot_read_fails_the_run_rather_than_passing_it() {
    // (case, the ruleset the run evaluates)
    let oversized = format!(
        "Rules = [ RowCount > 0, ColumnExists \"{}\" ]",
        "a".repeat(70_000)
    );
    let deeply_nested = format!(
        "Rules = [ ColumnValues \"id\" in {}1{} ]",
        "[".repeat(64),
        "]".repeat(64)
    );
    let rows: Vec<(&str, String)> = vec![
        (
            "text that declares no rule list at all",
            "RowCount > 0".to_string(),
        ),
        (
            "a rule list that is never closed",
            "Rules = [ RowCount > 0".to_string(),
        ),
        (
            "a rule carrying an unterminated string",
            "Rules = [ IsComplete \"city ]".to_string(),
        ),
        (
            "a rule type this evaluation cannot decide",
            "Rules = [ ColumnLength \"city\" > 2 ]".to_string(),
        ),
        (
            "a rule naming a column the frame does not hold",
            "Rules = [ IsComplete \"absent\" ]".to_string(),
        ),
        ("a ruleset nested past the depth read", deeply_nested),
        ("a ruleset past the size read", oversized),
    ];

    let (router, engine) = emulator_with_s3();
    create_bucket(&router).await;
    stage_script(&router, "dq/source/input.json", SOURCE).await;
    let location = stage_script(
        &router,
        &format!("{SCRIPTS}refused_dq.py"),
        EVALUATES_A_RULESET,
    )
    .await;

    for (ordinal, (case, ruleset)) in rows.iter().enumerate() {
        let job_name = format!("dq-refused-{ordinal}");
        ok(&router, "CreateJob", &job_body(&job_name, &location)).await;
        let run = run_to_rest(
            &router,
            &engine,
            &job_name,
            &json!({
                "--SOURCE_PATH": format!("s3://{BUCKET}/dq/source/"),
                "--RULESET": ruleset,
                "--BUCKET": BUCKET,
                "--OUTPUT": format!("dq/report/refused-{ordinal}.json"),
                "--CONTEXT": format!("refused_{ordinal}"),
                "--PUBLISH": "false",
            }),
        )
        .await;
        assert_eq!(
            run.get("JobRunState").and_then(Value::as_str),
            Some("FAILED"),
            "case {case:?}: a ruleset this evaluation cannot read fails the run, got {run}"
        );
        assert!(
            run.get("ErrorMessage")
                .and_then(Value::as_str)
                .is_some_and(|reason| reason.contains("InvalidRuleset")),
            "case {case:?}: the run reports why the ruleset could not be read, got {run}"
        );
        let written = object_body(&router, &format!("dq/report/refused-{ordinal}.json")).await;
        assert_eq!(
            written, None,
            "case {case:?}: a run that evaluated nothing wrote no report, got {written:?}"
        );
    }
}
