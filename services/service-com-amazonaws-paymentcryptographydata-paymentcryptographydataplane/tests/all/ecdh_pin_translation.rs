// SPDX-License-Identifier: CC0-1.0

//! The PIN encryption key an ECDH key exchange establishes, end to end over the wire:
//! `TranslatePinData` with an `IncomingWrappedKey` or an `OutgoingWrappedKey` whose
//! `WrappedKeyMaterial` is `DiffieHellmanSymmetricKey`.
//!
//! The rule under test: such a leg's `KeyIdentifier` names the ECC key pair the service
//! agrees a secret with rather than the PIN encryption key itself ("For ECDH, it is the
//! keyARN of the asymmetric ECC key", `TranslatePinData$IncomingKeyIdentifier`), and the
//! leg's block is read or written under the SYMMETRIC key that agreement derives: the
//! ECDH secret between that key pair and the public key the counterparty's certificate
//! publishes, run through the `KeyDerivationFunction`, the `KeyDerivationHashAlgorithm`
//! and the `SharedInformation` the leg named. So the counterparty, agreeing from the
//! opposite halves, derives the very key the answer's block is encrypted under — which is
//! what each case here checks by opening that block with the key IT derived — and a
//! certificate the authority `CertificateAuthorityPublicKeyIdentifier` names did not sign
//! establishes no key at all.
//!
//! The counterparty is this suite itself: it owns four elliptic curve key pairs of its
//! own (two certificate authorities and two leaves), signs its certificates with them
//! through `p256` and `x509-cert`, and runs the agreement with `p256`'s own ECDH — so the
//! public key the emulator agrees with is one this suite holds the private half of, and
//! every derived key a case checks against is computed outside the handler under test.
//!
//! Each case spans the class the rule generalises over rather than one recorded request:
//! both key derivation functions the model names, each `KeyDerivationHashAlgorithm`, three
//! `SymmetricKeyAlgorithm` values for the derived key, both legs (the PIN arriving under a
//! counterparty-derived key and the PIN leaving under one), and the four ways a
//! certificate chain can fail to be one the service admits.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use x509_cert::der::asn1::BitString;
use x509_cert::der::{Decode, DecodePem, Encode, EncodePem};
use x509_cert::name::Name;
use x509_cert::serial_number::SerialNumber;
use x509_cert::spki::{AlgorithmIdentifierOwned, ObjectIdentifier, SubjectPublicKeyInfoOwned};
use x509_cert::time::{Time, Validity};
use x509_cert::{Certificate, TbsCertificate, Version};

use service_com_amazonaws_paymentcryptographydata_paymentcryptographydataplane::state::crypto::{
    ecdh as derivation, pin,
};

use crate::data_protection::{
    control, create_key, data, emulator, encrypt_decrypt, error_code, error_message, ok_data,
    string, Key, PIN_DATA_PAN, TRANSLATE_PIN_DATA_URI, USAGE_PIN_ENCRYPTION,
};

/// The `KeyUsage` of the key pair an ECDH established key is derived from, from the
/// control plane's modelled `KeyUsage`: the TR-31 asymmetric key for key agreement.
const USAGE_KEY_AGREEMENT: &str = "TR31_K3_ASYMMETRIC_KEY_FOR_KEY_AGREEMENT";

/// The `KeyUsage` a root public key certificate is imported under ("KeyUsage:
/// TR31_S0_ASYMMETRIC_KEY_FOR_DIGITAL_SIGNATURE", `ImportKey`'s own documentation).
const USAGE_DIGITAL_SIGNATURE: &str = "TR31_S0_ASYMMETRIC_KEY_FOR_DIGITAL_SIGNATURE";

/// The curve every key pair in this suite is on, on both sides of the agreement.
const CURVE: &str = "ECC_NIST_P256";

/// The PIN every case translates.
const PIN: &str = "1234";

/// The one sentence this service states when the certificate chain a request presented is
/// not one it admits. Entirely fixed text, as the real service words it.
const INVALID_CERTIFICATE_CHAIN: &str = "Invalid certificate chain provided.";

/// `ecdsa-with-SHA256` (RFC 5758 section 3.2): the signature every certificate this suite
/// signs carries.
const ECDSA_WITH_SHA256: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.10045.4.3.2");

