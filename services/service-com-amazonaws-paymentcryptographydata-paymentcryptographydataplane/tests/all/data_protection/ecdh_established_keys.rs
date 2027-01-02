// SPDX-License-Identifier: CC0-1.0

//! The PIN encryption key an ECDH key exchange establishes, on the PIN DATA operations:
//! `GeneratePinData` and `VerifyPinData` with an `EncryptionWrappedKey` whose
//! `WrappedKeyMaterial` is a `DiffieHellmanSymmetricKey`.
//!
//! The rule under test: that member names the key the PIN block travels under on either
//! operation, and it is not the key `EncryptionKeyIdentifier` names — that identifier
//! names the ECC key pair the service agrees a secret with, and the block is written (or
//! read) under the SYMMETRIC key that agreement derives. "Using ECDH key exchange, you can
//! receive cardholder selectable PINs into Amazon Web Services Payment Cryptography. The
//! ECDH derived key protects the incoming PIN block. You can also use it for reveal PIN,
//! wherein the generated PIN block is protected by the ECDH derived key before transmission
//! from Amazon Web Services Payment Cryptography" (`GeneratePinData`'s own documentation) —
//! so a PIN this service generates reaches the counterparty that derived the same key, and
//! a PIN that counterparty presents under that key verifies here.
//!
//! The counterparty is this suite itself: it holds the private half of the key it certifies,
//! issues its own certificate authority's root, and runs the agreement and the derivation
//! with `p256` and `sha2` — so the key every case checks the answer against is computed
//! outside the handler under test.
//!
//! The same member on `TranslatePinData`, and the ways a certificate chain can fail to be
//! one the service admits, are read in `tests/all/ecdh_pin_translation.rs`; the cases here
//! are the two PIN data operations and the forms of the member they refuse.

use std::time::{Duration, SystemTime};

use aes::cipher::generic_array::GenericArray;
use aes::cipher::{BlockDecrypt, BlockEncrypt, KeyInit};
use aes::{Aes128, Aes192, Aes256};
use serde_json::{json, Value};
use sha2::{Digest, Sha256, Sha384, Sha512};
use smithy_server_runtime::MultiServiceRouter;

use super::{
    control, create_key, data, emulator, error_code, error_message, generate_pin_data_body,
    generate_verify, ok_data, string, verify_pin_data_body, visa_pin, Key,
    GENERATE_PIN_DATA_URI, PIN_DATA_PAN, USAGE_VISA_PIN_VERIFICATION, VERIFY_PIN_DATA_URI,
};

/// The `KeyUsage` of the key pair an ECDH exchange runs over, from the control plane's
/// modelled `KeyUsage`.
const USAGE_KEY_AGREEMENT: &str = "TR31_K3_ASYMMETRIC_KEY_FOR_KEY_AGREEMENT";

/// The `KeyUsage` a root certificate public key is imported under, from the same shape.
const USAGE_DIGITAL_SIGNATURE: &str = "TR31_S0_ASYMMETRIC_KEY_FOR_DIGITAL_SIGNATURE";

/// The `DeriveKeyUsage` of a key pair whose derived keys protect PIN blocks, from the
/// control plane's modelled `DeriveKeyUsage`.
const DERIVE_PIN_ENCRYPTION: &str = "TR31_P0_PIN_ENCRYPTION_KEY";

/// The `DeriveKeyUsage` of a key pair whose derived keys protect DATA, from the same
/// shape: a usage a PIN block is not protected under.
const DERIVE_DATA_ENCRYPTION: &str = "TR31_D0_SYMMETRIC_DATA_ENCRYPTION_KEY";

/// The curve both parties' key pairs are on. An agreement runs between two keys of ONE
/// curve, and this suite's counterparty key is a P-256 key.
const CURVE: &str = "ECC_NIST_P256";

/// The counterparty's own private key, as a fixed P-256 scalar: fixed rather than drawn so
/// a failing case is reproducible. The value only has to be a scalar of the curve.
const PARTY_PRIVATE_KEY: [u8; 32] = [0x11; 32];

