// SPDX-License-Identifier: CC0-1.0

//! A new backup must fit the receiving vault's retention bounds.
//! See https://docs.aws.amazon.com/aws-backup/latest/APIReference/API_PutBackupVaultLockConfiguration.html

use super::vault_and_backup_job::{
    call, call_reported, create_vault, router, start_job, ACCOUNT, REGION,
};
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

const VAULT: &str = "retention-test";

fn request(days: Option<i64>) -> Value {
    let mut body = json!({
        "BackupVaultName": VAULT,
        "ResourceArn": format!("arn:aws:elasticfilesystem:{REGION}:{ACCOUNT}:file-system/fs-12345678"),
        "IamRoleArn": format!("arn:aws:iam::{ACCOUNT}:role/service-role/AWSBackupDefaultServiceRole")
    });
    if let Some(days) = days {
        body["Lifecycle"] = json!({"DeleteAfterDays": days});
    }
    body
}

async fn lock(router: &MultiServiceRouter, limits: Value) {
    let (status, body) = call(
        router,
        "PUT",
        &format!("/backup-vaults/{VAULT}/vault-lock"),
        Some(&limits.to_string()),
    )
    .await;
    assert_eq!(status, 200, "{body}");
}

async fn stored(router: &MultiServiceRouter, expected: usize) {
    for (path, member) in [
        ("/backup-jobs".to_owned(), "BackupJobs"),
        (
            format!("/backup-vaults/{VAULT}/recovery-points"),
            "RecoveryPoints",
        ),
    ] {
        let (status, body) = call(router, "GET", &path, None).await;
        assert_eq!(status, 200, "{body}");
        assert_eq!(
            body[member].as_array().unwrap().len(),
            expected,
            "{member}: {body}"
        );
    }
}

async fn check(router: &MultiServiceRouter, input: Value, allowed: bool) -> Value {
    let (status, kind, body) =
        call_reported(router, "PUT", "/backup-jobs", Some(&input.to_string())).await;
    if allowed {
        assert_eq!(status, 200, "{input} => {body}");
        assert!(body["BackupJobId"].is_string() && body["RecoveryPointArn"].is_string());
    } else {
        assert_eq!(status, 400, "{input} => {body}");
        assert_eq!(kind, "InvalidParameterValueException");
        assert!(
            body["Message"]
                .as_str()
                .unwrap()
                .to_lowercase()
                .contains("retention"),
            "{body}"
        );
        assert!(body.get("BackupJobId").is_none() && body.get("RecoveryPointArn").is_none());
    }
    body
}

#[tokio::test]
async fn inclusive_bounds_gate_only_new_jobs_in_the_receiving_vault() {
    let router = router();
    assert_eq!(create_vault(&router, VAULT, "{}").await.0, 200);
    assert_eq!(create_vault(&router, "other-vault", "{}").await.0, 200);
    lock(
        &router,
        json!({"MinRetentionDays":14,"MaxRetentionDays":45}),
    )
    .await;
    for days in [13, 46] {
        check(&router, request(Some(days)), false).await;
    }
    stored(&router, 0).await;
    for days in [14, 28, 45] {
        check(&router, request(Some(days)), true).await;
    }
    stored(&router, 3).await;
    let mut other = request(Some(13));
    other["BackupVaultName"] = json!("other-vault");
    check(&router, other, true).await;
}

#[tokio::test]
async fn one_sided_bounds_and_no_expiration() {
    let router = router();
    assert_eq!(create_vault(&router, VAULT, "{}").await.0, 200);
    let mut indefinite = request(Some(-1));
    indefinite["Lifecycle"]["MoveToColdStorageAfterDays"] = json!(-1);
    lock(&router, json!({"MinRetentionDays":7})).await;
    check(&router, request(Some(6)), false).await;
    check(&router, request(Some(50)), true).await;
    check(&router, request(None), true).await;
    check(&router, indefinite.clone(), true).await;
    lock(&router, json!({"MaxRetentionDays":30})).await;
    check(&router, request(Some(1)), true).await;
    check(&router, request(Some(31)), false).await;
    check(&router, request(None), false).await;
    check(&router, indefinite, false).await;
    stored(&router, 4).await;
}

#[tokio::test]
async fn a_policy_change_preserves_replays_and_a_refusal_consumes_no_token() {
    let router = router();
    assert_eq!(create_vault(&router, VAULT, "{}").await.0, 200);
    let mut input = request(Some(10));
    input["IdempotencyToken"] = json!("before");
    let started = check(&router, input.clone(), true).await;
    lock(
        &router,
        json!({"MinRetentionDays":17,"MaxRetentionDays":17}),
    )
    .await;
    let (status, replay) = start_job(&router, &input.to_string()).await;
    assert_eq!(status, 200);
    assert_eq!(started["BackupJobId"], replay["BackupJobId"]);
    assert_eq!(started["RecoveryPointArn"], replay["RecoveryPointArn"]);
    input["IdempotencyToken"] = json!("after");
    check(&router, input.clone(), false).await;
    stored(&router, 1).await;
    input["Lifecycle"]["DeleteAfterDays"] = json!(17);
    check(&router, input, true).await;
    stored(&router, 2).await;
}

#[tokio::test]
async fn a_cooling_off_period_does_not_suspend_the_bounds() {
    let router = router();
    assert_eq!(create_vault(&router, VAULT, "{}").await.0, 200);
    lock(
        &router,
        json!({"ChangeableForDays":5,"MinRetentionDays":21,"MaxRetentionDays":30}),
    )
    .await;
    check(&router, request(Some(20)), false).await;
    check(&router, request(Some(31)), false).await;
    check(&router, request(Some(21)), true).await;
    stored(&router, 1).await;
}
