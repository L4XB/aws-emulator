// SPDX-License-Identifier: CC0-1.0

//! What an Amazon S3 bucket has to let Amazon Web Services Private CA do before this service
//! will write into it, and the write-access probe it leaves behind once it may.
//!
//! Private CA does not write into a caller's bucket as the caller: it writes as its OWN
//! service principal ([`PRIVATE_CA_SERVICE_PRINCIPAL`]), so what admits the write is a
//! statement of the BUCKET's own policy naming that principal. "To save the audit report to
//! your designated Amazon S3 bucket, you must create a bucket policy that grants Amazon Web
//! Services Private CA permission to access and write to it"
//! (`CreateCertificateAuthorityAuditReport` docs) and "Your S3 bucket policy must give write
//! permission to Amazon Web Services Private CA" (`CrlConfiguration` docs) — so a call that
//! points the service at a bucket, or asks it to deposit something in one, is refused unless
//! that bucket's policy says so.
//!
//! Such a grant is written with the confused-deputy conditions AWS documents for it —
//! `aws:SourceAccount` naming the account the authority belongs to and `aws:SourceArn` naming
//! the authority the write is made for — so the decision is taken with those two keys carried
//! as the request's condition context: a grant scoped to ANOTHER authority is a grant about
//! another call and admits nothing here. The reading itself is the tree's one evaluation of a
//! policy document (`service_common::iam_authorization`), so this service decides a bucket
//! policy exactly as every other service does.
//!
//! Only what Amazon S3 ANSWERED establishes anything, the rule [`super::bucket_absent`]
//! already follows: a bucket S3 reports carrying no policy grants the service nothing and the
//! call is refused, while a question that could not be put at all — an emulator with no object
//! store mounted, a read that failed — leaves the permissions unknown and refuses nothing.
//!
//! Nothing here holds this service's store guard: every question is awaited.

use super::*;

/// The service principal Amazon Web Services Private CA makes its own Amazon S3 calls as,
/// which is the principal a bucket policy names to open the bucket to this service.
pub const PRIVATE_CA_SERVICE_PRINCIPAL: &str = "acm-pca.amazonaws.com";

/// The Amazon S3 action Private CA takes on the BUCKET itself before it publishes a CRL into
/// it — the permission its own refusal names ([`CRL_BUCKET_PERMISSION_MESSAGE`]).
pub const BUCKET_LOCATION_ACTION: &str = "s3:GetBucketLocation";

/// The Amazon S3 action Private CA takes on the OBJECT it deposits.
pub const OBJECT_WRITE_ACTION: &str = "s3:PutObject";

/// What Amazon Web Services Private CA answers a CRL configuration whose bucket does not open
/// itself to this service.
///
/// Fixed text for the class: the service principal and the permission it names are part of the
/// sentence, and nothing of the request — no bucket, authority or account — is interpolated.
pub const CRL_BUCKET_PERMISSION_MESSAGE: &str = "The ACM Private CA Service Principal \
                                                 'acm-pca.amazonaws.com' requires \
                                                 's3:GetBucketLocation' permissions for your \
                                                 S3 bucket. Check your S3 bucket permissions \
                                                 and try again.";

/// What Amazon Web Services Private CA answers when the bucket a request names will not take
/// the object this service would write into it: the sentence that sends a caller to the whole
/// of what decides such a write.
///
/// Fixed text, naming nothing of the request.
pub const BUCKET_PERMISSION_ERROR_MESSAGE: &str = "Permission error with your S3 bucket. Check \
                                                   that your bucket policy, encryption \
                                                   settings, S3 Block Public Access settings, \
                                                   and global account permissions are \
                                                   configured correctly. For more information, \
                                                   check the service documentation.";

/// The key of the object Private CA writes into a CRL bucket to prove its write access when
/// the CRLs are to be privately held (`S3ObjectAcl` `BUCKET_OWNER_FULL_CONTROL`).
pub const PERMISSION_PROBE_KEY_PRIVATE: &str = "acm-pca-permission-test-key-private";

