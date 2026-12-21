// SPDX-License-Identifier: CC0-1.0

//! The key the destination bucket SEALS an audit report with, judged before the report is
//! produced.
//!
//! THE RULE: "Amazon Web Services Private CA assets that are stored in Amazon S3 can be
//! protected with encryption." (`CreateCertificateAuthorityAuditReport` docs.) Where the
//! bucket's default encryption seals new objects under a CUSTOMER MANAGED KMS key, storing the
//! report is a KMS operation on that key — its bytes are encrypted under a data key KMS mints
//! under it, which is `kms:GenerateDataKey`, the operation the object store's own decision about
//! such a write asks that key for — so the key's own key policy has to grant the Private CA
//! service principal that operation for what is being encrypted. A key policy that does not is a
//! permission fault of the destination: the call is refused 400 `ValidationException` with this
//! service's own sentence for that class, no `AuditReportId` or `S3Key` is answered and nothing
//! is written into the bucket.
//!
//! What the grant is scoped to is Amazon S3's own rule: "Amazon S3 uses the object or bucket
//! Amazon Resource Name (ARN) as the encryption context pair" (Amazon S3 User Guide, *Using
//! server-side encryption with KMS keys*) under `kms:EncryptionContext:aws:s3:arn` — the
//! BUCKET's ARN for an object stored under an S3 Bucket Key, and the object's own otherwise.
//! So the rows below differ along what the rule generalises over: which operations
//! the policy grants, whether it is conditioned at all, which ARN its condition covers, whether
//! the bucket enables an S3 Bucket Key, and whether the bucket is sealed by a customer key in
//! the first place.
//!
//! The bucket, its default encryption and the key are all made through their OWN services'
//! front doors on the shared engine, so what this service's refusal is grounded in is Amazon
//! S3's and KMS's own answers rather than anything this suite seeded.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use service_com_amazonaws_acmpca_acmprivateca::state::BUCKET_PERMISSION_ERROR_MESSAGE;

use crate::certificate_authority_audit_reports::objects_under;
use crate::crl_bucket_resolution::Emulator;
use crate::crl_publication::active_ca;
use crate::private_ca_lifecycle::string;
use crate::resource_policy::error_message;

/// How long a poll for a due transition may take before the suite gives up. Generous: it
/// bounds a wait for a CONDITION, not a measurement of how long the service takes.
const POLL_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll waits before looking again.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The KMS operations the documented statement for this destination grants: the data key the
/// report's bytes are encrypted under is minted under the key, and the envelope is opened with
/// it to read the report back.
const OBJECT_WRITE_ACTIONS: [&str; 2] = ["kms:GenerateDataKey", "kms:Decrypt"];

/// The `SSEAlgorithm` of server-side encryption with a KMS key
/// (`ServerSideEncryptionByDefault$SSEAlgorithm`).
const SSE_KMS: &str = "aws:kms";

/// The `SSEAlgorithm` of server-side encryption with Amazon S3 managed keys (same member).
const SSE_S3: &str = "AES256";

/// The folder a CA's audit reports are deposited under, which is what a key policy scoping a
/// grant to the reports of one bucket names.
const REPORT_PREFIX: &str = "audit-report/";

/// The account root, the principal the DEFAULT key policy names — every key policy below
/// carries it, because KMS refuses a document that would lock the account out of
/// `kms:PutKeyPolicy`, and because the account is what administers and reads the key.
fn account_root_statement() -> Value {
    json!({
        "Sid": "EnableIAMUserPermissions",
        "Effect": "Allow",
        "Principal": {"AWS": format!("arn:aws:iam::{}:root", engine::EMULATOR_ACCOUNT_ID)},
        "Action": "kms:*",
        "Resource": "*",
    })
}

/// A key policy granting the Private CA service principal `actions`, under `condition` when one
/// is given, beside the account-root statement every key policy carries.
fn key_policy(actions: &[&str], condition: Option<Value>) -> Value {
    let mut statements = vec![account_root_statement()];
    if !actions.is_empty() {
        let mut granted = json!({
            "Sid": "PrivateCaReportEncryption",
            "Effect": "Allow",
            "Principal": {"Service": "acm-pca.amazonaws.com"},
            "Action": actions,
            "Resource": "*",
        });
        if let Some(condition) = condition {
            granted["Condition"] = condition;
        }
        statements.push(granted);
    }
    json!({"Version": "2012-10-17", "Statement": statements})
}