/// `ecdsa-with-SHA256` (RFC 5758 section 3.2), the signature every certificate this suite
/// builds carries.
const ECDSA_WITH_SHA256: ::x509_cert::spki::ObjectIdentifier =
    ::x509_cert::spki::ObjectIdentifier::new_unwrap("1.2.840.10045.4.3.2");

/// The subject of the counterparty's leaf certificate, and the issuer its authority names.
const PARTY_SUBJECT: &str = "CN=ECDH PIN Data Counterparty";
/// See [`PARTY_SUBJECT`].
const AUTHORITY_SUBJECT: &str = "CN=ECDH PIN Data Counterparty Root CA";

/// One certificate authority of this suite: an elliptic curve key pair and the public key
/// it publishes, both real (`aws-lc-rs`) — the same primitives the services sign with.
struct Authority {
    pair: ::aws_lc_rs::signature::EcdsaKeyPair,
    public_key_spki: Vec<u8>,
}

/// A fresh certificate authority.
fn authority() -> Authority {
    use ::aws_lc_rs::encoding::{AsDer, PublicKeyX509Der};
    use ::aws_lc_rs::signature::KeyPair;

    let algorithm = &::aws_lc_rs::signature::ECDSA_P256_SHA256_ASN1_SIGNING;
    let pkcs8 = ::aws_lc_rs::signature::EcdsaKeyPair::generate_pkcs8(
        algorithm,
        &::aws_lc_rs::rand::SystemRandom::new(),
    )
    .expect("a P-256 key pair is generated");
    let pair = ::aws_lc_rs::signature::EcdsaKeyPair::from_pkcs8(algorithm, pkcs8.as_ref())
        .expect("the generated key pair decodes");
    let public_key_spki: PublicKeyX509Der<'static> =
        pair.public_key().as_der().expect("the public key encodes");
    Authority {
        pair,
        public_key_spki: public_key_spki.as_ref().to_vec(),
    }
}

impl Authority {
    /// The certificate this authority issues for the public key `public_key_spki`, in the
    /// form every certificate member of these APIs carries: "in PEM format (base64
    /// encoded)".
    fn issue(&self, subject: &str, public_key_spki: &[u8]) -> String {
        use ::x509_cert::der::asn1::BitString;
        use ::x509_cert::der::{Decode, Encode, EncodePem};
        use ::x509_cert::name::Name;
        use ::x509_cert::serial_number::SerialNumber;
        use ::x509_cert::spki::{AlgorithmIdentifierOwned, SubjectPublicKeyInfoOwned};
        use ::x509_cert::time::{Time, Validity};
        use ::x509_cert::{Certificate, TbsCertificate, Version};

        let now = SystemTime::now();
        // For ECDSA "the parameters field MUST be absent" (RFC 5758 section 3.2).
        let algorithm = AlgorithmIdentifierOwned {
            oid: ECDSA_WITH_SHA256,
            parameters: None,
        };
        let tbs_certificate = TbsCertificate {
            version: Version::V3,
            serial_number: SerialNumber::new(&[0x01]).expect("a serial number encodes"),
            signature: algorithm.clone(),
            issuer: AUTHORITY_SUBJECT
                .parse::<Name>()
                .expect("the issuer name parses"),
            validity: Validity {
                not_before: Time::try_from(now - Duration::from_secs(3600))
                    .expect("the start of validity encodes"),
                not_after: Time::try_from(now + Duration::from_secs(365 * 24 * 3600))
                    .expect("the end of validity encodes"),
            },
            subject: subject.parse::<Name>().expect("the subject name parses"),
            subject_public_key_info: SubjectPublicKeyInfoOwned::from_der(public_key_spki)
                .expect("the public key decodes"),
            issuer_unique_id: None,
            subject_unique_id: None,
            extensions: None,
        };
        let signed = self
            .pair
            .sign(
                &::aws_lc_rs::rand::SystemRandom::new(),
                &tbs_certificate.to_der().expect("the certificate body encodes"),
            )
            .expect("the certificate body is signed");
        let certificate = Certificate {
            tbs_certificate,
            signature_algorithm: algorithm,
            signature: BitString::from_bytes(signed.as_ref()).expect("the signature encodes"),
        };
        ::aws_smithy_types::base64::encode(
            certificate
                .to_pem(::x509_cert::der::pem::LineEnding::LF)
                .expect("the certificate frames as PEM"),
        )
    }
}

