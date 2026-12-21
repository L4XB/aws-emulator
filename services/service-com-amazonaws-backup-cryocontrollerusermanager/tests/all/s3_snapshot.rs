// SPDX-License-Identifier: CC0-1.0

//! Service-level S3 restore tests with independent pre- and post-backup content.

use crate::vault_and_backup_job::{
    call, create_vault, settled_backup_job, start_job, string_at, ACCOUNT, POLL_DEADLINE,
    POLL_WAIT, REGION,
};
use aws_sdk_s3::types::{
    BucketLocationConstraint, BucketVersioningStatus, CreateBucketConfiguration,
    VersioningConfiguration,
};
use serde_json::{json, Value};
use service_com_amazonaws_backup_cryocontrollerusermanager::EmulatedService;
use smithy_server_runtime::{EmbeddedEmulator, MultiServiceRouter};

const BUCKET: &str = "source-audit-archive";

async fn setup(versioned: bool) -> (MultiServiceRouter, aws_sdk_s3::Client) {
    let engine = std::sync::Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine.clone()));
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        engine,
    ));
    let callback = EmbeddedEmulator::from_router(router.clone());
    let s3 = service_common::s3_client::s3_client(&callback, REGION);
    s3.create_bucket()
        .bucket(BUCKET)
        .create_bucket_configuration(
            CreateBucketConfiguration::builder()
                .location_constraint(BucketLocationConstraint::from(REGION))
                .build(),
        )
        .send()
        .await
        .unwrap();
    if versioned {
        s3.put_bucket_versioning()
            .bucket(BUCKET)
            .versioning_configuration(
                VersioningConfiguration::builder()
                    .status(BucketVersioningStatus::Enabled)
                    .build(),
            )
            .send()
            .await
            .unwrap();
    }
    assert_eq!(create_vault(&router, "protected", "{}").await.0, 200);
    (router, s3)
}

fn role() -> String {
    format!("arn:aws:iam::{ACCOUNT}:role/Archive")
}

async fn backup(router: &MultiServiceRouter, acls: bool) -> Value {
    let mut request = json!({"BackupVaultName":"protected","ResourceArn":format!("arn:aws:s3:::{BUCKET}"),"IamRoleArn":role()});
    if !acls {
        request["BackupOptions"] = json!({"BackupACLs":"disabled"})
    }
    let (status, result) = start_job(router, &request.to_string()).await;
    assert_eq!(status, 200, "{result:?}");
    settled_backup_job(router, "S3", &string_at(&result, "BackupJobId")).await
}

async fn infer(router: &MultiServiceRouter, arn: &str, vault: &str) -> (u16, Value) {
    let path = format!(
        "/restore-testing/inferred-metadata?BackupVaultName={vault}&RecoveryPointArn={arn}"
    );
    call(router, "GET", &path, None).await
}

async fn restore(router: &MultiServiceRouter, arn: &str, metadata: Value) -> Value {
    let body =
        json!({"RecoveryPointArn":arn,"ResourceType":"S3","Metadata":metadata,"IamRoleArn":role()});
    let (status, result) = call(router, "PUT", "/restore-jobs", Some(&body.to_string())).await;
    assert_eq!(status, 200, "{result:?}");
    let path = format!("/restore-jobs/{}", string_at(&result, "RestoreJobId"));
    let end = std::time::Instant::now() + POLL_DEADLINE;
    loop {
        let (status, job) = call(router, "GET", &path, None).await;
        assert_eq!(status, 200, "{job:?}");
        if matches!(job["Status"].as_str(), Some("COMPLETED" | "FAILED")) {
            return job;
        }
        assert!(std::time::Instant::now() < end, "{job:?}");
        tokio::time::sleep(POLL_WAIT).await
    }
}

