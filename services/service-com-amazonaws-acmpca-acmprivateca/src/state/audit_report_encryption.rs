// SPDX-License-Identifier: CC0-1.0

//! Whether the key the destination bucket SEALS this service's objects with lets Amazon Web
//! Services Private CA write them.
//!
//! "Amazon Web Services Private CA assets that are stored in Amazon S3 can be protected with
//! encryption." (`CreateCertificateAuthorityAuditReport` docs.) A bucket whose default
//! encryption names a customer managed KMS key seals every object written into it under that
//! key, so the write this service performs on the caller's behalf is a KMS operation on it: the
//! bytes are encrypted under a data key KMS MINTS under that key, which is
//! [`OBJECT_WRITE_KEY_ACTION`] — the one operation the object store's own write decision asks
//! an SSE-KMS object's key for, so the emulator holds ONE account of what storing such an
//! object performs. What decides whether this service MAY perform it is the key's own KEY
//! POLICY, read for the service principal Private CA calls other services as
//! ([`PRIVATE_CA_SERVICE_PRINCIPAL`], the one this service's bucket-side permissions are read
//! for too — [`super::bucket_permissions`] is what a bucket has to let this service DO, and
//! this module what the key it seals the object with has to let it do).
//!
//! The SCOPING matters because it is how such a key is normally written: a key policy grants
//! the service that operation only under [`S3_ARN_ENCRYPTION_CONTEXT_KEY`], the
//! encryption-context entry Amazon S3 binds an object's data key to, so one key can be
//! confined to one bucket or to the objects under one prefix. Which ARN that entry carries is
//! Amazon S3's own rule: "Amazon S3 uses the object or bucket Amazon Resource Name (ARN) as
//! the encryption context pair" (Amazon S3 User Guide, *Using server-side encryption with KMS
//! keys*) — the BUCKET's ARN for an object stored under an S3 Bucket Key, and the object's own
//! otherwise. So a grant scoped to the objects under a bucket does not cover a write the
//! bucket's own S3 Bucket Key binds to the bucket, and a call that would perform such a write
//! is refused rather than answered with a key nothing could have sealed.
//!
//! Both answers come from the service that OWNS them — Amazon S3 for the bucket's default
//! encryption configuration, Amazon Web Services KMS for the key, its manager and its key
//! policy — reached the way the framework documents a handler reaching another emulated
//! service ([`smithy_server_runtime::OperationContext::callback`]): an AWS SDK client over the
//! in-process callback's HTTP client and credentials, so nothing here opens a socket or leaves
//! the host. The decision itself is [`::service_common::iam_authorization`], the tree's one
//! evaluation of policy documents against `(action, resource, principal)`.
//!
//! An answer that is not one of those services stating the bucket's or the key's own facts —
//! an emulator with no object store or no KMS mounted beside this one, a refusal, any other
//! failure to ask — establishes NOTHING, so it refuses nothing: a refusal has to be grounded
//! in what the owning service answered. A key Amazon Web Services MANAGES is left alone for
//! the same reason the services that read one leave it alone: its policy is written by Amazon
//! Web Services for the service that uses the key, so there is no statement of the caller's to
//! judge. Every call made here READS, so a refused request leaves the bucket, the key and this
//! service's own store exactly as the caller left them.

use ::service_common::iam_authorization::{self as iam, Decision};

use super::*;

/// The KMS operation storing one SSE-KMS object performs on the key that seals it: the data
/// key its bytes are encrypted under is one KMS mints under that key.
///
/// The same operation the object store's own decision about such a write asks that key for, so
/// a key policy admits this service's write here exactly where it would admit the write there.
const OBJECT_WRITE_KEY_ACTION: &str = "kms:GenerateDataKey";

/// The condition key a key policy scopes a grant to one bucket or to the objects under it by:
/// the encryption-context entry Amazon S3 binds an SSE-KMS object's data key to, naming the
/// resource being encrypted.
const S3_ARN_ENCRYPTION_CONTEXT_KEY: &str = "kms:EncryptionContext:aws:s3:arn";

/// The condition key naming the service the KMS request is made THROUGH, whose value is that
/// service's regional endpoint name — Amazon S3's, since the key is used by the object write.
const VIA_SERVICE_KEY: &str = "kms:ViaService";

/// The condition key naming the account the KMS request is made under.
const CALLER_ACCOUNT_KEY: &str = "kms:CallerAccount";

