// SPDX-License-Identifier: CC0-1.0

//! A backup job AWS Backup ACCEPTED is performed, and the client that waits for it sees that.
//!
//! RULE under test: **a backup job this service accepts is performed by COPYING the protected
//! resource, and this emulator copies it inside the `StartBackupJob` call — so the job has no
//! part of its backup outstanding when that call answers, and the FIRST read of it reports the
//! terminal state the backup came to, with `PercentDone` `100.0`, the bytes of the backup
//! transferred, the instant it completed and no completion still expected; the recovery point
//! it wrote is readable in the vault the backup was taken into, `COMPLETED`, on that same first
//! read.** Nothing here waits for a span, and nothing polls: the assertions are made on the
//! answer to the first read, because a job with nothing left to do owes a client no wait.
//!
//! Member and value source: `smithy_query(query="shape", shape="BackupJobState")` -> `CREATED |
//! PENDING | RUNNING | ABORTING | ABORTED | COMPLETED | FAILED | EXPIRED | PARTIAL`,
//! `smithy_query(query="shape", shape="RecoveryPointStatus")` -> `COMPLETED | PARTIAL | DELETING
//! | EXPIRED | AVAILABLE | STOPPED | CREATING`, and `smithy_query(query="operation",
//! operation="DescribeBackupJob,DescribeRecoveryPoint")` for the members each read reports.
//!
//! The rows differ along what the rule generalises over: the protected resource the backup is
//! taken of (and so the `ResourceType` derived from its ARN namespace, including the ARN forms
//! that carry no region or account) and what the backup was asked to keep beside the data —
//! nothing, a retention lifecycle with recovery-point tags, or a searchable index.
//!
//! The other side of the same rule — a job whose backup is still being performed, which only a
//! held-open backup can show — is covered by `backup_job_cancellation.rs`,
//! `recovery_point_read.rs` and their neighbours.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::vault_and_backup_job::{
    call, create_vault, router, start_job, string_at, ACCOUNT, REGION,
};

/// The `BackupJobState` a backup that was performed comes to rest in, the progress it reports
/// there, the status of the recovery point it wrote and the category AWS classes a job that
/// captured its resource in. Spelled out here rather than imported, so a wrong constant in the
/// implementation cannot make this suite pass.
const JOB_COMPLETED: &str = "COMPLETED";
const PERCENT_DONE_COMPLETE: &str = "100.0";
const RECOVERY_POINT_COMPLETED: &str = "COMPLETED";
const SUCCESS_CATEGORY: &str = "SUCCESS";

/// The role every row's backup is performed under.
fn role() -> String {
    format!("arn:aws:iam::{ACCOUNT}:role/service-role/AWSBackupDefaultServiceRole")
}

/// One row: the protected resource the backup is taken of, the `ResourceType` its ARN resolves
/// to, and what the start asks the backup to keep beside the data.
struct Row {
    case: &'static str,
    vault: &'static str,
    resource_arn: String,
    resource_type: &'static str,
    /// The members `StartBackupJob` is given beside the vault, the resource and the role.
    extras: Value,
    /// The `IndexStatus` the recovery point reports once the backup has been taken, or `None`
    /// when the backup asked for no index.
    index_status: Option<&'static str>,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "an EFS file system, nothing kept beside the data",
            vault: "taken-efs",
            resource_arn: format!(
                "arn:aws:elasticfilesystem:{REGION}:{ACCOUNT}:file-system/fs-0123456789abcdef0"
            ),
            resource_type: "EFS",
            extras: json!({}),
            index_status: None,
        },
        Row {
            case: "a DynamoDB table with a retention lifecycle and recovery-point tags",
            vault: "taken-ddb",
            resource_arn: format!("arn:aws:dynamodb:{REGION}:{ACCOUNT}:table/orders"),
            resource_type: "DynamoDB",
            extras: json!({
                "Lifecycle": { "DeleteAfterDays": 35 },
                "RecoveryPointTags": { "tier": "gold" },
            }),
            index_status: None,
        },
        Row {
            case: "an EBS volume",
            vault: "taken-ebs",
            resource_arn: format!("arn:aws:ec2:{REGION}:{ACCOUNT}:volume/vol-0123456789abcdef0"),
            resource_type: "EBS",
            extras: json!({}),
            index_status: None,
        },
        Row {
            case: "an S3 bucket, whose ARN names neither region nor account, with an index",
            vault: "taken-s3",
            resource_arn: "arn:aws:s3:::orders-archive".to_string(),
            resource_type: "S3",
            extras: json!({ "Index": "ENABLED" }),
            index_status: Some("ACTIVE"),
        },
    ]
}

