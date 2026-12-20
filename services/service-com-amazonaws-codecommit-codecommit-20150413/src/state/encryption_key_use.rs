// SPDX-License-Identifier: CC0-1.0

//! Whether a repository's KMS key may actually be USED: whether the key is one that can
//! encrypt a repository at all, and whether the authorities in force over it let THIS
//! caller have CodeCommit use it for THIS repository.
//!
//! [`super::encryption_key`] answers which key a selector names and whether KMS reports it
//! disabled. This module answers the two questions that remain, both of which KMS owns:
//!
//! 1. **Can the key encrypt a repository at all?** A repository's contents are sealed with
//!    a data key, so the key it is encrypted under has to be one KMS generates and unwraps
//!    data keys with: a SYMMETRIC ENCRYPTION key, which is KMS's own partition of the key
//!    specs ([`kms_store::Cmk::is_symmetric_encryption`] — an AES key whose `KeyUsage` is
//!    `ENCRYPT_DECRYPT`). An asymmetric key, a key whose usage is signing or message
//!    authentication, performs no such operation, so naming one is the modelled
//!    `EncryptionKeyInvalidUsageException` ("a KMS encryption key was used to try and
//!    encrypt or decrypt a repository, but either the repository or the key was not in a
//!    valid state to support the operation", client, 400). And a key lives at ONE Region's
//!    endpoint,
//!    which is the endpoint the repository's own Region is served from, so a key ARN naming
//!    another Region names no key this Region can reach: the modelled
//!    `EncryptionKeyNotFoundException`. A multi-Region key is no exception — its replica in
//!    another Region is a key of that Region.
//!
//! 2. **May this caller have the key used?** A cryptographic operation on a customer
//!    managed key is authorized by the key's own policy, by the calling principal's
//!    identity-based policies and by the grants on the key, and CodeCommit performs that
//!    operation on the caller's behalf — so a caller the key's authorities do not reach is
//!    refused with the modelled `EncryptionKeyAccessDeniedException`, with nothing read or
//!    written. The judgement is KMS's OWN ([`kms_authorization::authorize_use`]) over the
//!    key record in the KMS store on this same shared engine, asked with
//!    `kms:ViaService` naming this service's path to the key ([`via_service`]) and with the
//!    repository's id as the encryption context ([`REPOSITORY_ENCRYPTION_CONTEXT_KEY`]), so
//!    a key policy scoped to one repository id admits that repository and no other, and a
//!    policy that allows no cryptographic action admits nothing.
//!
//! The context entry is what makes the second question about the REPOSITORY and not only
//! about the key: CodeCommit names the repository it is acting for under
//! `aws:codecommit:id`, which is the condition key a customer writes
//! `kms:EncryptionContext:aws:codecommit:id` against.
//!
//! Nothing is refused on evidence this emulator does not hold: a selector KMS resolves no
//! key for (a key in an account or a key store this emulator does not keep) is left exactly
//! as [`super::encryption_key`] leaves it — a call AWS serves is not refused for want of a
//! key record to read.
//!
//! LOCKING: the caller is resolved BEFORE the KMS store is locked, because resolving it
//! reads the STS and IAM stores; this module then takes the KMS store's lock and no other,
//! and no KMS operation reaches into the CodeCommit store, so a handler asking while it
//! holds this service's own guard can never take two stores in opposite orders.
//!
//! A credential that speaks for NO principal at all — a session whose expiry the clock has
//! passed — is one the emulator's own signature verification refuses before any handler
//! runs, and where it does reach a handler (an endpoint serving unsigned requests) this
//! service has already resolved the request to the account's own principal
//! ([`caller_identity_arn`]); this gate states nothing about such a request rather than
//! deciding it for a principal the rest of the request is not being served as.

use super::*;

use ::service_com_amazonaws_kms_trentservice::state as kms_store;
use ::service_com_amazonaws_kms_trentservice::state::authorization as kms_authorization;

/// The encryption-context entry CodeCommit names the repository it is acting for under,
/// which is what a key policy conditioned on
/// `kms:EncryptionContext:aws:codecommit:id` is written against. Its value is the
/// repository's id ([`Repository::repository_id`]).
pub const REPOSITORY_ENCRYPTION_CONTEXT_KEY: &str = "aws:codecommit:id";

