// SPDX-License-Identifier: CC0-1.0

//! The S/MIME certificate an email identity's association NAMES, resolved against the
//! service that HOLDS it.
//!
//! `AssociateEmailIdentityCertificate` takes the ARN of a Certificate Manager
//! certificate, and SES then "prepares the certificate for use": whether that
//! preparation can succeed is a fact about the CERTIFICATE, which lives in Certificate
//! Manager's own store rather than in this one. So it is read from that store, in this
//! one shared engine, rather than from a copy here — the engine keys state by TYPE, so a
//! copy of its own here would be invisible to the holder and a certificate the holder has
//! would address nothing. The same holds of the certificate's validity, which a report of
//! the association states ([`certificate_expiry_time`]).
//!
//! The traffic runs the other way too: an identity that holds an association is USING that
//! certificate, which is a fact about this service's resource that Certificate Manager
//! answers for — it reports the resources using a certificate and refuses to delete or
//! revoke one while any of them does. So it is written where that service can read it: the
//! ONE shared directory of which resources reference a certificate
//! ([`certificate_association_directory`]), keyed by the ARN of the EMAIL IDENTITY holding
//! the association, which is the resource of this service that signs with the certificate.
//!
//! LOCK ORDER: take [`super::service_state`] first and this one second, which is the
//! order every other reader of another service's store takes.
//!
//! Split out of the state module root so this one concern lives in its own file; every
//! item is re-exported from [`crate::state`], so a caller still reaches it as
//! `crate::state::…`.

use super::*;

/// Certificate Manager's OWN record of this account's certificates, in the shared
/// engine: call it with a handler's `&*self.engine`.
///
/// `None` means the engine is not the shared in-memory engine, so there is no holder to
/// ask; a handler answers that the way it answers a missing store of its own.
pub fn acm_certificates<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<
    ::engine::ServiceState<
        ::service_com_amazonaws_acm_certificatemanager::state::ComAmazonawsAcmCertificatemanagerState,
    >,
> {
    ::service_com_amazonaws_acm_certificatemanager::state::service_state(engine)
}

/// Whether the certificate `certificate_arn` names can be used to SIGN a message at
/// `now`, as the service that holds that certificate says.
///
/// Three things have to hold of the held record, and each is read off it rather than
/// assumed:
///
/// * the holder has a certificate under that ARN at all — an ARN it has none under names
///   nothing to sign with;
/// * that certificate has been ISSUED and its validity has not run out — a request still
///   being validated, one that failed and one that has expired all have no key material
///   in force;
/// * its X.509 Extended Key Usage extension PERMITS email protection — RFC 5280 section
///   4.2.1.12's `emailProtection` purpose is the one "protection of email" is asserted
///   by, and a certificate whose extension names other purposes may not be used for it,
///   while one that carries no such extension is restricted to no purpose and so may
///   ([`certificate_permits_email_protection`]).
///
/// Together they are exactly the condition the modelled `FAILED` association status
/// covers: "the certificate couldn't be prepared for use, or the certificate has
/// expired".
///
/// WHO issued the certificate is not among them: the signing key SES prepares is the one
/// the account brought in, so a certificate the account imported is prepared whether an
/// authority or its own subject signed it — nothing in the preparation weighs the chain
/// above the leaf.
///
/// `false` for an engine that has no Certificate Manager store at all, since nothing
/// then vouches for the certificate either.
pub fn certificate_can_sign<Eng: Send + Sync + 'static>(
    engine: &Eng,
    certificate_arn: &str,
    now: SystemTime,
) -> bool {
    let Some(certificates) = acm_certificates(engine) else {
        return false;
    };
    let mut held = certificates.lock();
    // The holder's own reads materialise what the clock owes its records first — a
    // validation that has already fallen due has issued the certificate — so this read
    // sees the same record `DescribeCertificate` would report.
    held.materialize_due(now);
    held.certificates
        .get(certificate_arn)
        .is_some_and(|certificate| {
            certificate.status
                == ::service_com_amazonaws_acm_certificatemanager::state::STATUS_ISSUED
                && certificate.not_after.is_none_or(|not_after| now < not_after)
                && certificate_permits_email_protection(certificate)
        })
}

/// Whether `certificate`'s key may be used to protect email, read off the key purposes
/// the holder parsed out of its Extended Key Usage extension.
///
/// A certificate asserts the purposes its extension lists: `emailProtection` is the one
/// that covers signing a message, and the `anyExtendedKeyUsage` purpose covers every
/// one. A certificate carrying NO such extension restricts its key to no purpose at all,
/// so every purpose is open to it — the holder reports that absence as its own value
/// (`ExtendedKeyUsageName$NONE`). A certificate asserting only the TLS purposes a public
/// certificate authority issues for — server and client authentication — may not be used
/// to sign email, so an association naming one cannot be prepared.
fn certificate_permits_email_protection(
    certificate: &::service_com_amazonaws_acm_certificatemanager::state::Certificate,
) -> bool {
    use ::service_com_amazonaws_acm_certificatemanager::state as acm;
    certificate.extended_key_usages.iter().any(|purpose| {
        matches!(
            purpose.name.as_str(),
            EMAIL_PROTECTION_KEY_PURPOSE | ANY_KEY_PURPOSE
        ) || purpose.name == acm::EXTENDED_KEY_USAGE_NONE
    })
}

