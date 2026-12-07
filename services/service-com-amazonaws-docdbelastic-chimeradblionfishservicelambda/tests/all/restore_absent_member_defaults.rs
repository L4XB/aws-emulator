// SPDX-License-Identifier: CC0-1.0

//! What a restore reports for a member it does not carry, end to end over HTTP.
//!
//! The rule: a member an operation models and whose own documentation states what the
//! service uses when that member is ABSENT takes that documented value, not the value
//! some related resource happens to carry. On `RestoreClusterFromSnapshot` exactly one
//! member documents its absent case — `kmsKeyId`, "If an encryption key is not specified
//! here, Amazon DocumentDB uses the default encryption key that KMS creates for your
//! account" — the same sentence `CreateClusterInput$kmsKeyId` carries, so a restore
//! naming no key reports the account default key, exactly as a create naming none does.
//! Inheriting the source's key is the rule of a DIFFERENT member,
//! `CopyClusterSnapshotInput$kmsKeyId`, and the last suite here pins that the two
//! sentences stay with their own members.
//!
//! The rows differ along the form of the key the SOURCE carries (a key ARN, an alias, a
//! long opaque identifier, none at all) and along whether the restore names a key and in
//! which form — which is what the rule generalises over.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;
use std::sync::Arc;

/// The region every request here is signed for.
const REGION: &str = "eu-west-2";

/// The `kmsKeyId` a cluster minted without one reports.
///
/// Source: `RestoreClusterFromSnapshotInput$kmsKeyId` doc, the same sentence
/// `CreateClusterInput$kmsKeyId` carries — "If an encryption key is not specified here,
/// Amazon DocumentDB uses the default encryption key that KMS creates for your account"
/// — which this service reports as this sentinel rather than as an account-specific key
/// ARN.
const ACCOUNT_DEFAULT_KMS_KEY: &str = "AWS_OWNED_KMS_KEY";

/// A SigV4 `Authorization` header for this service in [`REGION`].
fn authorization() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDTESTONLY/20260101/{REGION}/docdb-elastic/aws4_request, \
         SignedHeaders=host;x-amz-date, Signature=deadbeef"
    )
}

/// One emulator: the shared engine plus a router carrying only this service.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_docdbelastic_chimeradblionfishservicelambda::EmulatedService::new(
            engine,
        ),
    );
    router
}

/// Percent-encode one `@httpLabel` value, the way an AWS SDK does.
fn label(value: &str) -> String {
    value
        .bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (byte as char).to_string()
            }
            other => format!("%{other:02X}"),
        })
        .collect()
}