/// The same probe for a publicly readable CRL (`S3ObjectAcl` `PUBLIC_READ`, the default).
pub const PERMISSION_PROBE_KEY_PUBLIC: &str = "acm-pca-permission-test-key";

/// Which probe key a configuration's `S3ObjectAcl` writes: the private one for
/// `BUCKET_OWNER_FULL_CONTROL`, the public one for the publicly readable form a configuration
/// naming no value takes ([`DEFAULT_S3_OBJECT_ACL`]).
#[must_use]
pub fn permission_probe_key(s3_object_acl: Option<&str>) -> &'static str {
    match s3_object_acl.unwrap_or(DEFAULT_S3_OBJECT_ACL) {
        "BUCKET_OWNER_FULL_CONTROL" => PERMISSION_PROBE_KEY_PRIVATE,
        _ => PERMISSION_PROBE_KEY_PUBLIC,
    }
}

/// The ARN of the Amazon S3 bucket `bucket`: `arn:aws:s3:::<bucket>`, the form a bucket
/// policy's `Resource` names the bucket itself by (a bucket name is globally unique, so the
/// Region and account fields of such an ARN are empty).
#[must_use]
pub fn bucket_arn(bucket: &str) -> String {
    format!("arn:aws:s3:::{bucket}")
}

/// The ARN of the object `key` of `bucket`, which is that bucket's ARN with the key under it.
#[must_use]
pub fn bucket_object_arn(bucket: &str, key: &str) -> String {
    format!("{}/{key}", bucket_arn(bucket))
}

/// The write-access probe a CA leaves in the bucket its CRLs go to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PermissionProbe {
    /// The bucket `CrlConfiguration$S3BucketName` names.
    pub bucket: String,
    /// The probe's own key ([`permission_probe_key`]).
    pub key: &'static str,
    /// The canned object ACL the probe is written with — the one the CRLs themselves are
    /// written with ([`crl_object_canned_acl`]), since proving the write means proving the
    /// write that is going to be made.
    pub canned_acl: &'static str,
}

/// The probe an ACCEPTED revocation configuration owes its bucket, when it names one at all.
///
/// A configuration whose CRLs are disabled, or that names no bucket, publishes nothing, so
/// there is no write access to prove.
#[must_use]
pub fn due_permission_probe(revocation: Option<&RevocationConfiguration>) -> Option<PermissionProbe> {
    let crl = revocation
        .and_then(|revocation| revocation.crl_configuration.as_ref())
        .filter(|crl| crl.enabled)?;
    Some(PermissionProbe {
        bucket: crl.s3_bucket_name.clone()?,
        key: permission_probe_key(crl.s3_object_acl.as_deref()),
        canned_acl: crl_object_canned_acl(crl.s3_object_acl.as_deref()),
    })
}

/// Write the probe `probe` into object storage, through the same in-process client every other
/// Amazon S3 call of this service takes ([`super::publish_crl`]).
///
/// A write object storage refuses is reported to the emulator's own log and nothing else: the
/// configuration the CA was given stands, exactly as it does when a CRL write is refused.
pub async fn write_permission_probe(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    probe: &PermissionProbe,
) {
    let answer = s3_client(ctx, region)
        .put_object()
        .bucket(&probe.bucket)
        .key(probe.key)
        .acl(::aws_sdk_s3::types::ObjectCannedAcl::from(probe.canned_acl))
        .body(::aws_sdk_s3::primitives::ByteStream::from(
            ::std::vec::Vec::new(),
        ))
        .send()
        .await;
    if let Err(error) = answer {
        ::tracing::warn!(
            bucket = %probe.bucket,
            key = %probe.key,
            error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
            "the write-access probe could not be written to object storage"
        );
    }
}

/// What the policy a bucket carries says about a call Private CA makes on it, in the three
/// cases a decision has to tell apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BucketGrant {
    /// The bucket's policy admits the call.
    Granted,
    /// Amazon S3 answered, and what it answered does not admit the call: a bucket carrying no
    /// policy at all, a policy about other callers, or one whose grant is scoped to another
    /// authority.
    Withheld,
    /// Amazon S3 did not say — nothing is established, so nothing is refused.
    Unknown,
}

