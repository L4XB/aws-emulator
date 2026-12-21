// SPDX-License-Identifier: CC0-1.0

//! A copy outside the destination's retention window cannot produce a recovery point.
//! https://docs.aws.amazon.com/aws-backup/latest/devguide/API_PutBackupVaultLockConfiguration.html

use crate::recovery_point_deletion::{completed_point, listed_points};
use crate::vault_and_backup_job::{
    call, create_vault, router, string_at, ACCOUNT, PAST_SETTLE, REGION,
};
use serde_json::json;

#[tokio::test]
async fn copies_apply_inclusive_retention_limits_without_phantom_points() {
    let router = router();
    for vault in ["source", "target"] {
        assert_eq!(create_vault(&router, vault, "{}").await.0, 200);
    }
    let source = completed_point(
        &router,
        "source",
        &engine::emulator_arn("dynamodb", REGION, "table/orders"),
    )
    .await;
    let (status, lock) = call(
        &router,
        "PUT",
        "/backup-vaults/target/vault-lock",
        Some(r#"{"MinRetentionDays":7,"MaxRetentionDays":30}"#),
    )
    .await;
    assert_eq!(status, 200, "{lock:?}");
    let target = engine::emulator_arn("backup", REGION, "backup-vault:target");
    let mut ids = Vec::new();
    for days in [6, 7, 30, 31, -1, 0] {
        let mut request = json!({"RecoveryPointArn":source,"SourceBackupVaultName":"source",
            "DestinationBackupVaultArn":target,"Lifecycle":{"DeleteAfterDays":days},
            "IamRoleArn":format!("arn:aws:iam::{ACCOUNT}:role/service-role/AWSBackupDefaultServiceRole"),
            "IdempotencyToken":format!("retention-{days}")});
        if days == 0 {
            request.as_object_mut().unwrap().remove("Lifecycle");
        }
        let request = request.to_string();
        let (code, body) = call(&router, "PUT", "/copy-jobs", Some(&request)).await;
        assert_eq!(code, 200, "{body:?}");
        let id = string_at(&body, "CopyJobId");
        let (code, replay) = call(&router, "PUT", "/copy-jobs", Some(&request)).await;
        assert_eq!(code, 200);
        assert_eq!(string_at(&replay, "CopyJobId"), id);
        ids.push((days, id));
    }
    tokio::time::sleep(PAST_SETTLE).await;
    let points = listed_points(&router, "target").await;
    for (days, id) in ids {
        let (status, body) = call(&router, "GET", &format!("/copy-jobs/{id}"), None).await;
        assert_eq!(status, 200);
        let job = &body["CopyJob"];
        assert_eq!(job["SourceRecoveryPointArn"], source);
        assert_eq!(job["DestinationBackupVaultArn"], target);
        assert!(job["CompletionDate"].is_number());
        if (7..=30).contains(&days) {
            assert_eq!(job["State"], "COMPLETED");
            let arn = string_at(job, "DestinationRecoveryPointArn");
            assert!(points.iter().any(|point| point["RecoveryPointArn"] == arn));
        } else {
            assert_eq!(job["State"], "FAILED", "retention {days}");
            assert!(job["DestinationRecoveryPointArn"].is_null());
            assert!(string_at(job, "StatusMessage")
                .to_lowercase()
                .contains("retention"));
        }
    }
    assert_eq!(points.len(), 2);
    assert_eq!(listed_points(&router, "source").await.len(), 1);
}
