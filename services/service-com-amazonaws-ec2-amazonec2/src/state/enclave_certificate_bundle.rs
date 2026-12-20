// SPDX-License-Identifier: CC0-1.0

//! The CERTIFICATE BUNDLE an enclave certificate association uploads, where Amazon S3 owns it.
//!
//! "When the IAM role is associated with the ACM certificate, the certificate, certificate
//! chain, and encrypted private key are placed in an Amazon S3 location that only the
//! associated IAM role can access" (`AssociateEnclaveCertificateIamRole`), and the association
//! answers WHERE it placed them — "the name of the Amazon S3 bucket to which the certificate
//! was uploaded" and "the Amazon S3 object key where the certificate, certificate chain, and
//! encrypted private key bundle are stored"
//! (`AssociateEnclaveCertificateIamRoleResult$CertificateS3BucketName` and
//! `$CertificateS3ObjectKey`). A bucket and a key are Amazon S3's resources, so the only place
//! that upload can happen is in THAT service's store: this module performs it there, through
//! the tree's one construction of the in-process Amazon S3 client
//! (`service_common::s3_client`), so the names the association reports — and the names every
//! later report of it repeats — resolve for the role that was granted `s3:GetObject` on them.
//! Nothing here opens a socket or names another service crate.
//!
//! The inverse is the same contract read backwards: "disassociating an IAM role from an ACM
//! certificate removes the Amazon S3 object that contains the certificate, certificate chain,
//! and encrypted private key from the Amazon S3 bucket"
//! (`DisassociateEnclaveCertificateIamRole`), so the removal deletes the object the
//! association wrote ([`remove_enclave_certificate_bundle`]).
//!
//! WHAT the object holds is the certificate's own material, read from the service that holds
//! it ([`super::acm_certificate_material`]) rather than made up here: the PEM certificate and
//! the PEM chain of trust ACM hands out for it. The PRIVATE KEY half of the documented bundle
//! is deliberately not written — the key would then be readable by anything that can read the
//! object, and the encryption the association reports a key id for is not something this
//! emulator performs — so the bundle carries the material that is really there and nothing
//! that only looks like it.
//!
//! An answer about the bucket or the object is the object store's to give. A refusal it
//! ANSWERED means no bundle was stored, which the association reports rather than hides; a
//! failure carrying no error code is not an answer about the upload at all — there was no
//! object store to ask — so it establishes nothing, the rule every cross-service hop of this
//! crate follows ([`super::write_stored_ami_object`]).
//!
//! Every call here AWAITS, so it is made with NO state guard held.

use ::smithy_server_runtime::OperationContext;

use super::AcmCertificateMaterial;

/// The media type the bundle object is stored under: it is a JSON document, which is what a
/// reader of the object is handed.
const BUNDLE_MEDIA_TYPE: &str = "application/json";

/// The member the bundle document carries the PEM certificate under.
const BUNDLE_CERTIFICATE_MEMBER: &str = "certificate";

/// The member it carries the PEM chain of trust under, absent for a certificate the owning
/// service hands out no chain for.
const BUNDLE_CERTIFICATE_CHAIN_MEMBER: &str = "certificateChain";

/// The Region an Amazon S3 `CreateBucket` that carries NO location constraint places its
/// bucket in: "if you don't specify a Region, the bucket is created in the US East (N.
/// Virginia) Region (us-east-1) by default"
/// (`CreateBucketConfiguration$LocationConstraint`), which is also why
/// `BucketLocationConstraint` enumerates every other Region code but not this one.
const UNCONSTRAINED_BUCKET_REGION: &str = "us-east-1";

/// The HTTP status Amazon S3 answers a `CreateBucket` whose name the one bucket namespace
/// already holds with: `BucketAlreadyOwnedByYou` and `BucketAlreadyExists` — the two errors
/// `CreateBucket` models — are both 409.
const BUCKET_EXISTS_STATUS: u16 = 409;

/// The bundle document for `material`: the certificate the association is about, and the chain
/// of trust ACM hands out with it.
///
/// Stated once, so the object this module writes and anything that reads it back describe one
/// document.
#[must_use]
pub fn enclave_certificate_bundle_document(material: &AcmCertificateMaterial) -> Vec<u8> {
    let mut document = ::serde_json::Map::new();
    document.insert(
        BUNDLE_CERTIFICATE_MEMBER.to_string(),
        ::serde_json::Value::String(material.certificate_pem.clone()),
    );
    if let Some(chain) = material.certificate_chain_pem.as_deref() {
        document.insert(
            BUNDLE_CERTIFICATE_CHAIN_MEMBER.to_string(),
            ::serde_json::Value::String(chain.to_string()),
        );
    }
    ::serde_json::Value::Object(document)
        .to_string()
        .into_bytes()
}

