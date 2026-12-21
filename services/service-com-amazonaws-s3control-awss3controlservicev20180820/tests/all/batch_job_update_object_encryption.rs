// SPDX-License-Identifier: CC0-1.0

//! What a submitted S3 Batch Operations job whose action updates object ENCRYPTION does,
//! driven end to end over HTTP against S3 Control, Amazon S3 and KMS on one shared engine.
//!
//! The rule under test: **a job's run carries its one action out as one request per object of
//! its object list to the API of the service that OWNS that work, so exactly the objects the
//! manifest lists are changed and every other object is left as it was.** For
//! `S3UpdateObjectEncryption` — "updates the server-side encryption type of an existing
//! encrypted object in a general purpose bucket" (`JobOperation$S3UpdateObjectEncryption`),
//! whose `ObjectEncryption` carries the one `SSEKMS` member with the `KMSKeyArn` the objects
//! are moved onto (`smithy_query(query="shape",shape="S3UpdateObjectEncryptionSSEKMS")`) —
//! that owning API is Amazon S3's own `UpdateObjectEncryption`, which re-seals the object's
//! envelope "without any data movement": so a listed object reports the job's target key and
//! still answers its original bytes, an unlisted object keeps the key it was written under,
//! and a task the owning service refuses is accounted for as a task that failed rather than
//! reported as a re-encryption nothing performed.
//!
//! The rows span what the rule generalises over: how many of the bucket's objects the manifest
//! lists (one, several, all of them), whether the action asks for an S3 Bucket Key beside the
//! key, and a manifest row naming an object the bucket does not hold. Three suites beside the
//! table pin what a job may name as the key: a reference that is no KMS key ARN is refused
//! before any job exists, an action naming no encryption at all fails the job, and a key ARN
//! this endpoint resolves no key for leaves every object on the key it had.
//!
//! Every key named here is one KMS itself minted through `CreateKey`, every object is written
//! and read back through Amazon S3's own operations, and the encryption each object reports is
//! the one Amazon S3's own store holds — nothing in this suite plants a key or an object.
//!
//! Every S3 Control call below is addressed to the account-prefixed authority a client builds
//! from the modelled `@endpoint(hostPrefix: "{AccountId}.")` these operations carry
//! (`<12-digit account id>.s3-control.<region>.amazonaws.com`, the harness's own
//! `call_in_region`), with the account in `x-amz-account-id` beside it — so the whole workflow
//! below is submitted, polled and listed at the address an SDK sends it to.

use service_com_amazonaws_s3control_awss3controlservicev20180820::state::{
    JOB_STATUS_COMPLETE, JOB_STATUS_FAILED,
};

use crate::access_point_lifecycle::{Reply, ACCOUNT, REGION, XMLNS};
use crate::batch_job_execution::{csv_manifest, poll_terminal, progress};
use crate::object_store::ObjectStore;

/// The response header `SSEKMSKeyId` binds to, which is where a read reports the key an object
/// is encrypted under (`smithy_query(query="operation",operation="HeadObject",
/// model_path="services/service-com-amazonaws-s3-amazons3/smithy-model/com-amazonaws-s3-amazons3.json")`).
const KEY_ID_HEADER: &str = "x-amz-server-side-encryption-aws-kms-key-id";

/// The header `ServerSideEncryption` binds to, and the value an object encrypted under a named
/// KMS key carries in it.
const ALGORITHM_HEADER: &str = "x-amz-server-side-encryption";
const KMS_ALGORITHM: &str = "aws:kms";

/// The IAM role every job below runs its action as — the form the modelled `IAMRoleArn`
/// pattern fixes (`^arn:[^:]+:iam::\d{12}:role/`). IAM is not mounted here, so no trust
/// document stands between the job and its tasks; what this suite is about is what the tasks
/// DO.
const ROLE_ARN: &str = "arn:aws:iam::123456789012:role/S3BatchOperations";

/// A `<Report>` element asking for no completion report: these rows read what the job did from
/// the objects themselves.
const NO_REPORT: &str = "<Enabled>false</Enabled>";

/// The bytes written at `key`, so every object of a row carries its own payload and a read
/// that answers another object's bytes is visible.
fn payload(key: &str) -> String {
    format!("the payload of {key}")
}