/// The counterparty's private key.
fn party_private_key() -> ::p256::SecretKey {
    ::p256::SecretKey::from_slice(&PARTY_PRIVATE_KEY).expect("the fixed scalar is a P-256 key")
}

/// The counterparty's public key, as the DER `SubjectPublicKeyInfo` a certificate carries.
fn party_public_key_spki() -> Vec<u8> {
    use ::p256::pkcs8::EncodePublicKey;

    party_private_key()
        .public_key()
        .to_public_key_der()
        .expect("the counterparty public key encodes")
        .as_bytes()
        .to_vec()
}

/// The shared secret the counterparty agrees with the public key `certificate` publishes
/// — the certificate `GetPublicKeyCertificate` answered for the service's key pair.
fn party_shared_secret(certificate: &str) -> Vec<u8> {
    use ::p256::pkcs8::DecodePublicKey;
    use ::x509_cert::der::{DecodePem, Encode};

    let pem =
        ::aws_smithy_types::base64::decode(certificate).expect("a certificate member is base64");
    let parsed = ::x509_cert::Certificate::from_pem(
        String::from_utf8(pem)
            .expect("the PEM document is text")
            .as_bytes(),
    )
    .expect("the certificate decodes");
    let spki = parsed
        .tbs_certificate
        .subject_public_key_info
        .to_der()
        .expect("the public key re-encodes");
    let service = ::p256::PublicKey::from_public_key_der(&spki)
        .expect("the certificate carries a P-256 public key");
    ::p256::ecdh::diffie_hellman(party_private_key().to_nonzero_scalar(), service.as_affine())
        .raw_secret_bytes()
        .to_vec()
}

/// The key the counterparty derives from `shared_secret`: the single-step derivation each
/// standard defines, written out here rather than asked of the service — X9.63 hashes
/// `Z ‖ counter ‖ SharedInfo` and SP 800-56A `counter ‖ Z ‖ FixedInfo`, both counting the
/// counter from one as a four-byte big-endian integer.
fn counterparty_derived_key(
    kdf: &str,
    hash: &str,
    shared_secret: &[u8],
    shared_information: &[u8],
    len: usize,
) -> Vec<u8> {
    let mut derived: Vec<u8> = Vec::new();
    let mut counter: u32 = 1;
    while derived.len() < len {
        let mut hashed: Vec<u8> = Vec::new();
        if kdf == "NIST_SP800" {
            hashed.extend_from_slice(&counter.to_be_bytes());
        }
        hashed.extend_from_slice(shared_secret);
        if kdf == "ANSI_X963" {
            hashed.extend_from_slice(&counter.to_be_bytes());
        }
        hashed.extend_from_slice(shared_information);
        let block = match hash {
            "SHA_256" => Sha256::digest(&hashed).to_vec(),
            "SHA_384" => Sha384::digest(&hashed).to_vec(),
            "SHA_512" => Sha512::digest(&hashed).to_vec(),
            other => panic!("no hash named {other:?}"),
        };
        derived.extend_from_slice(&block);
        counter += 1;
    }
    derived.truncate(len);
    derived
}

