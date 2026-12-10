// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for the compute a training job's `ResourceConfig` states as
//! CANDIDATE instance types rather than as one type: the priority list
//! `ResourceConfig$InstancePreferences`, the read-only pair
//! `SelectedInstanceType`/`SelectedInstanceCount` a read reports it through, and the
//! capacity the selected candidate is reserved under.
//!
//! The rules under test, each over a TABLE spanning the class it governs rather than one
//! call:
//!
//! * a configuration that offers candidates names launchable compute, so it is ADMITTED
//!   where one naming no instance type with a count greater than zero is refused — over the
//!   number of candidates, and over both places the model lets the instance count be stated
//!   (`InstancePreference$InstanceCount`: on every candidate, or once for the job);
//! * SageMaker "launches the training job on the first instance type in the list that has
//!   available capacity … Exactly one instance type is selected for the job"
//!   (`ResourceConfig$InstancePreferences`), and reports the one it took in the read-only
//!   pair, which every later read replays;
//! * a candidate that names its own training plan reserves that plan's capacity for the job
//!   it is selected for, and nothing for the candidates it was not
//!   (`InstancePreference$TrainingPlanArns`);
//! * every rule the model states in prose about such a list is refused 400
//!   `ValidationException` and stores no job — the members the list is mutually exclusive
//!   with, a type offered twice, a count stated in the wrong number of places, and the
//!   read-only pair in a request — for `CreateTrainingJob` and for the training job
//!   definition of `CreateHyperParameterTuningJob` alike, because the reading belongs to the
//!   `ResourceConfig` shape.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`,
//! `awsJson1_1`) through the same `MultiServiceRouter` the production router uses, on the
//! harness `tests/all/inference_deployment_lifecycle.rs` owns, so what these tests exercise
//! is what a real SDK client gets.

use serde_json::{json, Value};

use crate::inference_deployment_lifecycle::{error_code, message, Emulator, ACCOUNT};

/// The region every request below signs for.
const REGION: &str = "us-east-1";

/// A training plan ARN, as `TrainingPlanArn`'s own pattern spells one
/// (`^arn:aws[a-z\-]*:sagemaker:[a-z0-9\-]*:[0-9]{12}:training-plan/`, `len 50..2048`).
fn plan_arn(name: &str) -> String {
    format!("arn:aws:sagemaker:{REGION}:{ACCOUNT}:training-plan/{name}")
}

/// A `CreateTrainingJob` body naming `name` and carrying `resource_config`, with the
/// members the model marks required
/// (`smithy_query(query="operation",operation="CreateTrainingJob")`).
fn training_body(name: &str, resource_config: Value) -> Value {
    json!({
        "TrainingJobName": name,
        "AlgorithmSpecification": {
            "TrainingImage": format!("{ACCOUNT}.dkr.ecr.{REGION}.amazonaws.com/trainer:1"),
            "TrainingInputMode": "File",
        },
        "RoleArn": format!("arn:aws:iam::{ACCOUNT}:role/service-role/SageMakerTrainingRole"),
        "InputDataConfig": [{
            "ChannelName": "train",
            "DataSource": {
                "S3DataSource": { "S3DataType": "S3Prefix", "S3Uri": "s3://demo/train/" },
            },
        }],
        "OutputDataConfig": { "S3OutputPath": "s3://demo/output/" },
        "ResourceConfig": resource_config,
        "StoppingCondition": { "MaxRuntimeInSeconds": 3600 },
    })
}

/// One candidate instance type: `instance_type`, with its own `count` when the list states
/// one per candidate, reserved under `plan` when it names a training plan.
fn preference(instance_type: &str, count: Option<i64>, plan: Option<String>) -> Value {
    let mut preference = json!({ "InstanceType": instance_type });
    if let Some(count) = count {
        preference["InstanceCount"] = json!(count);
    }
    if let Some(plan) = plan {
        preference["TrainingPlanArns"] = json!([plan]);
    }
    preference
}

