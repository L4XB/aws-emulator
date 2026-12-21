// SPDX-License-Identifier: CC0-1.0

//! What an Amazon S3 bucket has to let Amazon Web Services Private CA do before this service
//! will write into it.
//!
//! The RULE under test: Private CA writes into a caller-named bucket as its OWN service
//! principal `acm-pca.amazonaws.com`, so what admits such a write is a statement of that
//! BUCKET's own policy naming that principal — decided with `aws:SourceAccount` and
//! `aws:SourceArn` naming the certificate authority the write is made for, which is how AWS
//! documents such a grant being scoped. A call that would write into a bucket whose policy
//! admits nothing is refused HTTP 400 `ValidationException`, nothing is created or changed and
//! nothing is written into the bucket; and because the default `S3ObjectAcl` is `PUBLIC_READ`,
//! a CRL configuration that leaves it at that default additionally needs a bucket that does not
//! block public objects. An ACCEPTED CRL configuration leaves the service's write-access probe
//! in the bucket, which is how a client sees that the access was proved.
//!
//! The status precondition of `UpdateCertificateAuthority` ("Your private CA must be in the
//! ACTIVE or DISABLED state before you can update it") is on the STATUS CHANGE that call
//! performs, so a request carrying only a `RevocationConfiguration` is judged on the
//! configuration — and therefore on its bucket — rather than on the status the CA holds.
//!
//! Every call goes over the wire through the two-service harness in
//! [`super::crl_bucket_resolution`]: the private CA and the object storage it writes to,
//! mounted on ONE engine, so every refusal is grounded in what Amazon S3 itself answered about
//! the bucket.

use serde_json::{json, Value};
use service_com_amazonaws_acmpca_acmprivateca::state::{
    BUCKET_PERMISSION_ERROR_MESSAGE, CRL_BUCKET_PERMISSION_MESSAGE, PERMISSION_PROBE_KEY_PRIVATE,
    PERMISSION_PROBE_KEY_PUBLIC, STATUS_PENDING_CERTIFICATE,
};

use crate::crl_bucket_resolution::Emulator;
use crate::crl_publication::active_ca;
use crate::private_ca_lifecycle::{
    root_ca_request, string, wait_for_the_clock, ACCOUNT, REGION,
};
use crate::resource_policy::error_message;

/// The sentence AWS answers a CRL configuration whose bucket opens nothing to this service
/// with, spelled out here rather than read off the service so the test pins the TEXT.
const EXPECTED_CRL_GRANT_SENTENCE: &str = "The ACM Private CA Service Principal \
                                           'acm-pca.amazonaws.com' requires \
                                           's3:GetBucketLocation' permissions for your S3 \
                                           bucket. Check your S3 bucket permissions and try \
                                           again.";

/// The sentence AWS answers a write its bucket will not take with, likewise spelled out.
const EXPECTED_BUCKET_PERMISSION_SENTENCE: &str = "Permission error with your S3 bucket. Check \
                                                   that your bucket policy, encryption \
                                                   settings, S3 Block Public Access settings, \
                                                   and global account permissions are \
                                                   configured correctly. For more information, \
                                                   check the service documentation.";

/// An ARN naming a certificate authority this emulator never minted — what a bucket policy
/// scoped to ANOTHER authority names. It is never created: `aws:SourceArn` is a value a
/// statement is written against, not a resource a decision resolves.
const ANOTHER_AUTHORITY: &str =
    "arn:aws:acm-pca:eu-west-1:000000000000:certificate-authority/\
     99999999-9999-4999-8999-999999999999";

/// A bucket policy statement granting `acm-pca.amazonaws.com` `actions` on the bucket and its
/// objects, under `condition` when a row names one.
fn service_grant(bucket: &str, actions: &[&str], condition: Option<Value>) -> Value {
    let mut statement = json!({
        "Effect": "Allow",
        "Principal": {"Service": "acm-pca.amazonaws.com"},
        "Action": actions,
        "Resource": [
            format!("arn:aws:s3:::{bucket}/*"),
            format!("arn:aws:s3:::{bucket}"),
        ],
    });
    if let Some(condition) = condition {
        statement["Condition"] = condition;
    }
    json!({"Version": "2012-10-17", "Statement": [statement]})
}

