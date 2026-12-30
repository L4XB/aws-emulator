// SPDX-License-Identifier: CC0-1.0

//! A pipeline must cite the job it created and wait for its model, including failures.
use super::*;

async fn observe(include_input: bool, wait: i32, missing_key: bool) {
    let emulator = Emulator::new();
    let bucket = "training-pipeline-data";
    let name = "model-build";
    emulator.given_bucket(bucket).await;
    let role = emulator.given_job_role("training-pipeline", bucket).await;
    let (_, key) = emulator.created_key(name, "model").await;
    if include_input {
        emulator
            .given_object(bucket, "train/rows.csv", "2,1,1\n3,2,1\n7,3,2\n4,4,0\n")
            .await;
    }
    let invalid_budget = wait < 1200;
    let output_key = if missing_key {
        format!("arn:aws:kms:{REGION}:{ACCOUNT}:key/11111111-2222-3333-4444-555555555555")
    } else {
        key.clone()
    };
    let definition = json!({"Version":"2020-12-01","Steps":[{
    "Name":"Fit","Type":"Training","Arguments":{
        "AlgorithmSpecification":{"TrainingImage":own_image("linear"),"TrainingInputMode":"File"},
        "RoleArn":role,
        "InputDataConfig":[{"ChannelName":"train","ContentType":"text/csv","DataSource":{
            "S3DataSource":{"S3DataType":"S3Prefix","S3Uri":format!("s3://{bucket}/train/")}
        }}],
        "ResourceConfig":{"InstanceType":"ml.m5.large","InstanceCount":1,"VolumeSizeInGB":20},
        "OutputDataConfig":{"S3OutputPath":format!("s3://{bucket}/models/"),"KmsKeyId":output_key},
        "CheckpointConfig":{"S3Uri":format!("s3://{bucket}/snapshots/"),"LocalPath":"/opt/ml/checkpoints"},
        "EnableManagedSpotTraining":true,
        "StoppingCondition":{"MaxRuntimeInSeconds":1200,"MaxWaitTimeInSeconds":wait}
    }}]});
    emulator
        .sagemaker_ok(
            name,
            "CreatePipeline",
            &json!({
                "PipelineName":name,"RoleArn":role,"PipelineDefinition":definition.to_string(),
                "ClientRequestToken":"11111111-1111-1111-1111-111111111111"
            }),
        )
        .await;
    let start =
        json!({"PipelineName":name,"ClientRequestToken":"22222222-2222-2222-2222-222222222222"});
    let first = emulator
        .sagemaker_ok(name, "StartPipelineExecution", &start)
        .await;
    assert_eq!(
        first,
        emulator
            .sagemaker_ok(name, "StartPipelineExecution", &start)
            .await
    );
    let id = json!({"PipelineExecutionArn":first["PipelineExecutionArn"]});
    let deadline = Instant::now() + Duration::from_secs(30);
    let run = loop {
        let run = emulator
            .sagemaker_ok(name, "DescribePipelineExecution", &id)
            .await;
        if run["PipelineExecutionStatus"] != "Executing" {
            break run;
        }
        look_again(deadline, name, "terminal pipeline", &run.to_string()).await;
    };
    let steps = emulator
        .sagemaker_ok(name, "ListPipelineExecutionSteps", &id)
        .await;
    let step = &steps["PipelineExecutionSteps"][0];
    assert_eq!(step["StepName"], "Fit", "{run} / {steps}");
    let jobs = emulator
        .sagemaker_ok(name, "ListTrainingJobs", &json!({}))
        .await;
    let listed = jobs["TrainingJobSummaries"].as_array().unwrap();
    let expected = if include_input && !invalid_budget && !missing_key {
        "Succeeded"
    } else {
        "Failed"
    };
    assert_eq!(
        run["PipelineExecutionStatus"], expected,
        "{run} / {steps} / {jobs}"
    );
    assert_eq!(step["StepStatus"], expected);
    if invalid_budget || !include_input {
        assert!(listed.is_empty(), "{jobs}");
        assert!(step["Metadata"]["TrainingJob"]["Arn"].is_null());
        return;
    }
    assert_eq!(listed.len(), 1, "{jobs}");
    let arn = step["Metadata"]["TrainingJob"]["Arn"].as_str().unwrap();
    let job = arn.rsplit('/').next().unwrap();
    let details = emulator
        .sagemaker_ok(name, "DescribeTrainingJob", &json!({"TrainingJobName":job}))
        .await;
    assert_eq!(details["TrainingJobArn"], arn);
    assert_eq!(
        details["TrainingJobStatus"],
        if !missing_key { "Completed" } else { "Failed" }
    );
    if !missing_key {
        let path = format!("models/{job}/output/model.tar.gz");
        let (status, headers, bytes) = emulator.s3("GET", &format!("/{bucket}/{path}"), &[]).await;
        assert_eq!(status, 200, "{details}");
        assert!(!bytes.is_empty());
        assert_eq!(
            header(&headers, "x-amz-server-side-encryption-aws-kms-key-id").as_deref(),
            Some(key.as_str())
        );
        assert_eq!(emulator.listed_keys(bucket, "snapshots/").await.len(), 1);
    } else {
        assert!(emulator.listed_keys(bucket, "models/").await.is_empty());
    }
}

#[tokio::test]
async fn publishes_once_before_success() {
    observe(true, 2400, false).await;
}
#[tokio::test]
async fn missing_input_is_refused_before_admission() {
    observe(false, 2400, false).await;
}
#[tokio::test]
async fn invalid_budget_is_a_failed_step_without_a_job() {
    observe(true, 10, false).await;
}