/// Whether the bucket `bucket` WITHHOLDS the call `action` on `resource` that Private CA
/// makes for the authority `source_arn` of account `source_account`.
///
/// `true` only when Amazon S3 answered and its answer does not admit the call; a question that
/// could not be put establishes nothing and withholds nothing (see the module docs).
pub async fn bucket_withholds_from_private_ca(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    bucket: &str,
    action: &str,
    resource: &str,
    source_arn: &str,
    source_account: &str,
) -> bool {
    carried_grant(ctx, region, bucket, action, resource, source_arn, source_account).await
        == BucketGrant::Withheld
}

/// The three-way reading [`bucket_withholds_from_private_ca`] answers from.
async fn carried_grant(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    bucket: &str,
    action: &str,
    resource: &str,
    source_arn: &str,
    source_account: &str,
) -> BucketGrant {
    let document = match s3_client(ctx, region)
        .get_bucket_policy()
        .bucket(bucket)
        .send()
        .await
    {
        // A bucket whose policy Amazon S3 reports, or reports as empty: what it says decides.
        Ok(answer) => answer.policy().unwrap_or_default().to_string(),
        Err(error) => {
            // A bucket Amazon S3 reports carrying no policy grants this service nothing,
            // which is a decided answer; anything else leaves the permissions unknown.
            if ::aws_smithy_types::error::metadata::ProvideErrorMetadata::code(&error)
                == Some(NO_SUCH_BUCKET_POLICY_CODE)
            {
                return BucketGrant::Withheld;
            }
            ::tracing::warn!(
                bucket = %bucket,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "the bucket's own policy could not be read from object storage"
            );
            return BucketGrant::Unknown;
        }
    };
    let principals = [PRIVATE_CA_SERVICE_PRINCIPAL.to_string()];
    // The two confused-deputy keys AWS documents such a grant being scoped by, so a statement
    // narrowed to one authority or one account is decided against THIS call's own.
    let context = [
        (SOURCE_ARN_CONDITION_KEY.to_string(), source_arn.to_string()),
        (
            SOURCE_ACCOUNT_CONDITION_KEY.to_string(),
            source_account.to_string(),
        ),
    ];
    let request = ::service_common::iam_authorization::Request::new(action, resource, &principals)
        .with_context(&context);
    match ::service_common::iam_authorization::resource_decision(&document, &request) {
        ::service_common::iam_authorization::Decision::Allowed => BucketGrant::Granted,
        _ => BucketGrant::Withheld,
    }
}

/// IAM's global condition key naming the RESOURCE a service is acting for, which is the
/// authority a Private CA write is made on behalf of.
pub const SOURCE_ARN_CONDITION_KEY: &str = "aws:SourceArn";

/// IAM's global condition key naming the ACCOUNT that resource belongs to.
pub const SOURCE_ACCOUNT_CONDITION_KEY: &str = "aws:SourceAccount";

/// The error code Amazon S3 answers a read of the policy of a bucket that carries none with,
/// which says the bucket has no policy rather than that the read failed.
const NO_SUCH_BUCKET_POLICY_CODE: &str = "NoSuchBucketPolicy";

/// The error code Amazon S3 answers a read of the Block Public Access configuration of a bucket
/// that carries none with.
const NO_SUCH_PUBLIC_ACCESS_BLOCK_CODE: &str = "NoSuchPublicAccessBlockConfiguration";

