// SPDX-License-Identifier: CC0-1.0

//! The KMS key a domain is encrypted with: the resolution of a create's `encryptionKey`
//! against KMS, the permission this service takes on that key, and the refusals a key it
//! cannot use produces.
//!
//! A domain "is used to encrypt content stored in a domain"
//! (`smithy_query(query="doc",shape="CreateDomainRequest",member="encryptionKey")`) with
//! ONE key, and `DomainDescription$encryptionKey` reports "the ARN of an Key Management
//! Service (KMS) key associated with a domain" — the key itself, as its ARN, whatever
//! spelling the create used. That resolution is made ONCE, where the domain is created,
//! and recorded on the domain, so every later read (`DescribeDomain`, `ListDomains`,
//! `DeleteDomain`) reports the same key without asking KMS again.
//!
//! Two kinds of reference reach here:
//!
//! * the caller NAMED a key — "an encryption key can be a key ID, a key Amazon Resource
//!   Name (ARN), a key alias, or a key alias ARN", four spellings of one key, so the key
//!   the domain reports is the one KMS resolves the reference to;
//! * the caller named NONE, which asks for the Amazon Web Services managed key this
//!   service owns in the account and Region ([`AWS_MANAGED_KEY_ALIAS`]). Its alias is a
//!   PREDEFINED Amazon Web Services alias — one that "exists in every account and Region"
//!   carrying no target key until something asks for it, when "KMS associates the alias
//!   with an Amazon Web Services managed key" — so asking for it is what gives it a key,
//!   and every later domain created without a key in that account and Region resolves the
//!   same alias to the SAME key. Such a key is Amazon Web Services' own to manage, and the
//!   policy that confines it to this service's path is written by KMS itself, so a create
//!   that names none asks for it and takes nothing further on it.
//!
//! ## What a create does with a key of the ACCOUNT'S
//!
//! "To specify an encryptionKey, your IAM role must have kms:DescribeKey and
//! kms:CreateGrant permissions on the encryption key that is used"
//! (`smithy_query(query="doc",shape="CreateDomainRequest",member="encryptionKey")`), and
//! "CodeArtifact supports only symmetric CMKs" — so a create that names a customer managed
//! key does FOUR things with KMS before any domain exists, in the order those two sentences
//! put them, and a create the key refuses leaves no domain and no permission behind:
//!
//! 1. it RESOLVES the reference. A reference this endpoint holds no key for names no key to
//!    encrypt anything with ([`key_not_found_message`]).
//! 2. it READS the key's details as this service, on the caller's behalf — the
//!    `kms:DescribeKey` above, which the authorities in force on the key decide
//!    ([`kms_authorization::authorize_use`]) with this service's regional endpoint as the
//!    service the request arrives through. A key whose policy refuses that read refuses the
//!    create, and the sentence the caller reads is KMS's own, relayed
//!    ([`relayed_kms_refusal`]).
//! 3. it checks what the details SAY: the key has to be a symmetric encryption key
//!    ([`KEY_NOT_SYMMETRIC_MESSAGE`]), because what this service does with a domain's key is
//!    ask it for data keys and ask it to open them again, which no HMAC or asymmetric key
//!    performs.
//! 4. it takes a GRANT on the key — the `kms:CreateGrant` above. A key that is not usable
//!    right now cannot carry one ([`KEY_UNUSABLE_MESSAGE`]), and neither can one whose
//!    authorities refuse this service that grant ([`GRANT_NOT_PERMITTED_MESSAGE`]).
//!
//! ## The grant a customer-key domain holds
//!
//! The service does not use the domain's key as the caller that named it: it asks the key
//! for the data keys the domain's assets are encrypted under long after the create has
//! returned, so it needs a permission KMS itself holds — a grant, "a policy instrument that
//! allows Amazon Web Services principals to use KMS keys in cryptographic operations"
//! (`smithy_query(query="doc",shape="CreateGrant",model_path="services/service-com-amazonaws-kms-trentservice/smithy-model/com-amazonaws-kms-trentservice.json")`).
//! It is the only observable binding of a domain to its key: it is what `kms:ListGrants`
//! reports, and what going away says the domain can no longer reach the key.
//!
//! So: a domain encrypted with a key of the account's holds exactly ONE grant on that key,
//! for this service's regional service principal ([`service_principal`]) as both grantee and
//! retiring principal, permitting what the domain's assets need of the key
//! ([`GRANT_OPERATIONS`]) and nothing else, and constrained by an encryption-context subset
//! naming THAT domain ([`domain_encryption_context`]) so the permission reaches one domain's
//! data — "these encryption context constraints allow the permissions in the grant only when
//! the encryption context in the request matches … or includes … the encryption context
//! specified in the constraint"
//! (`smithy_query(query="doc",shape="CreateGrantRequest",member="Constraints",model_path="services/service-com-amazonaws-kms-trentservice/smithy-model/com-amazonaws-kms-trentservice.json")`).
//! Deleting the domain retires it ([`retire_domain_grant`]), so the permission goes back when
//! the thing that needed it does, and re-creating the domain takes a fresh one.
//!
//! LOCKING: takes the KMS store's lock (and, resolving the caller, the STS and IAM stores'),
//! and a handler asks it while holding this service's own guard. No KMS, STS or IAM
//! operation reaches into the CodeArtifact store, so the guards can never be taken in
//! opposite orders, and the work done under them is one lookup, one policy decision and one
//! write.

