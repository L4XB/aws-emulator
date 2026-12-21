// SPDX-License-Identifier: CC0-1.0

//! Real service calls. Only the time of a sweep comes from the test.
use crate::vault_and_backup_job::{call, create_vault, string_at, REGION};
use aws_sdk_s3::types::{
    BucketLocationConstraint, BucketVersioningStatus, CreateBucketConfiguration,
    VersioningConfiguration,
};

use serde_json::{json, Value};
use service_com_amazonaws_backup_cryocontrollerusermanager::{state::plan_clock, EmulatedService};
use smithy_server_runtime::{EmbeddedEmulator, MultiServiceRouter};
use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};

// A historical date detects accidental settlement by the host clock.
const SUNDAY: u64 = 1_704_585_600;
const BUCKET: &str = "source-audit-archive";
const SELECTION: &str = "/restore-testing/plans/drill/selections/source";
const HOUR: u64 = 3600;

struct Guest {
    engine: Arc<engine::InMemoryEngine>,
    router: MultiServiceRouter,
    callback: EmbeddedEmulator,
    s3: aws_sdk_s3::Client,
}

impl Guest {
    async fn new(region: &str) -> Self {
        let engine = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(engine.clone()));
        router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
            engine.clone(),
        ));
        router.register_service(
            service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(
                engine.clone(),
            ),
        );
        let callback = EmbeddedEmulator::from_router(router.clone());
        let s3 = service_common::s3_client::s3_client(&callback, region);
        s3.create_bucket()
            .bucket(BUCKET)
            .create_bucket_configuration(
                CreateBucketConfiguration::builder()
                    .location_constraint(BucketLocationConstraint::from(region))
                    .build(),
            )
            .send()
            .await
            .unwrap();
        {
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

        let guest = Self {
            engine,
            router,
            s3,
            callback,
        };
        guest.tick(0).await;
        assert_eq!(create_vault(&guest.router, "protected", "{}").await.0, 200);
        guest
    }

    async fn tick(&self, n: u64) {
        plan_clock::advance(
            &self.engine,
            &self.callback,
            UNIX_EPOCH + Duration::from_secs(SUNDAY + n),
        )
        .await
        .unwrap();
    }

    async fn api(&self, method: &str, path: &str, body: Option<Value>) -> Value {
        let raw = body.map(|v| v.to_string());
        let (code, data) = call(&self.router, method, path, raw.as_deref()).await;
        assert!(
            (200..300).contains(&code),
            "{method} {path}: {code} {data:?}"
        );
        data
    }

    async fn put(&self, bucket: &str, value: &str) {
        self.s3
            .put_object()
            .bucket(bucket)
            .key("audit")
            .body(value.as_bytes().to_vec().into())
            .send()
            .await
            .unwrap();
    }

    async fn read(&self, bucket: &str) -> Vec<u8> {
        self.s3
            .get_object()
            .bucket(bucket)
            .key("audit")
            .send()
            .await
            .unwrap()
            .body
            .collect()
            .await
            .unwrap()
            .into_bytes()
            .to_vec()
    }

    async fn configure(&self, trusted: bool) -> String {
        let iam = service_common::iam_client::iam_client_through(&self.callback, REGION);
        let role=iam.create_role().role_name("Archive").assume_role_policy_document(json!({
            "Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"Service":"backup.amazonaws.com"},"Action":"sts:AssumeRole"}]}).to_string()).send().await.unwrap();
        let role = role.role().unwrap().arn();
        let source = format!("arn:aws:s3:::{BUCKET}");
        let rule = json!({"RuleName":"audit","TargetBackupVaultName":"protected","ScheduleExpression":"cron(0 1 * * ? *)",
            "StartWindowMinutes":60,"CompletionWindowMinutes":180,"Lifecycle":{"DeleteAfterDays":30}});
        let plan = self
            .api(
                "PUT",
                "/backup/plans",
                Some(json!({"BackupPlan":{"BackupPlanName":"source","Rules":[rule]}})),
            )
            .await;
        self.api(
            "PUT",
            &format!(
                "/backup/plans/{}/selections",
                string_at(&plan, "BackupPlanId")
            ),
            Some(json!({"BackupSelection":{
            "SelectionName":"source","IamRoleArn":role,"Resources":[&source]}})),
        )
        .await;
        let vault = engine::emulator_arn("backup", REGION, "backup-vault:protected");
        let test=self.api("PUT","/restore-testing/plans",Some(json!({"RestoreTestingPlan":{
           "RestoreTestingPlanName":"drill","RecoveryPointSelection":{"Algorithm":"LATEST_WITHIN_WINDOW",
           "IncludeVaults":[vault],"RecoveryPointTypes":["SNAPSHOT"],"SelectionWindowDays":14},
           "ScheduleExpression":"cron(0 4 * * ? *)","ScheduleExpressionTimezone":"UTC","StartWindowHours":3}}))).await;
        let assigned = if trusted {
            role.to_string()
        } else {
            format!("{role}Missing")
        };
        self.api("PUT","/restore-testing/plans/drill/selections",Some(json!({"RestoreTestingSelection":{
           "RestoreTestingSelectionName":"source","IamRoleArn":assigned,"ProtectedResourceType":"S3",
           "ProtectedResourceArns":[source],"ValidationWindowHours":8}}))).await;
        self.put(BUCKET, "snapshot").await;
        self.tick(HOUR).await;
        let due = self.api("GET", "/backup-jobs", None).await;
        assert_eq!(due["BackupJobs"][0]["State"], "CREATED", "{due}");
        self.tick(HOUR + 1).await;
        self.put(BUCKET, "changed").await;
        string_at(&test, "RestoreTestingPlanArn")
    }

    async fn list(&self) -> Vec<Value> {
        self.api("GET", "/restore-jobs", None).await["RestoreJobs"]
            .as_array()
            .unwrap()
            .clone()
    }

    async fn job(&self) -> Value {
        let jobs = self.list().await;
        assert_eq!(jobs.len(), 1);
        self.api(
            "GET",
            &format!("/restore-jobs/{}", string_at(&jobs[0], "RestoreJobId")),
            None,
        )
        .await
    }
}

const AT: u64 = 4 * HOUR;

#[tokio::test]
async fn validation_retires_only_the_original_test_bucket() {
    let g = Guest::new(REGION).await;
    let plan = g.configure(true).await;
    g.tick(AT - 1).await;
    assert!(g.list().await.is_empty());
    g.tick(AT).await;
    g.tick(AT).await;
    let job = g.job().await;
    assert_eq!(job["Status"], "PENDING", "{job}");
    assert_eq!(job["CreatedBy"]["RestoreTestingPlanArn"], plan);
    let path = format!(
        "/restore-jobs/{}/validations",
        string_at(&job, "RestoreJobId")
    );
    let success = json!({"ValidationStatus":"SUCCESSFUL","ValidationStatusMessage":"ok"});
    assert_eq!(
        call(&g.router, "PUT", &path, Some(&success.to_string()))
            .await
            .0,
        400
    );
    g.tick(AT + 4).await;
    let job = g.job().await;
    assert_eq!(job["ValidationStatus"], "VALIDATING");
    let arn = string_at(&job, "CreatedResourceArn");
    let target = arn.strip_prefix("arn:aws:s3:::").unwrap();
    assert_eq!(g.read(target).await, b"snapshot");
    g.api("PUT", &path, Some(success.clone())).await;
    assert_eq!(
        call(&g.router, "PUT", &path, Some(&success.to_string()))
            .await
            .0,
        400
    );
    g.api("DELETE", SELECTION, None).await;
    g.tick(AT + 5).await;
    assert_eq!(g.job().await["DeletionStatus"], "SUCCESSFUL");
    assert!(g.s3.head_bucket().bucket(target).send().await.is_err());
    assert_eq!(g.read(BUCKET).await, b"changed");
}

#[tokio::test]
async fn new_object_version_prevents_any_cleanup_after_timeout() {
    let g = Guest::new(REGION).await;
    g.configure(true).await;
    g.tick(AT + 4).await;
    let arn = string_at(&g.job().await, "CreatedResourceArn");
    let target = arn.strip_prefix("arn:aws:s3:::").unwrap();
    g.put(target, "external").await;
    g.tick(AT + 8 * HOUR + 3).await;
    let job = g.job().await;
    assert_eq!(job["ValidationStatus"], "TIMED_OUT");
    assert_eq!(job["DeletionStatus"], "FAILED");
    assert_eq!(g.read(target).await, b"external");
    assert_eq!(
        g.s3.list_object_versions()
            .bucket(target)
            .send()
            .await
            .unwrap()
            .versions()
            .len(),
        2
    );
}

#[tokio::test]
async fn removed_selection_and_missing_role_have_distinct_outcomes() {
    for trusted in [true, false] {
        let g = Guest::new(REGION).await;
        g.configure(trusted).await;
        if trusted {
            g.api("DELETE", SELECTION, None).await;
        }
        g.tick(AT + 10).await;
        if trusted {
            assert!(g.list().await.is_empty());
        } else {
            assert_eq!(g.job().await["Status"], "FAILED");
        }
        assert_eq!(g.s3.list_buckets().send().await.unwrap().buckets().len(), 1);
    }
}

#[tokio::test]
async fn bucket_in_another_region_is_not_a_source_for_this_vault() {
    let g = Guest::new("eu-central-1").await;
    g.configure(true).await;
    g.tick(AT + 4).await;
    let jobs = g.api("GET", "/backup-jobs", None).await;
    assert_eq!(jobs["BackupJobs"][0]["State"], "FAILED", "{jobs}");
    assert!(g.list().await.is_empty());
}
