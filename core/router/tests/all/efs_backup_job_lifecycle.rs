// SPDX-License-Identifier: CC0-1.0

//! An accepted backup of an Amazon EFS file system RUNS: the job leaves its transient state for
//! the terminal one, and the recovery point it writes becomes readable and outlives its source.
//!
//! RULE under test: **a backup job AWS Backup accepts is performed — it leaves the non-terminal
//! `CREATED` state for the terminal state the backup came to once the clock makes that
//! transition due, reporting `PercentDone` `100.0`, a `CompletionDate`, `BytesTransferred` equal
//! to the size the backup reports and the success message category, and expecting no further
//! completion; the recovery point it named reaches `COMPLETED` in the vault the backup was taken
//! into and is listed there; and that point is a record of the resource as it WAS, so deleting
//! the protected resource afterwards leaves it exactly where it is.** Nothing is echoed from the
//! request: every value asserted is read back through AWS Backup's own reads, and the protected
//! resource is created, read and deleted through Amazon EFS's own wire.
//!
//! Member and value source: `smithy_query(query="shape", shape="BackupJobState")` -> `CREATED |
//! PENDING | RUNNING | ABORTING | ABORTED | COMPLETED | FAILED | EXPIRED | PARTIAL`,
//! `smithy_query(query="shape", shape="RecoveryPointStatus")` -> `COMPLETED | PARTIAL | DELETING
//! | EXPIRED | AVAILABLE | STOPPED | CREATING`, and `smithy_query(query="operation",
//! operation="DescribeBackupJob,DescribeRecoveryPoint")` for the members each read reports.
//!
//! Why this suite lives beside the router: the protected resource belongs to Amazon EFS, the
//! role the backup runs under belongs to IAM and the job and its recovery point belong to AWS
//! Backup, so three crates have to agree for the rule to hold. Every resource below is created
//! through the real operation of the service that owns it on ONE shared engine.
//!
//! The rows differ along what the rule generalises over: what the backup was asked to keep
//! beside the data (nothing, recovery-point tags with a retention lifecycle, a searchable index)
//! and whether the source file system carries tags of its own.
//!
//! Nothing here sleeps for a span and nothing is asserted about elapsed time: every wait ends on
//! its CONDITION, and its deadline is only a safety net so a condition that is never reached
//! fails this test instead of hanging it.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request below is signed for, and so the Region of every ARN the services
/// mint.
const REGION: &str = "us-west-2";

/// How long a wait for a condition may run before this suite calls it a failure, and how long it
/// leaves between two looks. Far above every clock-owed span involved, so a loaded host cannot
/// decide an outcome.
const DEADLINE: Duration = Duration::from_secs(120);
const LOOK_AGAIN_AFTER: Duration = Duration::from_millis(25);

/// The `BackupJobState` values a started job comes to rest in, and the terminal state a backup
/// that was performed reaches; the progress it reports there, the status of the recovery point
/// it wrote and the message category AWS classes a job that captured its resource in. Spelled
/// out here rather than imported, so a wrong constant in the implementation cannot make this
/// suite pass.
const TERMINAL_JOB_STATES: &[&str] = &["COMPLETED", "FAILED", "ABORTED", "EXPIRED", "PARTIAL"];
const JOB_COMPLETED: &str = "COMPLETED";
const PERCENT_DONE_COMPLETE: &str = "100.0";
const RECOVERY_POINT_COMPLETED: &str = "COMPLETED";
const SUCCESS_CATEGORY: &str = "SUCCESS";

/// AWS Backup's `ResourceType` for an Amazon EFS file system (`GetSupportedResourceTypes`: `EFS`
/// for Amazon Elastic File System).
const RESOURCE_TYPE_EFS: &str = "EFS";

/// Amazon EFS's signing name (what routes a request to it) and the prefix its model binds its
/// operations under.
const EFS_SIGNING_NAME: &str = "elasticfilesystem";
const EFS_PREFIX: &str = "/2015-02-01";

/// The lifecycle state Amazon EFS reports for a file system that is ready for use (model enum
/// `LifeCycleState`).
const EFS_AVAILABLE: &str = "available";

/// A SigV4 `Authorization` whose credential scope names `signing_name`, which is what routes the
/// request; the signature itself is never checked by this harness.
fn authorization(signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}\
         /aws4_request, SignedHeaders=host, Signature=0000"
    )
}