/// One key pair the COUNTERPARTY owns: an authority that signs certificates, or a leaf
/// whose public half the emulator agrees a secret with.
///
/// The scalar is a fixed byte fill rather than a drawn value, so every run agrees the same
/// secrets and no case depends on a random source.
struct CounterpartyKey {
    secret: ::p256::SecretKey,
}

impl CounterpartyKey {
    /// The key pair whose private scalar is `fill` repeated over the curve's field.
    fn of(fill: u8) -> Self {
        Self {
            secret: ::p256::SecretKey::from_slice(&[fill; 32])
                .expect("a byte fill is a valid P-256 scalar"),
        }
    }

    /// This key's public half, as the DER X.509 `SubjectPublicKeyInfo` a certificate
    /// carries it in.
    fn public_key_spki(&self) -> Vec<u8> {
        use ::p256::pkcs8::EncodePublicKey;

        self.secret
            .public_key()
            .to_public_key_der()
            .expect("the public half encodes")
            .as_bytes()
            .to_vec()
    }

    /// A certificate for `subject`, naming `subject_common_name`, signed by THIS key.
    ///
    /// A certificate signed by the subject's own key is a self-signed root; one signed by
    /// another key is a leaf under that authority.
    fn certificate(&self, subject_common_name: &str, subject_public_key_spki: &[u8]) -> String {
        let algorithm = AlgorithmIdentifierOwned {
            oid: ECDSA_WITH_SHA256,
            // "the parameters field MUST be absent" for ECDSA (RFC 5758 section 3.2).
            parameters: None,
        };
        let tbs_certificate = TbsCertificate {
            version: Version::V3,
            serial_number: SerialNumber::new(&[0x01]).expect("a one-byte serial"),
            signature: algorithm.clone(),
            issuer: distinguished_name("Counterparty Authority"),
            validity: Validity {
                not_before: Time::try_from(fixed_instant(0)).expect("an encodable instant"),
                not_after: Time::try_from(fixed_instant(10 * 365 * 24 * 60 * 60))
                    .expect("an encodable instant"),
            },
            subject: distinguished_name(subject_common_name),
            subject_public_key_info: SubjectPublicKeyInfoOwned::from_der(subject_public_key_spki)
                .expect("a DER SubjectPublicKeyInfo"),
            issuer_unique_id: None,
            subject_unique_id: None,
            extensions: None,
        };
        let signed = tbs_certificate.to_der().expect("the body encodes");
        let certificate = Certificate {
            tbs_certificate,
            signature_algorithm: algorithm,
            signature: BitString::from_bytes(&self.sign(&signed)).expect("a signature bit string"),
        };
        // "in PEM format (base64 encoded)" (`CertificateType`'s own documentation).
        ::aws_smithy_types::base64::encode(
            certificate
                .to_pem(::x509_cert::der::pem::LineEnding::LF)
                .expect("the certificate frames as PEM"),
        )
    }

    /// `message` signed by this key under ECDSA with SHA-256, in the DER encoding RFC 5758
    /// section 3.2 requires.
    ///
    /// Signed by `aws-lc-rs` over the PKCS#8 form of this key, so this suite asks the curve
    /// library for no signing feature of its own: what it keeps that library for is the
    /// AGREEMENT below, which the emulator performs through the other one.
    fn sign(&self, message: &[u8]) -> Vec<u8> {
        use ::p256::pkcs8::EncodePrivateKey;

        let pkcs8 = self
            .secret
            .to_pkcs8_der()
            .expect("the private half encodes as PKCS#8");
        let pair = ::aws_lc_rs::signature::EcdsaKeyPair::from_pkcs8(
            &::aws_lc_rs::signature::ECDSA_P256_SHA256_ASN1_SIGNING,
            pkcs8.as_bytes(),
        )
        .expect("a P-256 signing key");
        pair.sign(&::aws_lc_rs::rand::SystemRandom::new(), message)
            .expect("the signature is made")
            .as_ref()
            .to_vec()
    }

    /// The raw ECDH secret between this key's private half and the public key
    /// `peer_public_key_spki` publishes — the emulator's own half of the agreement.
    fn shared_secret(&self, peer_public_key_spki: &[u8]) -> Vec<u8> {
        use ::p256::pkcs8::DecodePublicKey;

        let peer = ::p256::PublicKey::from_public_key_der(peer_public_key_spki)
            .expect("the emulator certified a P-256 public key");
        ::p256::ecdh::diffie_hellman(self.secret.to_nonzero_scalar(), peer.as_affine())
            .raw_secret_bytes()
            .to_vec()
    }
}

