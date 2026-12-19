// SPDX-License-Identifier: CC0-1.0

//! A directory bucket accepts a session policy naming the ARN returned by CreateBucket.
//! Rejected replacements must leave the previous grant intact.

use super::bucket_lifecycle::{create_bucket, get_bucket_policy, put_bucket_policy, router};
use super::directory_bucket_sessions_and_appends::{
    create_directory_bucket, directory_configuration,
};
use serde_json::{json, Value};
use service_com_amazonaws_s3_amazons3::state::{INVALID_RESOURCE_MESSAGE, MALFORMED_POLICY_CODE};
use smithy_server_runtime::MultiServiceRouter;

const NAME: &str = "session-scratch--use1-az4--x-s3";

async fn directory(router: &MultiServiceRouter, name: &str) -> String {
    let cfg = directory_configuration(
        Some("AvailabilityZone"),
        Some("use1-az4"),
        Some("SingleAvailabilityZone"),
        Some("Directory"),
    );
    let created = create_directory_bucket(router, name, &cfg).await;
    assert_eq!(created.status, 200);
    created.header("x-amz-bucket-arn").expect("directory ARN")
}

fn grant(arn: &str) -> Value {
    json!({
        "Version":"2012-10-17",
        "Statement":[{
            "Effect":"Allow",
            "Principal":{"Service":"lifecycle.s3.amazonaws.com"},
            "Action":"s3express:CreateSession",
            "Resource":arn,
            "Condition":{"StringEquals":{"s3express:SessionMode":"ReadWrite"}}
        }]
    })
}

async fn read(router: &MultiServiceRouter) -> Value {
    let answer = get_bucket_policy(router, NAME).await;
    assert_eq!(answer.status, 200);
    serde_json::from_slice(&answer.body).expect("stored policy")
}

async fn denied(router: &MultiServiceRouter, name: &str, doc: &Value) {
    let answer = put_bucket_policy(router, name, &doc.to_string()).await;
    assert_eq!(
        (answer.status, answer.error_code(), answer.error_message()),
        (
            400,
            MALFORMED_POLICY_CODE.to_string(),
            INVALID_RESOURCE_MESSAGE.to_string()
        ),
        "{doc}"
    );
}

#[tokio::test]
async fn lifecycle_grant_round_trips_on_the_arn_the_directory_reported() {
    let router = router();
    let arn = directory(&router, NAME).await;
    let doc = grant(&arn);
    let response = put_bucket_policy(&router, NAME, &doc.to_string()).await;
    assert_eq!(
        response.status,
        204,
        "{}",
        String::from_utf8_lossy(&response.body)
    );
    assert_eq!(read(&router).await, doc);
}

#[tokio::test]
async fn a_wrong_target_anywhere_in_the_document_preserves_the_prior_policy() {
    let router = router();
    let arn = directory(&router, NAME).await;
    let other = directory(&router, "peer-scratch--use1-az4--x-s3").await;
    let original = grant(&arn);
    assert_eq!(
        put_bucket_policy(&router, NAME, &original.to_string())
            .await
            .status,
        204
    );
    let prior = read(&router).await;
    for target in [
        other.clone(),
        arn.replace(":us-east-1:", ":us-west-2:"),
        arn.replace(
            &format!(":{}:", engine::emulator_account_id()),
            ":999999999999:",
        ),
        arn.replace("arn:aws:", "arn:aws-cn:"),
        arn.replace("bucket/", "accesspoint/"),
        arn.replace(NAME, "*"),
        format!("{arn}/object"),
    ] {
        denied(&router, NAME, &grant(&target)).await;
        assert_eq!(read(&router).await, prior);
    }
    let mut list = original.clone();
    list["Statement"][0]["Resource"] = json!([arn, other]);
    denied(&router, NAME, &list).await;
    let mut multi = original.clone();
    multi["Statement"] = json!([original["Statement"][0], grant(&other)["Statement"][0]]);
    denied(&router, NAME, &multi).await;
    let mut unrelated = original.clone();
    unrelated["Statement"][0]["Action"] = json!(["s3express:CreateSession", "s3:GetObject"]);
    denied(&router, NAME, &unrelated).await;
    assert_eq!(read(&router).await, prior);
}

#[tokio::test]
async fn a_general_purpose_bucket_cannot_accept_a_directory_arn() {
    let router = router();
    let name = "session-scratch-standard";
    assert_eq!(create_bucket(&router, name, None, None).await.status, 200);
    let arn = format!(
        "arn:aws:s3express:us-east-1:{}:bucket/{name}",
        engine::emulator_account_id()
    );
    denied(&router, name, &grant(&arn)).await;
    assert_eq!(get_bucket_policy(&router, name).await.status, 404);
}
