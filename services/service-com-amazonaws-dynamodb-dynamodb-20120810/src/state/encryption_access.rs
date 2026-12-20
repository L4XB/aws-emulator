// SPDX-License-Identifier: CC0-1.0

//! Whether the CALLER of a data-plane call may USE the KMS key the table it addresses is
//! encrypted under.
//!
//! A table whose `SSESpecification` names a KMS key holds its items encrypted under a table
//! key that is itself sealed under that KMS key ([`super::encryption`]), so EVERY call that
//! reaches those items has to open the table key first — one `kms:Decrypt` on the KMS key
//! ([`DECRYPT_OPERATION`]), performed AS THE CALLER and THROUGH this service's own path to the
//! key. A read serves no item without it and a write stores none, so the key is a SECOND
//! authority over every data-plane call on such a table, beside the `dynamodb:<Operation>` the
//! principal has to be allowed ([`super::authorization`]): a caller no authority in force on
//! the key reaches that operation for is refused, which is what makes revoking a key grant
//! lock a table rather than leave it served.
//!
//! The decision is KMS's OWN ([`kms_store::authorization::authorize_use`]), taken against the
//! key policy, the caller's identity-based policies and the grants on the key that KMS's and
//! IAM's handlers wrote — so this service and KMS cannot disagree about a key, and the
//! sentence a refused caller reads is the one KMS itself words for the refused use. WHO the
//! caller is comes from the credential the request presents, resolved by that same module, so
//! a session of a role is decided as the role it is a session of.
//!
//! The table key of a table carries the encryption context that names that table
//! ([`super::encryption_grant::table_encryption_context`]), which is what the grant this
//! service holds on the key is constrained to — so the decision is taken under that context,
//! and a key-policy statement or a grant constraint scoped to one table's data decides the
//! calls on THAT table alone.
//!
//! An answer that is not KMS deciding the use establishes nothing, so it refuses nothing: a
//! table encrypted with the Amazon Web Services owned key (which names no key of the
//! account's), no KMS mounted beside this service, a key ARN that endpoint resolves no key
//! for — the absence of a key is [`super::check_table_key_accessible`]'s relay rather than a
//! want of permission — and a key AWS MANAGES, whose policy AWS manages for the service that
//! owns it, which is the key the default DynamoDB alias stands for.
//!
//! LOCKING: as in [`super::encryption`], this takes the KMS store's guard (and, resolving the
//! caller, the STS and IAM stores' guards) while a handler holds this service's own. None of
//! those services reads this service's store, so the guards can never be taken in opposite
//! orders, and the work done under both is a lookup and a policy decision.

use ::service_com_amazonaws_kms_trentservice::state as kms_store;

/// The KMS operation every data-plane call on an encrypted table performs on the table's KMS
/// key: the table key the items are encrypted under is itself sealed under it, and opening
/// that table key is `kms:Decrypt`. Spelled without the `kms:` namespace, which is what
/// [`kms_store::authorization::RequestedUse`] takes.
pub const DECRYPT_OPERATION: &str = "Decrypt";

/// Why the authorities in force on the KMS key `table` is encrypted under refuse this caller
/// the `kms:Decrypt` a call on that table's items performs — the sentence KMS words for that
/// refusal, which a handler answers as `AccessDeniedException` — and `None` when the call may
/// be served (see the module docs for what refuses nothing).
///
/// A READ of the stores it consults: it decides, and changes nothing a later caller sees.
pub fn table_key_use_denial<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    table: &super::Table,
) -> Option<String> {
    let encryption = table.encryption.as_ref()?;
    let keys = kms_store::service_state(engine)?;
    // Resolved BEFORE the KMS store is locked: it reads the STS and IAM stores.
    let caller = kms_store::authorization::caller(engine, ctx);
    let store = keys.lock();
    let key = match store.resolve(&table.region, &encryption.key_arn) {
        kms_store::KeyRef::Found(key) => key,
        // An identifier whose account segment is not an account id is one KMS refuses for
        // want of permission before it looks any key up, in its own wording for that. A
        // handler that asked [`super::check_table_key_accessible`] first has already relayed
        // that key as one this endpoint holds none of, so this arm answers for a reader that
        // asks this decision on its own.
        kms_store::KeyRef::UnauthorizedAccount => {
            return Some(kms_store::unauthorized_account_message(DECRYPT_OPERATION))
        }
        kms_store::KeyRef::NotFound | kms_store::KeyRef::MalformedArn => return None,
    };
    if key.key_manager != kms_store::KEY_MANAGER_CUSTOMER {
        return None;
    }
    kms_store::authorization::authorize_use(
        &caller,
        &store,
        &table.region,
        key,
        kms_store::authorization::RequestedUse::through_service(
            DECRYPT_OPERATION,
            // The value of `kms:ViaService` for a cryptographic operation this service
            // performs on a caller's behalf: its own regional endpoint name, which is what a
            // key policy confining a key to this service's use of it names.
            &super::regional_endpoint_host(&table.region),
        ),
        // The encryption context this table's table key carries, which is what the grant this
        // service holds on the key is constrained to.
        Some(&super::encryption_grant::table_encryption_context(
            &table.name,
        )),
        // The call presents no grant token of its own: a caller's permission on the key comes
        // from the authorities already in force on it.
        None,
    )
    .err()
}