/// One AES block enciphered or deciphered under `material`, whichever `encrypt` says.
fn aes_block(material: &[u8], block: &mut [u8], encrypt: bool) {
    let state = GenericArray::from_mut_slice(block);
    match material.len() {
        16 => {
            let cipher = Aes128::new_from_slice(material).expect("an AES-128 key");
            if encrypt {
                cipher.encrypt_block(state);
            } else {
                cipher.decrypt_block(state);
            }
        }
        24 => {
            let cipher = Aes192::new_from_slice(material).expect("an AES-192 key");
            if encrypt {
                cipher.encrypt_block(state);
            } else {
                cipher.decrypt_block(state);
            }
        }
        _ => {
            let cipher = Aes256::new_from_slice(material).expect("an AES-256 key");
            if encrypt {
                cipher.encrypt_block(state);
            } else {
                cipher.decrypt_block(state);
            }
        }
    }
}

/// The nibbles of a byte sequence.
fn nibbles_of(bytes: &[u8]) -> Vec<u8> {
    bytes
        .iter()
        .flat_map(|byte| [byte >> 4, byte & 0x0F])
        .collect()
}

/// The bytes of a nibble sequence, high nibble first.
fn bytes_of(nibbles: &[u8]) -> Vec<u8> {
    nibbles
        .chunks(2)
        .map(|pair| (pair[0] << 4) | pair.get(1).copied().unwrap_or_default())
        .collect()
}

/// The account number field of an ISO 9564 format 4 block: the account number's length
/// counted from twelve, then its digits, then zeros.
fn account_field(pan: &str) -> Vec<u8> {
    let digits: Vec<u8> = pan
        .chars()
        .map(|digit| u8::try_from(digit.to_digit(10).expect("a PAN digit")).expect("one nibble"))
        .collect();
    let mut field = vec![0u8; 32];
    field[0] = u8::try_from(digits.len() - 12).expect("one nibble");
    for (slot, digit) in field[1..].iter_mut().zip(digits.iter()) {
        *slot = *digit;
    }
    bytes_of(&field)
}

/// `left` exclusive-ored with `right`, in place.
fn xor(left: &mut [u8], right: &[u8]) {
    for (target, source) in left.iter_mut().zip(right.iter()) {
        *target ^= source;
    }
}

/// The ISO 9564 format 4 PIN block of `pin` under the AES key `material`, as the
/// counterparty builds one: the PIN field enciphered, the account number field exclusive-ored
/// in, and the result enciphered again.
fn counterparty_pin_block(material: &[u8], pin: &str) -> String {
    let mut field = vec![
        4u8,
        u8::try_from(pin.chars().count()).expect("a short PIN"),
    ];
    for digit in pin.chars() {
        field.push(u8::try_from(digit.to_digit(10).expect("a PIN digit")).expect("one nibble"));
    }
    while field.len() < 16 {
        field.push(0x0A);
    }
    // The second half of a format 4 PIN field carries fill a reader ignores; a fixed
    // pattern keeps a failing case reproducible.
    field.extend(std::iter::repeat_n(0x05u8, 16));
    let mut state = bytes_of(&field);
    aes_block(material, &mut state, true);
    xor(&mut state, &account_field(PIN_DATA_PAN));
    aes_block(material, &mut state, true);
    hex::encode_upper(state)
}

/// The PIN inside `block`, read under the key `material` — what the counterparty does with
/// the block the service answers.
fn counterparty_pin(material: &[u8], block: &str) -> String {
    let mut state = hex::decode(block).expect("a PIN block is hexadecimal");
    aes_block(material, &mut state, false);
    xor(&mut state, &account_field(PIN_DATA_PAN));
    aes_block(material, &mut state, false);
    let field = nibbles_of(&state);
    let length = usize::from(field[1]);
    field[2..2 + length]
        .iter()
        .map(|nibble| char::from_digit(u32::from(*nibble), 10).expect("a PIN digit"))
        .collect()
}