/// An instant `seconds` after a fixed point, so every certificate this suite signs carries
/// the same validity whenever the suite runs.
fn fixed_instant(seconds: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(1_600_000_000 + seconds)
}

/// The X.500 distinguished name of one common name (RFC 4514 section 2.1).
fn distinguished_name(common_name: &str) -> Name {
    format!("CN={common_name}")
        .parse()
        .expect("a well-formed distinguished name")
}

/// The ECDH parameters one leg of a translation names: a whole
/// `EcdhDerivationAttributes`, as the request carries it and as the counterparty derives
/// its own copy of the key from.
#[derive(Debug, Clone)]
struct Ecdh {
    key_derivation_function: &'static str,
    key_derivation_hash_algorithm: &'static str,
    key_algorithm: &'static str,
    shared_information: &'static str,
}

impl Ecdh {
    /// The `WrappedKey` member a leg under these parameters carries.
    fn wrapped_key(&self, authority: &str, certificate: &str) -> Value {
        json!({
            "WrappedKeyMaterial": {"DiffieHellmanSymmetricKey": {
                "CertificateAuthorityPublicKeyIdentifier": authority,
                "PublicKeyCertificate": certificate,
                "KeyAlgorithm": self.key_algorithm,
                "KeyDerivationFunction": self.key_derivation_function,
                "KeyDerivationHashAlgorithm": self.key_derivation_hash_algorithm,
                "SharedInformation": self.shared_information,
            }},
        })
    }

    /// The key the COUNTERPARTY derives for these parameters from the secret it agreed.
    ///
    /// The derivation is the service's own published one, whose agreement with the ANS
    /// X9.63 worked example is pinned by the unit test beside it
    /// (`state::crypto::ecdh`); what this suite asserts with the key is that the HANDLER
    /// computes its block under it.
    fn counterparty_key(&self, shared_secret: &[u8]) -> Vec<u8> {
        derivation::derived_key(
            shared_secret,
            self.key_derivation_function,
            self.key_derivation_hash_algorithm,
            self.key_algorithm,
            self.shared_information,
        )
        .expect("the modelled parameters name a derivation")
    }
}

/// The PIN block format an ECDH established key of `key_algorithm` protects: "The
/// ISO_Format_4 PIN block format is the only one supporting AES encryption"
/// (`PinBlockFormatForPinData`), and every key this suite derives is an AES key.
const ISO_FORMAT_4: pin::PinBlockFormat = pin::PinBlockFormat::Iso4;

/// The `TranslationIsoFormats` member of that format.
fn iso_format_4() -> Value {
    json!({"IsoFormat4": {"PrimaryAccountNumber": PIN_DATA_PAN}})
}

/// A PIN block of `pin` under the key `key_algorithm` and `material` name, as the
/// counterparty builds the one it sends and opens the one it is answered with.
fn pin_block(key_algorithm: &str, material: &[u8], pin: &str) -> String {
    pin::encrypt_pin_block(
        ISO_FORMAT_4,
        key_algorithm,
        material,
        pin,
        Some(PIN_DATA_PAN),
    )
    .expect("an AES key protects an ISO format 4 block")
}

/// The PIN inside `block` under that same key.
fn pin_of(key_algorithm: &str, material: &[u8], block: &str) -> Result<String, String> {
    pin::decrypt_pin_block(
        ISO_FORMAT_4,
        key_algorithm,
        material,
        block,
        Some(PIN_DATA_PAN),
    )
    .map_err(|refusal| format!("{refusal:?}"))
}

/// The key check value of a derived AES key, as the answer reports it: "Amazon Web
/// Services Payment Cryptography computes the KCV according to the CMAC specification"
/// (`TranslatePinDataOutput$KeyCheckValue`).
fn cmac_check_value(key_algorithm: &str, material: &[u8]) -> String {
    ::service_com_amazonaws_paymentcryptography_paymentcryptographycontrolplane::state::key_check_value(
        "CMAC", key_algorithm, material,
    )
    .expect("an AES key has a CMAC check value")
}

