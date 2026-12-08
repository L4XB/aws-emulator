// SPDX-License-Identifier: CC0-1.0

//! What a private CA does for a REGISTRATION AUTHORITY that enrols a device on its behalf.
//!
//! A device enrolment protocol puts a registration authority in front of a CA: the device
//! talks to the authority, and the authority talks to the CA. Three things are then asked of
//! the CA, and all three are asked of the key pair the CA holds, so all three are answered
//! here — by the owner of that key pair — rather than by the asking service:
//!
//! * the certificate itself, which is [`issue_through_certificate_authority`], the one
//!   managed issuance every certificate-management service goes through;
//! * the content-encryption key a device transported to the CA's PUBLIC half, which only the
//!   private half opens ([`enrolment_key_transport_plaintext`]); and
//! * the signature the answer the device reads carries, which is the CA's own, so the device
//!   verifies it against the certificate the CA publishes ([`enrolment_signature`]).
//!
//! The key pair never leaves this crate: the asking service hands over a ciphertext or a
//! message and takes back a plaintext or a signature ([`super::key_material`]). Both answers
//! come only from a CA this store holds and reports [`STATUS_ACTIVE`] — a CA out of service
//! performs nothing for a device — and neither writes anything: no status moves, no quota is
//! consumed and no counter is bumped by an enrolment the CA was asked to take part in. The
//! certificate an enrolment issues is recorded by the issuance above, which is the one write
//! an enrolment makes.
//!
//! LOCK ORDER: the asking service holds its OWN store and takes this one under it, the order
//! every cross-service read in this emulator uses.

use super::*;

/// The plaintext of `ciphertext`, which a device enrolling through a registration authority
/// encrypted to the public half of `certificate_authority_arn`'s key pair.
///
/// `None` when this store holds no such CA, when the CA is not in service, when it holds no
/// key pair, when its key transports no key at all (every family but RSA), or when the
/// ciphertext is not one that key opens.
pub fn enrolment_key_transport_plaintext<
    Eng: ::std::marker::Send + ::std::marker::Sync + 'static,
>(
    engine: &Eng,
    certificate_authority_arn: &str,
    ciphertext: &[u8],
    now: SystemTime,
) -> Option<Vec<u8>> {
    with_active_key_pair(engine, certificate_authority_arn, now, |key_pair| {
        key_pair.key_transport_plaintext(ciphertext)
    })
}

/// The signature `certificate_authority_arn`'s key pair makes over `message` under the
/// modelled `SigningAlgorithm` `signing_algorithm` — the signature a registration authority
/// puts on the answer it hands a device, which the device verifies against the certificate
/// the CA publishes.
///
/// `None` under the same conditions as above, and for an algorithm outside the CA key's own
/// family, which is the rule every signature this CA makes is held to
/// ([`CaKeyPair::signature`]).
pub fn enrolment_signature<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    certificate_authority_arn: &str,
    signing_algorithm: &str,
    message: &[u8],
    now: SystemTime,
) -> Option<Vec<u8>> {
    with_active_key_pair(engine, certificate_authority_arn, now, |key_pair| {
        key_pair.signature(signing_algorithm, message)
    })
}

/// Run `operation` on the key pair of the CA `certificate_authority_arn` names, when this
/// store holds it and reports it in service.
///
/// The one place both answers above reach a key pair, so the conditions under which a CA
/// takes part in an enrolment are stated once. The status is read off the CA's record up to
/// date with the clock ([`ComAmazonawsAcmpcaAcmprivatecaState::certificate_authority_mut`]),
/// which materialises only the transition that record was already owed.
fn with_active_key_pair<Eng: ::std::marker::Send + ::std::marker::Sync + 'static, T>(
    engine: &Eng,
    certificate_authority_arn: &str,
    now: SystemTime,
    operation: impl FnOnce(&CaKeyPair) -> Option<T>,
) -> Option<T> {
    let state = service_state(engine)?;
    let mut state = state.lock();
    let record = state.certificate_authority_mut(certificate_authority_arn, now)?;
    if record.status != STATUS_ACTIVE {
        return None;
    }
    operation(record.key_pair.as_ref()?)
}