/// The same shape with an explicit `Deny`, which is how a bucket's owner shuts this service
/// out of a bucket it would otherwise be granted.
fn service_denial(bucket: &str, actions: &[&str]) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Deny",
            "Principal": {"Service": "acm-pca.amazonaws.com"},
            "Action": actions,
            "Resource": [
                format!("arn:aws:s3:::{bucket}/*"),
                format!("arn:aws:s3:::{bucket}"),
            ],
        }],
    })
}

/// Every object key `bucket` holds, in the order S3 lists them.
async fn bucket_keys(emulator: &Emulator, case: &str, bucket: &str) -> Vec<String> {
    let (status, body) = emulator
        .s3("GET", &format!("{bucket}?list-type=2"), &[], Vec::new())
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the listing of {bucket:?} to answer 200, got {status}"
    );
    let text = String::from_utf8(body).expect("an object listing is XML text");
    text.split("<Key>")
        .skip(1)
        .filter_map(|tail| tail.split_once("</Key>"))
        .map(|(key, _)| key.to_string())
        .collect()
}

/// The CRL configuration a row submits for `bucket`, with the object ACL a row names (or none
/// at all, which takes the publicly readable default).
fn crl_configuration(bucket: &str, object_acl: Option<&str>) -> Value {
    let mut crl = json!({
        "Enabled": true,
        "S3BucketName": bucket,
        "ExpirationInDays": 7,
    });
    if let Some(acl) = object_acl {
        crl["S3ObjectAcl"] = json!(acl);
    }
    json!({"CrlConfiguration": crl})
}

/// The `CrlConfiguration` a CA reports, as the service describes it.
async fn described_crl(emulator: &Emulator, case: &str, arn: &str) -> Value {
    let described = emulator
        .ok(
            case,
            "DescribeCertificateAuthority",
            &json!({"CertificateAuthorityArn": arn}),
        )
        .await;
    described
        .get("CertificateAuthority")
        .and_then(|authority| authority.get("RevocationConfiguration"))
        .and_then(|revocation| revocation.get("CrlConfiguration"))
        .cloned()
        .unwrap_or(Value::Null)
}

/// One row of the audit-report table: the policy the destination bucket carries and whether
/// that policy admits the deposit.
struct ReportRow {
    /// The case every assertion names.
    case: &'static str,
    /// The bucket the report is asked for, created fresh for the row.
    bucket: &'static str,
    /// The policy to put on it, or `None` to leave it carrying none at all.
    policy: Option<fn(&str) -> Value>,
    /// Whether the deposit is admitted.
    admitted: bool,
}