/// A `ResourceConfig` offering `preferences`, with the job-level instance `count` when the
/// list leaves it to the job.
fn preferring(preferences: Vec<Value>, count: Option<i64>) -> Value {
    let mut config = json!({ "InstancePreferences": preferences, "VolumeSizeInGB": 30 });
    if let Some(count) = count {
        config["InstanceCount"] = json!(count);
    }
    config
}

/// The `ResourceConfig` of the stored training job `name`, as `DescribeTrainingJob` replays
/// it.
async fn described_resource_config(emulator: &Emulator, name: &str) -> Value {
    let described = emulator
        .ok("DescribeTrainingJob", &json!({ "TrainingJobName": name }))
        .await;
    described
        .get("ResourceConfig")
        .cloned()
        .unwrap_or_else(|| panic!("expected a ResourceConfig in {described}"))
}

/// RULE: a `ResourceConfig` that offers candidate instance types names launchable compute,
/// and the job is launched on the FIRST candidate with the count that candidate runs — the
/// read-only pair every later read replays, beside the list the request carried.
#[tokio::test]
async fn a_created_job_runs_on_the_first_candidate_its_configuration_offers() {
    // Rows differ along how many candidates are offered, which place states the instance
    // count, and whether the selected candidate reserves capacity under a training plan.
    let rows: Vec<(&str, Value, &str, i64, bool)> = vec![
        (
            "one candidate with its own count",
            preferring(vec![preference("ml.m5.large", Some(2), None)], None),
            "ml.m5.large",
            2,
            false,
        ),
        (
            "the first of five candidates, each with its own count",
            preferring(
                vec![
                    preference("ml.c5.xlarge", Some(3), None),
                    preference("ml.m5.large", Some(1), None),
                    preference("ml.m5.xlarge", Some(2), None),
                    preference("ml.c5.2xlarge", Some(4), None),
                    preference("ml.m4.xlarge", Some(5), None),
                ],
                None,
            ),
            "ml.c5.xlarge",
            3,
            false,
        ),
        (
            "two candidates under one count for the job",
            preferring(
                vec![
                    preference("ml.m5.xlarge", None, None),
                    preference("ml.m5.large", None, None),
                ],
                Some(4),
            ),
            "ml.m5.xlarge",
            4,
            false,
        ),
        (
            "a selected candidate reserved under its own training plan",
            preferring(
                vec![
                    preference("ml.m5.large", Some(1), Some(plan_arn("reserved-first"))),
                    preference("ml.m5.xlarge", Some(1), None),
                ],
                None,
            ),
            "ml.m5.large",
            1,
            true,
        ),
        (
            "a training plan named only by a candidate the job was not launched on",
            preferring(
                vec![
                    preference("ml.m5.large", Some(1), None),
                    preference("ml.m5.xlarge", Some(1), Some(plan_arn("reserved-second"))),
                ],
                None,
            ),
            "ml.m5.large",
            1,
            false,
        ),
    ];

    let emulator = Emulator::new();
    for (index, (case, config, instance_type, count, reserved)) in rows.into_iter().enumerate() {
        let name = format!("candidate-case-{index}");
        let (status, answer) = emulator
            .call("CreateTrainingJob", &training_body(&name, config.clone()))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: a candidate list is launchable compute, got {status} with {answer}"
        );

        // Read back through the implemented describe, so what is asserted is the STORED
        // configuration rather than anything this call computed.
        let held = described_resource_config(&emulator, &name).await;
        assert_eq!(
            held.get("SelectedInstanceType").and_then(Value::as_str),
            Some(instance_type),
            "case {case:?}: the first candidate is the one selected, got {held}"
        );
        assert_eq!(
            held.get("SelectedInstanceCount").and_then(Value::as_i64),
            Some(count),
            "case {case:?}: the selected candidate's instance count, got {held}"
        );
        assert_eq!(
            held.get("InstancePreferences"),
            config.get("InstancePreferences"),
            "case {case:?}: the candidate list the request carried must be replayed, got {held}"
        );
        // The pair is the service's own resolution, so the single-type members stay absent:
        // a reader told the job runs on one type would otherwise read two answers.
        assert_eq!(
            held.get("InstanceType"),
            None,
            "case {case:?}: a configuration offering candidates names no single type, got {held}"
        );

        // "UseReservedCapacity": the job runs on capacity reserved ahead of it exactly when
        // the candidate it was launched on names a training plan.
        assert_eq!(
            held.get("UseReservedCapacity").and_then(Value::as_bool),
            Some(reserved),
            "case {case:?}: expected UseReservedCapacity={reserved}, got {held}"
        );
        // And the plan the job holds is that same one: a listing filtered on it answers with
        // the job exactly when the selected candidate reserved it.
        let listed = emulator
            .ok(
                "ListTrainingJobs",
                &json!({ "TrainingPlanArnEquals": plan_arn("reserved-first") }),
            )
            .await;
        let names: Vec<String> = listed
            .get("TrainingJobSummaries")
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("expected TrainingJobSummaries in {listed}"))
            .iter()
            .filter_map(|summary| summary.get("TrainingJobName").and_then(Value::as_str))
            .map(str::to_string)
            .collect();
        assert_eq!(
            names.contains(&name),
            reserved,
            "case {case:?}: the job is listed under the plan it reserved exactly when it \
             reserved one, got {names:?}"
        );
    }
}