/// Mint a key pair for an ECDH key exchange through the control plane's own `CreateKey`.
async fn key_agreement_pair(
    router: &MultiServiceRouter,
    modes: Value,
    derive_key_usage: Option<&str>,
) -> Key {
    let mut body = json!({
        "KeyAttributes": {
            "KeyUsage": USAGE_KEY_AGREEMENT,
            "KeyClass": "ASYMMETRIC_KEY_PAIR",
            "KeyAlgorithm": CURVE,
            "KeyModesOfUse": modes,
        },
        "Exportable": true,
    });
    if let (Some(usage), Value::Object(target)) = (derive_key_usage, &mut body) {
        target.insert("DeriveKeyUsage".to_string(), json!(usage));
    }
    let (status, parsed) = control(router, "CreateKey", &body).await;
    assert_eq!(
        status, 200,
        "CreateKey for a key agreement pair: expected 200, got {status} {parsed}"
    );
    let key = parsed
        .get("Key")
        .unwrap_or_else(|| panic!("CreateKey answered no Key: {parsed}"));
    Key {
        arn: string(key, "KeyArn").to_string(),
        key_check_value: string(key, "KeyCheckValue").to_string(),
    }
}

/// Import a root certificate public key through the control plane's own `ImportKey`.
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
        "ImportKey for a root certificate: expected 200, got {status} {parsed}"
    );
    let key = parsed
        .get("Key")
        .unwrap_or_else(|| panic!("ImportKey answered no Key: {parsed}"));
    string(key, "KeyArn").to_string()
}

/// The public key certificate the control plane answers for `identifier`.
async fn public_key_certificate(router: &MultiServiceRouter, identifier: &str) -> String {
    let (status, parsed) = control(
        router,
        "GetPublicKeyCertificate",
        &json!({"KeyIdentifier": identifier}),
    )
    .await;
    assert_eq!(
        status, 200,
        "GetPublicKeyCertificate: expected 200, got {status} {parsed}"
    );
    string(&parsed, "KeyCertificate").to_string()
}

/// The `DiffieHellmanSymmetricKey` wrapped key one case names.
fn ecdh_wrapped_key(
    authority_identifier: &str,
    certificate: &str,
    key_algorithm: &str,
    kdf: &str,
    hash: &str,
    shared_information: &str,
) -> Value {
    json!({
        "WrappedKeyMaterial": {"DiffieHellmanSymmetricKey": {
            "CertificateAuthorityPublicKeyIdentifier": authority_identifier,
            "PublicKeyCertificate": certificate,
            "KeyAlgorithm": key_algorithm,
            "KeyDerivationFunction": kdf,
            "KeyDerivationHashAlgorithm": hash,
            "SharedInformation": shared_information,
        }},
    })
}

/// Everything one exchange needs: the key pair the service holds, the root the
/// counterparty's certificate chains to, the certificate itself, and the secret this suite
/// agreed with the key the service published.
struct Exchange {
    key: Key,
    root: String,
    certificate: String,
    shared_secret: Vec<u8>,
}

/// Set one exchange up, with a key pair bound to `derive_key_usage`.
async fn exchange(router: &MultiServiceRouter, derive_key_usage: Option<&str>) -> Exchange {
    let authority = authority();
    let root =
        import_root(router, &authority.issue(AUTHORITY_SUBJECT, &authority.public_key_spki)).await;
    let certificate = authority.issue(PARTY_SUBJECT, &party_public_key_spki());
    let key = key_agreement_pair(router, json!({"DeriveKey": true}), derive_key_usage).await;
    let published = public_key_certificate(router, &key.arn).await;
    let shared_secret = party_shared_secret(&published);
    Exchange {
        key,
        root,
        certificate,
        shared_secret,
    }
}