/// The `SSEAlgorithm` members of a default encryption configuration that seal an object under
/// a KMS key: "server-side encryption with Key Management Service (KMS) keys (SSE-KMS)" and
/// its dual-layer form (`ServerSideEncryptionByDefault$SSEAlgorithm`, whose values are
/// `AES256`, `aws:kms` and `aws:kms:dsse`). Every other member seals it under a key the
/// caller grants nothing on.
const KMS_SSE_ALGORITHMS: &[&str] = &["aws:kms", "aws:kms:dsse"];

/// Whether the key the bucket `bucket` seals the object `key` with WITHHOLDS the write this
/// service would perform — which is what the call asking for that write is refused for
/// ([`BUCKET_PERMISSION_ERROR_MESSAGE`], the one sentence this service words a destination it
/// may not write into with).
///
/// `false` — refuse nothing — for a bucket whose default encryption seals objects under no
/// customer managed key (Amazon S3's own managed keys, and the Amazon Web Services managed key
/// a KMS rule naming no key uses), for a key whose policy grants the service principal the
/// operations the write performs, and for every answer that establishes nothing about the
/// bucket or the key (see the module docs).
pub async fn report_encryption_withholds_write(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    bucket: &str,
    key: &str,
) -> bool {
    let Some(sealed) = default_encryption_key(ctx, region, bucket).await else {
        return false;
    };
    let Some(customer_key) = customer_managed_key(ctx, region, &sealed.kms_key_id).await else {
        return false;
    };
    // What the data key is bound to, by Amazon S3's own rule: the bucket under an S3 Bucket
    // Key, the object itself otherwise (the module docs carry the sentence). Both ARNs are
    // spelled by the one place this service spells an Amazon S3 ARN
    // ([`super::bucket_permissions`]).
    let encrypted = if sealed.bucket_key_enabled {
        bucket_arn(bucket)
    } else {
        bucket_object_arn(bucket, key)
    };
    !key_policy_permits_write(&customer_key.policy, region, &customer_key.key_arn, &encrypted)
}

/// The KMS key a bucket's default encryption seals new objects under, as the two facts the
/// decision needs.
#[derive(Debug, Clone, PartialEq, Eq)]
struct SealedByKey {
    /// `ApplyServerSideEncryptionByDefault$KMSMasterKeyID`, as the configuration carries it.
    kms_key_id: String,
    /// `ServerSideEncryptionRule$BucketKeyEnabled`, which decides which ARN the encryption
    /// context carries.
    bucket_key_enabled: bool,
}

/// The customer managed key `bucket`'s default encryption configuration seals new objects
/// under, and `None` when it seals them under none to judge.
///
/// `None` covers every rule that is not SSE-KMS under a NAMED key: a bucket encrypted with
/// Amazon S3 managed keys, and a KMS rule naming no key — which is the Amazon Web Services
/// managed key for Amazon S3, whose policy Amazon Web Services writes for the service that uses
/// it. It also covers every answer that is not Amazon S3 stating the bucket's configuration,
/// which establishes nothing.
async fn default_encryption_key(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    bucket: &str,
) -> Option<SealedByKey> {
    let answer = s3_client(ctx, region)
        .get_bucket_encryption()
        .bucket(bucket)
        .send()
        .await;
    let configuration = match answer {
        Ok(configuration) => configuration,
        Err(error) => {
            ::tracing::debug!(
                bucket = ?bucket,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "the destination bucket's default encryption could not be read, so the key \
                 sealing what is written into it is not judged"
            );
            return None;
        }
    };
    let settings = configuration.server_side_encryption_configuration()?;
    settings
        .rules()
        .iter()
        .find_map(|rule| {
            let by_default = rule.apply_server_side_encryption_by_default()?;
            if !KMS_SSE_ALGORITHMS.contains(&by_default.sse_algorithm().as_str()) {
                return None;
            }
            Some(SealedByKey {
                kms_key_id: by_default.kms_master_key_id()?.to_string(),
                // "General purpose buckets - By default, S3 Bucket Key is not enabled"
                // (`ServerSideEncryptionRule$BucketKeyEnabled`), so a rule that names none
                // has it off.
                bucket_key_enabled: rule.bucket_key_enabled().unwrap_or(false),
            })
        })
}

