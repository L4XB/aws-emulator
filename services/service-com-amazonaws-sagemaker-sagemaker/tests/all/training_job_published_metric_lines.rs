// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for the SEQUENCE a built-in algorithm's published metric set keeps, and
//! for the one line of its container's log no sibling suite reads.
//!
//! `AlgorithmSpecification.MetricDefinitions` targets `MetricDefinitionList`, a Smithy `list`
//! (`@length 0..40`, no `@uniqueItems`), so an entry's POSITION is part of the value a read
//! answers with (`smithy_query(query="shape", shape="AlgorithmSpecification,
//! MetricDefinitionList")`). The sequence is the ALGORITHM's: it is neither grouped by channel nor
//! sorted by name, and it does not move between jobs. `tests/all/training_job_published_metric_
//! order.rs` holds that the sequence does not move between READS; what this suite holds is the
//! sequence ITSELF, so a reshuffle of the published table fails here rather than only in a replay.
//!
//! The expressions are `tests/all/training_job_metric_definition_read_back.rs` and the unit tests
//! of `src/state/builtin_algorithm_metrics.rs`; the one expression neither of them covers is the
//! THROUGHPUT line, which that container writes per channel it reads, so it is asserted here.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`, `awsJson1_1`)
//! through the same `MultiServiceRouter` the production router uses, on the harness
//! `tests/all/inference_deployment_lifecycle.rs` owns.

use serde_json::{json, Value};

use crate::inference_deployment_lifecycle::Emulator;
use crate::training_job_admission::training_body;
use crate::training_job_algorithm_image_detail::{image_path, specification};

/// The metric set the linear models algorithm publishes, in the sequence it publishes it in: one
/// entry per metric per channel its container measures that metric on.
///
/// Written out here rather than read from `state::builtin_algorithm_metrics`, so a set or a
/// sequence edited in the implementation fails this test instead of silently moving with it.
const PUBLISHED_SEQUENCE: &[&str] = &[
    "validation:binary_log_loss",
    "test:dcg",
    "train:progress",
    "validation:mae",
    "test:binary_f_beta",
    "train:objective_loss",
    "validation:multiclass_balanced_accuracy",
    "validation:macro_precision",
    "validation:dcg",
    "test:mse",
    "validation:binary_f_beta",
    "test:macro_recall",
    "test:absolute_loss",
    "train:recall",
    "train:mse",
    "train:precision",
    "train:objective_loss:final",
    "test:multiclass_accuracy",
    "validation:absolute_loss",
    "train:binary_f_beta",
    "test:recall",
    "validation:macro_recall",
    "test:macro_f_beta",
    "test:objective_loss",
    "validation:binary_balanced_accuracy",
    "test:precision",
    "validation:multiclass_top_k_accuracy",
    "train:binary_classification_accuracy",
    "validation:multiclass_accuracy",
    "test:multiclass_top_k_accuracy",
    "validation:binary_classification_accuracy",
    "train:absolute_loss",
    "test:binary_classification_accuracy",
    "validation:multiclass_log_loss",
    "train:throughput",
    "validation:macro_f_beta",
    "test:macro_precision",
    "validation:mse",
    "test:roc_auc_score",
];

/// The `AlgorithmSpecification.MetricDefinitions` a job launched on `image` is reported with.
async fn published_set(emulator: &Emulator, name: &str, image: &str) -> Vec<Value> {
    let body = training_body(name, specification(image), "s3://demo/output/");
    emulator.ok("CreateTrainingJob", &body).await;
    let described = emulator
        .ok("DescribeTrainingJob", &json!({ "TrainingJobName": name }))
        .await;
    described
        .pointer("/AlgorithmSpecification/MetricDefinitions")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("expected MetricDefinitions in {described}"))
        .clone()
}