/// Upload the bundle of `certificate_arn` to `bucket` under `object_key`, standing the bucket
/// up first where the object store does not hold it yet.
///
/// `Err` is the answer Amazon S3 gave when it REFUSED the upload, which means no bundle is
/// stored at the names the association would report. `Ok` is the upload stored, and it is also
/// the answer for everything that establishes nothing about it: a failure carrying no error
/// code (an emulator assembled with no object store to ask), and a certificate the owning
/// service hands out no material for (nothing was uploaded because there is nothing to
/// upload) — both of which are traced for an operator rather than turned into a refusal of a
/// request that named a certificate ACM holds.
pub async fn upload_enclave_certificate_bundle(
    ctx: &OperationContext<'_>,
    region: &str,
    bucket: &str,
    object_key: &str,
    certificate_arn: &str,
) -> Result<(), String> {
    let Some(material) = super::acm_certificate_material(ctx, region, certificate_arn).await else {
        ::tracing::debug!(
            certificate = %certificate_arn,
            bucket = %bucket,
            key = %object_key,
            "the certificate manager handed out no material for this certificate, so no \
             enclave certificate bundle was uploaded for it"
        );
        return Ok(());
    };
    create_bundle_bucket(ctx, region, bucket).await?;
    write_bundle_object(
        ctx,
        region,
        bucket,
        object_key,
        enclave_certificate_bundle_document(&material),
    )
    .await
}

/// Stand up the bucket the bundles of this account's enclave certificates are uploaded to, in
/// `region`, unless the object store already holds it.
///
/// The bucket is the SERVICE's rather than the caller's — no request names it
/// ([`super::enclave_certificate_s3_bucket_name`]) — so the association creates it the first
/// time it uploads a bundle into it, and every later upload finds it there. A name the one
/// bucket namespace already holds answers 409, and this emulator serves one account, so that
/// bucket is this account's own and the upload goes into it.
async fn create_bundle_bucket(
    ctx: &OperationContext<'_>,
    region: &str,
    bucket: &str,
) -> Result<(), String> {
    // The bucket is placed in the Region of the call, which on a `CreateBucket` is said with
    // the location constraint rather than with the signing Region — see
    // [`UNCONSTRAINED_BUCKET_REGION`] for the one Region that is said by saying nothing.
    let mut create = ::service_common::s3_client::s3_client(ctx.callback(), region)
        .create_bucket()
        .bucket(bucket);
    if region != UNCONSTRAINED_BUCKET_REGION {
        create = create.create_bucket_configuration(
            ::aws_sdk_s3::types::CreateBucketConfiguration::builder()
                .location_constraint(::aws_sdk_s3::types::BucketLocationConstraint::from(region))
                .build(),
        );
    }
    let error = match create.send().await {
        // The bucket is there now.
        Ok(_) => return Ok(()),
        Err(error) => error,
    };
    let answered_exists = error
        .raw_response()
        .is_some_and(|response| response.status().as_u16() == BUCKET_EXISTS_STATUS);
    if answered_exists {
        // It was already there, so there was nothing to create.
        return Ok(());
    }
    let Some(answer) = answered(&error) else {
        ::tracing::debug!(
            bucket = %bucket,
            region = %region,
            error = ?error,
            "nothing answered the create of the enclave certificate bundle bucket: this \
             emulator has no Amazon S3 to upload a bundle into"
        );
        return Ok(());
    };
    ::tracing::warn!(
        bucket = %bucket,
        region = %region,
        answer = %answer,
        "the emulator's Amazon S3 refused the create of the enclave certificate bundle bucket"
    );
    Err(answer)
}