use std::collections::HashMap;
use std::time::SystemTime;

use ::service_com_amazonaws_kms_trentservice::ops::types::GrantConstraints;
use ::service_com_amazonaws_kms_trentservice::state as kms_store;
use ::service_com_amazonaws_kms_trentservice::state::authorization as kms_authorization;

/// The alias of the Amazon Web Services managed key CodeArtifact encrypts a domain with
/// when the create names no key: `aws/<service-name>` is the form of such an alias, under
/// this service's own name.
pub const AWS_MANAGED_KEY_ALIAS: &str = "alias/aws/codeartifact";

/// The encryption-context key that names the DOMAIN whose data keys this service asks a
/// key for, and so the key of the `EncryptionContextSubset` constraint that scopes a
/// domain's grant to that one domain. Its value is the domain's ARN, which names one domain
/// of one account in one Region.
pub const DOMAIN_CONTEXT_KEY: &str = "aws:codeartifact:domain";

/// What a domain's grant permits, which is what this service does with the key for that
/// domain: it asks the key for the data key an asset is encrypted under (`GenerateDataKey`),
/// seals and opens content under it (`Encrypt`, `Decrypt`), re-wraps an asset's data key
/// TOWARDS the domain's key when content is copied into the domain (`ReEncryptTo`), and
/// gives the permission back when the domain goes (`RetireGrant`).
///
/// Nothing wider: a grant is a permission on a customer's key, so it names what the domain's
/// assets need and leaves every other operation to the key's policy. Each is a value of the
/// KMS model's `GrantOperation` enum
/// (`smithy_query(query="shape",shape="GrantOperation",model_path="services/service-com-amazonaws-kms-trentservice/smithy-model/com-amazonaws-kms-trentservice.json")`).
pub const GRANT_OPERATIONS: &[&str] = &[
    "Decrypt",
    "Encrypt",
    "GenerateDataKey",
    "ReEncryptTo",
    "RetireGrant",
];

/// The `ValidationExceptionReason` a refusal about the request's `encryptionKey` carries:
/// the model declares exactly one value for a key that could not be used
/// (`ENCRYPTION_KEY_ERROR`, see `VALIDATION_EXCEPTION_REASON_VALUES` in `ops::types`), so
/// every refusal in this module reports it and a client can branch on the reason rather than
/// on the sentence.
pub const VALIDATION_REASON_ENCRYPTION_KEY_ERROR: &str = "ENCRYPTION_KEY_ERROR";