/// THE RULE for the audit report: the report is deposited by Private CA itself, as its own
/// service principal, so only a bucket whose own policy grants that principal the object write
/// — for THIS authority — takes one; every other bucket is refused 400 `ValidationException`
/// with the permission sentence, and nothing is written into it.
///
/// The rows differ along what the rule generalises over: a bucket with no policy at all, a
/// grant scoped by `aws:SourceArn` to another authority, a grant of actions that do not cover
/// the write, an explicit refusal of the principal, a grant scoped to this account and its
/// authorities, and an unconditioned grant.
#[tokio::test]
async fn an_audit_report_is_deposited_only_into_a_bucket_whose_policy_admits_this_service() {
    let emulator = Emulator::new();

    let rows: [ReportRow; 6] = [
        ReportRow {
            case: "a bucket carrying no policy at all",
            bucket: "report-ungranted",
            policy: None,
            admitted: false,
        },
        ReportRow {
            case: "a grant scoped by aws:SourceArn to another authority",
            bucket: "report-other-authority",
            policy: Some(|bucket| {
                service_grant(
                    bucket,
                    &["s3:PutObject", "s3:PutObjectAcl", "s3:GetBucketAcl"],
                    Some(json!({"ArnEquals": {"aws:SourceArn": ANOTHER_AUTHORITY}})),
                )
            }),
            admitted: false,
        },
        ReportRow {
            case: "a grant of actions that do not cover the object write",
            bucket: "report-wrong-action",
            policy: Some(|bucket| service_grant(bucket, &["s3:GetBucketLocation"], None)),
            admitted: false,
        },
        ReportRow {
            case: "an explicit refusal of this service's principal",
            bucket: "report-denied",
            policy: Some(|bucket| service_denial(bucket, &["s3:PutObject"])),
            admitted: false,
        },
        ReportRow {
            case: "a grant scoped to this account and its authorities",
            bucket: "report-granted-scoped",
            policy: Some(|bucket| {
                service_grant(
                    bucket,
                    &["s3:PutObject", "s3:PutObjectAcl", "s3:GetBucketAcl"],
                    Some(json!({
                        "StringEquals": {"aws:SourceAccount": ACCOUNT},
                        "ArnLike": {
                            "aws:SourceArn":
                                format!(
                                    "arn:aws:acm-pca:{REGION}:{ACCOUNT}:certificate-authority/*"
                                ),
                        },
                    })),
                )
            }),
            admitted: true,
        },
        ReportRow {
            case: "an unconditioned grant of the write",
            bucket: "report-granted-open",
            policy: Some(|bucket| service_grant(bucket, &["s3:PutObject"], None)),
            admitted: true,
        },
    ];

    // The REFUSED rows share one authority: a refused report withdraws its claim, so the
    // published interval it would have closed stays open and the next row is still decided by
    // its bucket's policy. An ACCEPTED row closes that interval, so it gets one of its own.
    let (refused_authority, _) = active_ca(
        &emulator,
        "the authority the refused rows are about",
        "report-grant-refused",
        None,
    )
    .await;

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        assert_eq!(
            emulator.create_bucket_without_grant(row.bucket).await,
            200,
            "case {case:?}: the destination bucket is created through S3"
        );
        if let Some(policy) = row.policy {
            let written = emulator
                .put_bucket_policy(row.bucket, &policy(row.bucket))
                .await;
            assert_eq!(
                written, 204,
                "case {case:?}: expected PutBucketPolicy to answer 204, got {written}"
            );
        }
        let arn = if row.admitted {
            active_ca(&emulator, case, &format!("report-grant-{index}"), None)
                .await
                .0
        } else {
            refused_authority.clone()
        };
        let request = json!({
            "CertificateAuthorityArn": arn,
            "S3BucketName": row.bucket,
            "AuditReportResponseFormat": "CSV",
        });

        if row.admitted {
            let answer = emulator
                .ok(case, "CreateCertificateAuthorityAuditReport", &request)
                .await;
            let key = string(&answer, "S3Key", case);
            let keys = bucket_keys(&emulator, case, row.bucket).await;
            assert!(
                keys.contains(&key),
                "case {case:?}: expected the bucket to hold the report at {key:?}, got {keys:?}"
            );
            continue;
        }

        let (status, answer) = emulator
            .call("CreateCertificateAuthorityAuditReport", &request)
            .await;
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
            message, EXPECTED_BUCKET_PERMISSION_SENTENCE,
            "case {case:?}: expected the permission sentence, got {message:?}"
        );
        assert_eq!(
            message, BUCKET_PERMISSION_ERROR_MESSAGE,
            "case {case:?}: the service words that fault in one sentence, got {message:?}"
        );
        assert!(
            answer.get("AuditReportId").is_none(),
            "case {case:?}: a refused report mints no id, got {answer:?}"
        );
        let keys = bucket_keys(&emulator, case, row.bucket).await;
        assert!(
            keys.is_empty(),
            "case {case:?}: a refused report writes nothing into the bucket, got {keys:?}"
        );
    }
}