/// RULE: `GeneratePinData` writes the PIN block it answers under the key the exchange
/// established — so the counterparty, deriving that key from the other two halves, reads
/// the PIN out of it — and `VerifyPinData` reads a block that counterparty wrote under the
/// same key, verifying it against the value the generation answered.
///
/// The rows span what the derivation generalises over: both modelled
/// `KeyDerivationFunction` values, each `KeyDerivationHashAlgorithm`, the derived
/// `KeyAlgorithm` values an ISO format 4 block is ciphered under, and `SharedInformation`
/// of more than one length.
#[tokio::test]
async fn pin_data_is_generated_into_and_verified_out_of_an_ecdh_established_key() {
    let router = emulator();
    let exchange = exchange(&router, Some(DERIVE_PIN_ENCRYPTION)).await;
    let pvk = create_key(
        &router,
        "TDES_2KEY",
        USAGE_VISA_PIN_VERIFICATION,
        generate_verify(),
    )
    .await;

    // (case, key derivation function, hash, derived key algorithm, shared information)
    let rows: &[(&str, &str, &str, &str, &str)] = &[
        (
            "an AES-128 key derived by the X9.63 function under SHA-256",
            "ANSI_X963",
            "SHA_256",
            "AES_128",
            "0102030405060708",
        ),
        (
            "an AES-192 key derived by the SP 800-56A function under SHA-384",
            "NIST_SP800",
            "SHA_384",
            "AES_192",
            "A1B2",
        ),
        (
            "an AES-256 key derived by the X9.63 function under SHA-512",
            "ANSI_X963",
            "SHA_512",
            "AES_256",
            "0F1E2D3C4B5A69788796A5B4C3D2E1F0",
        ),
    ];

    for (case, kdf, hash, key_algorithm, shared_information) in rows {
        let length = match *key_algorithm {
            "AES_128" => 16,
            "AES_192" => 24,
            _ => 32,
        };
        let derived = counterparty_derived_key(
            kdf,
            hash,
            &exchange.shared_secret,
            &hex::decode(shared_information).expect("the shared information is hexadecimal"),
            length,
        );
        let wrapped = ecdh_wrapped_key(
            &exchange.root,
            &exchange.certificate,
            key_algorithm,
            kdf,
            hash,
            shared_information,
        );

        // Generated INTO the established key: the block the answer carries is the one the
        // counterparty's own derived key opens.
        let mut body = generate_pin_data_body(
            &pvk.arn,
            &exchange.key.arn,
            visa_pin(),
            "ISO_FORMAT_4",
            Some(6),
        );
        if let Value::Object(target) = &mut body {
            target.insert("EncryptionWrappedKey".to_string(), wrapped.clone());
        }
        let generated = ok_data(&router, GENERATE_PIN_DATA_URI, &body).await;
        assert_eq!(
            string(&generated, "EncryptionKeyArn"),
            exchange.key.arn,
            "case {case:?}: the answer names the key pair the exchange ran over, got {generated}"
        );
        let pin = counterparty_pin(&derived, string(&generated, "EncryptedPinBlock"));
        assert_eq!(
            pin.chars().count(),
            6,
            "case {case:?}: expected the PinDataLength the request named, got {pin:?} in \
             {generated}"
        );

        // Verified OUT of it: a block this suite writes under the same key carries the PIN
        // the generation's own verification value stands for.
        let verification_value = generated
            .get("PinData")
            .and_then(|data| data.get("VerificationValue"))
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case:?}: expected a verification value in {generated}"))
            .to_string();
        let mut body = verify_pin_data_body(
            &pvk.arn,
            &exchange.key.arn,
            json!({"VisaPin": {
                "PinVerificationKeyIndex": 1,
                "VerificationValue": verification_value,
            }}),
            "ISO_FORMAT_4",
            &counterparty_pin_block(&derived, &pin),
        );
        if let Value::Object(target) = &mut body {
            target.insert("EncryptionWrappedKey".to_string(), wrapped);
        }
        let verified = ok_data(&router, VERIFY_PIN_DATA_URI, &body).await;
        assert_eq!(
            string(&verified, "EncryptionKeyArn"),
            exchange.key.arn,
            "case {case:?}: the verification reads the block under the established key, got \
             {verified}"
        );
    }
}