/// A `kms:EncryptionContext:aws:s3:arn` condition covering every ARN matching `pattern`, which
/// is how a key policy confines a grant to one bucket or to the objects under one prefix.
fn encryption_context_condition(pattern: &str) -> Value {
    json!({"StringLike": {"kms:EncryptionContext:aws:s3:arn": pattern}})
}

/// A customer managed KMS key carrying `policy`, made through KMS's own `CreateKey`, as the ARN
/// a bucket's default encryption names it by.
async fn created_key(emulator: &Emulator, case: &str, policy: &Value) -> String {
    let (status, answer) = emulator
        .kms(
            "CreateKey",
            &json!({
                "Description": case,
                "Policy": policy.to_string(),
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateKey must answer 200, got {status} {answer:?}"
    );
    string(&answer["KeyMetadata"], "Arn", case)
}

/// Create `bucket` through S3 and give it a default encryption configuration: `algorithm`,
/// `key` when the algorithm names one, and the S3 Bucket Key setting `bucket_key`.
async fn encrypted_bucket(
    emulator: &Emulator,
    case: &str,
    bucket: &str,
    algorithm: &str,
    key: Option<&str>,
    bucket_key: bool,
) {
    let created = emulator.create_bucket(bucket).await;
    assert_eq!(
        created, 200,
        "case {case:?}: CreateBucket({bucket:?}) must answer 200, got {created}"
    );
    let named_key = key.map_or_else(String::new, |key| {
        format!("<KMSMasterKeyID>{key}</KMSMasterKeyID>")
    });
    let payload = format!(
        "<ServerSideEncryptionConfiguration \
         xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\"><Rule>\
         <ApplyServerSideEncryptionByDefault><SSEAlgorithm>{algorithm}</SSEAlgorithm>\
         {named_key}</ApplyServerSideEncryptionByDefault>\
         <BucketKeyEnabled>{bucket_key}</BucketKeyEnabled>\
         </Rule></ServerSideEncryptionConfiguration>"
    );
    let (status, body) = emulator
        .s3(
            "PUT",
            &format!("{bucket}?encryption"),
            &[("content-type", "application/xml")],
            payload.into_bytes(),
        )
        .await;
    assert!(
        (200..300).contains(&status),
        "case {case:?}: PutBucketEncryption({bucket:?}) must succeed, got {status} {}",
        String::from_utf8_lossy(&body)
    );
}

/// Ask `arn` for an audit report into `bucket`, and answer what the call said.
async fn request_report(emulator: &Emulator, arn: &str, bucket: &str) -> (u16, Value) {
    emulator
        .call(
            "CreateCertificateAuthorityAuditReport",
            &json!({
                "CertificateAuthorityArn": arn,
                "S3BucketName": bucket,
                "AuditReportResponseFormat": "JSON",
            }),
        )
        .await
}

/// Whether `bucket` holds the object `key`, read through S3's own front door — which is what
/// says the key a report answered is the key of an object that is really there.
async fn object_is_held(emulator: &Emulator, bucket: &str, key: &str) -> bool {
    emulator
        .s3("GET", &format!("{bucket}/{key}"), &[], Vec::new())
        .await
        .0
        == 200
}

/// Poll `DescribeCertificateAuthorityAuditReport` until the report `id` names reports a
/// terminal status, and answer it.
async fn report_status(emulator: &Emulator, case: &str, arn: &str, id: &str) -> String {
    let body = json!({"CertificateAuthorityArn": arn, "AuditReportId": id});
    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        let described = emulator
            .ok(case, "DescribeCertificateAuthorityAuditReport", &body)
            .await;
        let status = string(&described, "AuditReportStatus", case);
        if status != "CREATING" {
            return status;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the report {id} still reports {status:?}"
        );
        std::thread::sleep(POLL_INTERVAL);
    }
}

/// One row of either table: the bucket the report is asked for, its default encryption and the
/// key policy behind it.
struct Row {
    case: &'static str,
    /// The bucket the report is asked for, created by the row itself.
    bucket: &'static str,
    /// The default `SSEAlgorithm` the bucket seals new objects with.
    algorithm: &'static str,
    /// Whether the bucket enables an S3 Bucket Key, which decides which ARN the data key's
    /// encryption context carries.
    bucket_key: bool,
    /// The operations the key policy grants the service principal, empty for a policy that
    /// states nothing about it at all.
    granted: &'static [&'static str],
    /// The ARN pattern the grant's `kms:EncryptionContext:aws:s3:arn` condition covers, or
    /// `None` for an unconditioned grant. `{bucket}` stands for the row's own bucket.
    scoped_to: Option<&'static str>,
}

