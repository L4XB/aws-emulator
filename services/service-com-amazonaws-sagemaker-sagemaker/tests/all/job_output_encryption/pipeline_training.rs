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