/// How this service words a `CreateDomain` whose `encryptionKey` names no key KMS holds:
/// fixed text and the reference the request sent, so the caller can see which value was
/// looked up.
#[must_use]
pub fn key_not_found_message(requested: &str) -> String {
    format!("KMS key not found: {requested}")
}

/// How this service words a `CreateDomain` whose key could not carry the grant the domain
/// needs — a key that is not usable right now (awaiting deletion, disabled, awaiting
/// imported key material). ENTIRELY fixed text: it names neither the key nor which of those
/// it was, so nothing about the key leaks to a caller the key itself would refuse.
pub const KEY_UNUSABLE_MESSAGE: &str = "KMS key is invalid or lacks permission to create grants.";

/// How this service words a `CreateDomain` whose key is not a symmetric encryption key:
/// "CodeArtifact supports only symmetric CMKs"
/// (`smithy_query(query="doc",shape="CreateDomainRequest",member="encryptionKey")`).
pub const KEY_NOT_SYMMETRIC_MESSAGE: &str = "KMS key type not supported. The key must be symmetric";

/// How this service words a `CreateDomain` whose key refuses this service the grant: the
/// authorities in force on the key — its key policy above all — do not allow the
/// `kms:CreateGrant` the create has to make.
pub const GRANT_NOT_PERMITTED_MESSAGE: &str = "KMS key does not have permission to create a grant.";

/// The KMS operation this service performs to read a domain key's details on the caller's
/// behalf, spelled as [`kms_authorization::RequestedUse`] takes it (without the `kms:`
/// namespace).
const DESCRIBE_KEY_OPERATION: &str = "DescribeKey";

/// The KMS operation this service performs to take the permission a domain's key has to give
/// it, spelled the same way.
const CREATE_GRANT_OPERATION: &str = "CreateGrant";

/// This service's REGIONAL service principal, `<service>.<region>.amazonaws.com`: the
/// identity the grant on a domain's key is held by and retired by, and the value of
/// `kms:ViaService` for the calls this service makes on a caller's behalf — one path to a
/// key, so one name for it.
#[must_use]
pub fn service_principal(region: &str) -> String {
    format!(
        "{}.{region}.amazonaws.com",
        crate::state::SERVICE_SIGNING_NAME
    )
}

/// The encryption context the data keys of the domain whose ARN is `domain_arn` carry, which
/// is what that domain's grant is constrained by ([`DOMAIN_CONTEXT_KEY`]).
///
/// One builder, read by the write that takes the grant and by the reader that recognises the
/// grant a domain already holds, so the two cannot disagree.
#[must_use]
pub fn domain_encryption_context(domain_arn: &str) -> HashMap<String, String> {
    HashMap::from([(DOMAIN_CONTEXT_KEY.to_string(), domain_arn.to_string())])
}

/// Why a create cannot use the key it named, as the error the handler answers with.
///
/// The handler names the modelled shape, because the error channel is per operation; what is
/// decided here is WHICH refusal class it is and the sentence it carries.
#[derive(Debug)]
pub enum DomainKeyRefusal {
    /// The request's `encryptionKey` cannot be used: `ValidationException` (400), carrying
    /// this sentence and [`VALIDATION_REASON_ENCRYPTION_KEY_ERROR`].
    Validation(String),
    /// The authorities in force on the key refuse this service the read it makes on the
    /// caller's behalf: `AccessDeniedException` (403), carrying KMS's own sentence relayed
    /// ([`relayed_kms_refusal`]).
    AccessDenied(String),
}