/// The whole counterparty side of this suite, set up once per case: the authority the
/// requests name, the leaf certificate they carry, and the secret the emulator's key pair
/// agreed with that leaf.
struct Counterparty {
    /// The `KeyArn` of the imported root public key certificate.
    authority_arn: String,
    /// The counterparty leaf certificate, in PEM (base64 encoded).
    certificate: String,
    /// The SAME leaf public key, under the same subject and issuer names, certified by an
    /// authority this chain's root did not sign for: the impostor a chain check has to
    /// catch on the signature alone.
    impostor_certificate: String,
    /// The ECDH secret between the leaf's private half and the emulator's key pair.
    shared_secret: Vec<u8>,
}

/// Mint the emulator's key agreement pair and the counterparty's chain against it.
///
/// `derive_key_usage` is what the pair's derived key is declared to be for, and
/// `authority_fill`/`leaf_fill` pick the counterparty key pairs, so a case can build a
/// second chain under a DIFFERENT authority by asking for other fills.
async fn key_agreement_pair(
    router: &MultiServiceRouter,
    derive_key_usage: Option<&str>,
    modes: Value,
) -> (String, Vec<u8>) {
    let mut body = json!({
        "KeyAttributes": {
            "KeyUsage": USAGE_KEY_AGREEMENT,
            "KeyClass": "ASYMMETRIC_KEY_PAIR",
            "KeyAlgorithm": CURVE,
            "KeyModesOfUse": modes,
        },
        "Exportable": true,
    });
    if let (Value::Object(target), Some(usage)) = (&mut body, derive_key_usage) {
        target.insert("DeriveKeyUsage".to_string(), json!(usage));
    }
    let (status, parsed) = control(router, "CreateKey", &body).await;
    assert_eq!(
        status, 200,
        "CreateKey for a key agreement pair: expected 200, got {status} {parsed}"
    );
    let arn = string(
        parsed
            .get("Key")
            .unwrap_or_else(|| panic!("CreateKey answered no Key: {parsed}")),
        "KeyArn",
    )
    .to_string();
    let public_key = emulator_public_key(router, &arn).await;
    (arn, public_key)
}

/// The DER `SubjectPublicKeyInfo` of the public half the emulator certifies for the key
/// `arn`, read out of `GetPublicKeyCertificate`'s own answer.
async fn emulator_public_key(router: &MultiServiceRouter, arn: &str) -> Vec<u8> {
    let (status, parsed) = control(
        router,
        "GetPublicKeyCertificate",
        &json!({"KeyIdentifier": arn}),
    )
    .await;
    assert_eq!(
        status, 200,
        "GetPublicKeyCertificate for {arn}: expected 200, got {status} {parsed}"
    );
    let pem = ::aws_smithy_types::base64::decode(string(&parsed, "KeyCertificate"))
        .expect("the certificate is base64");
    let certificate =
        Certificate::from_pem(&pem).expect("the certificate is an X.509 document in PEM");
    certificate
        .tbs_certificate
        .subject_public_key_info
        .to_der()
        .expect("the certified public key re-encodes")
}

/// Import one counterparty certificate as a ROOT public key certificate and answer the
/// `KeyArn` the control plane holds it under.
async fn import_root(router: &MultiServiceRouter, certificate: &str) -> String {
    let body = json!({
        "KeyMaterial": {"RootCertificatePublicKey": {
            "KeyAttributes": {
                "KeyUsage": USAGE_DIGITAL_SIGNATURE,
                "KeyClass": "PUBLIC_KEY",
                "KeyAlgorithm": CURVE,
                "KeyModesOfUse": {"Verify": true},
            },
            "PublicKeyCertificate": certificate,
        }},
    });
    let (status, parsed) = control(router, "ImportKey", &body).await;
    assert_eq!(
        status, 200,
        "ImportKey of a root public key certificate: expected 200, got {status} {parsed}"
    );
    string(
        parsed
            .get("Key")
            .unwrap_or_else(|| panic!("ImportKey answered no Key: {parsed}")),
        "KeyArn",
    )
    .to_string()
}