/// The recovery points the vault `vault` lists.
async fn listed_points(router: &MultiServiceRouter, case: &str, vault: &str) -> Vec<Value> {
    let (status, listed) = call(
        router,
        "GET",
        &format!("/backup-vaults/{vault}/recovery-points"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListRecoveryPointsByBackupVault must answer 200, got {status} {listed:?}"
    );
    listed["RecoveryPoints"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// RULE: the backup the start accepted has been taken by the time that call answers, so the
/// first read of the job reports the terminal state it came to and the first read of the point
/// it wrote reports that point completed.
#[tokio::test]
async fn an_accepted_backup_job_is_completed_on_the_first_read_of_it() {
    let router = router();

    for row in rows() {
        let case = row.case;
        let (status, created) = create_vault(&router, row.vault, "{}").await;
        assert_eq!(
            status, 200,
            "setup {case:?}: expected CreateBackupVault 200, got {status} {created:?}"
        );

        let mut request = json!({
            "BackupVaultName": row.vault,
            "ResourceArn": row.resource_arn,
            "IamRoleArn": role(),
        });
        for (member, value) in row
            .extras
            .as_object()
            .expect("the row's extra members are an object")
        {
            request[member] = value.clone();
        }
        let (status, started) = start_job(&router, &request.to_string()).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected StartBackupJob 200, got {status} {started:?}"
        );
        let job_id = string_at(&started, "BackupJobId");
        let point_arn = string_at(&started, "RecoveryPointArn");

        // THE FIRST READ, with no wait of any kind: the job has come to rest in the state its
        // backup came to, and reports how far it got and when it finished.
        let (status, described) = call(&router, "GET", &format!("/backup-jobs/{job_id}"), None)
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected DescribeBackupJob 200, got {status} {described:?}"
        );
        assert_eq!(
            (
                described.get("State").and_then(Value::as_str),
                described.get("PercentDone").and_then(Value::as_str),
                described.get("MessageCategory").and_then(Value::as_str),
            ),
            (
                Some(JOB_COMPLETED),
                Some(PERCENT_DONE_COMPLETE),
                Some(SUCCESS_CATEGORY),
            ),
            "case {case:?}: expected the job to report the backup it took, got {described:?}"
        );
        assert!(
            described.get("CompletionDate").is_some(),
            "case {case:?}: a job that has completed reports when it did, got {described:?}"
        );
        assert!(
            described.get("ExpectedCompletionDate").is_none(),
            "case {case:?}: a job that HAS completed expects no further completion, \
             got {described:?}"
        );
        assert_eq!(
            described.get("BytesTransferred"),
            described.get("BackupSizeInBytes"),
            "case {case:?}: a completed job has moved the whole backup, got {described:?}"
        );
        assert_eq!(
            (
                string_at(&described, "ResourceType"),
                string_at(&described, "ResourceArn"),
                string_at(&described, "RecoveryPointArn"),
            ),
            (
                row.resource_type.to_string(),
                row.resource_arn.clone(),
                point_arn.clone(),
            ),
            "case {case:?}: the job reports the backup it was started for, got {described:?}"
        );

        // AND THE RECOVERY POINT IT WROTE IS THERE, on the first read of it too.
        let (status, point) = call(
            &router,
            "GET",
            &format!("/backup-vaults/{}/recovery-points/{point_arn}", row.vault),
            None,
        )
        .await;
        assert_eq!(
            (status, string_at(&point, "Status")),
            (200, RECOVERY_POINT_COMPLETED.to_string()),
            "case {case:?}: the point the backup wrote is readable and completed, \
             got {status} {point:?}"
        );
        assert_eq!(
            point.get("IndexStatus").and_then(Value::as_str),
            row.index_status,
            "case {case:?}: expected IndexStatus {:?}, got {point:?}",
            row.index_status
        );
        assert_eq!(
            string_at(&point, "ResourceArn"),
            row.resource_arn,
            "case {case:?}: the point is a backup of this row's resource, got {point:?}"
        );

        // And the vault's own listing agrees with that read.
        let listed = listed_points(&router, case, row.vault).await;
        assert_eq!(
            listed
                .iter()
                .map(|held| (
                    string_at(held, "RecoveryPointArn"),
                    string_at(held, "Status")
                ))
                .collect::<Vec<_>>(),
            vec![(point_arn.clone(), RECOVERY_POINT_COMPLETED.to_string())],
            "case {case:?}: the vault lists exactly the completed point the job wrote, \
             got {listed:?}"
        );

        // The job's own listing reports the same stored job, so a client that lists rather
        // than describes is told the same thing.
        let (status, jobs) = call(
            &router,
            "GET",
            &format!("/backup-jobs?resourceArn={}", row.resource_arn),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected ListBackupJobs 200, got {status} {jobs:?}"
        );
        let listed_jobs = jobs["BackupJobs"].as_array().cloned().unwrap_or_default();
        assert_eq!(
            listed_jobs
                .iter()
                .map(|job| (string_at(job, "BackupJobId"), string_at(job, "State")))
                .collect::<Vec<_>>(),
            vec![(job_id.clone(), JOB_COMPLETED.to_string())],
            "case {case:?}: the listing reports the same completed job, got {jobs:?}"
        );
    }
}