/// A customer-managed KMS key, created with KMS's own `CreateKey`: its ARN.
async fn created_key(store: &ObjectStore, description: &str) -> String {
    let (status, body) = store
        .kms(
            REGION,
            "CreateKey",
            &format!("{{\"Description\":\"{description}\"}}"),
        )
        .await;
    assert_eq!(
        status, 200,
        "creating the key {description:?} must succeed, got {status} with {body}"
    );
    let answered: ::serde_json::Value =
        ::serde_json::from_str(&body).expect("CreateKey answers a JSON document");
    answered["KeyMetadata"]["Arn"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateKey must answer the key's Arn, got {body}"))
        .to_string()
}

/// An alias of the key `key_arn` names, created with KMS's own `CreateAlias`.
async fn created_alias(store: &ObjectStore, alias: &str, key_arn: &str) {
    let (status, body) = store
        .kms(
            REGION,
            "CreateAlias",
            &format!("{{\"AliasName\":\"{alias}\",\"TargetKeyId\":\"{key_arn}\"}}"),
        )
        .await;
    assert_eq!(
        status, 200,
        "creating the alias {alias:?} must succeed, got {status} with {body}"
    );
}

/// Write `key` into `bucket` encrypted under the KMS key `key_arn`, through Amazon S3's own
/// `PutObject`, so the object a job's task acts on is one the object store itself holds.
async fn put_encrypted(store: &ObjectStore, case: &str, bucket: &str, key: &str, key_arn: &str) {
    let written = store
        .s3_with_headers(
            REGION,
            "PUT",
            &format!("/{bucket}/{key}"),
            &[
                (ALGORITHM_HEADER, KMS_ALGORITHM),
                (KEY_ID_HEADER, key_arn),
            ],
            payload(key).as_bytes(),
        )
        .await;
    assert_eq!(
        written.status, 200,
        "case {case:?}: {bucket}/{key} must be written under {key_arn} first, got {} with {}",
        written.status, written.body
    );
}

/// The key `bucket` reports `key` as encrypted under, read through Amazon S3's own
/// `HeadObject`, and the bytes it answers through `GetObject`.
async fn reported_encryption(store: &ObjectStore, case: &str, bucket: &str, key: &str) -> String {
    let head = store
        .s3_with_headers(REGION, "HEAD", &format!("/{bucket}/{key}"), &[], b"")
        .await;
    assert_eq!(
        head.status, 200,
        "case {case:?}: HeadObject of {bucket}/{key} must answer 200, got {}",
        head.status
    );
    assert_eq!(
        head.header(ALGORITHM_HEADER).as_deref(),
        Some(KMS_ALGORITHM),
        "case {case:?}: {bucket}/{key} must stay encrypted under a KMS key, got {:?}",
        head.header(ALGORITHM_HEADER)
    );
    head.header(KEY_ID_HEADER).unwrap_or_else(|| {
        panic!("case {case:?}: {bucket}/{key} must report the key it is encrypted under")
    })
}

/// The `<Operation>` body of a job that moves every object of its list onto `key_arn`,
/// optionally asking for an S3 Bucket Key with it.
///
/// `SSEKMS` is written `<SSE-KMS>`: the member carries that `xmlName`
/// (`smithy_query(query="shape",shape="ObjectEncryption")`).
fn update_encryption(key_arn: &str, bucket_key_enabled: Option<bool>) -> String {
    let bucket_key = match bucket_key_enabled {
        Some(enabled) => format!("<BucketKeyEnabled>{enabled}</BucketKeyEnabled>"),
        None => String::new(),
    };
    format!(
        "<S3UpdateObjectEncryption><ObjectEncryption><SSE-KMS>\
         <KMSKeyArn>{key_arn}</KMSKeyArn>{bucket_key}\
         </SSE-KMS></ObjectEncryption></S3UpdateObjectEncryption>"
    )
}

/// `CreateJob` with `operation` over the manifest `manifest`, as a client submits it.
async fn create_job(store: &ObjectStore, token: &str, operation: &str, manifest: &str) -> Reply {
    let body = format!(
        "<CreateJobRequest xmlns=\"{XMLNS}\"><ClientRequestToken>{token}</ClientRequestToken>\
         <ConfirmationRequired>false</ConfirmationRequired><Operation>{operation}</Operation>\
         <Report>{NO_REPORT}</Report>{manifest}<Priority>10</Priority>\
         <RoleArn>{ROLE_ARN}</RoleArn></CreateJobRequest>"
    );
    store
        .s3control(REGION, "POST", "/v20180820/jobs", &body)
        .await
}

/// Submit one job and answer the id the service assigned it.
async fn submit(
    store: &ObjectStore,
    case: &str,
    token: &str,
    operation: &str,
    manifest: &str,
) -> String {
    let reply = create_job(store, token, operation, manifest).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: CreateJob must be served, got {} with {}",
        reply.status, reply.body
    );
    reply
        .text("JobId")
        .unwrap_or_else(|| panic!("case {case:?}: CreateJob answers a JobId: {}", reply.body))
}

