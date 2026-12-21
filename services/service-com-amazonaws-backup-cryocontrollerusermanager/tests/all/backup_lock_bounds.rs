// SPDX-License-Identifier: CC0-1.0

//! Direct backups must respect both inclusive bounds at acceptance.
//! https://docs.aws.amazon.com/aws-backup/latest/devguide/API_PutBackupVaultLockConfiguration.html

use crate::recovery_point_deletion::listed_points;
use crate::vault_and_backup_job::{
    call, create_vault, router, start_job, string_at, ACCOUNT, PAST_SETTLE, REGION,
};
use serde_json::json;

#[tokio::test]
async fn backup_retries_keep_the_original_decision_after_a_governance_change() {
    let router = router();
    assert_eq!(create_vault(&router, "guarded", "{}").await.0, 200);
    let path = "/backup-vaults/guarded/vault-lock";
    let first = r#"{"MinRetentionDays":7,"MaxRetentionDays":30}"#;
    assert_eq!(call(&router, "PUT", path, Some(first)).await.0, 200);
    let mut submissions = Vec::new();
    // A missing expiry also creates an indefinite point in this store.
    for days in [6, 7, 30, 31, -1, 0] {
        let mut request = json!({
            "ResourceArn":engine::emulator_arn("dynamodb",REGION,"table/orders"),
            "BackupVaultName":"guarded",
            "IamRoleArn":format!("arn:aws:iam::{ACCOUNT}:role/service-role/AWSBackupDefaultServiceRole"),
            "Lifecycle":{"DeleteAfterDays":days},
            "IdempotencyToken":format!("bounds-{days}"),
        });
        if days == 0 {
            request.as_object_mut().unwrap().remove("Lifecycle");
        }
        let (status, started) = start_job(&router, &request.to_string()).await;
        assert_eq!(status, 200, "{started:?}");
        submissions.push((days, request, started));
    }
    let second = r#"{"MinRetentionDays":31,"MaxRetentionDays":60}"#;
    assert_eq!(call(&router, "PUT", path, Some(second)).await.0, 200);
    let mut fresh = submissions[3].1.clone();
    fresh["IdempotencyToken"] = json!("fresh");
    let (status, current) = start_job(&router, &fresh.to_string()).await;
    assert_eq!(status, 200);
    assert_ne!(current["BackupJobId"], submissions[3].2["BackupJobId"]);
    tokio::time::sleep(PAST_SETTLE).await;
    let points = listed_points(&router, "guarded").await;
    assert_eq!(points.len(), 3);
    assert!(points
        .iter()
        .any(|point| point["RecoveryPointArn"] == current["RecoveryPointArn"]));
    for (days, request, started) in submissions {
        let (status, replay) = start_job(&router, &request.to_string()).await;
        assert_eq!(status, 200);
        assert_eq!(replay["BackupJobId"], started["BackupJobId"]);
        assert_eq!(replay["RecoveryPointArn"], started["RecoveryPointArn"]);
        let id = string_at(&started, "BackupJobId");
        let (status, job) = call(&router, "GET", &format!("/backup-jobs/{id}"), None).await;
        assert_eq!(status, 200);
        let allowed = (7..=30).contains(&days);
        assert_eq!(
            points
                .iter()
                .any(|point| point["RecoveryPointArn"] == started["RecoveryPointArn"]),
            allowed
        );
        if allowed {
            assert_eq!(job["State"], "COMPLETED");
        } else {
            assert_eq!(job["State"], "FAILED");
            assert!(string_at(&job, "StatusMessage")
                .to_lowercase()
                .contains("retention"));
        }
    }
    assert_eq!(listed_points(&router, "guarded").await.len(), 3);
}
