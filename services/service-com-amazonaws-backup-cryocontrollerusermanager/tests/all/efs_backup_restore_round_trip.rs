// SPDX-License-Identifier: CC0-1.0

//! A backup of an Amazon EFS file system, read back and restored through the service that owns
//! the file system.
//!
//! RULES under test:
//!
//! * **what a backup of a file system CAPTURES is that file system's own configuration, as
//!   Amazon EFS reports it** — so the recovery point's restore metadata names the file system
//!   the backup was taken of, whether it is encrypted and under which key, and its performance
//!   mode, read from Amazon EFS when the backup was taken rather than from the request;
//! * **a restore of that recovery point CREATES a file system in Amazon EFS** — the restore job
//!   reports the ARN that service answered with, Amazon EFS's own read holds a file system
//!   under it, and the tags the recovery point carries are copied onto it only when the start
//!   asked for them ("if this equals True, tags included in the backup will be copied to the
//!   restored resource", the model doc for
//!   `StartRestoreJob$CopySourceTagsToRestoredResource`);
//! * **`ListRecoveryPointsByResource` reports the recovery points of ONE protected resource**,
//!   whichever vault holds them, with `BackupVaultName` only for the resource types AWS reports
//!   it for ("only Amazon EFS and Amazon EC2 recovery points return BackupVaultName", the model
//!   doc for its `RecoveryPoints`), and nothing at all for a resource nothing was backed up of.
//!
//! Member and value source: `smithy_query(query="operation",
//! operation="ListRecoveryPointsByResource,GetRecoveryPointRestoreMetadata,StartRestoreJob")`,
//! and AWS Backup's *Metadata for Amazon EFS* for the metadata keys an EFS recovery point
//! carries (which the model's doc for `StartRestoreJob$Metadata` links).
//!
//! Amazon EFS is mounted beside AWS Backup on ONE engine here, because every fact asserted
//! below is read from the service that owns it: the file system through Amazon EFS's own wire,
//! the recovery point and the jobs through AWS Backup's.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::vault_and_backup_job::{
    call, create_vault, string_at, ACCOUNT, POLL_DEADLINE, POLL_WAIT, REGION,
};

/// The prefix Amazon EFS binds its operations under, and the lifecycle state it reports for a
/// file system that is ready for use (model enum `LifeCycleState`).
const EFS_PREFIX: &str = "/2015-02-01";
const EFS_AVAILABLE: &str = "available";

/// `value` as one PATH SEGMENT, which is how an SDK sends a `@httpLabel` whose value carries
/// the characters a path is divided by: a label is not greedy, so the `:` and `/` of an ARN
/// travel percent-encoded rather than as segment separators.
fn as_path_label(value: &str) -> String {
    value.replace('%', "%25").replace(':', "%3A").replace('/', "%2F")
}

/// The role every backup and restore below is performed under.
fn role() -> String {
    format!("arn:aws:iam::{ACCOUNT}:role/service-role/AWSBackupDefaultServiceRole")
}

/// AWS Backup and Amazon EFS on ONE engine, so a backup of a file system reads the same store
/// an Amazon EFS client does and a restore creates the file system there.
fn emulator() -> MultiServiceRouter {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_backup_cryocontrollerusermanager::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_efs_magnolioapiservice_v20150201::EmulatedService::new(engine),
    );
    router
}