/// One row of the table: which of the bucket's objects the manifest lists, what the action asks
/// for, and which objects must end up on the job's target key.
struct Row {
    case: &'static str,
    /// Every object written into the row's bucket, encrypted under the ORIGINAL key.
    written: &'static [&'static str],
    /// The keys the manifest lists, in manifest order — a key the bucket does not hold
    /// included, which is a task the owning service answers for.
    listed: &'static [&'static str],
    /// `BucketKeyEnabled` beside the key, or `None` for an action that names only the key.
    bucket_key_enabled: Option<bool>,
    /// The written objects that must report the TARGET key afterwards; every other written
    /// object must still report the original one.
    rekeyed: &'static [&'static str],
    /// The `(succeeded, failed)` task counts the settled job must account for.
    outcome: (i64, i64),
}

/// RULE: the job moves exactly the objects its manifest lists onto the key its action names,
/// leaves every other object on the key it was written under, keeps each object's bytes, and
/// settles `Complete` accounting for every row of its list.
#[tokio::test]
async fn a_job_rekeys_exactly_the_objects_its_manifest_lists() {
    let rows = [
        Row {
            case: "two of three objects",
            written: &["finance/q1.csv", "finance/q2.csv", "finance/q3.csv"],
            listed: &["finance/q1.csv", "finance/q2.csv"],
            bucket_key_enabled: None,
            rekeyed: &["finance/q1.csv", "finance/q2.csv"],
            outcome: (2, 0),
        },
        Row {
            case: "one of two objects, with an S3 Bucket Key",
            written: &["report.txt", "other.txt"],
            listed: &["report.txt"],
            bucket_key_enabled: Some(true),
            rekeyed: &["report.txt"],
            outcome: (1, 0),
        },
        Row {
            case: "every object of the bucket, with no S3 Bucket Key",
            written: &["logs/a", "logs/b"],
            listed: &["logs/a", "logs/b"],
            bucket_key_enabled: Some(false),
            rekeyed: &["logs/a", "logs/b"],
            outcome: (2, 0),
        },
        Row {
            case: "a manifest row naming an object the bucket does not hold",
            written: &["kept.txt"],
            listed: &["kept.txt", "absent.txt"],
            bucket_key_enabled: None,
            rekeyed: &["kept.txt"],
            outcome: (1, 1),
        },
    ];

    let store = ObjectStore::with_kms();
    let original = created_key(&store, "the key the objects are written under").await;
    let target = created_key(&store, "the key the jobs move them onto").await;

    // Every row's job is submitted first and polled afterwards, so the span the service holds a
    // job for before its run begins is waited out once for the whole table.
    let mut submitted = Vec::new();
    for (at, row) in rows.iter().enumerate() {
        let bucket = format!("batch-rekey-{at}");
        store.create_bucket(row.case, REGION, &bucket).await;
        for key in row.written {
            put_encrypted(&store, row.case, &bucket, key, &original).await;
        }
        let manifest_body: String = row
            .listed
            .iter()
            .map(|key| format!("{bucket},{key}\n"))
            .collect();
        let e_tag = store
            .put_object(
                row.case,
                REGION,
                &bucket,
                "manifest.csv",
                manifest_body.as_bytes(),
            )
            .await;
        let job_id = submit(
            &store,
            row.case,
            &format!("rekey-{at}"),
            &update_encryption(&target, row.bucket_key_enabled),
            &csv_manifest(&bucket, "manifest.csv", &e_tag),
        )
        .await;
        submitted.push((row, bucket, job_id));
    }

    for (row, bucket, job_id) in &submitted {
        let case = row.case;
        let settled = poll_terminal(&store, case, job_id).await;
        assert_eq!(
            settled.text("Status").as_deref(),
            Some(JOB_STATUS_COMPLETE),
            "case {case:?}: expected the job to complete, got body {}",
            settled.body
        );
        let listed = i64::try_from(row.listed.len()).expect("the row count fits");
        assert_eq!(
            progress(case, &settled),
            (listed, row.outcome.0, row.outcome.1),
            "case {case:?}: expected every manifest row accounted for, got body {}",
            settled.body
        );

        for key in row.written {
            let expected = if row.rekeyed.contains(key) {
                &target
            } else {
                &original
            };
            let reported = reported_encryption(&store, case, bucket, key).await;
            assert_eq!(
                &reported, expected,
                "case {case:?}: expected {bucket}/{key} to be encrypted under {expected}, got \
                 {reported}"
            );
            // "Without any data movement": the object's bytes are untouched by the
            // re-encryption.
            let (status, bytes) = store.object(REGION, bucket, key).await;
            assert_eq!(
                (status, String::from_utf8_lossy(&bytes).into_owned()),
                (200, payload(key)),
                "case {case:?}: expected {bucket}/{key} to answer its own bytes, got {status}"
            );
        }
    }
}

