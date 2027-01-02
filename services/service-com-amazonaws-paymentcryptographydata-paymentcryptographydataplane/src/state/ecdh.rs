// SPDX-License-Identifier: CC0-1.0

//! The one reading of an ECDH established key, for every operation that takes a
//! `WrappedKey`: the `DiffieHellmanSymmetricKey` member of `WrappedKeyMaterial`.
//!
//! That member says the same thing wherever it appears: the key the request's
//! `KeyIdentifier` names is not the key the call computes under — it is the ECC key pair
//! the service agrees a secret with, and the call runs under the SYMMETRIC key that
//! agreement derives. "For ECDH, it is the keyARN of the asymmetric ECC key"
//! (`TranslatePinData$IncomingKeyIdentifier`, and the same sentence on its outgoing twin).
//!
//! So the reading is one reading, in three steps, none of them invented here:
//!
//! 1. the counterparty's public key is read out of `PublicKeyCertificate` — admitted only
//!    when the root public key `CertificateAuthorityPublicKeyIdentifier` names actually
//!    signed that certificate, which is "the `keyArn` of the certificate that signed the
//!    client's `PublicKeyCertificate`" (that member's own documentation);
//! 2. the shared secret is agreed between that public key and the PRIVATE half of the
//!    named key pair, which never leaves the key's own store
//!    ([`key_store::StoredKey::ecdh_shared_secret`]);
//! 3. the symmetric key is derived from that secret by the named key derivation function,
//!    hash and shared information ([`derivation`]).
//!
//! The key is not stored: it belongs to the one call that derived it, and the same request
//! sent again derives exactly the same key, because every input of the derivation is
//! either the request's own or the stored key pair's.
//!
//! What the answer reports about such a key is what a caller can check: the `KeyArn` is
//! the canonical ARN of the key pair the derivation ran under — the derived key has no ARN
//! of its own — and the key check value is the DERIVED key's, computed by the algorithm
//! `WrappedKey$KeyCheckValueAlgorithm` names, so the counterparty can compare it against
//! the check value of the key it derived on its own side.

use ::service_com_amazonaws_paymentcryptography_paymentcryptographycontrolplane::state as key_store;

use super::crypto::ecdh as derivation;
use super::{
    invalid_derive_key_usage, invalid_key_usage, key_modes, missing_mode, with_key, KeyRefusal,
};
use crate::ops::types::EcdhDerivationAttributes;

/// The `KeyUsage` a key agreement key pair carries, from the control plane's modelled
/// `KeyUsage`: the TR-31 asymmetric key for key agreement, which is the K3 pair an ECDH
/// established key is derived from.
pub const KEY_USAGE_KEY_AGREEMENT: &str = "TR31_K3_ASYMMETRIC_KEY_FOR_KEY_AGREEMENT";

/// How this service states that the certificate chain a request presented is not one it
/// admits: the counterparty certificate is no certificate at all, or the authority the
/// request named did not sign it.
///
/// Entirely fixed text. What a caller has to change is the pair of members it sent — the
/// certificate or the authority that is supposed to have signed it — and naming either
/// back would say which of the two this service found wanting, so the sentence states the
/// chain and nothing of the request.
pub const INVALID_CERTIFICATE_CHAIN: &str = "Invalid certificate chain provided.";

/// The symmetric key one `DiffieHellmanSymmetricKey` attribute set names.
pub struct DerivedKey {
    /// The canonical `KeyArn` the control plane holds the KEY PAIR under — what an
    /// operation answers with, since the derived key itself has no ARN.
    pub key_arn: String,
    /// The DERIVED key's check value, computed by the algorithm the `WrappedKey` named or
    /// the default for its algorithm.
    pub key_check_value: String,
    /// The derived key's modelled `SymmetricKeyAlgorithm`, which is the cipher every
    /// computation under it runs.
    pub key_algorithm: String,
    /// The derived key's bytes. Private, so a caller reaches them only through
    /// [`Self::material`] and no formatter can put them anywhere.
    material: Vec<u8>,
}

impl ::std::fmt::Debug for DerivedKey {
    /// Reports the key's length and never its bytes, the rule every key-bearing type of
    /// this service follows.
    fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        f.debug_struct("DerivedKey")
            .field("key_arn", &self.key_arn)
            .field("key_check_value", &self.key_check_value)
            .field("key_algorithm", &self.key_algorithm)
            .field(
                "material",
                &format_args!("<redacted {} bytes>", self.material.len()),
            )
            .finish()
    }
}

impl DerivedKey {
    /// This key's bytes, for one computation.
    #[must_use]
    pub fn material(&self) -> &[u8] {
        &self.material
    }
}