/// The counterparty chain for the key pair whose public half is `public_key`: an authority
/// of its own, imported as a root public key certificate, and a leaf certificate under it.
async fn counterparty(
    router: &MultiServiceRouter,
    authority_fill: u8,
    leaf_fill: u8,
    public_key: &[u8],
) -> Counterparty {
    let authority = CounterpartyKey::of(authority_fill);
    let leaf = CounterpartyKey::of(leaf_fill);
    // An authority of the same name that this chain's root is NOT: it certifies the very
    // same leaf public key, so only the signature tells the two certificates apart.
    let impostor = CounterpartyKey::of(authority_fill.wrapping_add(0x80));
    let authority_certificate =
        authority.certificate("Counterparty Authority", &authority.public_key_spki());
    Counterparty {
        authority_arn: import_root(router, &authority_certificate).await,
        certificate: authority.certificate("Counterparty Leaf", &leaf.public_key_spki()),
        impostor_certificate: impostor.certificate("Counterparty Leaf", &leaf.public_key_spki()),
        shared_secret: leaf.shared_secret(public_key),
    }
}

/// A `TranslatePinData` body whose legs carry the wrapped keys `incoming` and `outgoing`
/// name, both sides in ISO 9564 format 4.
fn translate_body(
    incoming_key: &str,
    outgoing_key: &str,
    block: &str,
    incoming: Option<Value>,
    outgoing: Option<Value>,
) -> Value {
    let mut body = json!({
        "IncomingKeyIdentifier": incoming_key,
        "OutgoingKeyIdentifier": outgoing_key,
        "IncomingTranslationAttributes": iso_format_4(),
        "OutgoingTranslationAttributes": iso_format_4(),
        "EncryptedPinBlock": block,
    });
    if let Value::Object(target) = &mut body {
        if let Some(wrapped) = incoming {
            target.insert("IncomingWrappedKey".to_string(), wrapped);
        }
        if let Some(wrapped) = outgoing {
            target.insert("OutgoingWrappedKey".to_string(), wrapped);
        }
    }
    body
}

/// RULE: a leg whose `WrappedKey` carries `DiffieHellmanSymmetricKey` computes its block
/// under the key the named ECC key pair and the counterparty's certificate DERIVE, so the
/// counterparty opens the answer's block with the key it derived on its own side, and the
/// answer reports that derived key's check value.
///
/// The table spans both `KeyDerivationFunction` values, every
/// `KeyDerivationHashAlgorithm`, three derived `SymmetricKeyAlgorithm` values and the two
/// ways the legs can differ: the shared information, and the derivation itself.
#[tokio::test]
async fn an_ecdh_established_key_protects_each_leg_of_a_translation() {
    let router = emulator();
    let (key_arn, public_key) = key_agreement_pair(
        &router,
        Some(USAGE_PIN_ENCRYPTION),
        json!({"DeriveKey": true}),
    )
    .await;
    let counterparty = counterparty(&router, 0x11, 0x22, &public_key).await;
    // (case, the incoming leg's parameters, the outgoing leg's)
    let rows: Vec<(&str, Ecdh, Ecdh)> = vec![
        (
            "the two key derivation functions the model names",
            Ecdh {
                key_derivation_function: "NIST_SP800",
                key_derivation_hash_algorithm: "SHA_256",
                key_algorithm: "AES_128",
                shared_information: "a1b2c3",
            },
            Ecdh {
                key_derivation_function: "ANSI_X963",
                key_derivation_hash_algorithm: "SHA_256",
                key_algorithm: "AES_128",
                shared_information: "a1b2c3",
            },
        ),
        (
            "shared information that differs between the legs",
            Ecdh {
                key_derivation_function: "ANSI_X963",
                key_derivation_hash_algorithm: "SHA_384",
                key_algorithm: "AES_192",
                shared_information: "0011",
            },
            Ecdh {
                key_derivation_function: "ANSI_X963",
                key_derivation_hash_algorithm: "SHA_384",
                key_algorithm: "AES_192",
                shared_information: "0012",
            },
        ),
        (
            "the strongest hash and key algorithm on both legs",
            Ecdh {
                key_derivation_function: "NIST_SP800",
                key_derivation_hash_algorithm: "SHA_512",
                key_algorithm: "AES_256",
                shared_information: "ffee",
            },
            Ecdh {
                key_derivation_function: "NIST_SP800",
                key_derivation_hash_algorithm: "SHA_512",
                key_algorithm: "AES_256",
                shared_information: "ffee",
            },
        ),
    ];
    for (case, incoming, outgoing) in rows {
        let incoming_key = incoming.counterparty_key(&counterparty.shared_secret);
        let outgoing_key = outgoing.counterparty_key(&counterparty.shared_secret);
        let block = pin_block(incoming.key_algorithm, &incoming_key, PIN);
        let answered = ok_data(
            &router,
            TRANSLATE_PIN_DATA_URI,
            &translate_body(
                &key_arn,
                &key_arn,
                &block,
                Some(incoming.wrapped_key(&counterparty.authority_arn, &counterparty.certificate)),
                Some(outgoing.wrapped_key(&counterparty.authority_arn, &counterparty.certificate)),
            ),
        )
        .await;
        let translated = string(&answered, "PinBlock");
        assert_eq!(
            pin_of(outgoing.key_algorithm, &outgoing_key, translated).as_deref(),
            Ok(PIN),
            "case {case:?}: the answered block must carry the PIN under the key the \
             counterparty derived, got {answered}"
        );
        assert_eq!(
            string(&answered, "KeyArn"),
            key_arn,
            "case {case:?}: the answer names the key pair the derivation ran under, got \
             {answered}"
        );
        assert_eq!(
            string(&answered, "KeyCheckValue"),
            cmac_check_value(outgoing.key_algorithm, &outgoing_key),
            "case {case:?}: the answer reports the DERIVED key's check value, got {answered}"
        );
        // Where the two legs derive different keys, the answer is a block only the
        // outgoing one opens: the incoming key no longer reads the PIN out of it.
        if incoming_key != outgoing_key {
            assert_ne!(
                pin_of(incoming.key_algorithm, &incoming_key, translated).as_deref(),
                Ok(PIN),
                "case {case:?}: a block written under the outgoing derived key must not open \
                 under the incoming one, got {answered}"
            );
        }
    }
}