/// RULE: every rule the model states in prose about a candidate list is refused 400
/// `ValidationException` with the sentence of that rule, and stores no training job.
#[tokio::test]
async fn create_training_job_refuses_a_candidate_list_it_cannot_launch() {
    // The sentences, from `state::training_capacity`'s own constants.
    let exclusive = "ResourceConfig.InstancePreferences is mutually exclusive with \
                     InstanceType, InstanceGroups, InstancePlacementConfig and \
                     EnableManagedSpotTraining.";
    let read_only = "ResourceConfig.SelectedInstanceType and SelectedInstanceCount are \
                     read-only and are not accepted in a request that creates a training \
                     job.";
    let doubled = "ResourceConfig.InstanceCount must not be set both per InstancePreferences \
                   entry and on the resource configuration.";
    let absent = "ResourceConfig requires InstanceCount either on every InstancePreferences \
                  entry or on the resource configuration, but it was omitted in both places.";
    let no_compute = "InstanceType and InstanceCount greater than 0 must be specified";

    // Rows differ along WHICH prose rule the configuration breaks: the members it may not
    // sit beside (each of them), the identity of the candidates, where the count is stated,
    // and the read-only pair.
    let rows: Vec<(&str, Value, Option<bool>, String)> = vec![
        (
            "candidates beside a single instance type",
            json!({
                "InstancePreferences": [preference("ml.m5.large", Some(1), None)],
                "InstanceType": "ml.m5.xlarge",
                "VolumeSizeInGB": 30,
            }),
            None,
            exclusive.to_string(),
        ),
        (
            "candidates beside a heterogeneous cluster",
            json!({
                "InstancePreferences": [preference("ml.m5.large", Some(1), None)],
                "InstanceGroups": [{
                    "InstanceGroupName": "workers",
                    "InstanceType": "ml.m5.xlarge",
                    "InstanceCount": 2,
                }],
                "VolumeSizeInGB": 30,
            }),
            None,
            exclusive.to_string(),
        ),
        (
            "candidates beside a placement configuration",
            json!({
                "InstancePreferences": [preference("ml.m5.large", Some(1), None)],
                "InstancePlacementConfig": { "EnableMultipleJobs": false },
                "VolumeSizeInGB": 30,
            }),
            None,
            exclusive.to_string(),
        ),
        (
            "candidates for a job asking for managed spot training",
            preferring(vec![preference("ml.m5.large", Some(1), None)], None),
            Some(true),
            exclusive.to_string(),
        ),
        (
            "one instance type offered twice",
            preferring(
                vec![
                    preference("ml.m5.large", Some(1), None),
                    preference("ml.m5.large", Some(2), None),
                ],
                None,
            ),
            None,
            "ResourceConfig.InstancePreferences must name each instance type only once, but \
             \"ml.m5.large\" appears more than once."
                .to_string(),
        ),
        (
            "a count on only two of three candidates",
            preferring(
                vec![
                    preference("ml.m5.large", Some(1), None),
                    preference("ml.m5.xlarge", Some(2), None),
                    preference("ml.c5.xlarge", None, None),
                ],
                None,
            ),
            None,
            "ResourceConfig.InstancePreferences must set InstanceCount on every preference \
             or on none of them, but 2 of 3 set it."
                .to_string(),
        ),
        (
            "a count stated per candidate and for the job",
            preferring(vec![preference("ml.m5.large", Some(1), None)], Some(1)),
            None,
            doubled.to_string(),
        ),
        (
            "a count stated in neither place",
            preferring(vec![preference("ml.m5.large", None, None)], None),
            None,
            absent.to_string(),
        ),
        (
            "a candidate count of zero",
            preferring(vec![preference("ml.m5.large", Some(0), None)], None),
            None,
            no_compute.to_string(),
        ),
        (
            "a job-level count of zero over two candidates",
            preferring(
                vec![
                    preference("ml.m5.large", None, None),
                    preference("ml.m5.xlarge", None, None),
                ],
                Some(0),
            ),
            None,
            no_compute.to_string(),
        ),
        (
            "a candidate's training plan beside the job's",
            json!({
                "InstancePreferences": [
                    preference("ml.m5.large", Some(1), Some(plan_arn("reserved-plan"))),
                ],
                "TrainingPlanArn": plan_arn("reserved-plan"),
                "VolumeSizeInGB": 30,
            }),
            None,
            "ResourceConfig.InstancePreferences entries that name TrainingPlanArns are \
             mutually exclusive with ResourceConfig.TrainingPlanArn."
                .to_string(),
        ),
        (
            "the read-only selected type beside the candidates it was resolved from",
            json!({
                "InstancePreferences": [preference("ml.m5.large", Some(1), None)],
                "SelectedInstanceType": "ml.m5.large",
                "VolumeSizeInGB": 30,
            }),
            None,
            read_only.to_string(),
        ),
        (
            "the read-only selected count on a single-type configuration",
            json!({
                "InstanceType": "ml.m5.large",
                "InstanceCount": 1,
                "SelectedInstanceCount": 1,
                "VolumeSizeInGB": 30,
            }),
            None,
            read_only.to_string(),
        ),
    ];

    let emulator = Emulator::new();
    for (index, (case, config, spot, refusal)) in rows.into_iter().enumerate() {
        let name = format!("refused-candidate-case-{index}");
        let mut body = training_body(&name, config);
        if let Some(spot) = spot {
            body["EnableManagedSpotTraining"] = json!(spot);
        }
        let (status, answer) = emulator.call("CreateTrainingJob", &body).await;
        assert_eq!(
            (status, error_code(&answer).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected 400 ValidationException, got {status} with {answer}"
        );
        assert_eq!(
            message(&answer),
            refusal,
            "case {case:?}: the refusal's message, got {answer}"
        );
        let (status, _) = emulator
            .call("DescribeTrainingJob", &json!({ "TrainingJobName": name }))
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: a refused create must store no training job"
        );
    }
}