/// RULE: the same `EncryptionWrappedKey` member the PIN data operations serve is refused
/// where it establishes no key: a certificate the named root did not sign, a key pair whose
/// `DeriveKeyUsage` is not the PIN encryption key, and the TR-31 wrapped form, which this
/// slice does not unwrap.
#[tokio::test]
async fn the_pin_data_operations_refuse_a_wrapped_key_that_establishes_none() {
    let router = emulator();
    let exchange = exchange(&router, Some(DERIVE_PIN_ENCRYPTION)).await;
    let for_data = key_agreement_pair(
        &router,
        json!({"DeriveKey": true}),
        Some(DERIVE_DATA_ENCRYPTION),
    )
    .await;
    let pvk = create_key(
        &router,
        "TDES_2KEY",
        USAGE_VISA_PIN_VERIFICATION,
        generate_verify(),
    )
    .await;
    // A certificate carrying the same public key under the same names, signed by an
    // authority this account does not hold: the one difference is the signature.
    let rogue = authority().issue(PARTY_SUBJECT, &party_public_key_spki());
    let trusted = ecdh_wrapped_key(
        &exchange.root,
        &exchange.certificate,
        "AES_128",
        "ANSI_X963",
        "SHA_256",
        "0A0B",
    );

    // (case, the key the request names, the wrapped key it carries, status, code, message)
    let rows: Vec<(&str, String, Value, u16, &str, String)> = vec![
        (
            "a certificate no imported root signed",
            exchange.key.arn.clone(),
            ecdh_wrapped_key(&exchange.root, &rogue, "AES_128", "ANSI_X963", "SHA_256", "0A0B"),
            400,
            "ValidationException",
            "Invalid certificate chain provided.".to_string(),
        ),
        (
            "a key pair whose derived keys protect data rather than PINs",
            for_data.arn.clone(),
            trusted.clone(),
            400,
            "ValidationException",
            format!(
                "DeriveKeyUsage of the input key {} is invalid for the operation.",
                for_data.arn
            ),
        ),
        (
            "the TR-31 wrapped form, which this slice does not unwrap",
            exchange.key.arn.clone(),
            json!({
                "WrappedKeyMaterial": {
                    "Tr31KeyBlock": "B0096P0TB00S0100KS1800604B120F9292800000A1B2C3D4",
                },
            }),
            501,
            "NotImplemented",
            String::new(),
        ),
    ];

    for (case, identifier, wrapped, status, code, message) in rows {
        // Both operations read the member the same way, so each row is asked of both.
        let mut generate = generate_pin_data_body(
            &pvk.arn,
            &identifier,
            visa_pin(),
            "ISO_FORMAT_4",
            Some(4),
        );
        if let Value::Object(target) = &mut generate {
            target.insert("EncryptionWrappedKey".to_string(), wrapped.clone());
        }
        let mut verify = verify_pin_data_body(
            &pvk.arn,
            &identifier,
            json!({"VisaPin": {"PinVerificationKeyIndex": 1, "VerificationValue": "1234"}}),
            "ISO_FORMAT_4",
            "0123456789ABCDEF0123456789ABCDEF",
        );
        if let Value::Object(target) = &mut verify {
            target.insert("EncryptionWrappedKey".to_string(), wrapped);
        }
        for (operation, uri, body) in [
            ("GeneratePinData", GENERATE_PIN_DATA_URI, generate),
            ("VerifyPinData", VERIFY_PIN_DATA_URI, verify),
        ] {
            let (answered, parsed) = data(&router, uri, &body).await;
            assert_eq!(
                (answered, error_code(&parsed).as_str()),
                (status, code),
                "case {case:?} on {operation}: expected {status} {code}, got {answered} {parsed}"
            );
            if !message.is_empty() {
                assert_eq!(
                    error_message(&parsed),
                    message,
                    "case {case:?} on {operation}: expected the refusal to state {message:?}, \
                     got {parsed}"
                );
            }
        }
    }
}