/// RULE: the same reading serves EITHER leg, so one side of a translation can be an ECDH
/// established key while the other is a PIN encryption key this service holds — the PIN
/// arriving under a counterparty-derived key, and the PIN leaving under one.
#[tokio::test]
async fn one_leg_may_be_ecdh_established_while_the_other_names_a_stored_key() {
    let router = emulator();
    let (key_arn, public_key) = key_agreement_pair(
        &router,
        Some(USAGE_PIN_ENCRYPTION),
        json!({"DeriveKey": true}),
    )
    .await;
    let counterparty = counterparty(&router, 0x11, 0x22, &public_key).await;
    let parameters = Ecdh {
        key_derivation_function: "ANSI_X963",
        key_derivation_hash_algorithm: "SHA_256",
        key_algorithm: "AES_128",
        shared_information: "5a5a",
    };
    let derived = parameters.counterparty_key(&counterparty.shared_secret);
    let wrapped = parameters.wrapped_key(&counterparty.authority_arn, &counterparty.certificate);
    let stored: Key = create_key(&router, "AES_128", USAGE_PIN_ENCRYPTION, encrypt_decrypt()).await;
    let stored_block = translated_under_stored_key(&router, &stored, &derived, &wrapped, &key_arn).await;

    // The reveal-PIN direction: the block this service holds travels back out under the
    // key the counterparty derived.
    let answered = ok_data(
        &router,
        TRANSLATE_PIN_DATA_URI,
        &translate_body(
            &stored.arn,
            &key_arn,
            &stored_block,
            None,
            Some(wrapped.clone()),
        ),
    )
    .await;
    assert_eq!(
        pin_of(parameters.key_algorithm, &derived, string(&answered, "PinBlock")).as_deref(),
        Ok(PIN),
        "case {:?}: the PIN must leave under the counterparty's derived key, got {answered}",
        "outgoing ECDH established key"
    );
    assert_eq!(
        string(&answered, "KeyCheckValue"),
        cmac_check_value(parameters.key_algorithm, &derived),
        "case {:?}: the answer reports the derived key's check value, got {answered}",
        "outgoing ECDH established key"
    );
}

/// The block a translation from the counterparty's derived key into the stored PIN
/// encryption key `stored` answers with, asserted to carry the PIN under that stored key.
///
/// This is the cardholder-selectable-PIN direction of the rule, and what it answers is the
/// block the reveal-PIN direction above then translates back out.
async fn translated_under_stored_key(
    router: &MultiServiceRouter,
    stored: &Key,
    derived: &[u8],
    wrapped: &Value,
    key_arn: &str,
) -> String {
    let answered = ok_data(
        router,
        TRANSLATE_PIN_DATA_URI,
        &translate_body(
            key_arn,
            &stored.arn,
            &pin_block("AES_128", derived, PIN),
            Some(wrapped.clone()),
            None,
        ),
    )
    .await;
    assert_eq!(
        string(&answered, "KeyArn"),
        stored.arn,
        "case {:?}: the answer names the outgoing key, got {answered}",
        "incoming ECDH established key"
    );
    assert_eq!(
        string(&answered, "KeyCheckValue"),
        stored.key_check_value,
        "case {:?}: a stored outgoing key reports its own check value, got {answered}",
        "incoming ECDH established key"
    );
    string(&answered, "PinBlock").to_string()
}