/// The KMS operation that OPENS a repository's contents — unwrapping the data key they are
/// sealed with — which is the authority every call that reads or writes those contents
/// needs.
const DECRYPT_OPERATION: &str = "Decrypt";

/// The KMS operation that mints the data key new contents are sealed with, which a call
/// that STORES contents needs beside [`DECRYPT_OPERATION`].
const GENERATE_DATA_KEY_OPERATION: &str = "GenerateDataKey";

/// The regional endpoint name a cryptographic operation CodeCommit performs on a caller's
/// behalf reaches the key through: the value of `kms:ViaService`, which is what a key policy
/// confining a key to this service's use of it names.
fn via_service(region: &str) -> String {
    format!(
        "{}.{region}.amazonaws.com",
        crate::service::identity_authorization::ACTION_NAMESPACE
    )
}

/// Why a `kmsKeyId` a request names cannot become the key a repository is encrypted under.
///
/// One value for the two operations that BIND a key to a repository, so neither can refuse
/// the same key in different terms; each maps it onto the error of its own model.
#[derive(Debug)]
pub enum RejectedEncryptionKey {
    /// The key is not at the endpoint the repository's Region is served from, so this
    /// Region holds no such key.
    NotFound(EncryptionKeyNotFoundException),
    /// The key cannot generate or unwrap a data key, so it cannot encrypt a repository.
    InvalidUsage(EncryptionKeyInvalidUsageException),
    /// The authorities in force over the key do not let this caller have CodeCommit use it
    /// for this repository.
    AccessDenied(EncryptionKeyAccessDeniedException),
}

/// How this service words `EncryptionKeyNotFoundException`, including for a key that is
/// not at the endpoint the repository's Region is served from: the fixed words around the
/// key the refused call would have used, which is the refusal's one variable part — the
/// same shape as the `EncryptionKeyDisabledException` this crate already words
/// ([`encryption_key_disabled_message`]).
pub fn encryption_key_not_found_message(named_key: &str) -> String {
    format!("KMS key {named_key} is not found")
}

/// How this service words `EncryptionKeyInvalidUsageException`, the refusal of a key that
/// performs no data-key operation: the same fixed words around the key, stating what about
/// the key is wrong with it.
pub fn encryption_key_invalid_usage_message(named_key: &str) -> String {
    format!("KMS key {named_key} has invalid key usage")
}

/// How this service words `EncryptionKeyAccessDeniedException`: CodeCommit is the one
/// refused, because it is CodeCommit that performs the cryptographic operation — on the
/// caller's behalf and therefore under the caller's own authority — and the key it could not
/// use is the refusal's one variable part. Neither the principal nor the document that
/// withheld the permission is named, which is what a refusal about a key the caller may not
/// even read can say.
pub fn encryption_key_access_denied_message(named_key: &str) -> String {
    format!("AWS CodeCommit is not authorized to access the KMS key {named_key}")
}

/// How a refusal of the ROTATION names the key it could not use: a rotation needs the key
/// the repository is on now AND the key it is being pointed at — the first to open what is
/// there, the second to seal it — so the refusal names the pair rather than claiming which
/// of the two was withheld.
pub fn rotated_encryption_key_name(kms_key_id: &str) -> String {
    format!("The current KMS key of this repository or {kms_key_id}")
}