/// KMS's refusal `message`, as the caller of THIS service reads it: the sentence KMS worded,
/// followed by the envelope an Amazon Web Services SDK renders around a service's own refusal
/// caught while another service was serving a call — the tree's ONE rendering of it
/// ([`::service_common::relayed_refusal::caught_exception_message`]), so a client parses the
/// relayed service, status, code and request id out of one form whichever service relayed the
/// call.
///
/// This service states no opening of its own and the relayed answer names no exception class,
/// so the message is KMS's sentence and the clause. The request id is the id of the KMS call
/// this service made — a per-run correlation value, minted in the form every emulated service
/// mints one — and everything else comes from the answer being relayed.
#[must_use]
pub fn relayed_kms_refusal(message: &str) -> String {
    ::service_common::relayed_refusal::caught_exception_message(
        "",
        "",
        message,
        ::service_common::relayed_refusal::CaughtCall {
            service: KMS_SDK_SERVICE_NAME,
            status: KMS_ACCESS_DENIED_STATUS,
            code: KMS_ACCESS_DENIED_CODE,
            request_id: &::service_common::query_error_envelope::new_request_id(),
        },
    )
}

/// The called service's name, as the SDK layer that relayed the call reports it — neither its
/// endpoint prefix nor the casing of its `sdkId`.
const KMS_SDK_SERVICE_NAME: &str = "AWSKMS";

/// The error code KMS answers a refused use of a key under, which is also the simple name of
/// the exception class the SDK caught, and the HTTP status that class carries
/// (`smithy_query(query="operation",operation="DescribeKey",model_path="services/service-com-amazonaws-kms-trentservice/smithy-model/com-amazonaws-kms-trentservice.json")`
/// — KMS answers an authorization failure as a 400 client error).
const KMS_ACCESS_DENIED_CODE: &str = "AccessDeniedException";
/// See [`KMS_ACCESS_DENIED_CODE`].
const KMS_ACCESS_DENIED_STATUS: u16 = 400;

/// The value `DomainDescription$encryptionKey` records for the domain `domain_arn` being
/// created in `region`, from the `encryptionKey` the request named (`requested`), or from no
/// key at all — and, for a key of the account's, the grant that domain holds on it.
///
/// `Ok(None)` only when the request named no key and no managed key could be associated for
/// the Region — there is then no key to report, and `encryptionKey` is modelled optional.
/// `Err` is the create refused: see [`DomainKeyRefusal`] and the module docs for the four
/// things a create does with a key of the account's, each of which can refuse it. Nothing is
/// written on any refusal, so a refused create leaves no grant behind either.
///
/// No KMS store in this process (an engine that is not the shared in-memory one): the key
/// cannot be resolved, so the caller's own reference is recorded unchanged, no permission is
/// taken, and a create that named none reports no key rather than one nothing holds.
pub fn domain_encryption_key<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    domain_arn: &str,
    requested: Option<&str>,
) -> Result<Option<String>, DomainKeyRefusal> {
    let Some(state) = kms_store::service_state(engine) else {
        return Ok(requested.map(str::to_string));
    };
    let reference = requested.unwrap_or(AWS_MANAGED_KEY_ALIAS);
    // Resolved BEFORE the KMS store is locked: it reads the STS and IAM stores.
    let caller = kms_authorization::caller(engine, ctx);
    let mut keys = state.lock();

    // The Amazon Web Services managed key of the account and Region: KMS associates it with
    // the predefined alias the first time something asks, and manages the key and the policy
    // that confines it to this service — so there is nothing for this service to check or to
    // take on it.
    if kms_store::is_predefined_aws_alias(reference) {
        return Ok(keys
            .associate_predefined_aws_alias(region, reference)
            .map(|key| key.arn.clone())
            .or_else(|| requested.map(str::to_string)));
    }

    let granted = grantable_key(&caller, &keys, region, reference)?;
    let key_arn = granted.key_arn.clone();
    take_domain_grant(&mut keys, region, domain_arn, granted)?;
    Ok(Some(key_arn))
}