/// Whether the bucket `bucket` blocks the publicly readable objects a CRL configuration taking
/// the default `S3ObjectAcl` would write.
///
/// "If you have have enabled the Block Public Access (BPA) feature in your S3 account, then you
/// must specify the value of this parameter as `BUCKET_OWNER_FULL_CONTROL`, and not doing so
/// results in an error." (`CrlConfiguration$S3ObjectAcl`.) The switch that decides is the one
/// Amazon S3 documents for a write carrying a public ACL (`BlockPublicAcls`: "PUT Object calls
/// fail if the request includes a public ACL"), read off the bucket itself.
///
/// `false` for every answer that is not Amazon S3 reporting that switch on — a bucket carrying
/// no configuration at all, and any failure to ask — since a refusal has to be grounded in what
/// object storage answered.
pub async fn bucket_blocks_public_objects(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    bucket: &str,
) -> bool {
    match s3_client(ctx, region)
        .get_public_access_block()
        .bucket(bucket)
        .send()
        .await
    {
        Ok(answer) => answer
            .public_access_block_configuration()
            .and_then(::aws_sdk_s3::types::PublicAccessBlockConfiguration::block_public_acls)
            .unwrap_or(false),
        Err(error) => {
            if ::aws_smithy_types::error::metadata::ProvideErrorMetadata::code(&error)
                != Some(NO_SUCH_PUBLIC_ACCESS_BLOCK_CODE)
            {
                ::tracing::warn!(
                    bucket = %bucket,
                    error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                    "the bucket's Block Public Access settings could not be read from object \
                     storage"
                );
            }
            false
        }
    }
}

/// Why the CRL configuration `revocation` is one this service will not publish to the bucket
/// it names, or `None` when it is one it will.
///
/// The ONE place `CreateCertificateAuthority` and `UpdateCertificateAuthority` read these two
/// rules out of, so the same configuration is admitted or refused the same way whichever call
/// carries it, in the same sentence:
///
/// 1. the bucket's own policy has to open the bucket to this service's principal
///    ([`bucket_withholds_from_private_ca`]), which is the permission
///    [`CRL_BUCKET_PERMISSION_MESSAGE`] names;
/// 2. a configuration that leaves `S3ObjectAcl` at its publicly readable default cannot be
///    served by a bucket that blocks public objects ([`bucket_blocks_public_objects`]), which
///    is the conflict [`BUCKET_PERMISSION_ERROR_MESSAGE`] sends a caller to.
///
/// `source_arn` is the authority the CRLs are published for — the one a grant's `aws:SourceArn`
/// is judged against — and `source_account` the account it belongs to.
///
/// Call it with NO store guard held: it awaits.
pub async fn crl_bucket_refusal(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    revocation: Option<&RevocationConfiguration>,
    source_arn: &str,
    source_account: &str,
) -> Option<&'static str> {
    let crl = revocation
        .and_then(|revocation| revocation.crl_configuration.as_ref())
        .filter(|crl| crl.enabled)?;
    let bucket = crl.s3_bucket_name.as_deref()?;
    if bucket_withholds_from_private_ca(
        ctx,
        region,
        bucket,
        BUCKET_LOCATION_ACTION,
        &bucket_arn(bucket),
        source_arn,
        source_account,
    )
    .await
    {
        return Some(CRL_BUCKET_PERMISSION_MESSAGE);
    }
    if crl.s3_object_acl.as_deref().unwrap_or(DEFAULT_S3_OBJECT_ACL) == DEFAULT_S3_OBJECT_ACL
        && bucket_blocks_public_objects(ctx, region, bucket).await
    {
        return Some(BUCKET_PERMISSION_ERROR_MESSAGE);
    }
    None
}