/// RULE: the published sequence is the ALGORITHM's, so every job on that algorithm's image is
/// reported with the same entry at the same index, whichever Region's registry published the
/// image and however the path names it.
#[tokio::test]
async fn a_job_on_a_published_image_reports_the_algorithms_own_sequence() {
    // Rows differ along what the rule generalises over: the Region whose registry published the
    // image, and whether the path carries a tag, a digest or neither — none of which is a
    // property of the algorithm, so none of them may move an entry.
    let rows: Vec<(&str, String)> = vec![
        (
            "the published image of one Region, with a tag",
            format!(
                "{}:1",
                image_path("433757028032", "us-west-2", "linear-learner")
            ),
        ),
        (
            "the same algorithm in another Region, with no tag",
            image_path("811284229777", "us-east-1", "linear-learner"),
        ),
        (
            "the same repository pinned by digest",
            format!(
                "{}@sha256:{}",
                image_path("433757028032", "us-west-2", "linear-learner"),
                "4".repeat(64)
            ),
        ),
    ];
    for (index, (case, image)) in rows.into_iter().enumerate() {
        let emulator = Emulator::new();
        let reported = published_set(&emulator, &format!("sequence-{index}"), &image).await;
        let sequence: Vec<&str> = reported
            .iter()
            .filter_map(|entry| entry.get("Name").and_then(Value::as_str))
            .collect();
        assert_eq!(
            sequence, PUBLISHED_SEQUENCE,
            "case {case:?}: the entry at every index is the one that algorithm publishes there"
        );
        // `MetricDefinitionList` is `@length 0..40`, so the whole published set is carriable by
        // the member that carries it.
        assert!(
            reported.len() <= 40,
            "case {case:?}: MetricDefinitionList is @length 0..40, got {} entries",
            reported.len()
        );
    }
}

/// One published entry under test: the metric the catalog names, a line that algorithm's
/// container writes, and the value the entry's expression must read out of it — `None` where the
/// line belongs to another metric, so the entry must read nothing from it.
struct LineRow {
    case: &'static str,
    metric: &'static str,
    line: &'static str,
    captured: Option<&'static str>,
}

/// RULE: every entry of the published catalog reads the metric it NAMES out of the line that
/// algorithm's container writes that metric on — the channel measured, the token the metric is
/// logged as and the kind of value behind it — so a line is read by the entry whose metric it
/// carries and by no other.
#[tokio::test]
async fn every_published_entry_reads_the_line_its_own_metric_is_logged_on() {
    let emulator = Emulator::new();
    let image = format!(
        "{}:1",
        image_path("811284229777", "us-east-1", "linear-learner")
    );
    let reported = published_set(&emulator, "published-lines", &image).await;
    let expression_of = |metric: &str| -> ::regex::Regex {
        let entry = reported
            .iter()
            .find(|entry| entry.get("Name").and_then(Value::as_str) == Some(metric))
            .unwrap_or_else(|| panic!("expected the published metric {metric:?} in {reported:?}"));
        let regex = entry
            .get("Regex")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("MetricDefinition.Regex is required, got {entry}"));
        ::regex::Regex::new(regex)
            .unwrap_or_else(|error| panic!("{regex:?} is no expression: {error}"))
    };

    // Rows differ along what the rule generalises over: the channel the measurement was taken on,
    // the kind of value its line carries (a score, a loss, neither — which that container writes
    // as its own `None`), whether the logged token carries a value the run configured into it (an
    // F-score's beta), the line the metric is written on (a quality line, the container's own
    // throughput line), and whether the line belongs to the metric at all.
    let rows = [
        LineRow {
            case: "a score measured on the channel held out of the fit and the validation",
            metric: "test:recall",
            line: "#quality_metric: host=algo-1, test recall <score>=0.8125",
            captured: Some("0.8125"),
        },
        LineRow {
            case: "the ranking score of a fitted model on that same channel",
            metric: "test:roc_auc_score",
            line: "#quality_metric: host=algo-2, test roc_auc_score <score>=0.97",
            captured: Some("0.97"),
        },
        LineRow {
            case: "a log loss, whose line carries neither a loss nor a score",
            metric: "validation:multiclass_log_loss",
            line: "#quality_metric: host=algo-1, validation multiclass_logloss <None>=1.0986",
            captured: Some("1.0986"),
        },
        LineRow {
            case: "an F-score, logged with the beta it was computed for",
            metric: "validation:macro_f_beta",
            line: "#quality_metric: host=algo-1, validation macro_f_0.5 <score>=0.42",
            captured: Some("0.42"),
        },
        LineRow {
            case: "a loss measured on the channel held out while the model is fitted",
            metric: "validation:mse",
            line: "#quality_metric: host=algo-1, validation mse <loss>=1.5e-2",
            captured: Some("1.5e-2"),
        },
        LineRow {
            case: "how many records a second the fit consumed, on the throughput line",
            metric: "train:throughput",
            line: "#throughput_metric: host=algo-1, train throughput=25000.0 records/second",
            captured: Some("25000.0"),
        },
        LineRow {
            case: "another channel's line against this metric's expression",
            metric: "test:recall",
            line: "#quality_metric: host=algo-1, validation recall <score>=0.5",
            captured: None,
        },
        LineRow {
            case: "another metric's line against a log loss's expression",
            metric: "validation:multiclass_log_loss",
            line: "#quality_metric: host=algo-1, validation binary_logloss <None>=0.3",
            captured: None,
        },
    ];

    for row in rows {
        let LineRow {
            case,
            metric,
            line,
            captured: expected,
        } = row;
        let captured = expression_of(metric)
            .captures(line)
            .and_then(|captured| captured.get(1))
            .map(|value| value.as_str().to_string());
        assert_eq!(
            captured.as_deref(),
            expected,
            "case {case:?}: {metric:?} must read {expected:?} out of {line:?}, got {captured:?}"
        );
    }
}