/// Retire the grant the domain whose ARN is `domain_arn` held on its key, because the domain
/// is gone: the permission it gave this service goes back with it.
///
/// The grant is recognised by what it SAYS — this service's regional principal, constrained
/// to this domain ([`holds_domain`]) — rather than by an id this service would have to
/// remember, so the grant a domain holds is retired whichever call took it, and a grant a
/// client already revoked stays revoked. A domain encrypted with a key this process holds
/// none of, or with the Amazon Web Services managed key, holds no such grant and nothing is
/// retired.
pub fn retire_domain_grant<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    domain_arn: &str,
) {
    let Some(state) = kms_store::service_state(engine) else {
        return;
    };
    let mut keys = state.lock();
    let held: Vec<String> = keys
        .grants_in(region)
        .into_iter()
        .filter(|grant| holds_domain(grant, region, domain_arn))
        .map(|grant| grant.grant_id.clone())
        .collect();
    for grant_id in held {
        keys.remove_grant(region, &grant_id);
    }
}

/// The key a create may encrypt a domain with, as KMS answered for it — or why it may not.
struct GrantableKey {
    /// The key id of the KMS key, which is what a grant records: a grant names the key it
    /// RESOLVED to, so repointing an alias moves no grant.
    key_id: String,
    /// That key's ARN, which is what the domain records as its `encryptionKey` and what a
    /// grant reader reports the grant's key as.
    key_arn: String,
    /// The [`GRANT_OPERATIONS`] this key can carry ([`permitted_operations`]).
    operations: Vec<String>,
}

/// The four questions a create asks KMS about the key `reference` names, in the order the
/// documented permissions put them (see the module docs).
fn grantable_key(
    caller: &kms_authorization::Caller,
    keys: &kms_store::ComAmazonawsKmsTrentserviceState,
    region: &str,
    reference: &str,
) -> Result<GrantableKey, DomainKeyRefusal> {
    // A reference this endpoint resolves no key for names nothing to encrypt a domain with:
    // a key id or ARN no key is held under, an alias pointing at nothing, and an identifier
    // that is not a key reference of this account and Region at all are one answer, because
    // in every one of them KMS has no key to describe.
    let kms_store::KeyRef::Found(key) = keys.resolve(region, reference) else {
        return Err(DomainKeyRefusal::Validation(key_not_found_message(
            reference,
        )));
    };

    // The read this service makes on the caller's behalf, decided by the authorities in
    // force on the key — the key's own policy, the caller's identity-based policies and the
    // grants on the key — with this service named as the one the request arrives through, so
    // a policy that fences this service out of the key's details is what refuses it. The
    // sentence is KMS's, relayed.
    if let Err(refusal) = kms_authorization::authorize_use(
        caller,
        keys,
        region,
        key,
        kms_authorization::RequestedUse::through_service(
            DESCRIBE_KEY_OPERATION,
            &service_principal(region),
        ),
        // Reading a key's details carries no encryption context.
        None,
        // The call presents no grant token of its own.
        None,
    ) {
        return Err(DomainKeyRefusal::AccessDenied(relayed_kms_refusal(
            &refusal,
        )));
    }

    // What those details say. A domain's assets are sealed with data keys this service asks
    // the key for, which only a symmetric encryption key serves.
    if !key.is_symmetric_encryption() {
        return Err(DomainKeyRefusal::Validation(
            KEY_NOT_SYMMETRIC_MESSAGE.to_string(),
        ));
    }

    // The grant itself: a key that admits no cryptographic use right now carries no grant
    // either, and neither does one whose authorities refuse this service that grant.
    if !key.is_usable() {
        return Err(DomainKeyRefusal::Validation(
            KEY_UNUSABLE_MESSAGE.to_string(),
        ));
    }
    if kms_authorization::authorize_use(
        caller,
        keys,
        region,
        key,
        kms_authorization::RequestedUse::through_service(
            CREATE_GRANT_OPERATION,
            &service_principal(region),
        ),
        // Creating a grant carries no encryption context of its own: the context is what the
        // grant CONSTRAINS, which is judged when the grant is later used.
        None,
        None,
    )
    .is_err()
    {
        return Err(DomainKeyRefusal::Validation(
            GRANT_NOT_PERMITTED_MESSAGE.to_string(),
        ));
    }

    Ok(GrantableKey {
        key_id: key.key_id.clone(),
        key_arn: key.arn.clone(),
        operations: permitted_operations(key),
    })
}