/// One restJson1 call to the service `signing_name` serves: a METHOD and a PATH, answered with
/// the HTTP status and the parsed body.
async fn rest(
    router: &MultiServiceRouter,
    signing_name: &str,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let mut builder = http::Request::builder()
        .method(method)
        .uri(format!("https://{signing_name}.{REGION}.amazonaws.com{path}"))
        .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
        .header("authorization", authorization(signing_name));
    let payload = match &body {
        Some(value) => {
            builder = builder.header("content-type", "application/json");
            Bytes::from(serde_json::to_vec(value).expect("the test body serializes"))
        }
        None => Bytes::new(),
    };
    let request = builder.body(payload).expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let answered = response.into_body();
    let parsed = if answered.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&answered)
            .unwrap_or_else(|_| json!({ "__unparsed": String::from_utf8_lossy(&answered) }))
    };
    (status, parsed)
}

/// One Amazon EFS call.
async fn efs(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> (u16, Value) {
    rest(router, EFS_SIGNING_NAME, method, path, body).await
}

/// One AWS Backup call.
async fn backup(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> (u16, Value) {
    rest(router, "backup", method, path, body).await
}

/// One awsQuery call to IAM that has to succeed, answered with its XML body.
async fn iam(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    parameters: &[(&str, &str)],
) -> String {
    let mut body = format!("Action={action}&Version=2010-05-08");
    for (name, value) in parameters {
        body.push('&');
        body.push_str(&crate::query_wire::form_encode(name));
        body.push('=');
        body.push_str(&crate::query_wire::form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", "iam.amazonaws.com")
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization("iam"))
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let text = String::from_utf8_lossy(response.body()).to_string();
    assert_eq!(
        status, 200,
        "case {case:?}: iam {action} must answer 200, got {status} with {text}"
    );
    text
}

/// The role AWS Backup performs a row's backup under: trusted by the service principal AWS
/// Backup assumes its service role as, carrying the AWS-managed policy AWS publishes for the
/// backup half of that role (AWS Backup, *Managed policies*,
/// `AWSBackupServiceRolePolicyForBackup`). Answers its ARN, as IAM minted it.
async fn backup_role(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    let trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": "backup.amazonaws.com" },
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string();
    let created = iam(
        router,
        case,
        "CreateRole",
        &[("RoleName", name), ("AssumeRolePolicyDocument", &trust)],
    )
    .await;
    iam(
        router,
        case,
        "AttachRolePolicy",
        &[
            ("RoleName", name),
            (
                "PolicyArn",
                "arn:aws:iam::aws:policy/service-role/AWSBackupServiceRolePolicyForBackup",
            ),
        ],
    )
    .await;
    crate::query_wire::opt_element(&created, "Arn")
        .unwrap_or_else(|| panic!("case {case:?}: no <Arn> in {created}"))
}

/// The one file system Amazon EFS reports for `file_system_id`, or `Value::Null` when it reports
/// none.
async fn reported_file_system(router: &MultiServiceRouter, file_system_id: &str) -> Value {
    let (status, read) = efs(
        router,
        "GET",
        &format!("{EFS_PREFIX}/file-systems?FileSystemId={file_system_id}"),
        None,
    )
    .await;
    if status != 200 {
        return Value::Null;
    }
    read["FileSystems"][0].clone()
}

/// A file system of this account, polled through Amazon EFS's own read until that service
/// reports it `available`. Answers its id and its ARN, both as Amazon EFS minted them.
async fn available_file_system(
    router: &MultiServiceRouter,
    case: &str,
    creation_token: &str,
    tags: Value,
) -> (String, String) {
    let (status, created) = efs(
        router,
        "POST",
        &format!("{EFS_PREFIX}/file-systems"),
        Some(json!({ "CreationToken": creation_token, "Tags": tags })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: CreateFileSystem must answer 201, got {status} with {created}"
    );
    let file_system_id = created["FileSystemId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no FileSystemId in {created}"))
        .to_string();
    let file_system_arn = created["FileSystemArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no FileSystemArn in {created}"))
        .to_string();

    let until = Instant::now() + DEADLINE;
    loop {
        let reported = reported_file_system(router, &file_system_id).await;
        if reported["LifeCycleState"] == json!(EFS_AVAILABLE) {
            return (file_system_id, file_system_arn);
        }
        assert!(
            Instant::now() < until,
            "case {case:?}: the file system never became {EFS_AVAILABLE}, last read {reported}"
        );
        tokio::task::yield_now().await;
        std::thread::sleep(LOOK_AGAIN_AFTER);
    }
}

/// The backup job `job_id` once AWS Backup reports it in a terminal state, looked for again
/// until it does or until [`DEADLINE`] passes.
async fn settled_backup_job(router: &MultiServiceRouter, case: &str, job_id: &str) -> Value {
    let until = Instant::now() + DEADLINE;
    loop {
        let (status, read) = backup(router, "GET", &format!("/backup-jobs/{job_id}"), None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeBackupJob must answer 200, got {status} with {read}"
        );
        if read["State"]
            .as_str()
            .is_some_and(|state| TERMINAL_JOB_STATES.contains(&state))
        {
            return read;
        }
        assert!(
            Instant::now() < until,
            "case {case:?}: the backup job never left its transient state, last read {read}"
        );
        tokio::task::yield_now().await;
        std::thread::sleep(LOOK_AGAIN_AFTER);
    }
}

/// The recovery point `recovery_point_arn` as the vault `vault` reports it, looked for again
/// until that read answers 200 or until [`DEADLINE`] passes: the point is written by the same
/// job, so this waits for the vault to hold it rather than for a span.
async fn settled_recovery_point(
    router: &MultiServiceRouter,
    case: &str,
    vault: &str,
    recovery_point_arn: &str,
) -> Value {
    let until = Instant::now() + DEADLINE;
    loop {
        let (status, read) = backup(
            router,
            "GET",
            &format!("/backup-vaults/{vault}/recovery-points/{recovery_point_arn}"),
            None,
        )
        .await;
        if status == 200 {
            return read;
        }
        assert!(
            Instant::now() < until,
            "case {case:?}: the recovery point never became readable, last answer {status} {read}"
        );
        tokio::task::yield_now().await;
        std::thread::sleep(LOOK_AGAIN_AFTER);
    }
}

/// The recovery points the vault `vault` lists.
async fn listed_points(router: &MultiServiceRouter, case: &str, vault: &str) -> Vec<Value> {
    let (status, read) = backup(
        router,
        "GET",
        &format!("/backup-vaults/{vault}/recovery-points"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListRecoveryPointsByBackupVault must answer 200, got {status} with {read}"
    );
    read["RecoveryPoints"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// One row: the estate it works on, what the backup is asked to keep beside the data, and what
/// the source file system carries.
struct Row {
    case: &'static str,
    /// The `CreationToken` the file system is created with, and the vault and role names of the
    /// row — each row works on its own estate, so no row can be satisfied by another's.
    token: &'static str,
    vault: &'static str,
    role: &'static str,
    /// The tags the SOURCE file system carries, as Amazon EFS takes them.
    source_tags: Value,
    /// The members `StartBackupJob` is given beside the vault, the resource and the role.
    extras: Value,
    /// The `IndexStatus` the recovery point must report once the backup has finished, or `None`
    /// when the backup asked for no index.
    index_status: Option<&'static str>,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a backup that keeps nothing beside the data",
            token: "efs-backup-plain",
            vault: "efs-backup-plain-vault",
            role: "EfsBackupPlainRole",
            source_tags: json!([]),
            extras: json!({}),
            index_status: None,
        },
        Row {
            case: "a backup with recovery-point tags and a retention lifecycle",
            token: "efs-backup-tagged",
            vault: "efs-backup-tagged-vault",
            role: "EfsBackupTaggedRole",
            source_tags: json!([{ "Key": "Name", "Value": "books" }]),
            extras: json!({
                "RecoveryPointTags": { "tier": "gold" },
                "Lifecycle": { "DeleteAfterDays": 35 },
            }),
            index_status: None,
        },
        Row {
            case: "a backup that also builds a searchable index",
            token: "efs-backup-indexed",
            vault: "efs-backup-indexed-vault",
            role: "EfsBackupIndexedRole",
            source_tags: json!([{ "Key": "Name", "Value": "ledgers" }]),
            extras: json!({ "Index": "ENABLED" }),
            index_status: Some("ACTIVE"),
        },
    ]
}

/// RULE: the backup AWS Backup accepted is performed — the job reaches the terminal state the
/// work came to and reports how far it got, and the recovery point it wrote is readable in its
/// vault and outlives the file system it was taken of.
#[tokio::test]
async fn an_accepted_efs_backup_job_reaches_its_terminal_state_and_lands_its_recovery_point() {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = aws_emulator_router::build_router(engine);
    router.set_request_authentication(false);

    for row in rows() {
        let case = row.case;
        let role_arn = backup_role(&router, case, row.role).await;
        let (file_system_id, file_system_arn) =
            available_file_system(&router, case, row.token, row.source_tags.clone()).await;

        let (status, vault) = backup(
            &router,
            "PUT",
            &format!("/backup-vaults/{}", row.vault),
            Some(json!({})),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateBackupVault must answer 200, got {status} with {vault}"
        );

        let mut request = json!({
            "BackupVaultName": row.vault,
            "ResourceArn": file_system_arn,
            "IamRoleArn": role_arn,
        });
        for (member, value) in row
            .extras
            .as_object()
            .expect("the row's extra members are an object")
        {
            request[member] = value.clone();
        }
        let (status, started) = backup(&router, "PUT", "/backup-jobs", Some(request)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: StartBackupJob must answer 200, got {status} with {started}"
        );
        let job_id = started["BackupJobId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no BackupJobId in {started}"))
            .to_string();
        let point_arn = started["RecoveryPointArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no RecoveryPointArn in {started}"))
            .to_string();

        // THE JOB LEAVES ITS TRANSIENT STATE: the clock owes it the terminal state the backup
        // came to, and the read reports that state with how far the job got.
        let settled = settled_backup_job(&router, case, &job_id).await;
        assert_eq!(
            settled["State"],
            json!(JOB_COMPLETED),
            "case {case:?}: expected State {JOB_COMPLETED}, got {settled}"
        );
        assert_eq!(
            settled["PercentDone"],
            json!(PERCENT_DONE_COMPLETE),
            "case {case:?}: expected PercentDone {PERCENT_DONE_COMPLETE}, got {settled}"
        );
        assert_eq!(
            settled["MessageCategory"],
            json!(SUCCESS_CATEGORY),
            "case {case:?}: expected MessageCategory {SUCCESS_CATEGORY}, got {settled}"
        );
        assert!(
            settled["CompletionDate"].is_number(),
            "case {case:?}: a job that has completed reports when it did, got {settled}"
        );
        assert_eq!(
            settled["BytesTransferred"], settled["BackupSizeInBytes"],
            "case {case:?}: a completed job has moved the whole backup, got {settled}"
        );
        assert_eq!(
            settled["ResourceType"],
            json!(RESOURCE_TYPE_EFS),
            "case {case:?}: expected ResourceType {RESOURCE_TYPE_EFS}, got {settled}"
        );
        assert_eq!(
            settled["ResourceArn"],
            json!(file_system_arn.clone()),
            "case {case:?}: the job is about the file system it was started for, got {settled}"
        );
        assert_eq!(
            settled["RecoveryPointArn"],
            json!(point_arn.clone()),
            "case {case:?}: the job names the point the start answered with, got {settled}"
        );
        assert!(
            settled["ExpectedCompletionDate"].is_null(),
            "case {case:?}: a job that HAS completed expects no further completion, got {settled}"
        );

        // AND THE RECOVERY POINT IT WROTE IS THERE: the vault reports it COMPLETED, about the
        // same resource, and the vault's own listing agrees with that read.
        let point = settled_recovery_point(&router, case, row.vault, &point_arn).await;
        assert_eq!(
            point["Status"],
            json!(RECOVERY_POINT_COMPLETED),
            "case {case:?}: expected Status {RECOVERY_POINT_COMPLETED}, got {point}"
        );
        assert_eq!(
            point["ResourceArn"],
            json!(file_system_arn.clone()),
            "case {case:?}: the point is a backup of the file system, got {point}"
        );
        assert_eq!(
            point["ResourceType"],
            json!(RESOURCE_TYPE_EFS),
            "case {case:?}: expected ResourceType {RESOURCE_TYPE_EFS}, got {point}"
        );
        assert_eq!(
            point["IndexStatus"],
            row.index_status.map_or(Value::Null, |status| json!(status)),
            "case {case:?}: expected IndexStatus {:?}, got {point}",
            row.index_status
        );
        let listed = listed_points(&router, case, row.vault).await;
        assert_eq!(
            listed
                .iter()
                .map(|held| held["RecoveryPointArn"].clone())
                .collect::<Vec<_>>(),
            vec![json!(point_arn.clone())],
            "case {case:?}: the vault lists exactly the point the job wrote, got {listed:?}"
        );

        // AND IT OUTLIVES ITS SOURCE: a recovery point describes the resource as it WAS, so
        // deleting the file system in Amazon EFS leaves the point exactly where it is.
        let (status, deleted) = efs(
            &router,
            "DELETE",
            &format!("{EFS_PREFIX}/file-systems/{file_system_id}"),
            None,
        )
        .await;
        assert_eq!(
            status, 204,
            "case {case:?}: DeleteFileSystem must answer 204, got {status} with {deleted}"
        );
        let until = Instant::now() + DEADLINE;
        loop {
            let reported = reported_file_system(&router, &file_system_id).await;
            if reported.is_null() {
                break;
            }
            assert!(
                Instant::now() < until,
                "case {case:?}: Amazon EFS never released the file system, last read {reported}"
            );
            tokio::task::yield_now().await;
            std::thread::sleep(LOOK_AGAIN_AFTER);
        }
        let (status, after) = backup(
            &router,
            "GET",
            &format!("/backup-vaults/{}/recovery-points/{point_arn}", row.vault),
            None,
        )
        .await;
        assert_eq!(
            (status, after["Status"].clone()),
            (200, json!(RECOVERY_POINT_COMPLETED)),
            "case {case:?}: the point outlives its deleted source, got {status} with {after}"
        );
        assert_eq!(
            after["ResourceArn"],
            json!(file_system_arn),
            "case {case:?}: the point still names the resource it captured, got {after}"
        );
    }
}