/// A customer managed KMS key as the decision reads it: the ARN a key policy's own `Resource`
/// stands for, and the policy itself.
#[derive(Debug, Clone, PartialEq, Eq)]
struct CustomerManagedKey {
    /// `KeyMetadata$Arn`, the key the decision names as its resource: "in a key policy, the
    /// value of the `Resource` element is `*`, which means this KMS key" (Key Management
    /// Service Developer Guide, *Key policies*).
    key_arn: String,
    /// The document `GetKeyPolicy` serves for it.
    policy: String,
}

/// What KMS holds for the key `key_id` names, and `None` when there is nothing of the
/// caller's to judge: a key Amazon Web Services manages, whose key policy Amazon Web Services
/// writes for the service that uses the key, and every answer that is not KMS stating the
/// key's own facts (see the module docs).
///
/// The key itself is read through the tree's ONE reading of a KMS key identifier
/// ([`::service_common::kms_key::described_key`], which resolves every form the identifier
/// takes, in the Region the key lives in, and classifies the answer), and the policy is asked
/// over THAT same hop ([`::service_common::kms_key::endpoint_holding`]) — nothing here builds a
/// client or re-decides which key the configuration named. `GetKeyPolicy` is answered for a key
/// rather than for an alias ("Specify the key ID or key ARN of the KMS key",
/// `GetKeyPolicyRequest$KeyId`), so the ARN KMS reported is what it is asked for.
async fn customer_managed_key(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    key_id: &str,
) -> Option<CustomerManagedKey> {
    let ::service_common::kms_key::KeyAnswer::Described(described) =
        ::service_common::kms_key::described_key(ctx, region, key_id).await
    else {
        return None;
    };
    if described.is_aws_managed() {
        return None;
    }
    let client = ::service_common::kms_key::endpoint_holding(ctx, region, key_id)?;
    let key_arn = described.key_arn;
    match client.get_key_policy().key_id(&key_arn).send().await {
        Ok(answer) => Some(CustomerManagedKey {
            key_arn,
            policy: answer.policy()?.to_string(),
        }),
        Err(error) => unjudged_key(key_id, &error),
    }
}

/// Note that KMS did not state the key's facts, so the key is judged against no policy and
/// nothing is refused on it.
///
/// Worth a line to an operator, because a deployment with no KMS to ask is one where this
/// gate does not run; the configuration's own value is rendered in its escaped `Debug` form,
/// so an identifier carrying a newline cannot forge a log line.
fn unjudged_key<E: ::std::error::Error + 'static, R: ::std::fmt::Debug>(
    key_id: &str,
    error: &::aws_smithy_runtime_api::client::result::SdkError<E, R>,
) -> Option<CustomerManagedKey> {
    ::tracing::debug!(
        kms_key = ?key_id,
        error = %::aws_smithy_types::error::display::DisplayErrorContext(error),
        "KMS stated nothing about the key the destination bucket seals this service's \
         objects with, so the key is not judged against a policy"
    );
    None
}

/// Whether `policy` lets Amazon Web Services Private CA store an object sealed under the key
/// `key_arn` names, whose data key is bound to `encrypted_arn`.
///
/// Permitted only when the policy ALLOWS the service principal the operation the write performs
/// ([`OBJECT_WRITE_KEY_ACTION`]): a policy that states nothing about this principal grants it
/// nothing, one scoped by an encryption context the write does not carry grants it nothing here,
/// and an explicit deny refuses whatever else the document allows.
fn key_policy_permits_write(
    policy: &str,
    region: &str,
    key_arn: &str,
    encrypted_arn: &str,
) -> bool {
    let principals = [PRIVATE_CA_SERVICE_PRINCIPAL.to_string()];
    let account = ::emulator_server::emulator_account_id().to_string();
    let context = [
        (
            S3_ARN_ENCRYPTION_CONTEXT_KEY.to_string(),
            encrypted_arn.to_string(),
        ),
        (
            VIA_SERVICE_KEY.to_string(),
            format!("s3.{region}.amazonaws.com"),
        ),
        (CALLER_ACCOUNT_KEY.to_string(), account),
    ];
    let published = [
        S3_ARN_ENCRYPTION_CONTEXT_KEY,
        VIA_SERVICE_KEY,
        CALLER_ACCOUNT_KEY,
    ];
    let request = iam::Request::new(OBJECT_WRITE_KEY_ACTION, key_arn, &principals)
        .with_context(&context)
        .with_published_keys(&published);
    iam::resource_decision(policy, &request) == Decision::Allowed
}