/// Why `kms_key_id` cannot become the key the repository `repository_id` in `region` is
/// encrypted under, or `None` when it can.
///
/// Asked by `CreateRepository` and `UpdateRepositoryEncryptionKey` once the selector has
/// been resolved to the key itself ([`resolve_encryption_key`]) and before anything is
/// recorded, so a refused call leaves the account exactly as it was. `repository_id` is the
/// id of the repository the key would encrypt — the one the create is about to hold, or the
/// one being rotated — because that id is the encryption context the key is used under.
/// `named_key` is how the refusal NAMES the key it could not use: the SELECTOR the request
/// asked for the key by — which for a create naming no key at all is the service's managed
/// key alias ([`DEFAULT_ENCRYPTION_KEY_ALIAS`]) — and, for a rotation, the pair that call
/// needs ([`rotated_encryption_key_name`]). A call on a repository's CONTENTS names the key
/// the repository HOLDS instead, because no selector was asked for.
pub fn rejected_encryption_key<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kms_key_id: &str,
    repository_id: &str,
    named_key: &str,
) -> Option<RejectedEncryptionKey> {
    // A key ARN says which Region's endpoint holds the key, and a repository's key has to be
    // at the endpoint the repository itself is served from. Judged from the ARN alone, so a
    // key this emulator holds no record of is refused on the same evidence as one it does.
    if let Some(key_region) = encryption_key_arn_region(kms_key_id) {
        if key_region != region {
            return Some(RejectedEncryptionKey::NotFound(
                EncryptionKeyNotFoundException {
                    message: Some(encryption_key_not_found_message(named_key)),
                },
            ));
        }
    }
    let keys = kms_store::service_state(engine)?;
    // Resolved before the key store is locked: it reads the STS and IAM stores.
    let caller = kms_authorization::caller(engine, ctx);
    if caller.principals.is_empty() {
        // A credential speaking for no principal at all (see the module docs).
        return None;
    }
    let store = keys.lock();
    let key = match store.resolve(region, kms_key_id) {
        kms_store::KeyRef::Found(key) => key,
        kms_store::KeyRef::UnauthorizedAccount => {
            return Some(RejectedEncryptionKey::AccessDenied(access_denied(named_key)))
        }
        // No key record to read: nothing is concluded from evidence this emulator does not
        // hold (see the module docs).
        kms_store::KeyRef::NotFound | kms_store::KeyRef::MalformedArn => return None,
    };
    // The key has to be one KMS generates and unwraps data keys with.
    if !key.is_symmetric_encryption() {
        return Some(RejectedEncryptionKey::InvalidUsage(
            EncryptionKeyInvalidUsageException {
                message: Some(encryption_key_invalid_usage_message(named_key)),
            },
        ));
    }
    // Binding the repository to the key is CodeCommit generating that repository's data key
    // under it, so that is the authority the caller needs.
    let context = encryption_context(repository_id);
    key_use_refusal(
        &caller,
        &store,
        region,
        key,
        &[DECRYPT_OPERATION, GENERATE_DATA_KEY_OPERATION],
        &context,
    )
    .map(|()| RejectedEncryptionKey::AccessDenied(access_denied(named_key)))
}

/// The refusal a call that READS `repository`'s contents answers when the authorities in
/// force over its key do not let this caller have CodeCommit open them, or `None` when they
/// do.
///
/// Asked in the same place, and for the same reason, as the key's own state
/// ([`disabled_encryption_key`]): after the repository is found and before a single object
/// of it is read, because the contents are sealed under that key and reaching them is
/// unwrapping the data key they are sealed with.
pub fn encryption_key_read_denied<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    repository: &Repository,
) -> Option<EncryptionKeyAccessDeniedException> {
    denied_use_of_repository_key(engine, ctx, repository, &[DECRYPT_OPERATION])
}

/// [`encryption_key_read_denied`] for a call that STORES new contents in `repository`: such
/// a call seals them under a data key of its own, so it needs the authority to mint one
/// beside the authority to open what is already there.
pub fn encryption_key_write_denied<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    repository: &Repository,
) -> Option<EncryptionKeyAccessDeniedException> {
    denied_use_of_repository_key(
        engine,
        ctx,
        repository,
        &[DECRYPT_OPERATION, GENERATE_DATA_KEY_OPERATION],
    )
}

/// The one reading of "may this caller have CodeCommit perform `operations` on the key
/// `repository` is encrypted under".
fn denied_use_of_repository_key<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    repository: &Repository,
    operations: &[&str],
) -> Option<EncryptionKeyAccessDeniedException> {
    let keys = kms_store::service_state(engine)?;
    // Resolved before the key store is locked: it reads the STS and IAM stores.
    let caller = kms_authorization::caller(engine, ctx);
    if caller.principals.is_empty() {
        // A credential speaking for no principal at all (see the module docs).
        return None;
    }
    let store = keys.lock();
    let key = match store.resolve(&repository.region, &repository.kms_key_id) {
        kms_store::KeyRef::Found(key) => key,
        // No key record to read: nothing is concluded from evidence this emulator does not
        // hold (see the module docs).
        _ => return None,
    };
    let context = encryption_context(&repository.repository_id);
    key_use_refusal(
        &caller,
        &store,
        &repository.region,
        key,
        operations,
        &context,
    )
    .map(|()| access_denied(&repository.kms_key_id))
}