/// One Amazon EFS call, answered with its status and parsed body.
async fn efs(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: Option<&str>,
) -> (u16, Value) {
    let mut builder = http::Request::builder()
        .method(method)
        .uri(format!("http://localhost{EFS_PREFIX}{path}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDTESTONLY/20260101/{REGION}/elasticfilesystem\
                 /aws4_request, SignedHeaders=host, Signature=00"
            ),
        );
    if body.is_some() {
        builder = builder.header("content-type", "application/json");
    }
    let payload = body.map_or_else(bytes::Bytes::new, |body| {
        bytes::Bytes::copy_from_slice(body.as_bytes())
    });
    let request = builder.body(payload).expect("a well-formed test request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let answered = response.into_body();
    let parsed = if answered.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&answered).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// A file system of this account, created through Amazon EFS and looked at again until that
/// service reports it ready. Answers its id and the ARN Amazon EFS minted for it.
async fn available_file_system(
    router: &MultiServiceRouter,
    case: &str,
    creation_token: &str,
    tags: &Value,
) -> (String, String) {
    let (status, created) = efs(
        router,
        "POST",
        "/file-systems",
        Some(&json!({ "CreationToken": creation_token, "Tags": tags }).to_string()),
    )
    .await;
    assert_eq!(
        status, 201,
        "setup {case:?}: CreateFileSystem must answer 201, got {status} {created:?}"
    );
    let file_system_id = string_at(&created, "FileSystemId");
    let file_system_arn = string_at(&created, "FileSystemArn");

    let deadline = std::time::Instant::now() + POLL_DEADLINE;
    loop {
        let (_, read) = efs(
            router,
            "GET",
            &format!("/file-systems?FileSystemId={file_system_id}"),
            None,
        )
        .await;
        if read["FileSystems"][0]["LifeCycleState"] == json!(EFS_AVAILABLE) {
            return (file_system_id, file_system_arn);
        }
        assert!(
            std::time::Instant::now() < deadline,
            "setup {case:?}: the file system never became {EFS_AVAILABLE}, last read {read:?}"
        );
        std::thread::sleep(POLL_WAIT);
    }
}

/// The one file system Amazon EFS holds under `file_system_id`, or `Value::Null`.
async fn reported_file_system(router: &MultiServiceRouter, file_system_id: &str) -> Value {
    let (status, read) = efs(
        router,
        "GET",
        &format!("/file-systems?FileSystemId={file_system_id}"),
        None,
    )
    .await;
    if status != 200 {
        return Value::Null;
    }
    read["FileSystems"][0].clone()
}

/// Start a backup of `resource_arn` into `vault`, with the recovery-point tags the case asks
/// for, and answer the ARN of the point it wrote.
async fn backed_up(
    router: &MultiServiceRouter,
    case: &str,
    vault: &str,
    resource_arn: &str,
    recovery_point_tags: &Value,
) -> String {
    let mut request = json!({
        "BackupVaultName": vault,
        "ResourceArn": resource_arn,
        "IamRoleArn": role(),
    });
    if !recovery_point_tags.as_object().is_none_or(|tags| tags.is_empty()) {
        request["RecoveryPointTags"] = recovery_point_tags.clone();
    }
    let (status, started) = call(router, "PUT", "/backup-jobs", Some(&request.to_string())).await;
    assert_eq!(
        status, 200,
        "setup {case:?}: StartBackupJob must answer 200, got {status} {started:?}"
    );
    string_at(&started, "RecoveryPointArn")
}

/// The restore job `restore_job_id` once AWS Backup reports it in a terminal status, looked at
/// again until it does or until [`POLL_DEADLINE`] passes.
async fn settled_restore_job(router: &MultiServiceRouter, case: &str, restore_job_id: &str) -> Value {
    let terminal = ["COMPLETED", "FAILED", "ABORTED"];
    let deadline = std::time::Instant::now() + POLL_DEADLINE;
    loop {
        let (status, read) = call(
            router,
            "GET",
            &format!("/restore-jobs/{restore_job_id}"),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeRestoreJob must answer 200, got {status} {read:?}"
        );
        if terminal.contains(&string_at(&read, "Status").as_str()) {
            return read;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: the restore job never ended, last read {read:?}"
        );
        std::thread::sleep(POLL_WAIT);
    }
}

/// RULE: a backup of a file system captures what Amazon EFS reports for it, and a restore of
/// that point creates a file system back in Amazon EFS — carrying the point's tags only when
/// the restore was asked to copy them.
///
/// The rows differ along what the rule generalises over: whether the restore asks for the
/// source's tags, and whether the recovery point carries any to copy.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_efs_backup_is_described_and_restored_through_amazon_efs() {
    // (case, the tags the backup puts on the recovery point, whether the restore asks for them,
    // the tags the restored file system must carry)
    let cases: Vec<(&str, Value, bool, Value)> = vec![
        (
            "tags on the point, copied",
            json!({ "tier": "gold" }),
            true,
            json!({ "tier": "gold" }),
        ),
        (
            "tags on the point, not asked for",
            json!({ "tier": "gold" }),
            false,
            json!({}),
        ),
        ("no tags at all, copied", json!({}), true, json!({})),
    ];

    for (case, point_tags, copy_source_tags, expected_tags) in cases {
        let router = emulator();
        let (status, created) = create_vault(&router, "efs-round-trip", "{}").await;
        assert_eq!(
            status, 200,
            "setup {case:?}: CreateBackupVault must answer 200, got {status} {created:?}"
        );
        let (source_id, source_arn) = available_file_system(
            &router,
            case,
            &format!("efs-round-trip-{}", case.len()),
            &json!([{ "Key": "Name", "Value": "books" }]),
        )
        .await;
        let point_arn = backed_up(&router, case, "efs-round-trip", &source_arn, &point_tags).await;

        // WHAT THE BACKUP CAPTURED: the file system's own configuration, as Amazon EFS
        // reports it, named by the file system the backup was taken of.
        let (status, metadata) = call(
            &router,
            "GET",
            &format!("/backup-vaults/efs-round-trip/recovery-points/{point_arn}/restore-metadata"),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetRecoveryPointRestoreMetadata must answer 200, got {status} \
             {metadata:?}"
        );
        let captured = metadata["RestoreMetadata"].clone();
        assert_eq!(
            (
                captured["file-system-id"].as_str(),
                captured["Encrypted"].as_str(),
                captured["PerformanceMode"].as_str(),
                captured["newFileSystem"].as_str(),
            ),
            (
                Some(source_id.as_str()),
                Some("false"),
                Some("generalPurpose"),
                Some("true"),
            ),
            "case {case:?}: the metadata must describe the file system Amazon EFS holds, \
             got {metadata:?}"
        );

        // THE RESTORE: it creates a file system in Amazon EFS, and the job reports the ARN
        // that service answered with.
        let mut request = json!({
            "RecoveryPointArn": point_arn,
            "IamRoleArn": role(),
            "Metadata": captured,
        });
        if copy_source_tags {
            request["CopySourceTagsToRestoredResource"] = json!(true);
        }
        let (status, started) = call(
            &router,
            "PUT",
            "/restore-jobs",
            Some(&request.to_string()),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: StartRestoreJob must answer 200, got {status} {started:?}"
        );
        let settled = settled_restore_job(&router, case, &string_at(&started, "RestoreJobId")).await;
        assert_eq!(
            string_at(&settled, "Status"),
            "COMPLETED",
            "case {case:?}: the restore must report the file system it created, got {settled:?}"
        );
        let restored_arn = string_at(&settled, "CreatedResourceArn");
        let restored_id = restored_arn
            .rsplit('/')
            .next()
            .expect("the ARN names a file system")
            .to_string();
        assert_ne!(
            restored_id, source_id,
            "case {case:?}: a restore creates a file system of its own, got {settled:?}"
        );

        // AND AMAZON EFS HOLDS IT: the restored file system is read through that service's own
        // wire, with the tags the restore was asked to copy and no others.
        let restored = reported_file_system(&router, &restored_id).await;
        assert_eq!(
            restored["FileSystemArn"].as_str(),
            Some(restored_arn.as_str()),
            "case {case:?}: Amazon EFS must hold the file system the restore reported, \
             got {restored:?}"
        );
        let carried: serde_json::Map<String, Value> = restored["Tags"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|tag| (string_at(tag, "Key"), tag["Value"].clone()))
            .collect();
        assert_eq!(
            Value::Object(carried),
            expected_tags,
            "case {case:?}: expected the restored file system to carry {expected_tags}, \
             got {restored:?}"
        );
    }
}