impl Row {
    /// Make the row's key and bucket, and answer the bucket the report is asked for.
    async fn prepared(&self, emulator: &Emulator) -> &'static str {
        if self.algorithm != SSE_KMS {
            // Nothing of the caller's seals this bucket, so there is no key to make.
            encrypted_bucket(
                emulator,
                self.case,
                self.bucket,
                self.algorithm,
                None,
                self.bucket_key,
            )
            .await;
            return self.bucket;
        }
        let condition = self
            .scoped_to
            .map(|pattern| encryption_context_condition(&pattern.replace("{bucket}", self.bucket)));
        let key = created_key(emulator, self.case, &key_policy(self.granted, condition)).await;
        encrypted_bucket(
            emulator,
            self.case,
            self.bucket,
            self.algorithm,
            Some(&key),
            self.bucket_key,
        )
        .await;
        self.bucket
    }
}

/// THE RULE, refusing side: a report into a bucket sealed by a customer managed key whose key
/// policy does not grant Private CA the operations the write performs — for what is actually
/// being encrypted — is refused, and nothing is deposited.
#[tokio::test]
async fn a_key_policy_that_withholds_the_write_refuses_the_report() {
    let emulator = Emulator::new();
    let rows: [Row; 4] = [
        // The key policy states nothing at all about the service principal.
        Row {
            case: "a key policy with no statement for the service principal",
            bucket: "acme-reports-ungranted-key",
            algorithm: SSE_KMS,
            bucket_key: false,
            granted: &[],
            scoped_to: None,
        },
        // Both operations are granted, but only for objects under ANOTHER bucket: the report's
        // own object ARN is outside the condition.
        Row {
            case: "a grant scoped to the objects of another bucket",
            bucket: "acme-reports-key-scoped-elsewhere",
            algorithm: SSE_KMS,
            bucket_key: false,
            granted: &OBJECT_WRITE_ACTIONS,
            scoped_to: Some("arn:aws:s3:::acme-reports-somewhere-else/*"),
        },
        // Only ONE of the two operations the write performs: the data key cannot be minted.
        Row {
            case: "a grant of the decrypt alone",
            bucket: "acme-reports-key-decrypt-only",
            algorithm: SSE_KMS,
            bucket_key: false,
            granted: &["kms:Decrypt"],
            scoped_to: None,
        },
        // The bucket enables an S3 Bucket Key, so the data key is bound to the BUCKET's ARN,
        // which a grant scoped to the objects under that bucket does not cover.
        Row {
            case: "a bucket-key bucket whose grant covers its object ARNs",
            bucket: "acme-reports-bucket-key-object-scope",
            algorithm: SSE_KMS,
            bucket_key: true,
            granted: &OBJECT_WRITE_ACTIONS,
            scoped_to: Some("arn:aws:s3:::{bucket}/*"),
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let bucket = row.prepared(&emulator).await;
        let (arn, _) = active_ca(
            &emulator,
            case,
            &format!("report-encryption-{index}"),
            None,
        )
        .await;

        let (status, answer) = request_report(&emulator, &arn, bucket).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the report to be refused, got {status} {answer:?}"
        );
        let code = answer
            .get("__type")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        assert!(
            code.contains("ValidationException"),
            "case {case:?}: expected ValidationException, got {code:?} ({answer:?})"
        );
        let message = error_message(&answer, case);
        assert_eq!(
            message, BUCKET_PERMISSION_ERROR_MESSAGE,
            "case {case:?}: expected {BUCKET_PERMISSION_ERROR_MESSAGE:?}, got {message:?}"
        );
        assert!(
            answer.get("AuditReportId").is_none() && answer.get("S3Key").is_none(),
            "case {case:?}: a refused report answers no id and no key, got {answer:?}"
        );
        // Nothing was deposited: the bucket holds no report object.
        let deposited = objects_under(&emulator, case, bucket, REPORT_PREFIX).await;
        assert_eq!(
            deposited, 0,
            "case {case:?}: a refused report deposits nothing, the bucket holds {deposited} \
             object(s) under {REPORT_PREFIX:?}"
        );
        // The refusal closed no interval either: the CA is still free to produce the report
        // its caller came for, which is what the accepted table proves it then does.
        let (again, answered) = request_report(&emulator, &arn, bucket).await;
        assert_eq!(
            again, 400,
            "case {case:?}: the identical call is refused the same way, got {again} {answered:?}"
        );
        assert_eq!(
            error_message(&answered, case),
            BUCKET_PERMISSION_ERROR_MESSAGE,
            "case {case:?}: the second call reads the same sentence, got {answered:?}"
        );
    }
}