/// Whether the authorities in force do NOT let `caller` have this service perform every one
/// of `operations` on `key` under `context` — `Some(())` when one of them is withheld, and
/// `None` when all of them are allowed.
///
/// The decision is KMS's ([`kms_authorization::authorize_use`]) over the key's own policy,
/// the caller's identity-based policies and the grants on the key, with `kms:ViaService`
/// naming this service's path to it — so a policy that allows one cryptographic action and
/// not another decides a read of a repository and a write to it on its own. The sentence
/// KMS states names the principal, the action and the key, which is more than this
/// service's own refusal says ([`encryption_key_access_denied_message`]), so it is traced
/// for the operator rather than answered to the caller.
fn key_use_refusal(
    caller: &kms_authorization::Caller,
    store: &kms_store::ComAmazonawsKmsTrentserviceState,
    region: &str,
    key: &kms_store::Cmk,
    operations: &[&str],
    context: &::std::collections::HashMap<String, String>,
) -> Option<()> {
    let via_service = via_service(region);
    operations.iter().find_map(|operation| {
        let withheld = kms_authorization::authorize_use(
            caller,
            store,
            region,
            key,
            kms_authorization::RequestedUse::through_service(operation, &via_service),
            Some(context),
            None,
        )
        .err()?;
        ::tracing::info!(
            audit = true,
            outcome = "refused_encryption_key_access",
            key = %key.arn,
            reason = %withheld,
            "the authorities in force over the repository's encryption key do not admit this call"
        );
        Some(())
    })
}

/// The encryption context one cryptographic operation on a repository's key is made under:
/// the one entry naming the repository it is made for ([`REPOSITORY_ENCRYPTION_CONTEXT_KEY`]).
fn encryption_context(repository_id: &str) -> ::std::collections::HashMap<String, String> {
    ::std::collections::HashMap::from([(
        REPOSITORY_ENCRYPTION_CONTEXT_KEY.to_string(),
        repository_id.to_string(),
    )])
}

/// The modelled refusal of a cryptographic operation no authority in force reached.
fn access_denied(named_key: &str) -> EncryptionKeyAccessDeniedException {
    EncryptionKeyAccessDeniedException {
        message: Some(encryption_key_access_denied_message(named_key)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a cryptographic operation CodeCommit performs on a caller's behalf reaches the
    /// key through this service's own regional endpoint name, which is the value a key
    /// policy's `kms:ViaService` condition names. The rows differ along the Region, which is
    /// the value's one variable part.
    #[test]
    fn the_path_to_a_key_is_this_services_regional_endpoint() {
        for region in ["us-west-2", "eu-west-1", "ap-southeast-4"] {
            let path = via_service(region);
            assert_eq!(
                path,
                format!("codecommit.{region}.amazonaws.com"),
                "case {region:?}: expected this service's regional endpoint, got {path:?}"
            );
        }
    }

    /// RULE: the encryption context of a call on a repository's key names that repository's
    /// id under `aws:codecommit:id` and nothing else, whatever the id looks like.
    #[test]
    fn the_encryption_context_names_the_repository_id() {
        for id in ["3f9c1a1e-0000-4b2a-9d55-1f8c1e2d3a4b", "", "not-a-uuid"] {
            let context = encryption_context(id);
            assert_eq!(
                context.len(),
                1,
                "case {id:?}: the context carries exactly one entry, got {context:?}"
            );
            assert_eq!(
                context.get(REPOSITORY_ENCRYPTION_CONTEXT_KEY).map(String::as_str),
                Some(id),
                "case {id:?}: the context names the repository id, got {context:?}"
            );
        }
    }
}