/// One row of the listing table: the resource asked about, the points that listing must
/// report, and the vault each of them reports (`None` for a type AWS reports none for).
struct ListingRow {
    case: &'static str,
    resource_arn: String,
    expected_points: Vec<String>,
    expected_vaults: Vec<Option<String>>,
}

/// RULE: `ListRecoveryPointsByResource` reports the points of the resource it names, whichever
/// vault holds them, and `BackupVaultName` only for the types AWS reports it for.
///
/// The rows differ along the protected resource (and so the type the listing reports the vault
/// for), including a resource nothing was backed up of.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_points_of_one_resource_are_listed_whichever_vault_holds_them() {
    let router = emulator();
    for vault in ["by-resource-one", "by-resource-two"] {
        let (status, created) = create_vault(&router, vault, "{}").await;
        assert_eq!(
            status, 200,
            "setup: CreateBackupVault {vault:?} must answer 200, got {status} {created:?}"
        );
    }
    let (_, file_system_arn) = available_file_system(
        &router,
        "the listing",
        "efs-by-resource",
        &json!([]),
    )
    .await;
    let table_arn = format!("arn:aws:dynamodb:{REGION}:{ACCOUNT}:table/orders");

    // The file system is backed up into BOTH vaults, the table into one, so the listing has to
    // answer across vaults rather than out of one of them.
    let first = backed_up(
        &router,
        "the listing",
        "by-resource-one",
        &file_system_arn,
        &json!({}),
    )
    .await;
    let second = backed_up(
        &router,
        "the listing",
        "by-resource-two",
        &file_system_arn,
        &json!({}),
    )
    .await;
    let table_point = backed_up(
        &router,
        "the listing",
        "by-resource-one",
        &table_arn,
        &json!({}),
    )
    .await;

    let cases: Vec<ListingRow> = vec![
        ListingRow {
            case: "an EFS file system backed up into two vaults",
            resource_arn: file_system_arn.clone(),
            expected_points: vec![first.clone(), second.clone()],
            expected_vaults: vec![
                Some("by-resource-one".to_string()),
                Some("by-resource-two".to_string()),
            ],
        },
        ListingRow {
            case: "a DynamoDB table, whose points report no vault",
            resource_arn: table_arn.clone(),
            expected_points: vec![table_point.clone()],
            expected_vaults: vec![None],
        },
        ListingRow {
            case: "a resource nothing was backed up of",
            resource_arn: format!("arn:aws:dynamodb:{REGION}:{ACCOUNT}:table/never-backed-up"),
            expected_points: Vec::new(),
            expected_vaults: Vec::new(),
        },
    ];

    for row in cases {
        let ListingRow {
            case,
            resource_arn,
            expected_points,
            expected_vaults,
        } = row;
        let (status, listed) = call(
            &router,
            "GET",
            &format!(
                "/resources/{}/recovery-points",
                as_path_label(&resource_arn)
            ),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: ListRecoveryPointsByResource must answer 200, got {status} {listed:?}"
        );
        let points = listed["RecoveryPoints"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let mut reported: Vec<String> = points
            .iter()
            .map(|point| string_at(point, "RecoveryPointArn"))
            .collect();
        reported.sort();
        let mut expected = expected_points.clone();
        expected.sort();
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the points of that resource, got {listed:?}"
        );
        let mut vaults: Vec<Option<String>> = points
            .iter()
            .map(|point| {
                point
                    .get("BackupVaultName")
                    .and_then(Value::as_str)
                    .map(ToString::to_string)
            })
            .collect();
        vaults.sort();
        let mut expected_vaults = expected_vaults.clone();
        expected_vaults.sort();
        assert_eq!(
            vaults, expected_vaults,
            "case {case:?}: expected the vault to be reported only where AWS reports it, \
             got {listed:?}"
        );
        for point in &points {
            assert_eq!(
                string_at(point, "Status"),
                "COMPLETED",
                "case {case:?}: a listed point reports the status the backup came to, \
                 got {point:?}"
            );
        }
    }

    // THE PAGES: a page of one walks the file system's two points exactly once, through the
    // cursor this listing vends, and a cursor it did not vend names no page of the result set.
    let mut walked: Vec<String> = Vec::new();
    let mut cursor: Option<String> = None;
    for page in 0..2 {
        let query = match &cursor {
            Some(token) => format!("?maxResults=1&nextToken={token}"),
            None => "?maxResults=1".to_string(),
        };
        let (status, listed) = call(
            &router,
            "GET",
            &format!(
                "/resources/{}/recovery-points{query}",
                as_path_label(&file_system_arn)
            ),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "page {page}: ListRecoveryPointsByResource must answer 200, got {status} {listed:?}"
        );
        let points = listed["RecoveryPoints"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            points.len(),
            1,
            "page {page}: a page of one reports one point, got {listed:?}"
        );
        walked.push(string_at(&points[0], "RecoveryPointArn"));
        cursor = listed
            .get("NextToken")
            .and_then(Value::as_str)
            .map(ToString::to_string);
    }
    walked.sort();
    let mut expected = vec![first.clone(), second.clone()];
    expected.sort();
    assert_eq!(
        walked, expected,
        "the pages must walk the resource's points exactly once, got {walked:?}"
    );
    assert_eq!(
        cursor, None,
        "the last page of the result set vends no cursor, got {cursor:?}"
    );

    let (status, refused) = call(
        &router,
        "GET",
        &format!(
            "/resources/{}/recovery-points?nextToken=bm90LWEtY3Vyc29y",
            as_path_label(&file_system_arn)
        ),
        None,
    )
    .await;
    assert_eq!(
        (status, crate::vault_and_backup_job::error_code(&refused)),
        (400, "InvalidParameterValueException".to_string()),
        "a cursor this listing did not vend names no page of the result set, \
         got {status} {refused:?}"
    );
}