/// The answer this service gives a request carrying a value it will not take: its own S3-style
/// `<Code>`/`<Message>` vocabulary, which `tests/all/input_refusal_vocabulary.rs` pins over the
/// other members of this service and which is written out here rather than imported from the
/// implementation.
const REFUSED_STATUS: u16 = 400;
const REFUSED_CODE: &str = "InvalidRequest";
const REFUSED_MESSAGE: &str = "Request invalid";

/// One reference that is no KMS KEY ARN, and so no value of the member that carries the key a
/// job moves its objects onto.
struct RefusedKey {
    case: &'static str,
    reference: String,
}

/// RULE: `KMSKeyArn` takes the ARN of a KMS KEY (`@pattern
/// ^arn:aws[a-zA-Z0-9-]*:kms:[a-z0-9-]+:[0-9]{12}:key/[a-zA-Z0-9-]+$`,
/// `smithy_query(query="shape",shape="S3UpdateObjectEncryptionSSEKMS")`), so a reference in any
/// other form — an alias ARN, an alias name, a bare key id — is refused when the job is
/// submitted, no job comes into being, and no object's encryption changes.
#[tokio::test]
async fn a_job_whose_target_key_is_not_a_key_arn_is_refused_and_changes_nothing() {
    let store = ObjectStore::with_kms();
    let original = created_key(&store, "the key the object is written under").await;
    let target = created_key(&store, "the key an alias of which the rows name").await;
    let alias = "alias/rekey-target";
    created_alias(&store, alias, &target).await;
    let bucket = "batch-rekey-refused";
    let key = "kept.txt";
    store.create_bucket("setup", REGION, bucket).await;
    put_encrypted(&store, "setup", bucket, key, &original).await;
    let e_tag = store
        .put_object(
            "setup",
            REGION,
            bucket,
            "manifest.csv",
            format!("{bucket},{key}\n").as_bytes(),
        )
        .await;
    let manifest = csv_manifest(bucket, "manifest.csv", &e_tag);

    let key_id = target
        .rsplit('/')
        .next()
        .expect("a key ARN names its key id after the last separator")
        .to_string();
    let rows = [
        RefusedKey {
            case: "the alias ARN of an alias this endpoint does resolve",
            reference: format!("arn:aws:kms:{REGION}:{ACCOUNT}:{alias}"),
        },
        RefusedKey {
            case: "that same alias by name",
            reference: alias.to_string(),
        },
        RefusedKey {
            case: "the target key's own id, with no ARN around it",
            reference: key_id,
        },
        RefusedKey {
            case: "an ARN of another service's resource",
            reference: format!("arn:aws:s3:::{bucket}"),
        },
    ];

    for (at, row) in rows.iter().enumerate() {
        let case = row.case;
        let refused = create_job(
            &store,
            &format!("refused-{at}"),
            &update_encryption(&row.reference, None),
            &manifest,
        )
        .await;
        assert_eq!(
            (
                refused.status,
                refused.code(),
                refused.text("Message").unwrap_or_default()
            ),
            (
                REFUSED_STATUS,
                REFUSED_CODE.to_string(),
                REFUSED_MESSAGE.to_string()
            ),
            "case {case:?}: expected this service's own refusal of a value it will not take, got \
             {} with {}",
            refused.status,
            refused.body
        );
        assert!(
            refused.text("JobId").is_none(),
            "case {case:?}: a refused submit answers no JobId, got {}",
            refused.body
        );
    }

    // Nothing was submitted, so the account holds no job at all and the object is still on the
    // key it was written under.
    let jobs = store.s3control(REGION, "GET", "/v20180820/jobs", "").await;
    assert!(
        jobs.status == 200 && jobs.texts("JobId").is_empty(),
        "expected the account to hold no job after the refusals, got {} with {}",
        jobs.status,
        jobs.body
    );
    let reported = reported_encryption(&store, "after the refusals", bucket, key).await;
    assert_eq!(
        reported, original,
        "expected {bucket}/{key} to stay on the key it was written under, got {reported}"
    );
}