/// Whether the bucket an audit report is to be deposited in withholds that deposit.
///
/// The report is written as this service's own principal, so what admits it is a statement of
/// the bucket's policy granting that principal the object write at the key the report goes to
/// — judged for the authority the report is about, which is what a grant scoped by
/// `aws:SourceArn` to one certificate authority admits.
///
/// Call it with NO store guard held: it awaits.
pub async fn audit_report_bucket_withholds(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    deposit: &AuditReportDeposit,
    source_arn: &str,
    source_account: &str,
) -> bool {
    bucket_withholds_from_private_ca(
        ctx,
        region,
        &deposit.bucket,
        OBJECT_WRITE_ACTION,
        &bucket_object_arn(&deposit.bucket, &deposit.key),
        source_arn,
        source_account,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the probe a CRL configuration leaves in its bucket is the one its `S3ObjectAcl`
    /// names — the private key for the privately held form, the public one for the publicly
    /// readable form a configuration naming no value takes — and it is written with the same
    /// canned ACL the CRLs themselves are.
    #[test]
    fn the_probe_follows_the_object_acl_the_configuration_names() {
        // (case, the configured S3ObjectAcl, the probe key, the canned ACL)
        let rows = [
            (
                "privately held CRLs",
                Some("BUCKET_OWNER_FULL_CONTROL"),
                PERMISSION_PROBE_KEY_PRIVATE,
                "bucket-owner-full-control",
            ),
            (
                "publicly readable CRLs",
                Some("PUBLIC_READ"),
                PERMISSION_PROBE_KEY_PUBLIC,
                "public-read",
            ),
            (
                "no value, which takes the publicly readable default",
                None,
                PERMISSION_PROBE_KEY_PUBLIC,
                "public-read",
            ),
        ];
        for (case, acl, key, canned) in rows {
            let revocation = RevocationConfiguration {
                crl_configuration: Some(CrlConfiguration {
                    enabled: true,
                    expiration_in_days: Some(7),
                    s3_bucket_name: Some("revocation".to_string()),
                    s3_object_acl: acl.map(str::to_string),
                    ..CrlConfiguration::default()
                }),
                ocsp_configuration: None,
            };
            let probe = due_permission_probe(Some(&revocation));
            assert_eq!(
                probe,
                Some(PermissionProbe {
                    bucket: "revocation".to_string(),
                    key,
                    canned_acl: canned,
                }),
                "case {case:?}: expected the probe {key:?} written {canned:?}, got {probe:?}"
            );
        }
    }

    /// RULE: a configuration that publishes no CRL at all owes its bucket no probe — there is
    /// no write access to prove.
    #[test]
    fn a_configuration_that_publishes_nothing_owes_no_probe() {
        // (case, the revocation configuration)
        let rows: [(&str, Option<RevocationConfiguration>); 4] = [
            ("no revocation configuration at all", None),
            (
                "an empty revocation configuration",
                Some(RevocationConfiguration::default()),
            ),
            (
                "CRLs disabled",
                Some(RevocationConfiguration {
                    crl_configuration: Some(CrlConfiguration::default()),
                    ocsp_configuration: None,
                }),
            ),
            (
                "CRLs enabled with no bucket named",
                Some(RevocationConfiguration {
                    crl_configuration: Some(CrlConfiguration {
                        enabled: true,
                        ..CrlConfiguration::default()
                    }),
                    ocsp_configuration: None,
                }),
            ),
        ];
        for (case, revocation) in rows {
            let probe = due_permission_probe(revocation.as_ref());
            assert!(
                probe.is_none(),
                "case {case:?}: expected no probe, got {probe:?}"
            );
        }
    }

    /// RULE: the ARNs a bucket policy's `Resource` names are built from the bucket and the key
    /// alone — a bucket name is globally unique, so neither carries a Region or an account.
    #[test]
    fn the_bucket_and_object_arns_carry_no_region_or_account() {
        // (case, bucket, key, the object ARN)
        let rows = [
            (
                "a report under its authority's folder",
                "pca-audit",
                "audit-report/11111111-2222-3333-4444-555555555555/report.csv",
                "arn:aws:s3:::pca-audit/audit-report/11111111-2222-3333-4444-555555555555/\
                 report.csv",
            ),
            (
                "a probe at the bucket's root",
                "pca.revocation-01",
                PERMISSION_PROBE_KEY_PRIVATE,
                "arn:aws:s3:::pca.revocation-01/acm-pca-permission-test-key-private",
            ),
        ];
        for (case, bucket, key, expected) in rows {
            let bucket_only = bucket_arn(bucket);
            assert_eq!(
                bucket_only,
                format!("arn:aws:s3:::{bucket}"),
                "case {case:?}: expected the bucket's own ARN, got {bucket_only:?}"
            );
            let object = bucket_object_arn(bucket, key);
            assert_eq!(
                object, expected,
                "case {case:?}: expected {expected:?}, got {object:?}"
            );
        }
    }
}