/// Send one request and return its status and parsed JSON body.
async fn call(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body.map(|b| b.to_string()).unwrap_or_default();
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://docdb-elastic.{REGION}.amazonaws.com{path}"))
        .header("host", format!("docdb-elastic.{REGION}.amazonaws.com"))
        .header("authorization", authorization())
        .header("content-type", "application/json")
        .body(bytes::Bytes::from(payload))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|e| {
            panic!(
                "{method} {path}: body is not JSON ({e}): {}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    (status, parsed)
}

/// Create one cluster under `name`, optionally carrying `kms_key_id`, and return its
/// `cluster` object.
async fn create_cluster(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    kms_key_id: Option<&str>,
) -> Value {
    let mut body = json!({
        "clusterName": name,
        "authType": "PLAIN_TEXT",
        "adminUserName": "admin",
        "adminUserPassword": "Secret123!",
        "shardCapacity": 2,
        "shardCount": 1,
    });
    if let Some(key) = kms_key_id {
        body["kmsKeyId"] = json!(key);
    }
    let (status, response) = call(router, "POST", "/cluster", Some(body)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the fixture cluster must be created, got {status} with {response}"
    );
    response["cluster"].clone()
}

/// Snapshot `cluster_arn` under `name` and return the new `snapshot` object.
async fn create_snapshot(
    router: &MultiServiceRouter,
    case: &str,
    cluster_arn: &str,
    name: &str,
) -> Value {
    let (status, response) = call(
        router,
        "POST",
        "/cluster-snapshot",
        Some(json!({"clusterArn": cluster_arn, "snapshotName": name})),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the fixture snapshot must be created, got {status} with {response}"
    );
    response["snapshot"].clone()
}

/// Restore `snapshot_arn` under `name`, optionally naming `kms_key_id`, and return the
/// restored `cluster` object.
async fn restore(
    router: &MultiServiceRouter,
    case: &str,
    snapshot_arn: &str,
    name: &str,
    kms_key_id: Option<&str>,
) -> Value {
    let mut body = json!({"clusterName": name});
    if let Some(key) = kms_key_id {
        body["kmsKeyId"] = json!(key);
    }
    let path = format!("/cluster-snapshot/{}/restore", label(snapshot_arn));
    let (status, response) = call(router, "POST", &path, Some(body)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: a restore under a free name must answer 200, got {status} with \
         {response}"
    );
    response["cluster"].clone()
}

/// `GET /cluster/{arn}`, which must answer 200, returning the `cluster` object.
async fn get_cluster(router: &MultiServiceRouter, case: &str, arn: &str) -> Value {
    let (status, response) = call(router, "GET", &format!("/cluster/{}", label(arn)), None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the cluster {arn:?} must be readable, got {status} with {response}"
    );
    response["cluster"].clone()
}

/// `GET /cluster-snapshot/{arn}`, which must answer 200, returning the `snapshot` object.
async fn get_snapshot(router: &MultiServiceRouter, case: &str, arn: &str) -> Value {
    let (status, response) =
        call(router, "GET", &format!("/cluster-snapshot/{}", label(arn)), None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the snapshot {arn:?} must be readable, got {status} with {response}"
    );
    response["snapshot"].clone()
}

/// One row: what the source cluster was encrypted with, and what the restore names.
struct Case {
    name: &'static str,
    /// The `kmsKeyId` the SOURCE cluster is created with, or `None` to leave it out.
    source_key: Option<&'static str>,
    /// The `kmsKeyId` the restore request carries, or `None` to leave it out.
    restore_key: Option<&'static str>,
    /// The `kmsKeyId` the restored cluster must report.
    expected: &'static str,
}

#[tokio::test]
async fn a_restore_that_names_no_kms_key_reports_the_account_default_key() {
    // The key forms come from `RestoreClusterFromSnapshotInput$kmsKeyId`, which documents
    // both an ARN and, for a key the calling account owns, an alias.
    let cases = vec![
        Case {
            name: "source encrypted with a key ARN, restore names no key",
            source_key: Some("arn:aws:kms:eu-west-2:000000000000:key/abc"),
            restore_key: None,
            expected: ACCOUNT_DEFAULT_KMS_KEY,
        },
        Case {
            name: "source encrypted with an alias, restore names no key",
            source_key: Some("alias/source-alias"),
            restore_key: None,
            expected: ACCOUNT_DEFAULT_KMS_KEY,
        },
        Case {
            name: "source encrypted with an opaque key id, restore names no key",
            source_key: Some("12345678-1234-1234-1234-123456789012"),
            restore_key: None,
            expected: ACCOUNT_DEFAULT_KMS_KEY,
        },
        Case {
            name: "source carries no key either, restore names no key",
            source_key: None,
            restore_key: None,
            expected: ACCOUNT_DEFAULT_KMS_KEY,
        },
        Case {
            name: "source encrypted with a key ARN, restore names a different ARN",
            source_key: Some("arn:aws:kms:eu-west-2:000000000000:key/abc"),
            restore_key: Some("arn:aws:kms:eu-west-2:000000000000:key/restored"),
            expected: "arn:aws:kms:eu-west-2:000000000000:key/restored",
        },
        Case {
            name: "source encrypted with a key ARN, restore names an alias",
            source_key: Some("arn:aws:kms:eu-west-2:000000000000:key/abc"),
            restore_key: Some("alias/restored-alias"),
            expected: "alias/restored-alias",
        },
        Case {
            name: "source carries no key, restore names one",
            source_key: None,
            restore_key: Some("alias/restored-from-default"),
            expected: "alias/restored-from-default",
        },
    ];

    let router = emulator();
    for (index, case) in cases.into_iter().enumerate() {
        let label_of_case = case.name;
        let source = create_cluster(
            &router,
            label_of_case,
            &format!("keysource{index}"),
            case.source_key,
        )
        .await;
        let source_arn = source["clusterArn"].as_str().expect("an ARN").to_string();
        // The fixture is only interesting if the source really carries the key the row
        // names, so that an inherited value could not pass for the documented default.
        assert_eq!(
            source["kmsKeyId"].as_str(),
            Some(case.source_key.unwrap_or(ACCOUNT_DEFAULT_KMS_KEY)),
            "case {label_of_case:?}: the source cluster must carry the row's key, got \
             {source}"
        );
        let snapshot = create_snapshot(
            &router,
            label_of_case,
            &source_arn,
            &format!("keysnapshot{index}"),
        )
        .await;
        let snapshot_arn = snapshot["snapshotArn"].as_str().expect("an ARN").to_string();

        let restored = restore(
            &router,
            label_of_case,
            &snapshot_arn,
            &format!("keyrestored{index}"),
            case.restore_key,
        )
        .await;
        assert_eq!(
            restored["kmsKeyId"].as_str(),
            Some(case.expected),
            "case {label_of_case:?}: expected kmsKeyId {:?}, got {:?}",
            case.expected,
            restored["kmsKeyId"]
        );

        // The value persisted: a read of the restored cluster reports the same key.
        let restored_arn = restored["clusterArn"].as_str().expect("an ARN").to_string();
        let read_back = get_cluster(&router, label_of_case, &restored_arn).await;
        assert_eq!(
            read_back["kmsKeyId"], restored["kmsKeyId"],
            "case {label_of_case:?}: GetCluster must report the restored kmsKeyId {:?}, \
             got {:?}",
            restored["kmsKeyId"], read_back["kmsKeyId"]
        );

        // Restoring changes neither the snapshot nor the cluster it was taken from.
        let snapshot_after = get_snapshot(&router, label_of_case, &snapshot_arn).await;
        assert_eq!(
            snapshot_after["kmsKeyId"], snapshot["kmsKeyId"],
            "case {label_of_case:?}: the source snapshot's kmsKeyId must be unchanged by \
             a restore, expected {:?}, got {:?}",
            snapshot["kmsKeyId"], snapshot_after["kmsKeyId"]
        );
        let source_after = get_cluster(&router, label_of_case, &source_arn).await;
        assert_eq!(
            source_after["kmsKeyId"], source["kmsKeyId"],
            "case {label_of_case:?}: the source cluster's kmsKeyId must be unchanged by a \
             restore, expected {:?}, got {:?}",
            source["kmsKeyId"], source_after["kmsKeyId"]
        );
    }
}

#[tokio::test]
async fn a_create_and_a_restore_that_name_no_key_agree_on_the_default() {
    // Both members carry the identical sentence, so the two minting paths must report the
    // identical value for an absent key.
    let router = emulator();
    let created = create_cluster(&router, "a create with no kmsKeyId", "defaultcreate", None).await;
    let keyed = create_cluster(
        &router,
        "a create with a kmsKeyId",
        "keyedcreate",
        Some("arn:aws:kms:eu-west-2:000000000000:key/keyed"),
    )
    .await;
    let keyed_arn = keyed["clusterArn"].as_str().expect("an ARN").to_string();
    let snapshot = create_snapshot(
        &router,
        "a snapshot of the keyed cluster",
        &keyed_arn,
        "keyedsnapshot",
    )
    .await;
    let snapshot_arn = snapshot["snapshotArn"].as_str().expect("an ARN").to_string();
    let restored = restore(
        &router,
        "a restore with no kmsKeyId",
        &snapshot_arn,
        "defaultrestore",
        None,
    )
    .await;

    assert_eq!(
        restored["kmsKeyId"], created["kmsKeyId"],
        "a restore naming no kmsKeyId must report what a create naming none reports, \
         expected {:?}, got {:?}",
        created["kmsKeyId"], restored["kmsKeyId"]
    );
}

#[tokio::test]
async fn a_snapshot_copy_still_inherits_the_source_snapshot_key() {
    // `CopyClusterSnapshotInput$kmsKeyId` is the member that documents inheritance ("the
    // copy of the elastic cluster snapshot is encrypted with the same AWS KMS key as the
    // source elastic cluster snapshot"), so a copy keeps inheriting while the restore of
    // that copy takes the account default. One sentence per member.
    let router = emulator();
    let case = "a copy of a keyed snapshot, then a restore of the copy";
    let source_key = "arn:aws:kms:eu-west-2:000000000000:key/copysource";
    let cluster = create_cluster(&router, case, "copykeysource", Some(source_key)).await;
    let cluster_arn = cluster["clusterArn"].as_str().expect("an ARN").to_string();
    let snapshot = create_snapshot(&router, case, &cluster_arn, "copykeysnapshot").await;
    let snapshot_arn = snapshot["snapshotArn"].as_str().expect("an ARN").to_string();

    let copy_path = format!("/cluster-snapshot/{}/copy", label(&snapshot_arn));
    let (status, response) = call(
        &router,
        "POST",
        &copy_path,
        Some(json!({"targetSnapshotName": "copykeytarget"})),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: a copy under a free name must answer 200, got {status} with \
         {response}"
    );
    let copy = response["snapshot"].clone();
    assert_eq!(
        copy["kmsKeyId"].as_str(),
        Some(source_key),
        "case {case:?}: a copy naming no kmsKeyId is encrypted with the source \
         snapshot's key {source_key:?}, got {copy}"
    );

    let copy_arn = copy["snapshotArn"].as_str().expect("an ARN").to_string();
    let restored = restore(&router, case, &copy_arn, "copykeyrestored", None).await;
    assert_eq!(
        restored["kmsKeyId"].as_str(),
        Some(ACCOUNT_DEFAULT_KMS_KEY),
        "case {case:?}: a restore naming no kmsKeyId reports the account default key, \
         got {restored}"
    );
}