/// THE RULE for a CRL configuration: the bucket its CRLs go to has to open itself to this
/// service's principal, so a configuration naming a bucket that does not is refused 400
/// `ValidationException` with the sentence naming the principal and the permission — whichever
/// call carries the configuration, and leaving nothing created or changed.
#[tokio::test]
async fn a_crl_configuration_is_stored_only_for_a_bucket_whose_policy_admits_this_service() {
    let emulator = Emulator::new();
    for bucket in ["crl-grant-absent", "crl-grant-other", "crl-grant-present"] {
        assert_eq!(
            emulator.create_bucket_without_grant(bucket).await,
            200,
            "bucket {bucket}: the CRL bucket is created through S3"
        );
    }
    // A grant naming another authority, and the documented grant over this account's own.
    assert_eq!(
        emulator
            .put_bucket_policy(
                "crl-grant-other",
                &service_grant(
                    "crl-grant-other",
                    &["s3:GetBucketLocation", "s3:PutObject"],
                    Some(json!({"ArnEquals": {"aws:SourceArn": ANOTHER_AUTHORITY}})),
                ),
            )
            .await,
        204,
        "the grant naming another authority is written through S3"
    );
    assert_eq!(
        emulator.grant_private_ca("crl-grant-present").await,
        204,
        "the documented Private CA grant is written through S3"
    );

    // (case, bucket, whether the configuration is stored)
    let rows: [(&str, &str, bool); 3] = [
        ("a bucket carrying no policy at all", "crl-grant-absent", false),
        (
            "a grant scoped by aws:SourceArn to another authority",
            "crl-grant-other",
            false,
        ),
        ("the grant AWS documents for a CRL bucket", "crl-grant-present", true),
    ];

    // The create: a refused configuration leaves no CA behind.
    for (index, (case, bucket, stored)) in rows.iter().enumerate() {
        let mut body = root_ca_request(&format!("crl-grant-{index}"));
        body["RevocationConfiguration"] =
            crl_configuration(bucket, Some("BUCKET_OWNER_FULL_CONTROL"));
        if *stored {
            let created = emulator.ok(case, "CreateCertificateAuthority", &body).await;
            let arn = string(&created, "CertificateAuthorityArn", case);
            let crl = described_crl(&emulator, case, &arn).await;
            assert_eq!(
                crl.get("S3BucketName").and_then(Value::as_str),
                Some(*bucket),
                "case {case:?}: expected the CA to keep bucket {bucket:?}, got {crl:?}"
            );
            continue;
        }
        let (status, answer) = emulator.call("CreateCertificateAuthority", &body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the create to be refused, got {status} {answer:?}"
        );
        let message = error_message(&answer, case);
        assert_eq!(
            message, EXPECTED_CRL_GRANT_SENTENCE,
            "case {case:?}: expected the grant sentence, got {message:?}"
        );
        assert_eq!(
            message, CRL_BUCKET_PERMISSION_MESSAGE,
            "case {case:?}: the service words that fault in one sentence, got {message:?}"
        );
        assert!(
            answer.get("CertificateAuthorityArn").is_none(),
            "case {case:?}: a refused create answers no ARN, got {answer:?}"
        );
        assert!(
            bucket_keys(&emulator, case, bucket).await.is_empty(),
            "case {case:?}: a refused create writes nothing into the bucket"
        );
    }

    // The update: the same rule, and a refused configuration leaves the CA holding the one it
    // had.
    let (arn, _) = active_ca(
        &emulator,
        "the CA the updates are made against",
        "crl-grant-update",
        Some(&crl_configuration(
            "crl-grant-present",
            Some("BUCKET_OWNER_FULL_CONTROL"),
        )),
    )
    .await;
    for (case, bucket, stored) in rows {
        let request = json!({
            "CertificateAuthorityArn": arn,
            "RevocationConfiguration": crl_configuration(bucket, Some("BUCKET_OWNER_FULL_CONTROL")),
        });
        if stored {
            emulator
                .ok(case, "UpdateCertificateAuthority", &request)
                .await;
            continue;
        }
        let (status, answer) = emulator.call("UpdateCertificateAuthority", &request).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the update to be refused, got {status} {answer:?}"
        );
        let message = error_message(&answer, case);
        assert_eq!(
            message, EXPECTED_CRL_GRANT_SENTENCE,
            "case {case:?}: expected the grant sentence, got {message:?}"
        );
        let crl = described_crl(&emulator, case, &arn).await;
        assert_eq!(
            crl.get("S3BucketName").and_then(Value::as_str),
            Some("crl-grant-present"),
            "case {case:?}: a refused update leaves the configuration as it was, got {crl:?}"
        );
    }
}