/// RULE: a job whose action names no encryption to apply has nothing for its tasks to carry
/// out, so it reaches `Failed` with `FailureReasons` saying so — never a status claiming a
/// re-encryption nothing performed — and every object of its list keeps the key it had.
#[tokio::test]
async fn a_job_naming_the_action_with_no_encryption_fails_and_changes_nothing() {
    let store = ObjectStore::with_kms();
    let original = created_key(&store, "the key the object is written under").await;
    let bucket = "batch-rekey-unnamed";
    let key = "kept.txt";
    store.create_bucket("setup", REGION, bucket).await;
    put_encrypted(&store, "setup", bucket, key, &original).await;
    let e_tag = store
        .put_object(
            "setup",
            REGION,
            bucket,
            "manifest.csv",
            format!("{bucket},{key}\n").as_bytes(),
        )
        .await;

    let case = "the action with an ObjectEncryption naming no SSE-KMS";
    let job_id = submit(
        &store,
        case,
        "rekey-unnamed",
        "<S3UpdateObjectEncryption><ObjectEncryption></ObjectEncryption>\
         </S3UpdateObjectEncryption>",
        &csv_manifest(bucket, "manifest.csv", &e_tag),
    )
    .await;

    let settled = poll_terminal(&store, case, &job_id).await;
    assert_eq!(
        settled.text("Status").as_deref(),
        Some(JOB_STATUS_FAILED),
        "case {case:?}: expected the job to fail rather than run, got body {}",
        settled.body
    );
    let reason = settled.text("FailureReason").unwrap_or_default();
    assert!(
        !reason.is_empty(),
        "case {case:?}: expected a failure reason saying what stopped the job, got body {}",
        settled.body
    );
    let reported = reported_encryption(&store, case, bucket, key).await;
    assert_eq!(
        reported, original,
        "case {case:?}: expected {bucket}/{key} to stay on the key it was written under, got \
         {reported}"
    );
}

/// RULE: which key may seal an object's envelope is the owning services' answer, so a target
/// that IS a key ARN but names no key this endpoint holds fails every task of the job — the job
/// settles `Complete` with each row accounted for as a failure — and leaves every object on the
/// key it had.
#[tokio::test]
async fn a_job_whose_target_key_resolves_to_no_key_rekeys_nothing() {
    let store = ObjectStore::with_kms();
    let original = created_key(&store, "the key the objects are written under").await;
    let bucket = "batch-rekey-dangling";
    let keys = ["one.txt", "two.txt"];
    store.create_bucket("setup", REGION, bucket).await;
    for key in keys {
        put_encrypted(&store, "setup", bucket, key, &original).await;
    }
    let manifest_body: String = keys.iter().map(|key| format!("{bucket},{key}\n")).collect();
    let e_tag = store
        .put_object(
            "setup",
            REGION,
            bucket,
            "manifest.csv",
            manifest_body.as_bytes(),
        )
        .await;

    // A key ARN of this account and Region in the form the member takes, that no `CreateKey` of
    // this endpoint ever minted.
    let unminted =
        format!("arn:aws:kms:{REGION}:{ACCOUNT}:key/4f5fb9d9-3e64-4ee1-a07a-0cf0bcfee9f9");
    let case = "a key ARN no key of this endpoint has";
    let job_id = submit(
        &store,
        case,
        "rekey-dangling",
        &update_encryption(&unminted, None),
        &csv_manifest(bucket, "manifest.csv", &e_tag),
    )
    .await;

    let settled = poll_terminal(&store, case, &job_id).await;
    assert_eq!(
        settled.text("Status").as_deref(),
        Some(JOB_STATUS_COMPLETE),
        "case {case:?}: expected the job to run its tasks and complete, got body {}",
        settled.body
    );
    let listed = i64::try_from(keys.len()).expect("the row count fits");
    assert_eq!(
        progress(case, &settled),
        (listed, 0, listed),
        "case {case:?}: expected every task to be accounted for as a failure, got body {}",
        settled.body
    );
    for key in keys {
        let reported = reported_encryption(&store, case, bucket, key).await;
        assert_eq!(
            reported, original,
            "case {case:?}: expected {bucket}/{key} to stay on the key it was written under, got \
             {reported}"
        );
    }
}
