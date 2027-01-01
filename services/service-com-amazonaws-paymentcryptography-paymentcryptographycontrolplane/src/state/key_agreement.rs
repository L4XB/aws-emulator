// SPDX-License-Identifier: CC0-1.0

//! The elliptic curve Diffie-Hellman agreement a stored key pair performs with a
//! counterparty, and the counterparty certificate it runs against.
//!
//! One concern: the two halves an ECDH established key comes from. The PRIVATE half is
//! this store's own — the pair [`super::key_pair`] generated when the key was minted,
//! which never leaves the service — and the PUBLIC half is the one a counterparty's
//! certificate publishes. Neither plane of this service keeps an ECDH derived key: what
//! this file answers is the raw agreed secret, which the caller derives a symmetric key
//! from, so the derivation's own parameters are decided where the operation that needs
//! the key reads them.
//!
//! The certificate is admitted on the same terms `ImportKey`'s trusted public key
//! mechanism states ([`super::public_key_import`], whose certificate decoding and
//! signature check this file reuses): a counterparty public key counts only when the
//! authority the request names — a root public key certificate already in this store —
//! actually signed the certificate carrying it, so a certificate some other authority
//! issued agrees nothing.
//!
//! The primitive is `aws-lc-rs`'s own ECDH over the stored PKCS#8 private half; no
//! arithmetic is composed here, and no curve library is linked for it beyond the one this
//! crate already signs and verifies with. Because the agreement is a function of the two
//! key pairs alone, the counterparty running it from the opposite halves reaches exactly
//! the same secret — which is what makes an ECDH established key shared rather than
//! invented.

use x509_cert::der::Encode;

use super::public_key_import::{
    named_curve, parse_certificate, public_key_info, signature_check, SignatureCheck,
};
use super::{StoredKey, KEY_CLASS_PUBLIC_KEY, KEY_USAGE_DIGITAL_SIGNATURE};

/// Why no shared secret could be agreed with a key of this store.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyAgreementRefusal {
    /// The key is no elliptic curve key pair of this store: a symmetric key, an RSA pair,
    /// or a public key imported on its own, none of which holds a private half on a curve
    /// an agreement runs over.
    NotKeyAgreementPair,
    /// The counterparty's certificate carries no public key this pair agrees with: not an
    /// elliptic curve key, or one on another curve than this pair's own.
    PeerPublicKey,
    /// The library implements the agreement and refused this one, the request already
    /// judged against every rule the primitive states — this store's own invariant rather
    /// than anything a caller asked for.
    Failed,
}

/// Why no counterparty public key could be read under the authority a request named.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CertificateChainRejection {
    /// The key the request named as the authority is not a public key certificate this
    /// store holds for signature verification, so it certifies nothing.
    NotAnAuthority,
    /// The member is no X.509 certificate in PEM format (base64 encoded).
    NotACertificate,
    /// The certificate is not signed by that authority, or is signed under a signature
    /// scheme this service does not verify — either way the chain presented is not one
    /// this store admits.
    NotSigned,
    /// The authority's own stored public key could not be read, which is this store's own
    /// invariant rather than anything the request carried.
    AuthorityUnreadable,
}