/// THE RULE for the object ACL: "If you have have enabled the Block Public Access (BPA)
/// feature in your S3 account, then you must specify the value of this parameter as
/// `BUCKET_OWNER_FULL_CONTROL`, and not doing so results in an error."
/// (`CrlConfiguration$S3ObjectAcl`, whose default is `PUBLIC_READ`.)
///
/// The rows cross what the rule generalises over: the three values the member can carry (the
/// private form, the publicly readable form, and none at all) against a bucket that blocks
/// public objects and one that does not.
#[tokio::test]
async fn a_publicly_readable_crl_needs_a_bucket_that_does_not_block_public_objects() {
    let emulator = Emulator::new();
    for (bucket, blocked) in [("crl-bpa-on", true), ("crl-bpa-off", false)] {
        // A publicly readable object needs a bucket whose ACLs affect permissions, which is
        // the Object Ownership setting S3 documents for exactly that.
        let ownership = (!blocked).then_some("ObjectWriter");
        assert_eq!(
            emulator.create_bucket_owned(bucket, ownership).await,
            200,
            "bucket {bucket}: the CRL bucket is created through S3"
        );
        assert_eq!(
            emulator.put_public_access_block(bucket, blocked).await,
            200,
            "bucket {bucket}: expected PutPublicAccessBlock to answer 200"
        );
    }

    // (case, the S3ObjectAcl the configuration names, the bucket, whether it is stored)
    let rows: [(&str, Option<&str>, &str, bool); 6] = [
        (
            "the private form on a bucket that blocks public objects",
            Some("BUCKET_OWNER_FULL_CONTROL"),
            "crl-bpa-on",
            true,
        ),
        (
            "the publicly readable form on a bucket that blocks public objects",
            Some("PUBLIC_READ"),
            "crl-bpa-on",
            false,
        ),
        (
            "no value at all on a bucket that blocks public objects",
            None,
            "crl-bpa-on",
            false,
        ),
        (
            "the private form on a bucket that does not block them",
            Some("BUCKET_OWNER_FULL_CONTROL"),
            "crl-bpa-off",
            true,
        ),
        (
            "the publicly readable form on a bucket that does not block them",
            Some("PUBLIC_READ"),
            "crl-bpa-off",
            true,
        ),
        (
            "no value at all on a bucket that does not block them",
            None,
            "crl-bpa-off",
            true,
        ),
    ];

    for (index, (case, object_acl, bucket, stored)) in rows.iter().enumerate() {
        let mut body = root_ca_request(&format!("crl-acl-{index}"));
        body["RevocationConfiguration"] = crl_configuration(bucket, *object_acl);
        if *stored {
            let created = emulator.ok(case, "CreateCertificateAuthority", &body).await;
            let arn = string(&created, "CertificateAuthorityArn", case);
            let crl = described_crl(&emulator, case, &arn).await;
            assert_eq!(
                crl.get("S3BucketName").and_then(Value::as_str),
                Some(*bucket),
                "case {case:?}: expected the configuration to be stored, got {crl:?}"
            );
            continue;
        }
        let (status, answer) = emulator.call("CreateCertificateAuthority", &body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the create to be refused, got {status} {answer:?}"
        );
        let message = error_message(&answer, case);
        assert_eq!(
            message, EXPECTED_BUCKET_PERMISSION_SENTENCE,
            "case {case:?}: expected the permission sentence, got {message:?}"
        );
        assert!(
            answer.get("CertificateAuthorityArn").is_none(),
            "case {case:?}: a refused create answers no ARN, got {answer:?}"
        );
    }
}