/// RULE: a counterparty public key counts only when the authority the request names
/// actually signed the certificate carrying it — so a certificate another authority issued,
/// one carrying the same public key under the same names but another authority's signature,
/// and a member that is no certificate at all are each refused with the one fixed sentence,
/// while an authority identifier naming no key is not found and one naming a key that is no
/// root public key certificate is refused as invalid. A refusal is one request's verdict:
/// the trusted chain still translates after it.
#[tokio::test]
async fn a_certificate_the_named_authority_did_not_sign_establishes_no_key() {
    let router = emulator();
    let (key_arn, public_key) = key_agreement_pair(
        &router,
        Some(USAGE_PIN_ENCRYPTION),
        json!({"DeriveKey": true}),
    )
    .await;
    let trusted = counterparty(&router, 0x11, 0x22, &public_key).await;
    // A SECOND chain, signed by an authority of its own: its leaf is not one the first
    // authority signed, and its authority did not sign the first leaf.
    let other = counterparty(&router, 0x33, 0x44, &public_key).await;
    let parameters = Ecdh {
        key_derivation_function: "ANSI_X963",
        key_derivation_hash_algorithm: "SHA_256",
        key_algorithm: "AES_128",
        shared_information: "7788",
    };
    let block = pin_block(
        parameters.key_algorithm,
        &parameters.counterparty_key(&trusted.shared_secret),
        PIN,
    );
    let stored: Key = create_key(&router, "AES_128", USAGE_PIN_ENCRYPTION, encrypt_decrypt()).await;
    let missing_authority = format!("{}0000", &key_arn[..key_arn.len() - 4]);
    // (case, the authority the request names, the certificate it carries, the status and
    // error code it must answer, the sentence it must state)
    let rows: Vec<(&str, String, String, u16, &str, &str)> = vec![
        (
            "the leaf the named authority signed",
            trusted.authority_arn.clone(),
            trusted.certificate.clone(),
            200,
            "",
            "",
        ),
        (
            "a leaf another authority signed",
            trusted.authority_arn.clone(),
            other.certificate.clone(),
            400,
            "ValidationException",
            INVALID_CERTIFICATE_CHAIN,
        ),
        (
            "the same public key and names, signed by another authority",
            trusted.authority_arn.clone(),
            trusted.impostor_certificate.clone(),
            400,
            "ValidationException",
            INVALID_CERTIFICATE_CHAIN,
        ),
        (
            "an authority that signed another leaf",
            other.authority_arn.clone(),
            trusted.certificate.clone(),
            400,
            "ValidationException",
            INVALID_CERTIFICATE_CHAIN,
        ),
        (
            "a member that is no certificate at all",
            trusted.authority_arn.clone(),
            ::aws_smithy_types::base64::encode("not a certificate"),
            400,
            "ValidationException",
            INVALID_CERTIFICATE_CHAIN,
        ),
        (
            "an authority identifier naming no key",
            missing_authority,
            trusted.certificate.clone(),
            404,
            "ResourceNotFoundException",
            "",
        ),
        (
            "an authority identifier naming a key that certifies nothing",
            stored.arn.clone(),
            trusted.certificate.clone(),
            400,
            "ValidationException",
            "CertificateAuthorityPublicKeyIdentifier must name an imported root public key \
             certificate.",
        ),
    ];
    for (case, authority, certificate, status, code, message) in rows {
        let (answered_status, parsed) = data(
            &router,
            TRANSLATE_PIN_DATA_URI,
            &translate_body(
                &key_arn,
                &key_arn,
                &block,
                Some(parameters.wrapped_key(&authority, &certificate)),
                Some(parameters.wrapped_key(&trusted.authority_arn, &trusted.certificate)),
            ),
        )
        .await;
        assert_eq!(
            answered_status, status,
            "case {case:?}: expected {status}, got {answered_status} {parsed}"
        );
        if !code.is_empty() {
            assert_eq!(
                error_code(&parsed).as_str(),
                code,
                "case {case:?}: expected {code}, got {parsed}"
            );
        }
        if !message.is_empty() {
            assert_eq!(
                error_message(&parsed),
                message,
                "case {case:?}: the refusal must state the rule it broke, got {parsed}"
            );
        }
    }
    // A refused chain is one request's verdict and nothing else: the trusted chain still
    // translates afterwards, under the same key it did before.
    let answered = ok_data(
        &router,
        TRANSLATE_PIN_DATA_URI,
        &translate_body(
            &key_arn,
            &key_arn,
            &block,
            Some(parameters.wrapped_key(&trusted.authority_arn, &trusted.certificate)),
            Some(parameters.wrapped_key(&trusted.authority_arn, &trusted.certificate)),
        ),
    )
    .await;
    assert_eq!(
        pin_of(
            parameters.key_algorithm,
            &parameters.counterparty_key(&trusted.shared_secret),
            string(&answered, "PinBlock")
        )
        .as_deref(),
        Ok(PIN),
        "case {:?}: the trusted chain must still translate after a refused one, got \
         {answered}",
        "the trusted chain after a refusal"
    );
}