impl StoredKey {
    /// The public key the counterparty certificate `public_key_certificate` publishes, as
    /// a DER X.509 `SubjectPublicKeyInfo`, once THIS key — the authority a request named —
    /// is shown to have signed that certificate.
    ///
    /// The authority has to be what a certificate authority public key is in this store: a
    /// public key imported for digital signature, the same thing `ImportKey`'s trusted
    /// public key mechanism requires of the identifier it names. The signature is checked
    /// over the DER of the certificate's own `TBSCertificate` under that key, so a
    /// certificate another authority issued — or one whose body was altered after signing
    /// — is refused rather than agreed with.
    pub fn certified_public_key(
        &self,
        public_key_certificate: &str,
    ) -> Result<Vec<u8>, CertificateChainRejection> {
        let attributes = &self.key_attributes;
        if attributes.key_class != KEY_CLASS_PUBLIC_KEY
            || attributes.key_usage != KEY_USAGE_DIGITAL_SIGNATURE
        {
            return Err(CertificateChainRejection::NotAnAuthority);
        }
        let certificate = parse_certificate(public_key_certificate)
            .map_err(|_| CertificateChainRejection::NotACertificate)?;
        let issuer = public_key_info(self.material.bytes())
            .ok_or(CertificateChainRejection::AuthorityUnreadable)?;
        match signature_check(&certificate, &issuer) {
            SignatureCheck::Verified => {}
            SignatureCheck::NotSigned | SignatureCheck::SchemeNotVerified => {
                return Err(CertificateChainRejection::NotSigned)
            }
        }
        certificate
            .tbs_certificate
            .subject_public_key_info
            .to_der()
            .map_err(|_| CertificateChainRejection::NotACertificate)
    }

    /// The raw shared secret the ECDH primitive agrees between the PRIVATE half of this
    /// key's pair and the counterparty public key `peer_public_key_spki`, a DER X.509
    /// `SubjectPublicKeyInfo`.
    ///
    /// The two key pairs have to be on the same curve, so the curve is the one this key's
    /// own `KeyAlgorithm` names and a public key on any other is refused rather than agreed
    /// with: the certificate's own algorithm parameters say which curve its key is on
    /// ([`named_curve`]), and the agreement runs only when that is this key's curve.
    ///
    /// The bytes are the primitive's own output — the x coordinate of the agreed point,
    /// as wide as the curve's field — so the counterparty reaches exactly these bytes from
    /// the other two halves. The private half is only read here, never copied out.
    pub fn ecdh_shared_secret(
        &self,
        peer_public_key_spki: &[u8],
    ) -> Result<Vec<u8>, KeyAgreementRefusal> {
        use ::aws_lc_rs::agreement;

        let key_pair = self
            .key_pair
            .as_ref()
            .ok_or(KeyAgreementRefusal::NotKeyAgreementPair)?;
        let key_algorithm = self.key_attributes.key_algorithm.as_str();
        // The modelled `KeyAlgorithm` values that name an elliptic curve
        // (`smithy_query(query="shape",shape="KeyAlgorithm")`), named one by one rather
        // than matched on a prefix — the rule every table over that enum in this crate
        // follows, so a curve the model gains later refuses the agreement instead of
        // running it over some other curve.
        let algorithm = match key_algorithm {
            "ECC_NIST_P256" => &agreement::ECDH_P256,
            "ECC_NIST_P384" => &agreement::ECDH_P384,
            "ECC_NIST_P521" => &agreement::ECDH_P521,
            _ => return Err(KeyAgreementRefusal::NotKeyAgreementPair),
        };
        let peer = public_key_info(peer_public_key_spki)
            .ok_or(KeyAgreementRefusal::PeerPublicKey)?;
        if named_curve(&peer) != Some(key_algorithm) {
            return Err(KeyAgreementRefusal::PeerPublicKey);
        }
        // The public half as the curve point itself, which is what the
        // `SubjectPublicKeyInfo` of an elliptic curve key carries (RFC 5480 section 2.2).
        let point = peer
            .subject_public_key
            .as_bytes()
            .ok_or(KeyAgreementRefusal::PeerPublicKey)?
            .to_vec();
        // The private half is this store's own material, so bytes the library cannot
        // decode are this service's fault rather than anything about the request.
        let private_key =
            agreement::PrivateKey::from_private_key_der(algorithm, key_pair.private_key_pkcs8())
                .map_err(|_| KeyAgreementRefusal::Failed)?;
        agreement::agree(
            &private_key,
            agreement::UnparsedPublicKey::new(algorithm, point),
            KeyAgreementRefusal::PeerPublicKey,
            |secret| Ok(secret.to_vec()),
        )
    }
}