/// THE RULE for the probe: Private CA proves its write access to an ACCEPTED CRL bucket by
/// writing a permission-test object into it — the private key for privately held CRLs and the
/// public one for the publicly readable form — so such a bucket holds that object whether or
/// not any CRL has been published into it yet.
///
/// The rows differ along the object ACL the configuration names, and the probe is asserted
/// both for the create that accepted the configuration and for the update that MOVES it to
/// another bucket.
#[tokio::test]
async fn an_accepted_crl_bucket_holds_this_service_write_access_probe() {
    let emulator = Emulator::new();
    for (bucket, blocked) in [
        ("probe-private", true),
        ("probe-public", false),
        ("probe-moved", true),
    ] {
        // A publicly readable probe needs a bucket whose ACLs affect permissions, which is the
        // Object Ownership setting S3 documents for exactly that.
        let ownership = (!blocked).then_some("ObjectWriter");
        assert_eq!(
            emulator.create_bucket_owned(bucket, ownership).await,
            200,
            "bucket {bucket}: the CRL bucket is created through S3"
        );
        assert_eq!(
            emulator.put_public_access_block(bucket, blocked).await,
            200,
            "bucket {bucket}: expected PutPublicAccessBlock to answer 200"
        );
    }

    // (case, the S3ObjectAcl, the bucket, the probe key it owes)
    let rows: [(&str, Option<&str>, &str, &str); 2] = [
        (
            "privately held CRLs",
            Some("BUCKET_OWNER_FULL_CONTROL"),
            "probe-private",
            PERMISSION_PROBE_KEY_PRIVATE,
        ),
        (
            "publicly readable CRLs",
            Some("PUBLIC_READ"),
            "probe-public",
            PERMISSION_PROBE_KEY_PUBLIC,
        ),
    ];

    for (index, (case, object_acl, bucket, probe)) in rows.iter().enumerate() {
        let mut body = root_ca_request(&format!("probe-{index}"));
        body["RevocationConfiguration"] = crl_configuration(bucket, *object_acl);
        emulator.ok(case, "CreateCertificateAuthority", &body).await;
        let keys = bucket_keys(&emulator, case, bucket).await;
        // A CA that has not been given its certificate yet publishes no CRL, so the probe is
        // the ONE object such a bucket holds.
        assert_eq!(
            keys,
            vec![(*probe).to_string()],
            "case {case:?}: expected the bucket to hold only {probe:?}, got {keys:?}"
        );
    }

    // The move: an update that points an ACTIVE CA at another bucket proves its access there
    // too, so the new bucket holds the probe beside the CRL the CA now publishes into it.
    let case = "a CA whose CRL bucket the update moves";
    let (arn, _) = active_ca(
        &emulator,
        case,
        "probe-move",
        Some(&crl_configuration(
            "probe-private",
            Some("BUCKET_OWNER_FULL_CONTROL"),
        )),
    )
    .await;
    emulator
        .ok(
            case,
            "UpdateCertificateAuthority",
            &json!({
                "CertificateAuthorityArn": arn,
                "RevocationConfiguration": crl_configuration(
                    "probe-moved",
                    Some("BUCKET_OWNER_FULL_CONTROL"),
                ),
            }),
        )
        .await;
    let keys = bucket_keys(&emulator, case, "probe-moved").await;
    assert!(
        keys.contains(&PERMISSION_PROBE_KEY_PRIVATE.to_string()),
        "case {case:?}: expected the new bucket to hold {PERMISSION_PROBE_KEY_PRIVATE:?}, got \
         {keys:?}"
    );
    assert!(
        keys.iter().any(|key| key.ends_with(".crl")),
        "case {case:?}: expected the new bucket to hold the CA's CRL beside the probe, got \
         {keys:?}"
    );
}