#[tokio::test]
async fn wait_can_equal_the_runtime() {
    observe(true, 1200, false).await;
}
#[tokio::test]
async fn failed_publication_fails_an_admitted_job() {
    observe(true, 2400, true).await;
}

// The normal trainer reaches a different result after a change to the saved
// weights, even though its training data did not change. With identical
// feature columns the gradient cannot change their weight difference.
async fn interrupted(action: &str) {
    use service_com_amazonaws_sagemaker_sagemaker::state::{service_state, spot::SpotInterruption};
    let engine = Arc::new(engine::InMemoryEngine::new());
    let (hook, paused) = SpotInterruption::arm();
    service_state(&*engine).unwrap().lock().spot_interruption = Some(hook);
    let emulator = Emulator::from_engine(engine);
    let bucket = "interrupted-fit";
    let name = "interrupted";
    emulator.given_bucket(bucket).await;
    let role = emulator.given_job_role("training-resume", bucket).await;
    emulator
        .given_object(bucket, "train/data.csv", "1,2,2\n3,4,4\n5,6,6\n7,8,8\n")
        .await;
    let request = json!({
        "TrainingJobName":name,
        "RoleArn":role,
        "AlgorithmSpecification":{"TrainingImage":own_image("linear"),"TrainingInputMode":"File"},
        "InputDataConfig":[{"ChannelName":"train","ContentType":"text/csv","DataSource":{
            "S3DataSource":{"S3DataType":"S3Prefix","S3Uri":format!("s3://{bucket}/train/")}
        }}],
        "ResourceConfig":{"InstanceType":"ml.m5.large","InstanceCount":1,"VolumeSizeInGB":20},
        "OutputDataConfig":{"S3OutputPath":format!("s3://{bucket}/models/")},
        "CheckpointConfig":{"S3Uri":format!("s3://{bucket}/checkpoint/")},
        "EnableManagedSpotTraining":true,
        "StoppingCondition":{"MaxRuntimeInSeconds":1200,"MaxWaitTimeInSeconds":2400}
    });
    let watch = async {
        let (uri, resume) = tokio::time::timeout(Duration::from_secs(10), paused)
            .await
            .unwrap()
            .unwrap();
        assert!(uri.starts_with(&format!("s3://{bucket}/checkpoint/")));
        let path = uri.strip_prefix("s3:/").unwrap();
        let (status, _, data) = emulator.s3("GET", path, &[]).await;
        assert_eq!(status, 200);
        let mut state: Value = serde_json::from_slice(&data).unwrap();
        assert_eq!(state["trainingJobName"], name);
        assert_eq!(state["model"]["epochs"], 100);
        match action {
            "shift" => state["model"]["weights"] = json!([3.5, -2.5]),
            "wrong-job" => state["trainingJobName"] = json!("other-fit"),
            "stale" => state["model"]["epochs"] = json!(99),
            "wrong-width" => state["model"]["weights"] = json!([0.25]),
            "resume" | "erase" => {}
            _ => panic!("unknown checkpoint intervention {action}"),
        }
        if action != "resume" && action != "erase" {
            assert_eq!(
                emulator
                    .s3("PUT", path, state.to_string().as_bytes())
                    .await
                    .0,
                200
            );
        } else if action == "erase" {
            assert_eq!(emulator.s3("DELETE", path, &[]).await.0, 204);
        }
        resume.send(()).unwrap();
        path.to_owned()
    };
    let (_, path) = tokio::join!(
        emulator.sagemaker_ok(name, "CreateTrainingJob", &request),
        watch
    );
    let finished = emulator
        .ended(
            name,
            "DescribeTrainingJob",
            &json!({"TrainingJobName":name}),
            "TrainingJobStatus",
        )
        .await;
    if matches!(action, "erase" | "wrong-job" | "stale" | "wrong-width") {
        assert_eq!(finished["TrainingJobStatus"], "Failed", "{finished}");
        assert!(finished["FailureReason"]
            .as_str()
            .unwrap()
            .contains("checkpoint"));
        assert!(emulator.listed_keys(bucket, "models/").await.is_empty());
        return;
    }
    assert_eq!(finished["TrainingJobStatus"], "Completed", "{finished}");
    let (status, _, data) = emulator.s3("GET", &path, &[]).await;
    assert_eq!(status, 200);
    let final_state: Value = serde_json::from_slice(&data).unwrap();
    let model = &final_state["model"];
    assert_eq!(model["epochs"], 200);
    let w = &model["weights"];
    let difference = w[0].as_f64().unwrap() - w[1].as_f64().unwrap();
    let expected = if action == "shift" { 6.0 } else { 0.0 };
    assert!((difference - expected).abs() < 1e-8, "{model}");
}
#[tokio::test]
async fn restores_the_saved_state() {
    interrupted("resume").await;
}
#[tokio::test]
async fn restored_weights_influence_the_final_fit() {
    interrupted("shift").await;
}
#[tokio::test]
async fn lost_checkpoint_fails_without_a_model() {
    interrupted("erase").await;
}

#[tokio::test]
async fn checkpoint_from_a_different_job_cannot_finish_the_fit() {
    interrupted("wrong-job").await;
}

#[tokio::test]
async fn stale_epoch_count_fails_without_a_model() {
    interrupted("stale").await;
}

#[tokio::test]
async fn checkpoint_width_must_match_the_training_columns() {
    interrupted("wrong-width").await;
}