/// RULE: the key an ECDH leg names is the KEY AGREEMENT pair, used to DERIVE the PIN
/// encryption key — so a key of another usage, one whose modes of use do not permit
/// derivation, and a pair bound to deriving a key for something else each establish
/// nothing.
#[tokio::test]
async fn the_named_key_must_be_a_pair_that_derives_a_pin_encryption_key() {
    let router = emulator();
    let (served, public_key) = key_agreement_pair(
        &router,
        Some(USAGE_PIN_ENCRYPTION),
        json!({"DeriveKey": true}),
    )
    .await;
    let counterparty = counterparty(&router, 0x11, 0x22, &public_key).await;
    let parameters = Ecdh {
        key_derivation_function: "ANSI_X963",
        key_derivation_hash_algorithm: "SHA_256",
        key_algorithm: "AES_128",
        shared_information: "1122",
    };
    let block = pin_block(
        parameters.key_algorithm,
        &parameters.counterparty_key(&counterparty.shared_secret),
        PIN,
    );
    // A pair declared to derive a DATA encryption key rather than a PIN encryption key,
    // and a PIN encryption key this service holds, which is no key pair at all.
    let (other_usage, _) = key_agreement_pair(
        &router,
        Some("TR31_D0_SYMMETRIC_DATA_ENCRYPTION_KEY"),
        json!({"DeriveKey": true}),
    )
    .await;
    let stored: Key = create_key(&router, "AES_128", USAGE_PIN_ENCRYPTION, encrypt_decrypt()).await;
    // A pair that may not derive at all: the modes of use are what says whether this key is
    // put to the use an ECDH established key needs of it.
    let (no_derivation, _) = key_agreement_pair(
        &router,
        Some(USAGE_PIN_ENCRYPTION),
        json!({"NoRestrictions": false, "Verify": true}),
    )
    .await;
    // (case, the key the ECDH leg names, whether the call is served)
    let rows: Vec<(&str, String, bool)> = vec![
        ("the key agreement pair", served.clone(), true),
        (
            "a pair bound to deriving another usage",
            other_usage,
            false,
        ),
        (
            "a pair whose modes of use exclude derivation",
            no_derivation,
            false,
        ),
        ("a symmetric PIN encryption key", stored.arn.clone(), false),
    ];
    for (case, identifier, served_case) in rows {
        let (status, parsed) = data(
            &router,
            TRANSLATE_PIN_DATA_URI,
            &translate_body(
                &identifier,
                &identifier,
                &block,
                Some(
                    parameters.wrapped_key(&counterparty.authority_arn, &counterparty.certificate),
                ),
                Some(
                    parameters.wrapped_key(&counterparty.authority_arn, &counterparty.certificate),
                ),
            ),
        )
        .await;
        let expected = if served_case { 200 } else { 400 };
        assert_eq!(
            status, expected,
            "case {case:?}: expected {expected}, got {status} {parsed}"
        );
        if !served_case {
            assert_eq!(
                error_code(&parsed).as_str(),
                "ValidationException",
                "case {case:?}: a key that derives no PIN encryption key is refused as \
                 invalid, got {parsed}"
            );
        }
    }
}