/// RULE: a metric the container writes on a line of its OWN — how many records a second the fit
/// consumed of a channel, which it writes on a throughput line — is read off that line, and that
/// expression reads no quality line.
#[tokio::test]
async fn the_throughput_of_a_channel_is_read_off_the_containers_throughput_line() {
    let emulator = Emulator::new();
    let image = format!(
        "{}:1",
        image_path("433757028032", "us-west-2", "linear-learner")
    );
    let reported = published_set(&emulator, "throughput-line", &image).await;
    let entry = reported
        .iter()
        .find(|entry| entry.get("Name").and_then(Value::as_str) == Some("train:throughput"))
        .unwrap_or_else(|| panic!("expected train:throughput in {reported:?}"));
    let regex = entry
        .get("Regex")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("MetricDefinition.Regex is required, got {entry}"));
    let expression = ::regex::Regex::new(regex)
        .unwrap_or_else(|error| panic!("{regex:?} is no expression: {error}"));
    // Rows differ along the form the logged value takes, and the last two are lines of ANOTHER
    // metric: the throughput of another channel, and a quality line.
    let rows: [(&str, &str, Option<&str>); 4] = [
        (
            "a decimal rate",
            "#throughput_metric: host=algo-1, train throughput=25000.0 records/second",
            Some("25000.0"),
        ),
        (
            "an exponent form on another host",
            "#throughput_metric: host=algo-2, train throughput=2.5e4 records/second",
            Some("2.5e4"),
        ),
        (
            "the throughput of another channel",
            "#throughput_metric: host=algo-1, validation throughput=100.0 records/second",
            None,
        ),
        (
            "a quality line",
            "#quality_metric: host=algo-1, train throughput=100.0 records/second",
            None,
        ),
    ];
    for (case, line, expected) in rows {
        let captured = expression
            .captures(line)
            .and_then(|captured| captured.get(1))
            .map(|value| value.as_str().to_string());
        assert_eq!(
            captured.as_deref(),
            expected,
            "case {case:?}: expected {expected:?} out of {line:?}, got {captured:?}"
        );
    }
}