/// `ExtendedKeyUsageName`'s value for RFC 5280 section 4.2.1.12's `emailProtection` key
/// purpose (`1.3.6.1.5.5.7.3.4`), the purpose an S/MIME signing certificate asserts.
const EMAIL_PROTECTION_KEY_PURPOSE: &str = "EMAIL_PROTECTION";

/// `ExtendedKeyUsageName`'s value for `anyExtendedKeyUsage` (`2.5.29.37.0`), the purpose
/// that stands for every other one.
const ANY_KEY_PURPOSE: &str = "ANY";

/// When the certificate `certificate_arn` names stops being valid, as the service that
/// HOLDS it records it — and `None` when it holds no such certificate or records no
/// validity for it.
///
/// `IdentityCertificate$CertificateExpiryTime` is "the timestamp after which the
/// certificate is no longer valid", which is the validity of the ACM certificate the
/// association names: a fact of that certificate rather than of the association, so it is
/// READ from the holder on every report instead of being copied here, and a certificate
/// whose validity the holder later records differently is reported as the holder records
/// it.
pub fn certificate_expiry_time<Eng: Send + Sync + 'static>(
    engine: &Eng,
    certificate_arn: &str,
    now: SystemTime,
) -> Option<SystemTime> {
    let certificates = acm_certificates(engine)?;
    let mut held = certificates.lock();
    // The same materialised view of the holder's records [`certificate_can_sign`] reads,
    // so the status an association carries and the expiry reported beside it are read off
    // one state of that certificate.
    held.materialize_due(now);
    held.certificates.get(certificate_arn)?.not_after
}

/// The SHARED directory of which resources reference a Certificate Manager certificate,
/// in the shared engine: call it with a handler's `&*self.engine`.
///
/// `None` by leaving the directory unwritten: the record is an aid to the service that
/// HOLDS the certificate, never part of this operation's own answer, so an engine
/// carrying no directory still serves the call.
pub fn certificate_association_directory<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<
    ::engine::ServiceState<
        ::service_common::acm_certificate_associations::CertificateAssociationDirectory,
    >,
> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(
            ::engine::InMemoryEngine::state::<
                ::service_common::acm_certificate_associations::CertificateAssociationDirectory,
            >,
        )
}

impl EmailIdentityRecord {
    /// Every Certificate Manager certificate this identity is SIGNING with right now: the
    /// one named by each association it holds in force ([`IdentityCertificateRecord::in_force`]).
    ///
    /// Derived from the associations that exist rather than accumulated, so an
    /// association removed or cleaned up contributes nothing. An association already on
    /// its way out signs nothing — "after the association is removed, Amazon SES API v2
    /// stops adding an S/MIME signature to messages sent from that address" — so the
    /// identity has stopped using its certificate even while the record of it is being
    /// cleaned up.
    pub fn signing_certificate_arns(&self) -> Vec<String> {
        let mut arns: Vec<String> = self
            .certificates
            .values()
            .filter(|certificate| certificate.in_force())
            .map(|certificate| certificate.certificate_arn.clone())
            .collect();
        arns.sort();
        arns.dedup();
        arns
    }
}

/// Record in the shared directory exactly which certificates the email identity `record`
/// signs with, as this service's store now holds it.
///
/// Called by every operation that changes the associations an identity holds — one made,
/// one removed — with this service's own store already locked and holding the result of
/// the change. The entry is REPLACED, so an association the store no longer holds cannot
/// survive the call, and an identity signing with nothing holds no entry at all, which is
/// the state `DeleteEmailIdentity` requires before it will take the identity away.
///
/// A reference the identity gives up is given up AT ONCE rather than over a span: "after
/// the association is removed, Amazon SES API v2 stops adding an S/MIME signature to
/// messages sent from that address", so nothing of this service is still presenting the
/// certificate once the removal is accepted, and the certificate is free for its holder to
/// delete.
pub fn record_certificate_consumer<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    record: &EmailIdentityRecord,
    now: SystemTime,
) {
    record_certificate_consumer_set(
        engine,
        region,
        &record.name,
        record.signing_certificate_arns(),
        now,
    );
}

/// The one write behind it: the identity's ARN is the resource the directory is keyed by,
/// since the resource of this service that signs with the certificate is the identity
/// ([`super::identity_arn`]).
fn record_certificate_consumer_set<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    identity: &str,
    certificate_arns: Vec<String>,
    now: SystemTime,
) {
    let Some(directory) = certificate_association_directory(engine) else {
        return;
    };
    directory.lock().record_resource(
        &super::identity_arn(region, identity),
        certificate_arns,
        now,
        Duration::ZERO,
    );
}