/// THE RULE for the status precondition: "Your private CA must be in the ACTIVE or DISABLED
/// state before you can update it" is about the STATUS CHANGE the call performs, so a request
/// carrying only a `RevocationConfiguration` is judged on that configuration — a CA still
/// waiting for its certificate is refused on its BUCKET, and takes the identical update once
/// the bucket admits this service, while still waiting.
#[tokio::test]
async fn a_revocation_only_update_is_judged_on_its_bucket_rather_than_on_the_ca_status() {
    let emulator = Emulator::new();
    let bucket = "pending-crl-bucket";
    assert_eq!(
        emulator.create_bucket_without_grant(bucket).await,
        200,
        "the CRL bucket is created through S3, carrying no policy at first"
    );

    let case = "a CA waiting for its certificate";
    let created = emulator
        .ok(
            case,
            "CreateCertificateAuthority",
            &root_ca_request("pending-crl"),
        )
        .await;
    let arn = string(&created, "CertificateAuthorityArn", case);
    // The clock owes the CREATING -> PENDING_CERTIFICATE change; a test may wait for it.
    wait_for_the_clock();
    let described = emulator
        .ok(
            case,
            "DescribeCertificateAuthority",
            &json!({"CertificateAuthorityArn": arn}),
        )
        .await;
    let status = described
        .get("CertificateAuthority")
        .map(|authority| string(authority, "Status", case))
        .unwrap_or_default();
    assert_eq!(
        status, STATUS_PENDING_CERTIFICATE,
        "case {case:?}: the row needs a CA waiting for its certificate, got {status:?}"
    );

    let request = json!({
        "CertificateAuthorityArn": arn,
        "RevocationConfiguration": crl_configuration(bucket, Some("BUCKET_OWNER_FULL_CONTROL")),
    });

    // Refused on the bucket's permissions, not on the status the CA holds.
    let (refused, answer) = emulator.call("UpdateCertificateAuthority", &request).await;
    assert_eq!(
        refused, 400,
        "case {case:?}: expected the update to be refused, got {refused} {answer:?}"
    );
    let code = answer
        .get("__type")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    assert!(
        code.contains("ValidationException") && !code.contains("InvalidStateException"),
        "case {case:?}: expected the permission refusal rather than a status one, got {code:?}"
    );
    let message = error_message(&answer, case);
    assert_eq!(
        message, EXPECTED_CRL_GRANT_SENTENCE,
        "case {case:?}: expected the grant sentence, got {message:?}"
    );

    // Once the bucket admits this service, the IDENTICAL update is served and the CA is still
    // waiting for its certificate.
    assert_eq!(
        emulator.grant_private_ca(bucket).await,
        204,
        "the documented Private CA grant is written through S3"
    );
    emulator
        .ok(case, "UpdateCertificateAuthority", &request)
        .await;
    let crl = described_crl(&emulator, case, &arn).await;
    assert_eq!(
        crl.get("S3BucketName").and_then(Value::as_str),
        Some(bucket),
        "case {case:?}: expected the configuration to be stored, got {crl:?}"
    );
    let described = emulator
        .ok(
            case,
            "DescribeCertificateAuthority",
            &json!({"CertificateAuthorityArn": arn}),
        )
        .await;
    let status = described
        .get("CertificateAuthority")
        .map(|authority| string(authority, "Status", case))
        .unwrap_or_default();
    assert_eq!(
        status, STATUS_PENDING_CERTIFICATE,
        "case {case:?}: configuring CRLs moves no status, got {status:?}"
    );
}