/// The key the ECDH attribute set `attributes` establishes with the key pair `identifier`
/// names.
///
/// `key_check_value_algorithm` is the `WrappedKey$KeyCheckValueAlgorithm` the request
/// carried, and `derived_key_usage` what the calling operation derives the key FOR — the
/// control plane's `DeriveKeyUsage`, "the cryptographic usage of the derived symmetric
/// key", which a key pair bound to another usage does not produce.
///
/// The refusals are [`KeyRefusal`]'s, which every operation that reaches this already
/// lifts into its own modelled error channel: a `ResourceNotFoundException` for an
/// identifier naming no key, a `ValidationException` for a request this key pair cannot
/// serve as asked, and an `InternalServerException` for this service's own invariants.
pub fn derived_key<Eng: Send + Sync + 'static>(
    engine: &Eng,
    identifier: &str,
    attributes: &EcdhDerivationAttributes,
    key_check_value_algorithm: Option<&str>,
    derived_key_usage: &str,
) -> Result<DerivedKey, KeyRefusal> {
    // The counterparty's public key first: it is a fact about the two members the request
    // carried rather than about the key pair, and the authority is a key of its own, which
    // a caller naming a missing one is told about before anything is agreed.
    let peer = with_key(
        engine,
        &attributes.certificate_authority_public_key_identifier,
        |authority| {
            authority
                .certified_public_key(&attributes.public_key_certificate)
                .map_err(chain_refused)
        },
    )?;
    with_key(engine, identifier, |key| {
        // What the named key is FOR: an ECDH established key is derived from the key
        // agreement pair, so the usage is that pair's and the mode of use is `DeriveKey` —
        // not the Encrypt or Decrypt the same operation needs of a key it runs under
        // directly.
        if key.key_attributes.key_usage != KEY_USAGE_KEY_AGREEMENT {
            return Err(KeyRefusal::NotUsable(invalid_key_usage(&key.key_arn)));
        }
        if !key_modes(key).derive_key() {
            return Err(KeyRefusal::NotUsable(missing_mode(&key.key_arn)));
        }
        // "The cryptographic usage of the derived symmetric key"
        // (`CreateKey$DeriveKeyUsage`): a key pair created for one derived usage does not
        // establish a key for another. A pair created without one declares no such
        // restriction, so it establishes the key the operation asks for.
        if key
            .derive_key_usage
            .as_ref()
            .is_some_and(|bound| bound != derived_key_usage)
        {
            return Err(KeyRefusal::NotUsable(invalid_derive_key_usage(
                &key.key_arn,
            )));
        }
        let secret = key
            .ecdh_shared_secret(&peer)
            .map_err(|refusal| agreement_refused(key, refusal))?;
        let material = derivation::derived_key(
            &secret,
            &attributes.key_derivation_function,
            &attributes.key_derivation_hash_algorithm,
            &attributes.key_algorithm,
            &attributes.shared_information,
        )
        .map_err(KeyRefusal::NotUsable)?;
        let key_check_value = check_value(
            key_check_value_algorithm,
            &attributes.key_algorithm,
            &material,
        )?;
        Ok(DerivedKey {
            key_arn: key.key_arn.clone(),
            key_check_value,
            key_algorithm: attributes.key_algorithm.clone(),
            material,
        })
    })
}

/// The check value a derived key of `key_algorithm` reports.
///
/// `kcv_algorithm` is the one the `WrappedKey` named; a request that named none is
/// answered with the check value the control plane computes for a key of that algorithm by
/// default — TDES keys by encrypting a zero block, AES keys by CMAC over one, HMAC keys by
/// the hash of a zero-length message — which is the same default a key of that algorithm
/// minted in the control plane reports.
fn check_value(
    kcv_algorithm: Option<&str>,
    key_algorithm: &str,
    material: &[u8],
) -> Result<String, KeyRefusal> {
    let kcv_algorithm = match kcv_algorithm {
        Some(named) => named,
        None => key_store::default_kcv_algorithm(key_algorithm).ok_or_else(|| {
            KeyRefusal::NotUsable(format!(
                "KeyAlgorithm {key_algorithm} is not valid for a key derived by ECDH key \
                 agreement."
            ))
        })?,
    };
    key_store::key_check_value(kcv_algorithm, key_algorithm, material).ok_or_else(|| {
        KeyRefusal::NotUsable(format!(
            "KeyCheckValueAlgorithm {kcv_algorithm} is not valid for KeyAlgorithm \
             {key_algorithm}."
        ))
    })
}

/// How this service states what the key store made of the counterparty certificate.
fn chain_refused(rejection: key_store::CertificateChainRejection) -> KeyRefusal {
    match rejection {
        // Both are one answer to a caller: the chain it provided is not one this service
        // admits, and which of the two members is at fault is not stated back (see
        // [`INVALID_CERTIFICATE_CHAIN`]).
        key_store::CertificateChainRejection::NotACertificate
        | key_store::CertificateChainRejection::NotSigned => {
            KeyRefusal::NotUsable(INVALID_CERTIFICATE_CHAIN.to_string())
        }
        // The key the request named is not an authority at all, which is a fact about that
        // key rather than about the certificate it was supposed to have signed.
        key_store::CertificateChainRejection::NotAnAuthority => KeyRefusal::NotUsable(
            "CertificateAuthorityPublicKeyIdentifier must name an imported root public key \
             certificate."
                .to_string(),
        ),
        key_store::CertificateChainRejection::AuthorityUnreadable => KeyRefusal::Unavailable(
            "The public key of the certificate authority this request names could not be read."
                .to_string(),
        ),
    }
}

/// How this service states what the key store refused the agreement with.
fn agreement_refused(
    key: &key_store::StoredKey,
    refusal: key_store::KeyAgreementRefusal,
) -> KeyRefusal {
    match refusal {
        key_store::KeyAgreementRefusal::NotKeyAgreementPair => KeyRefusal::NotUsable(format!(
            "KeyAlgorithm {} is not valid for ECDH key agreement.",
            key.key_attributes.key_algorithm
        )),
        // The two key pairs of an agreement are on one curve, so a certificate carrying a
        // public key of another kind or another curve agrees nothing with this pair.
        key_store::KeyAgreementRefusal::PeerPublicKey => KeyRefusal::NotUsable(format!(
            "PublicKeyCertificate must carry a {} public key to derive a key with the key {}.",
            key.key_attributes.key_algorithm, key.key_arn
        )),
        key_store::KeyAgreementRefusal::Failed => KeyRefusal::Unavailable(format!(
            "The ECDH key agreement with key {} could not be performed.",
            key.key_arn
        )),
    }
}