/// Write the one grant the domain whose ARN is `domain_arn` holds on `granted`.
///
/// The KMS store is bounded, by the same bounds its own `CreateGrant` keeps: past them no grant
/// is written, exactly as that operation writes none — and the create is refused rather than
/// served, because a domain whose key carries no grant is a domain this service could not reach
/// the key for. The same answer for a platform that refuses the entropy a grant id is drawn
/// from: no grant is taken, so no domain is created.
fn take_domain_grant(
    keys: &mut kms_store::ComAmazonawsKmsTrentserviceState,
    region: &str,
    domain_arn: &str,
    granted: GrantableKey,
) -> Result<(), DomainKeyRefusal> {
    if !keys.has_room_for_another_grant()
        || keys.grants_for_key(region, &granted.key_id).len() >= kms_store::MAX_GRANTS_PER_KEY
    {
        return Err(DomainKeyRefusal::Validation(
            KEY_UNUSABLE_MESSAGE.to_string(),
        ));
    }
    // A grant id is drawn from the OS CSPRNG, as every KMS grant id is; a platform that
    // refuses entropy leaves no grant rather than a predictable id.
    let Some(grant_id) = kms_store::mint_grant_id() else {
        return Err(DomainKeyRefusal::Validation(
            KEY_UNUSABLE_MESSAGE.to_string(),
        ));
    };
    let principal = service_principal(region);
    keys.insert_grant(kms_store::Grant {
        grant_id,
        key_id: granted.key_id,
        key_arn: granted.key_arn,
        region: region.to_string(),
        issuing_account: kms_store::issuing_account_arn(),
        // "If a name was provided in the CreateGrant request, that name is returned.
        // Otherwise this value is null"
        // (`smithy_query(query="doc",shape="GrantListEntry",member="Name")`): no request
        // named this grant, so it carries none.
        name: None,
        creation_date: SystemTime::now(),
        grantee_principal: Some(principal.clone()),
        grantee_service_principal: None,
        retiring_principal: Some(principal),
        retiring_service_principal: None,
        operations: granted.operations,
        constraints: Some(GrantConstraints {
            encryption_context_subset: Some(domain_encryption_context(domain_arn)),
            ..GrantConstraints::default()
        }),
    });
    Ok(())
}

/// The [`GRANT_OPERATIONS`] the key `key` supports, read with KMS's own rule for what a grant
/// on a key may permit ([`kms_store::grant_operation_refusal`]) rather than a second account
/// of key material here — so an operation the key cannot perform is one no grant on it
/// carries. A symmetric encryption key, which is the only kind a domain is created with,
/// carries all of them.
fn permitted_operations(key: &kms_store::Cmk) -> Vec<String> {
    GRANT_OPERATIONS
        .iter()
        .filter(|operation| kms_store::grant_operation_refusal(key, operation).is_none())
        .map(|operation| (*operation).to_string())
        .collect()
}

/// Whether `grant` is the grant this service holds for the domain whose ARN is `domain_arn`:
/// one for this service's regional principal, constrained to that domain's data
/// ([`domain_encryption_context`]).
fn holds_domain(grant: &kms_store::Grant, region: &str, domain_arn: &str) -> bool {
    grant.grantee_identity() == Some(service_principal(region).as_str())
        && grant
            .constraints
            .as_ref()
            .and_then(|constraints| constraints.encryption_context_subset.as_ref())
            == Some(&domain_encryption_context(domain_arn))
}