/// Write `body` into `bucket` under `object_key` — the bundle object itself.
async fn write_bundle_object(
    ctx: &OperationContext<'_>,
    region: &str,
    bucket: &str,
    object_key: &str,
    body: Vec<u8>,
) -> Result<(), String> {
    let stored = ::service_common::s3_client::s3_client(ctx.callback(), region)
        .put_object()
        .bucket(bucket)
        .key(object_key)
        .content_type(BUNDLE_MEDIA_TYPE)
        .body(::aws_sdk_s3::primitives::ByteStream::from(body))
        .send()
        .await;
    let error = match stored {
        Ok(_) => return Ok(()),
        Err(error) => error,
    };
    let Some(answer) = answered(&error) else {
        ::tracing::debug!(
            bucket = %bucket,
            key = %object_key,
            error = ?error,
            "nothing answered the upload of an enclave certificate bundle: this emulator has \
             no Amazon S3 to store it in"
        );
        return Ok(());
    };
    ::tracing::warn!(
        bucket = %bucket,
        key = %object_key,
        answer = %answer,
        "the emulator's Amazon S3 refused the upload of an enclave certificate bundle"
    );
    Err(answer)
}

/// Remove the bundle object a disassociation takes away, at `bucket`/`object_key`.
///
/// "Disassociating an IAM role from an ACM certificate removes the Amazon S3 object that
/// contains the certificate, certificate chain, and encrypted private key from the Amazon S3
/// bucket" (`DisassociateEnclaveCertificateIamRole`) — one object per association, because the
/// key is the pair ("the object key is formatted as follows: `role_arn`/`certificate_arn`"), so
/// taking one association away leaves every other role's bundle where it is.
///
/// Amazon S3's `DeleteObject` is itself indifferent to whether the object was there, and this
/// service has nothing to answer about the removal either way — the disassociation's own answer
/// is that the role no longer has access — so a failure is traced for an operator and nothing
/// else.
pub async fn remove_enclave_certificate_bundle(
    ctx: &OperationContext<'_>,
    region: &str,
    bucket: &str,
    object_key: &str,
) {
    if let Err(error) = ::service_common::s3_client::s3_client(ctx.callback(), region)
        .delete_object()
        .bucket(bucket)
        .key(object_key)
        .send()
        .await
    {
        ::tracing::debug!(
            bucket = %bucket,
            key = %object_key,
            error = ?error,
            "the enclave certificate bundle of a disassociated role was not removed from the \
             object store"
        );
    }
}

/// What the object store SAID about a failed call, as one sentence — and `None` for a failure
/// carrying no error code at all, which is not an answer about the bucket or the object.
fn answered<E: ::aws_smithy_types::error::metadata::ProvideErrorMetadata>(
    error: &E,
) -> Option<String> {
    // The trait the two reading methods below belong to is in scope through the bound above.
    let code = error.code()?.to_string();
    Some(match error.message() {
        Some(message) => format!("{code}: {message}"),
        None => code,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The document is the material the owning service handed out: the certificate under the
    /// member a reader of the bundle takes it from, and the chain beside it only where there
    /// is one.
    #[test]
    fn the_bundle_document_carries_the_material_acm_handed_out() {
        // (case, the material, the chain the document should carry)
        let rows: Vec<(&str, AcmCertificateMaterial, Option<&str>)> = vec![
            (
                "a certificate with a chain of trust",
                AcmCertificateMaterial {
                    certificate_pem: "-----BEGIN CERTIFICATE-----\nleaf\n-----END CERTIFICATE-----"
                        .to_string(),
                    certificate_chain_pem: Some(
                        "-----BEGIN CERTIFICATE-----\nca\n-----END CERTIFICATE-----".to_string(),
                    ),
                },
                Some("-----BEGIN CERTIFICATE-----\nca\n-----END CERTIFICATE-----"),
            ),
            (
                "a certificate the owning service handed out no chain for",
                AcmCertificateMaterial {
                    certificate_pem: "-----BEGIN CERTIFICATE-----\nalone\n-----END CERTIFICATE-----"
                        .to_string(),
                    certificate_chain_pem: None,
                },
                None,
            ),
        ];

        for (case, material, chain) in rows {
            let document: ::serde_json::Value =
                ::serde_json::from_slice(&enclave_certificate_bundle_document(&material))
                    .unwrap_or_else(|error| {
                        panic!("case {case:?}: the bundle must be a JSON document, got {error}")
                    });
            assert_eq!(
                document[BUNDLE_CERTIFICATE_MEMBER].as_str(),
                Some(material.certificate_pem.as_str()),
                "case {case:?}: expected the certificate ACM handed out, got {document}"
            );
            assert_eq!(
                document[BUNDLE_CERTIFICATE_CHAIN_MEMBER].as_str(),
                chain,
                "case {case:?}: expected the chain {chain:?}, got {document}"
            );
            assert!(
                !document.to_string().contains("PRIVATE KEY"),
                "case {case:?}: expected no private key in the bundle, got {document}"
            );
        }
    }
}