/// THE RULE, serving side: a report into a bucket whose key policy DOES grant Private CA the
/// operations the write performs — for what is actually being encrypted — is produced and
/// deposited, and so is one into a bucket no customer managed key seals at all.
#[tokio::test]
async fn a_key_policy_that_admits_the_write_produces_the_report() {
    let emulator = Emulator::new();
    let rows: [Row; 4] = [
        // Both operations, scoped to the audit reports under this very bucket: the report's own
        // object ARN is inside the condition.
        Row {
            case: "a grant scoped to the reports under the bucket",
            bucket: "acme-reports-granted-key",
            algorithm: SSE_KMS,
            bucket_key: false,
            granted: &OBJECT_WRITE_ACTIONS,
            scoped_to: Some("arn:aws:s3:::{bucket}/audit-report/*"),
        },
        // The bucket enables an S3 Bucket Key, so the data key is bound to the bucket's own ARN
        // — which is exactly what this grant names.
        Row {
            case: "a bucket-key bucket whose grant names the bucket ARN",
            bucket: "acme-reports-bucket-key-bucket-scope",
            algorithm: SSE_KMS,
            bucket_key: true,
            granted: &OBJECT_WRITE_ACTIONS,
            scoped_to: Some("arn:aws:s3:::{bucket}"),
        },
        // Amazon S3 managed keys seal this bucket: there is no customer key policy to grant
        // anything, so the report is produced.
        Row {
            case: "a bucket sealed with Amazon S3 managed keys",
            bucket: "acme-reports-s3-managed-key",
            algorithm: SSE_S3,
            bucket_key: false,
            granted: &[],
            scoped_to: None,
        },
        // The data-key operation ALONE, which is what storing the object performs: the report
        // is produced without the key policy granting anything further.
        Row {
            case: "a grant of the data-key operation alone",
            bucket: "acme-reports-data-key-only",
            algorithm: SSE_KMS,
            bucket_key: false,
            granted: &["kms:GenerateDataKey"],
            scoped_to: None,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let bucket = row.prepared(&emulator).await;
        let (arn, _) = active_ca(
            &emulator,
            case,
            &format!("report-admitted-{index}"),
            None,
        )
        .await;

        let answered = emulator
            .ok(
                case,
                "CreateCertificateAuthorityAuditReport",
                &json!({
                    "CertificateAuthorityArn": arn,
                    "S3BucketName": bucket,
                    "AuditReportResponseFormat": "JSON",
                }),
            )
            .await;
        let key = string(&answered, "S3Key", case);
        let id = string(&answered, "AuditReportId", case);
        assert!(
            key.starts_with(REPORT_PREFIX),
            "case {case:?}: expected a report key under {REPORT_PREFIX:?}, got {key:?}"
        );
        // The key answered is the key of an object that is THERE.
        assert!(
            object_is_held(&emulator, bucket, &key).await,
            "case {case:?}: expected the bucket to hold the report at {key:?}"
        );
        let status = report_status(&emulator, case, &arn, &id).await;
        assert_eq!(
            status, "SUCCESS",
            "case {case:?}: expected the report to be produced, it reports {status:?}"
        );
    }
}
