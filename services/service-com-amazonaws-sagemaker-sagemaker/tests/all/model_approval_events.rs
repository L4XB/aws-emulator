// SPDX-License-Identifier: CC0-1.0

//! Observe the unfiltered approval event stream independently from the writer.
use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::{EmbeddedEmulator, MultiServiceRouter};
use std::sync::Arc;

async fn call(router: &MultiServiceRouter, service: &str, action: &str, body: Value) -> Value {
    let (prefix, protocol) = match service {
        "sagemaker" => ("SageMaker", "1.1"),
        "events" => ("AWSEvents", "1.1"),
        "sqs" => ("AmazonSQS", "1.0"),
        _ => unreachable!(),
    };
    let region = "us-east-1";
    let host = format!("{service}.{region}.amazonaws.com");
    let mut request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}/"))
        .header("host", &host)
        .header("content-type", format!("application/x-amz-json-{protocol}"))
        .header("x-amz-target", format!("{prefix}.{action}"))
        .body(serde_json::to_vec(&body).unwrap())
        .unwrap();
    let local = EmbeddedEmulator::from_router(router.clone());
    service_common::in_process_sigv4::sign_callback_request(&mut request, service, region, &local)
        .await
        .expect("local request");
    let response = router.dispatch(request.map(Bytes::from)).await;
    assert!(
        response.status().is_success(),
        "{action} failed with {}",
        response.status()
    );
    if response.body().is_empty() {
        return json!({});
    }
    serde_json::from_slice(response.body()).unwrap()
}

#[tokio::test]
async fn only_actual_approval_transitions_emit_package_decisions() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(
        service_com_amazonaws_sagemaker_sagemaker::EmulatedService::new(engine.clone()),
    );
    router.register_service(
        service_com_amazonaws_eventbridge_awsevents::EmulatedService::new(engine.clone()),
    );
    router.register_service(service_com_amazonaws_sqs_amazonsqs::EmulatedService::new(
        engine,
    ));
    let url = call(
        &router,
        "sqs",
        "CreateQueue",
        json!({"QueueName":"decisions"}),
    )
    .await["QueueUrl"]
        .clone();
    let queue = call(
        &router,
        "sqs",
        "GetQueueAttributes",
        json!({"QueueUrl":url,"AttributeNames":["QueueArn"]}),
    )
    .await["Attributes"]["QueueArn"]
        .clone();
    let rule = call(&router,"events","PutRule",json!({"Name":"review","State":"ENABLED",
        "EventPattern":json!({"source":["aws.sagemaker"],"detail-type":["SageMaker Model Package State Change"]}).to_string()})).await;
    let policy = json!({"Version":"2012-10-17","Statement":[{"Effect":"Allow",
        "Principal":{"Service":"events.amazonaws.com"},"Action":"sqs:SendMessage","Resource":queue,
        "Condition":{"ArnEquals":{"aws:SourceArn":rule["RuleArn"]}}}]});
    call(
        &router,
        "sqs",
        "SetQueueAttributes",
        json!({"QueueUrl":url,"Attributes":{"Policy":policy.to_string()}}),
    )
    .await;
    let targets = call(
        &router,
        "events",
        "PutTargets",
        json!({"Rule":"review","Targets":[{"Id":"changes","Arn":queue}]}),
    )
    .await;
    assert_eq!(targets["FailedEntryCount"], 0);

    let group = "model-changes";
    call(
        &router,
        "sagemaker",
        "CreateModelPackageGroup",
        json!({"ModelPackageGroupName":group}),
    )
    .await;
    let package = call(
        &router,
        "sagemaker",
        "CreateModelPackage",
        json!({"ModelPackageGroupName":group,
        "ModelApprovalStatus":"PendingManualApproval"}),
    )
    .await;
    let arn = &package["ModelPackageArn"];
    for mutation in [
        json!({"ModelApprovalStatus":"Rejected"}),
        json!({"ModelApprovalStatus":"Approved"}),
        json!({"ModelApprovalStatus":"Approved","ApprovalDescription":"reviewed"}),
        json!({"ModelApprovalStatus":"Approved"}),
    ] {
        let mut update = mutation;
        update["ModelPackageArn"] = arn.clone();
        let reply = call(&router, "sagemaker", "UpdateModelPackage", update).await;
        assert_eq!(&reply["ModelPackageArn"], arn);
    }
    let mut statuses = Vec::new();
    for _ in 0..4 {
        let batch = call(
            &router,
            "sqs",
            "ReceiveMessage",
            json!({"QueueUrl":url,"MaxNumberOfMessages":10,
                "WaitTimeSeconds":1,"VisibilityTimeout":30}),
        )
        .await;
        let messages = batch["Messages"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        if messages.is_empty() && statuses.len() >= 2 {
            break;
        }
        for message in messages {
            let event: Value = serde_json::from_str(message["Body"].as_str().unwrap()).unwrap();
            assert_eq!(event["resources"], json!([arn]));
            let detail = &event["detail"];
            assert_eq!(detail["ModelPackageGroupName"], group);
            assert_eq!(&detail["ModelPackageArn"], arn);
            assert_eq!(detail["ModelPackageVersion"], 1);
            assert_eq!(detail["ModelPackageStatus"], "Completed");
            assert_eq!(
                detail["UpdatedModelPackageFields"],
                json!(["ModelApprovalStatus"])
            );
            statuses.push(detail["ModelApprovalStatus"].as_str().unwrap().to_owned());
        }
    }
    statuses.sort();
    assert_eq!(statuses, ["Approved", "Rejected"]);
}
