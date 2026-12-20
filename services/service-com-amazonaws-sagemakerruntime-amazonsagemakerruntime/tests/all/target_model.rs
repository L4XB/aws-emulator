// SPDX-License-Identifier: CC0-1.0

//! A multi-model invocation addresses an object relative to the deployed ModelDataUrl.
//! The router here has no S3 service, so missing-object errors expose the resolved location.

use crate::endpoint_invocation::{Emulator, PAST_IN_SERVICE_DUE};
use serde_json::json;

const HEADER: &str = "x-amzn-sagemaker-target-model";

async fn pool() -> Emulator {
    let emulator = Emulator::new();
    emulator
        .control(
            "CreateModel",
            &json!({
                "ModelName":"shared-estimators",
                "PrimaryContainer":{
                    "Image":"123456789012.dkr.ecr.us-east-1.amazonaws.com/demo:1",
                    "Mode":"MultiModel","ModelDataUrl":"s3://model-bucket/releases/"
                }
            }),
        )
        .await;
    emulator.control("CreateEndpointConfig",&json!({
        "EndpointConfigName":"pool-config",
        "ProductionVariants":[{"VariantName":"default","ModelName":"shared-estimators",
                               "InstanceType":"ml.m5.large","InitialInstanceCount":1,"InitialVariantWeight":1.0}]
    })).await;
    emulator
        .control(
            "CreateEndpoint",
            &json!({"EndpointName":"pool","EndpointConfigName":"pool-config"}),
        )
        .await;
    tokio::time::sleep(PAST_IN_SERVICE_DUE).await;
    emulator
}

#[tokio::test]
async fn each_target_resolves_against_the_unchanged_model_prefix() {
    let emulator = pool().await;
    for target in ["first.tar.gz", "other/group.tar.gz", "first.tar.gz"] {
        let reply = emulator.invoke("pool", &[(HEADER, target)], b"1,2").await;
        assert_eq!(reply.status, 424);
        assert!(
            reply
                .message()
                .contains(&format!("s3://model-bucket/releases/{target}")),
            "wrong model location: {}",
            reply.message()
        );
    }
}

#[tokio::test]
async fn a_pool_needs_a_relative_target_and_an_ordinary_model_accepts_none() {
    let emulator = pool().await;
    for headers in [
        vec![],
        vec![(HEADER, "/first.tar.gz")],
        vec![(HEADER, "s3://other/model.tar.gz")],
    ] {
        let reply = emulator.invoke("pool", &headers, b"1,2").await;
        assert_eq!(
            (reply.status, reply.error_code()),
            (400, "ValidationError".into())
        );
    }
    emulator.deploy("ordinary", &["default"], json!({})).await;
    let reply = emulator
        .invoke("ordinary", &[(HEADER, "first.tar.gz")], b"1,2")
        .await;
    assert_eq!(reply.status, 400);
    let unchanged = emulator.invoke("ordinary", &[], b"1,2").await;
    assert_eq!(unchanged.status, 424);
}