#[tokio::test]
async fn a_restored_snapshot_uses_the_captured_versions_and_never_overwrites_a_bucket() {
    let (router, s3) = setup(true).await;
    for (key, value) in [
        ("audit/marker", "obsolete"),
        ("audit/marker", "current"),
        ("deleted", "gone"),
        ("empty", ""),
    ] {
        s3.put_object()
            .bucket(BUCKET)
            .key(key)
            .body(value.as_bytes().to_vec().into())
            .metadata("purpose", "audit")
            .content_type("text/plain")
            .send()
            .await
            .unwrap();
    }
    s3.delete_object()
        .bucket(BUCKET)
        .key("deleted")
        .send()
        .await
        .unwrap();
    let job = backup(&router, true).await;
    assert_eq!(job["State"], "COMPLETED", "{job:?}");
    let arn = string_at(&job, "RecoveryPointArn");
    let (code, output) = infer(&router, &arn, "protected").await;
    assert_eq!(code, 200, "{output:?}");
    let settings = &output["InferredMetadata"];
    let bucket = string_at(settings, "destinationBucketName");
    assert!(bucket.starts_with("awsbackup-restore-test-"));
    assert_eq!(
        settings,
        &json!({"destinationBucketName":bucket,"encrypted":"true","newBucket":"true","encryptionType":"SSE-S3","restoreACLs":"true"})
    );
    assert_ne!(
        infer(&router, &arn, "protected").await.1["InferredMetadata"]["destinationBucketName"],
        bucket
    );
    assert_ne!(infer(&router, &arn, "unrelated").await.0, 200);
    assert_ne!(infer(&router, &format!("{arn}x"), "protected").await.0, 200);
    s3.put_object()
        .bucket(BUCKET)
        .key("audit/marker")
        .body("after".as_bytes().to_vec().into())
        .send()
        .await
        .unwrap();
    s3.put_object()
        .bucket(BUCKET)
        .key("arrived-late")
        .body("new".as_bytes().to_vec().into())
        .send()
        .await
        .unwrap();
    s3.delete_object()
        .bucket(BUCKET)
        .key("empty")
        .send()
        .await
        .unwrap();
    let restored = restore(&router, &arn, settings.clone()).await;
    assert_eq!(restored["Status"], "COMPLETED", "{restored:?}");
    assert_eq!(
        restored["CreatedResourceArn"],
        format!("arn:aws:s3:::{bucket}")
    );
    let read = s3
        .get_object()
        .bucket(&bucket)
        .key("audit/marker")
        .send()
        .await
        .unwrap();
    assert_eq!(read.metadata().unwrap()["purpose"], "audit");
    assert_eq!(read.content_type(), Some("text/plain"));
    assert_eq!(
        read.body.collect().await.unwrap().into_bytes().as_ref(),
        b"current"
    );
    assert_eq!(
        s3.list_objects_v2()
            .bucket(&bucket)
            .send()
            .await
            .unwrap()
            .contents()
            .len(),
        2
    );
    assert_eq!(
        s3.get_object()
            .bucket(&bucket)
            .key("empty")
            .send()
            .await
            .unwrap()
            .content_length(),
        Some(0)
    );
    let retry = restore(&router, &arn, settings.clone()).await;
    assert_eq!(retry["Status"], "FAILED", "{retry:?}");
    assert_eq!(
        s3.list_object_versions()
            .bucket(&bucket)
            .send()
            .await
            .unwrap()
            .versions()
            .len(),
        2
    );
}

#[tokio::test]
async fn versioning_is_required_and_an_empty_snapshot_can_disable_acl_recovery() {
    let (router, _client) = setup(false).await;
    let job = backup(&router, true).await;
    assert_eq!(job["State"], "FAILED", "{job:?}");
    let (router, client) = setup(true).await;
    let job = backup(&router, false).await;
    assert_eq!(job["State"], "COMPLETED", "{job:?}");
    let arn = string_at(&job, "RecoveryPointArn");
    let (code, output) = infer(&router, &arn, "protected").await;
    assert_eq!(code, 200, "{output:?}");
    let mut settings = output["InferredMetadata"].clone();
    assert_eq!(settings["restoreACLs"], "false");
    let bucket = string_at(&settings, "destinationBucketName");
    let restored = restore(&router, &arn, settings.clone()).await;
    assert_eq!(restored["Status"], "COMPLETED", "{restored:?}");
    assert!(client
        .list_objects_v2()
        .bucket(bucket)
        .send()
        .await
        .unwrap()
        .contents()
        .is_empty());
    settings["destinationBucketName"] = json!(BUCKET);
    assert_eq!(restore(&router, &arn, settings).await["Status"], "FAILED");
}
