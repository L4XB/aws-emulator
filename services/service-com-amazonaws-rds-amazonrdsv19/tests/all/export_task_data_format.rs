// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the FORMAT an export task reports its data in, on every surface of
//! this service that answers with an export-task record.
//!
//! The rule under test: an export of a snapshot or a cluster writes its data to Amazon S3 in
//! Apache Parquet format, and the record of that export reports the format it wrote — so a
//! client that reads the export's on-disk format off the API gets the format the objects
//! really are rather than having to guess it. It is a property of the EXPORT rather than of
//! the call that reports it, so every surface answers the same value: the start that records
//! the task, the report that lists it and the cancellation that stops it.
//!
//! Amazon S3, IAM and KMS are mounted beside this service on ONE engine
//! (`rds_s3_integration::emulator`), because the export resolves its bucket, role and key
//! against them. Every call goes over the wire as a real awsQuery form POST, and every wait
//! is the poll loop this test target shares (`lifecycle_poll_loops::poll_until`) on a
//! REPORTING call.

use service_com_amazonaws_rds_amazonrdsv19::state as st;
use smithy_server_runtime::MultiServiceRouter;

use crate::db_instances::{call, expect_ok, optional_text, subtrees, text, REGION};
use crate::lifecycle_poll_loops::poll_until;
use crate::rds_s3_integration::{create_bucket, emulator, export_role_policy, kms, role};

/// The canonical account id every generated emulator presents.
const ACCOUNT: &str = "000000000000";

/// The file format Amazon RDS exports a snapshot's data to Amazon S3 in, which is what the
/// objects an export of this emulator writes carry
/// (`.gz.parquet`, as `snapshot_export_user_tables` reads them back).
const PARQUET: &str = "parquet";

/// `[(name, value.to_string()), ..]` — the query parameters of one call.
macro_rules! params {
    ($($name:expr => $value:expr),* $(,)?) => {
        [$(($name, $value.to_string())),*]
    };
}

/// `DescribeExportTasks` naming one task.
async fn read_task(router: &MultiServiceRouter, identifier: &str) -> (u16, String) {
    call(
        router,
        "DescribeExportTasks",
        &params!["ExportTaskIdentifier" => identifier],
    )
    .await
}

#[tokio::test]
async fn every_export_task_surface_reports_the_format_the_export_writes() {
    let case = "a DB snapshot exported to Amazon S3";
    let (router, _engine) = emulator();
    let instance = "emu-fmt-source";
    let snapshot = "emu-fmt-snapshot";
    let bucket = "emu-fmt-bucket";
    let task = "emu-fmt-export";

    // The source: an instance, its snapshot, and the destination the export writes to.
    expect_ok(
        case,
        call(
            &router,
            "CreateDBInstance",
            &params![
                "DBInstanceIdentifier" => instance,
                "Engine" => "mysql",
                "DBInstanceClass" => "db.t3.micro",
                "AllocatedStorage" => 20,
                "MasterUsername" => "emuadmin",
                "MasterUserPassword" => "emu-Secret-99",
                "DBName" => "appdb",
            ],
        )
        .await,
    );
    let read_instance = params!["DBInstanceIdentifier" => instance];
    poll_until(
        case,
        &format!("{instance} reaching available"),
        || call(&router, "DescribeDBInstances", &read_instance),
        |status, body| {
            status == 200
                && optional_text(body, "DBInstanceStatus").as_deref()
                    == Some(st::DB_INSTANCE_STATUS_AVAILABLE)
        },
    )
    .await;
    expect_ok(
        case,
        call(
            &router,
            "CreateDBSnapshot",
            &params![
                "DBInstanceIdentifier" => instance,
                "DBSnapshotIdentifier" => snapshot,
            ],
        )
        .await,
    );
    let read_snapshot = params!["DBSnapshotIdentifier" => snapshot];
    poll_until(
        case,
        &format!("{snapshot} reaching available"),
        || call(&router, "DescribeDBSnapshots", &read_snapshot),
        |status, body| {
            status == 200
                && optional_text(body, "Status").as_deref()
                    == Some(st::SNAPSHOT_STATUS_AVAILABLE)
        },
    )
    .await;

    create_bucket(&router, bucket, REGION).await;
    let key_id = kms(&router)
        .create_key()
        .description("the export's encryption key")
        .send()
        .await
        .expect("the emulated KMS creates the export key")
        .key_metadata()
        .map(|metadata| metadata.key_id().to_string())
        .expect("the created key reports its id");
    let role_arn = role(
        &router,
        "rds-export-format-role",
        st::EXPORT_SERVICE_PRINCIPAL,
        Some(export_role_policy(bucket)),
    )
    .await;

    // 1. The START records the task and answers with it.
    let started = expect_ok(
        case,
        call(
            &router,
            "StartExportTask",
            &params![
                "ExportTaskIdentifier" => task,
                "SourceArn" => format!("arn:aws:rds:{REGION}:{ACCOUNT}:snapshot:{snapshot}"),
                "S3BucketName" => bucket,
                "IamRoleArn" => role_arn,
                "KmsKeyId" => key_id,
            ],
        )
        .await,
    );
    assert_eq!(
        text(&started, "Format"),
        PARQUET,
        "case {case:?}: the started export reports the format it writes, got {started}"
    );

    // 2. The REPORT lists it, carrying the same format: a read cannot report less about the
    // export than the call that started it did.
    let listed = expect_ok(case, read_task(&router, task).await);
    let records = subtrees(&listed, "ExportTask");
    assert_eq!(
        records.len(),
        1,
        "case {case:?}: expected exactly one export task, got {listed}"
    );
    assert_eq!(
        text(&records[0], "Format"),
        PARQUET,
        "case {case:?}: the reported export carries the format it writes, got {listed}"
    );

    // 3. And the CANCELLATION answers the task it stopped, with the format unchanged: the
    // format is a property of the export, not of the call that reports it.
    let cancelled = expect_ok(
        case,
        call(
            &router,
            "CancelExportTask",
            &params!["ExportTaskIdentifier" => task],
        )
        .await,
    );
    assert_eq!(
        text(&cancelled, "Status"),
        st::EXPORT_TASK_STATUS_CANCELING,
        "case {case:?}: an accepted cancellation reports the transient status, got {cancelled}"
    );
    assert_eq!(
        text(&cancelled, "Format"),
        PARQUET,
        "case {case:?}: the cancelled export carries the format it wrote, got {cancelled}"
    );
}