/// RULE: the reading belongs to the `ResourceConfig` SHAPE, so the training job definition
/// of a tuning job is held to the same rules — a definition whose candidate list breaks one
/// is refused, and one that offers a launchable list is admitted and every training job the
/// tuning job LAUNCHES from it reports the candidate it was launched on.
#[tokio::test]
async fn a_tuning_job_definition_is_held_to_the_same_candidate_rules() {
    // (case, the definition's resource configuration, the refusal expected of it)
    let rows: Vec<(&str, Value, Option<&str>)> = vec![
        (
            "a count stated in neither place",
            preferring(vec![preference("ml.m5.large", None, None)], None),
            Some(
                "ResourceConfig requires InstanceCount either on every InstancePreferences \
                 entry or on the resource configuration, but it was omitted in both places.",
            ),
        ),
        (
            "candidates beside a single instance type",
            json!({
                "InstancePreferences": [preference("ml.m5.large", Some(1), None)],
                "InstanceType": "ml.m5.xlarge",
                "VolumeSizeInGB": 30,
            }),
            Some(
                "ResourceConfig.InstancePreferences is mutually exclusive with InstanceType, \
                 InstanceGroups, InstancePlacementConfig and EnableManagedSpotTraining.",
            ),
        ),
    ];

    let emulator = Emulator::new();
    for (index, (case, config, refusal)) in rows.into_iter().enumerate() {
        let name = format!("tuning-candidate-case-{index}");
        let mut body = crate::hyperparameter_tuning_job::valid_body(&name);
        body["TrainingJobDefinition"]["ResourceConfig"] = config;
        let (status, answer) = emulator.call("CreateHyperParameterTuningJob", &body).await;

        let Some(expected) = refusal else {
            panic!("case {case:?}: every row of this table is a refusal");
        };
        assert_eq!(
            (status, error_code(&answer).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected 400 ValidationException, got {status} with {answer}"
        );
        assert_eq!(
            message(&answer),
            expected,
            "case {case:?}: the refusal's message, got {answer}"
        );
    }
}

/// RULE: a training job a tuning job LAUNCHES from a definition that offers candidate
/// instance types is launched on one of them, exactly as a caller's own job is: every child
/// reports the selected pair, and the capacity the selected candidate reserves.
#[tokio::test]
async fn every_training_job_a_tuning_job_launches_from_candidates_reports_the_one_selected() {
    // Rows differ along where the count is stated and whether the candidate the children are
    // launched on reserves capacity under a training plan.
    let rows: Vec<(&str, Value, &str, i64, bool)> = vec![
        (
            "candidates with their own counts, the first reserved under a plan",
            preferring(
                vec![
                    preference("ml.c5.xlarge", Some(2), Some(plan_arn("tuning-reserved"))),
                    preference("ml.m5.large", Some(1), None),
                ],
                None,
            ),
            "ml.c5.xlarge",
            2,
            true,
        ),
        (
            "two candidates under one count for the job",
            preferring(
                vec![
                    preference("ml.m5.xlarge", None, None),
                    preference("ml.m5.large", None, None),
                ],
                Some(3),
            ),
            "ml.m5.xlarge",
            3,
            false,
        ),
    ];

    for (index, (case, config, instance_type, count, reserved)) in rows.into_iter().enumerate() {
        // One emulator per row, so every training job it holds is a child of this row's
        // tuning job.
        let emulator = Emulator::new();
        let name = format!("tuning-launch-case-{index}");
        let mut body = crate::hyperparameter_tuning_job::valid_body(&name);
        body["TrainingJobDefinition"]["ResourceConfig"] = config;
        let (status, answer) = emulator.call("CreateHyperParameterTuningJob", &body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: a launchable definition must be accepted, got {status} with {answer}"
        );

        let listed = emulator.ok("ListTrainingJobs", &json!({})).await;
        let children: Vec<String> = listed
            .get("TrainingJobSummaries")
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("case {case:?}: expected TrainingJobSummaries in {listed}"))
            .iter()
            .filter_map(|summary| summary.get("TrainingJobName").and_then(Value::as_str))
            .map(str::to_string)
            .collect();
        assert!(
            !children.is_empty(),
            "case {case:?}: the tuning job launches training jobs of its own, got {listed}"
        );

        // Every child, not only the first: the selection is a property of the configuration
        // each launched job runs with, not of how many the search picked.
        for child in &children {
            let held = described_resource_config(&emulator, child).await;
            assert_eq!(
                (
                    held.get("SelectedInstanceType").and_then(Value::as_str),
                    held.get("SelectedInstanceCount").and_then(Value::as_i64),
                    held.get("UseReservedCapacity").and_then(Value::as_bool),
                ),
                (Some(instance_type), Some(count), Some(reserved)),
                "case {case:?}/{child}: the launched child reports the candidate it runs on, \
                 got {held}"
            );
        }

        // And the plan a child reserved is the one it is listed under.
        let listed = emulator
            .ok(
                "ListTrainingJobs",
                &json!({ "TrainingPlanArnEquals": plan_arn("tuning-reserved") }),
            )
            .await;
        let under_plan = listed
            .get("TrainingJobSummaries")
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or_default();
        assert_eq!(
            under_plan == children.len(),
            reserved,
            "case {case:?}: the children are listed under the plan they reserved exactly when \
             the selected candidate reserved one, got {listed}"
        );
    }
}
