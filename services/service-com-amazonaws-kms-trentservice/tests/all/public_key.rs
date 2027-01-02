// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for `GetPublicKey`, driven over the wire through the shared
//! [`super::harness`].
//!
//! The rule under test: for an asymmetric KMS key in a usable key state,
//! `GetPublicKey` reports the PUBLIC half of that key's own key pair as a DER-encoded
//! X.509 `SubjectPublicKeyInfo`, together with the key's ARN, its `KeySpec` (and the
//! deprecated `CustomerMasterKeySpec`, which carries the same value), its
//! `KeyUsage` and exactly the one algorithm list that usage selects; a key that has no
//! public half is refused with the modelled error for why; and the call only reports —
//! it changes nothing a later caller sees.
//!
//! Three suites assert it over TABLES rather than one call:
//!
//! 1. every asymmetric `KeySpec` the model declares, under each `KeyUsage` that spec
//!    accepts, with the published key checked against the algorithm the spec names;
//! 2. a key whose key pair the CALLER imported, where the test holds the private key
//!    and so knows byte for byte which public key must come back;
//! 3. the refusals, over every kind of key and identifier that has no public half.

use serde_json::{json, Value};

use super::harness::{
    b64, contains, create_key, create_key_in, describe, describe_in, key_spec_region, ok, ok_in,
    refused, router, text, unb64, wrap, REGION,
};

/// One row of the spec table: an asymmetric `KeySpec`, the `KeyUsage` the key is
/// created with, the algorithm list the answer must carry under that usage, the
/// `CustomerMasterKeySpec` the answer reports (the same value as `KeySpec`, which the
/// deprecated member mirrors) and the DER `OBJECT IDENTIFIER` the published key must
/// carry.
struct SpecCase {
    key_spec: &'static str,
    key_usage: &'static str,
    algorithms_member: &'static str,
    algorithms: &'static [&'static str],
    customer_master_key_spec: Option<&'static str>,
    /// The RSA modulus size in bits, for a row whose published key is an RSA key, and
    /// `None` for every other family.
    rsa_modulus_bits: Option<usize>,
    object_identifier: &'static [u8],
}

/// The three per-usage algorithm lists a `GetPublicKey` answer can carry
/// (`smithy_query(query="operation",operation="GetPublicKey")`). Exactly one of them is
/// present, and it is the one belonging to the key's own `KeyUsage`.
const ALGORITHM_MEMBERS: [&str; 3] = [
    "EncryptionAlgorithms",
    "SigningAlgorithms",
    "KeyAgreementAlgorithms",
];

// The DER encoding of the `OBJECT IDENTIFIER` that identifies each published key's
// algorithm inside its `SubjectPublicKeyInfo` (RFC 5280 §4.1.2.7). An RSA key is
// identified by `rsaEncryption` and distinguished further by its modulus size; a NIST
// or secp curve key by its own named-curve identifier, which differs per key spec; an
// Edwards25519 key by `id-Ed25519` (RFC 8410 §3); an SM2 key by the `sm2p256v1` curve
// identifier of GM/T 0003-2012.

/// `rsaEncryption`, 1.2.840.113549.1.1.1.
const OID_RSA_ENCRYPTION: &[u8] = &[0x06, 0x09, 0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x01, 0x01];
/// `prime256v1` (secp256r1), 1.2.840.10045.3.1.7.
const OID_PRIME256V1: &[u8] = &[0x06, 0x08, 0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x03, 0x01, 0x07];
/// `secp384r1`, 1.3.132.0.34.
const OID_SECP384R1: &[u8] = &[0x06, 0x05, 0x2B, 0x81, 0x04, 0x00, 0x22];
/// `secp521r1`, 1.3.132.0.35.
const OID_SECP521R1: &[u8] = &[0x06, 0x05, 0x2B, 0x81, 0x04, 0x00, 0x23];
/// `secp256k1`, 1.3.132.0.10.
const OID_SECP256K1: &[u8] = &[0x06, 0x05, 0x2B, 0x81, 0x04, 0x00, 0x0A];
/// `id-Ed25519`, 1.3.101.112.
const OID_ED25519: &[u8] = &[0x06, 0x03, 0x2B, 0x65, 0x70];
/// `sm2p256v1`, 1.2.156.10197.1.301.
const OID_SM2: &[u8] = &[0x06, 0x08, 0x2A, 0x81, 0x1C, 0xCF, 0x55, 0x01, 0x82, 0x2D];

/// Every `KeySpec` of `smithy_query(query="shape",shape="KeySpec")` whose material is a
/// key pair — RSA at each modulus size, every NIST curve, secp256k1, Edwards25519 and
/// SM2 — under each `KeyUsage`
/// `smithy_query(query="doc",shape="CreateKeyRequest",member="KeyUsage")` says that spec
/// accepts, with the algorithms the "Key spec reference" gives for the pair. The
/// `CustomerMasterKeySpec` column is the value `KeySpec` carries: "the KeySpec and
/// CustomerMasterKeySpec fields have the same value"
/// (`smithy_query(query="shape",shape="GetPublicKeyResponse")`), so the deprecated member
/// mirrors it for every spec.
///
/// The ML-DSA specs are not here but in [`ml_dsa_keys_publish_their_verification_key`]:
/// their rows differ in what the published key IS — the raw verification key of a FIPS 204
/// parameter set rather than a key of an elliptic curve or an RSA modulus — so they are
/// asserted through that parameter set's own implementation.
const SPEC_CASES: &[SpecCase] = &[
    SpecCase {
        key_spec: "RSA_2048",
        key_usage: "ENCRYPT_DECRYPT",
        algorithms_member: "EncryptionAlgorithms",
        algorithms: &["RSAES_OAEP_SHA_1", "RSAES_OAEP_SHA_256"],
        customer_master_key_spec: Some("RSA_2048"),
        rsa_modulus_bits: Some(2048),
        object_identifier: OID_RSA_ENCRYPTION,
    },
    SpecCase {
        key_spec: "RSA_2048",
        key_usage: "SIGN_VERIFY",
        algorithms_member: "SigningAlgorithms",
        algorithms: &[
            "RSASSA_PKCS1_V1_5_SHA_256",
            "RSASSA_PKCS1_V1_5_SHA_384",
            "RSASSA_PKCS1_V1_5_SHA_512",
            "RSASSA_PSS_SHA_256",
            "RSASSA_PSS_SHA_384",
            "RSASSA_PSS_SHA_512",
        ],
        customer_master_key_spec: Some("RSA_2048"),
        rsa_modulus_bits: Some(2048),
        object_identifier: OID_RSA_ENCRYPTION,
    },
    SpecCase {
        key_spec: "RSA_3072",
        key_usage: "SIGN_VERIFY",
        algorithms_member: "SigningAlgorithms",
        algorithms: &[
            "RSASSA_PKCS1_V1_5_SHA_256",
            "RSASSA_PKCS1_V1_5_SHA_384",
            "RSASSA_PKCS1_V1_5_SHA_512",
            "RSASSA_PSS_SHA_256",
            "RSASSA_PSS_SHA_384",
            "RSASSA_PSS_SHA_512",
        ],
        customer_master_key_spec: Some("RSA_3072"),
        rsa_modulus_bits: Some(3072),
        object_identifier: OID_RSA_ENCRYPTION,
    },
    SpecCase {
        key_spec: "RSA_4096",
        key_usage: "ENCRYPT_DECRYPT",
        algorithms_member: "EncryptionAlgorithms",
        algorithms: &["RSAES_OAEP_SHA_1", "RSAES_OAEP_SHA_256"],
        customer_master_key_spec: Some("RSA_4096"),
        rsa_modulus_bits: Some(4096),
        object_identifier: OID_RSA_ENCRYPTION,
    },
    SpecCase {
        key_spec: "ECC_NIST_P256",
        key_usage: "SIGN_VERIFY",
        algorithms_member: "SigningAlgorithms",
        algorithms: &["ECDSA_SHA_256"],
        customer_master_key_spec: Some("ECC_NIST_P256"),
        rsa_modulus_bits: None,
        object_identifier: OID_PRIME256V1,
    },
    SpecCase {
        key_spec: "ECC_NIST_P256",
        key_usage: "KEY_AGREEMENT",
        algorithms_member: "KeyAgreementAlgorithms",
        algorithms: &["ECDH"],
        customer_master_key_spec: Some("ECC_NIST_P256"),
        rsa_modulus_bits: None,
        object_identifier: OID_PRIME256V1,
    },
    SpecCase {
        key_spec: "ECC_NIST_P384",
        key_usage: "KEY_AGREEMENT",
        algorithms_member: "KeyAgreementAlgorithms",
        algorithms: &["ECDH"],
        customer_master_key_spec: Some("ECC_NIST_P384"),
        rsa_modulus_bits: None,
        object_identifier: OID_SECP384R1,
    },
    SpecCase {
        key_spec: "ECC_NIST_P521",
        key_usage: "SIGN_VERIFY",
        algorithms_member: "SigningAlgorithms",
        algorithms: &["ECDSA_SHA_512"],
        customer_master_key_spec: Some("ECC_NIST_P521"),
        rsa_modulus_bits: None,
        object_identifier: OID_SECP521R1,
    },
    SpecCase {
        key_spec: "ECC_SECG_P256K1",
        key_usage: "SIGN_VERIFY",
        algorithms_member: "SigningAlgorithms",
        algorithms: &["ECDSA_SHA_256"],
        customer_master_key_spec: Some("ECC_SECG_P256K1"),
        rsa_modulus_bits: None,
        object_identifier: OID_SECP256K1,
    },
    SpecCase {
        key_spec: "ECC_NIST_EDWARDS25519",
        key_usage: "SIGN_VERIFY",
        algorithms_member: "SigningAlgorithms",
        algorithms: &["ED25519_PH_SHA_512", "ED25519_SHA_512"],
        // "The KeySpec and CustomerMasterKeySpec fields have the same value", whatever
        // the spec is — the deprecated member carries this one too.
        customer_master_key_spec: Some("ECC_NIST_EDWARDS25519"),
        rsa_modulus_bits: None,
        object_identifier: OID_ED25519,
    },
    SpecCase {
        key_spec: "SM2",
        key_usage: "ENCRYPT_DECRYPT",
        algorithms_member: "EncryptionAlgorithms",
        algorithms: &["SM2PKE"],
        customer_master_key_spec: Some("SM2"),
        rsa_modulus_bits: None,
        object_identifier: OID_SM2,
    },
    SpecCase {
        key_spec: "SM2",
        key_usage: "KEY_AGREEMENT",
        algorithms_member: "KeyAgreementAlgorithms",
        algorithms: &["ECDH"],
        customer_master_key_spec: Some("SM2"),
        rsa_modulus_bits: None,
        object_identifier: OID_SM2,
    },
];

/// The largest `PublicKey` the model accepts: `PublicKeyType` is `@length(1..8192)`
/// (`smithy_query(query="shape",shape="PublicKeyType")`).
const MAX_PUBLIC_KEY_LEN: usize = 8192;

/// The DER tag of a `SEQUENCE`, which is what a `SubjectPublicKeyInfo` is.
const DER_SEQUENCE: u8 = 0x30;

/// `GetPublicKey` for an identifier, requiring success, through the endpoint of `region`
/// — which is a Region that offers the key's spec (`key_spec_region`).
async fn public_key_of(
    router: &smithy_server_runtime::MultiServiceRouter,
    region: &str,
    identifier: &str,
) -> Value {
    ok_in(router, region, "GetPublicKey", &json!({"KeyId": identifier})).await
}

/// Assert the answer's own description of the key matches `case`'s row, and that
/// exactly the one algorithm list that key's usage selects is present.
fn assert_describes_the_key(case: &str, row: &SpecCase, key_arn: &str, answer: &Value) {
    assert_eq!(
        answer["KeyId"].as_str().unwrap_or_default(),
        key_arn,
        "case {case}: expected the key ARN {key_arn}, got {answer}"
    );
    assert_eq!(
        answer["KeySpec"].as_str().unwrap_or_default(),
        row.key_spec,
        "case {case}: expected KeySpec {}, got {answer}",
        row.key_spec
    );
    assert_eq!(
        answer["CustomerMasterKeySpec"].as_str(),
        row.customer_master_key_spec,
        "case {case}: expected CustomerMasterKeySpec {:?}, got {answer}",
        row.customer_master_key_spec
    );
    assert_eq!(
        answer["KeyUsage"].as_str().unwrap_or_default(),
        row.key_usage,
        "case {case}: expected KeyUsage {}, got {answer}",
        row.key_usage
    );
    let reported: Vec<String> = answer[row.algorithms_member]
        .as_array()
        .unwrap_or_else(|| panic!("case {case}: expected {} in {answer}", row.algorithms_member))
        .iter()
        .map(|value| value.as_str().unwrap_or_default().to_string())
        .collect();
    assert_eq!(
        reported, row.algorithms,
        "case {case}: expected {} {:?}, got {reported:?}",
        row.algorithms_member, row.algorithms
    );
    for member in ALGORITHM_MEMBERS {
        if member == row.algorithms_member {
            continue;
        }
        assert!(
            answer[member].is_null(),
            "case {case}: {member} belongs to another KeyUsage and must be absent, got {answer}"
        );
    }
}

/// Assert `public_key` is a `SubjectPublicKeyInfo` of the key pair `row` names.
fn assert_is_public_key_of(case: &str, row: &SpecCase, public_key: &[u8]) {
    assert!(
        (1..=MAX_PUBLIC_KEY_LEN).contains(&public_key.len()),
        "case {case}: expected a PublicKey within the modelled 1..{MAX_PUBLIC_KEY_LEN} \
         bytes, got {}",
        public_key.len()
    );
    assert_eq!(
        public_key.first().copied(),
        Some(DER_SEQUENCE),
        "case {case}: expected a DER SEQUENCE, got a first byte of {:?}",
        public_key.first()
    );
    assert!(
        contains(public_key, row.object_identifier),
        "case {case}: expected the published key to carry the object identifier \
         {:02X?}, got {:02X?}",
        row.object_identifier,
        public_key
    );
    if let Some(modulus_bits) = row.rsa_modulus_bits {
        let parsed = aws_lc_rs::rsa::PublicEncryptingKey::from_der(public_key)
            .unwrap_or_else(|error| panic!("case {case}: the published key is an RSA key: {error}"));
        assert_eq!(
            parsed.key_size_bits(),
            modulus_bits,
            "case {case}: expected a {modulus_bits}-bit modulus, got {}",
            parsed.key_size_bits()
        );
    }
}

/// Rule: every asymmetric KMS key publishes the public half of its own key pair, with
/// the spec, usage and algorithms that key carries.
#[tokio::test]
async fn get_public_key_publishes_the_public_half_of_every_asymmetric_key_spec() {
    let router = router();

    for row in SPEC_CASES {
        let case = format!("{} {}", row.key_spec, row.key_usage);
        let case = case.as_str();
        // Each spec is minted where it is offered (`key_spec_region`): WHICH public half a
        // key publishes is about its spec, not about the endpoint.
        let region = key_spec_region(row.key_spec);
        let metadata = create_key_in(
            &router,
            region,
            &json!({"KeySpec": row.key_spec, "KeyUsage": row.key_usage}),
        )
        .await;
        let key_id = text(case, &metadata, "KeyId");
        let key_arn = text(case, &metadata, "Arn");

        let answer = public_key_of(&router, region, &key_id).await;
        assert_describes_the_key(case, row, &key_arn, &answer);
        let public_key = unb64(case, &answer, "PublicKey");
        assert_is_public_key_of(case, row, &public_key);

        // The algorithm lists are the key's own, so the reader of the key metadata
        // reports the same ones.
        let described = describe_in(&router, region, &key_id).await;
        assert_eq!(
            described[row.algorithms_member], answer[row.algorithms_member],
            "case {case}: DescribeKey and GetPublicKey must report one list, got {described} \
             and {answer}"
        );

        // Reading the public half is a report: every identifier of the key answers the
        // same bytes, however often it is asked.
        for identifier in [key_id.as_str(), key_arn.as_str()] {
            let again = public_key_of(&router, region, identifier).await;
            assert_eq!(
                unb64(case, &again, "PublicKey"),
                public_key,
                "case {case}: the public key of {identifier} must not change between reads"
            );
        }

        // The key pair belongs to the KEY: another key of the same spec has another
        // one, so nothing here is a constant published for every caller.
        let other = create_key_in(
            &router,
            region,
            &json!({"KeySpec": row.key_spec, "KeyUsage": row.key_usage}),
        )
        .await;
        let other_key_id = text(case, &other, "KeyId");
        let other_public_key = unb64(
            case,
            &public_key_of(&router, region, &other_key_id).await,
            "PublicKey",
        );
        assert_ne!(
            other_public_key, public_key,
            "case {case}: two keys of one spec must not share a key pair"
        );
    }
}

/// The wrapping this suite imports asymmetric key material under: the only one a
/// private key is long enough to need — "supported for wrapping RSA and ECC key
/// material" (`smithy_query(query="doc",shape="GetParametersForImportRequest",member="WrappingAlgorithm")`).
const WRAPPING_ALGORITHM: &str = "RSA_AES_KEY_WRAP_SHA_256";

/// A freshly generated key pair of the key pair `key_spec` names: the private half as
/// PKCS#8 DER, which is what a caller importing asymmetric key material wraps, and the
/// public half as X.509 `SubjectPublicKeyInfo` DER, which is what `GetPublicKey` must
/// then answer. Both come from the library that implements the algorithm, taken from the
/// generated pair itself, so the expectation is computed here rather than restated from
/// the service.
fn key_pair_of(case: &str, key_spec: &str) -> (Vec<u8>, Vec<u8>) {
    use aws_lc_rs::encoding::{AsDer, Pkcs8V1Der, PublicKeyX509Der};
    use aws_lc_rs::signature::{
        EcdsaKeyPair, Ed25519KeyPair, KeyPair as _, ECDSA_P384_SHA384_ASN1_SIGNING,
    };
    use sm2::pkcs8::{EncodePrivateKey, EncodePublicKey};

    match key_spec {
        "RSA_2048" => {
            let private = aws_lc_rs::rsa::PrivateDecryptingKey::generate(
                aws_lc_rs::rsa::KeySize::Rsa2048,
            )
            .unwrap_or_else(|error| panic!("case {case}: an RSA key pair generates: {error}"));
            let public = private.public_key();
            let private_der: Pkcs8V1Der<'static> = AsDer::as_der(&private)
                .unwrap_or_else(|error| panic!("case {case}: the private key encodes: {error}"));
            let public_der: PublicKeyX509Der<'static> = AsDer::as_der(&public)
                .unwrap_or_else(|error| panic!("case {case}: the public key encodes: {error}"));
            (
                private_der.as_ref().to_vec(),
                public_der.as_ref().to_vec(),
            )
        }
        "ECC_NIST_P384" => {
            let pair = EcdsaKeyPair::generate(&ECDSA_P384_SHA384_ASN1_SIGNING)
                .unwrap_or_else(|error| panic!("case {case}: an EC key pair generates: {error}"));
            let public_der: PublicKeyX509Der<'static> = AsDer::as_der(pair.public_key())
                .unwrap_or_else(|error| panic!("case {case}: the public key encodes: {error}"));
            (
                pair.to_pkcs8v1()
                    .unwrap_or_else(|error| {
                        panic!("case {case}: the private key encodes: {error}")
                    })
                    .as_ref()
                    .to_vec(),
                public_der.as_ref().to_vec(),
            )
        }
        "ECC_NIST_EDWARDS25519" => {
            let pair = Ed25519KeyPair::generate().unwrap_or_else(|error| {
                panic!("case {case}: an Ed25519 key pair generates: {error}")
            });
            let public_der: PublicKeyX509Der<'static> = AsDer::as_der(pair.public_key())
                .unwrap_or_else(|error| panic!("case {case}: the public key encodes: {error}"));
            (
                pair.to_pkcs8v1()
                    .unwrap_or_else(|error| {
                        panic!("case {case}: the private key encodes: {error}")
                    })
                    .as_ref()
                    .to_vec(),
                public_der.as_ref().to_vec(),
            )
        }
        "SM2" => {
            let scalar = service_com_amazonaws_kms_trentservice::state::random_bytes(32)
                .unwrap_or_else(|| panic!("case {case}: the platform produces entropy"));
            let secret = sm2::SecretKey::from_slice(&scalar)
                .unwrap_or_else(|error| panic!("case {case}: the scalar is an SM2 key: {error}"));
            (
                secret
                    .to_pkcs8_der()
                    .unwrap_or_else(|error| {
                        panic!("case {case}: the private key encodes: {error}")
                    })
                    .as_bytes()
                    .to_vec(),
                secret
                    .public_key()
                    .to_public_key_der()
                    .unwrap_or_else(|error| {
                        panic!("case {case}: the public key encodes: {error}")
                    })
                    .as_ref()
                    .to_vec(),
            )
        }
        other => panic!("case {case}: {other} is not a key spec this test generates"),
    }
}

/// Import `private_key` into the KMS key `key_id`, the documented way: wrapped under the
/// public wrapping key the import parameters hand out, through the endpoint of `region`.
async fn import_private_key(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    region: &str,
    key_id: &str,
    private_key: &[u8],
) {
    let parameters = ok_in(
        router,
        region,
        "GetParametersForImport",
        &json!({
            "KeyId": key_id,
            "WrappingAlgorithm": WRAPPING_ALGORITHM,
            "WrappingKeySpec": "RSA_2048",
        }),
    )
    .await;
    let wrapping_key = unb64(case, &parameters, "PublicKey");
    let import_token = text(case, &parameters, "ImportToken");
    let wrapped = wrap(case, &wrapping_key, WRAPPING_ALGORITHM, private_key);
    ok_in(
        router,
        region,
        "ImportKeyMaterial",
        &json!({
            "KeyId": key_id,
            "ImportToken": import_token,
            "EncryptedKeyMaterial": b64(&wrapped),
            "ExpirationModel": "KEY_MATERIAL_DOES_NOT_EXPIRE",
        }),
    )
    .await;
}

/// Rule, continued: the published half is the public half of the key's OWN private key.
/// For a key whose material the caller imported, the test holds that private key, so it
/// knows byte for byte which public key must come back.
#[tokio::test]
async fn an_imported_key_pair_publishes_its_own_public_half() {
    let router = router();

    // Rows: one key spec per asymmetric family — RSA, a NIST curve, Edwards25519 and
    // SM2 — each under a usage its spec accepts.
    let rows = [
        ("RSA_2048", "SIGN_VERIFY"),
        ("ECC_NIST_P384", "KEY_AGREEMENT"),
        ("ECC_NIST_EDWARDS25519", "SIGN_VERIFY"),
        ("SM2", "ENCRYPT_DECRYPT"),
    ];
    for (key_spec, key_usage) in rows {
        let case = key_spec;
        // Each spec is minted where it is offered (`key_spec_region`), and every call about
        // the key goes to that same endpoint.
        let region = key_spec_region(key_spec);
        let metadata = create_key_in(
            &router,
            region,
            &json!({"Origin": "EXTERNAL", "KeySpec": key_spec, "KeyUsage": key_usage}),
        )
        .await;
        let key_id = text(case, &metadata, "KeyId");
        let key_arn = text(case, &metadata, "Arn");

        // Before the material is imported the key has no key pair at all, so there is
        // no public half to report.
        let (status, code, _message) =
            refused(&router, region, "GetPublicKey", &json!({"KeyId": key_id})).await;
        assert_eq!(
            (status, code.as_str()),
            (400, "KMSInvalidStateException"),
            "case {case}: a key still awaiting its material has no public key, got \
             {status} {code}"
        );

        let (private_key, expected_public_key) = key_pair_of(case, key_spec);
        import_private_key(&router, case, region, &key_id, &private_key).await;

        let answer = public_key_of(&router, region, &key_arn).await;
        assert_eq!(
            unb64(case, &answer, "PublicKey"),
            expected_public_key,
            "case {case}: expected the public half of the imported private key, got {answer}"
        );
        assert_eq!(
            answer["KeyId"].as_str().unwrap_or_default(),
            key_arn,
            "case {case}: expected the key ARN, got {answer}"
        );
        assert_eq!(
            answer["KeySpec"].as_str().unwrap_or_default(),
            key_spec,
            "case {case}: expected KeySpec {key_spec}, got {answer}"
        );
        assert_eq!(
            answer["KeyUsage"].as_str().unwrap_or_default(),
            key_usage,
            "case {case}: expected KeyUsage {key_usage}, got {answer}"
        );
    }
}

/// Rule, continued: a key with no public half is refused with the modelled error for
/// why, and nothing about the key changes.
#[tokio::test]
async fn get_public_key_refuses_every_key_that_has_no_public_half() {
    let router = router();

    let symmetric = create_key(&router, &json!({"Description": "symmetric"})).await;
    let hmac = create_key(
        &router,
        &json!({"KeySpec": "HMAC_256", "KeyUsage": "GENERATE_VERIFY_MAC"}),
    )
    .await;
    // A key in another account's namespace: the row below names it through an ARN whose
    // account segment names no account, which is refused before anything about the key
    // is read.
    let foreign = create_key(
        &router,
        &json!({"KeySpec": "ECC_NIST_P256", "KeyUsage": "SIGN_VERIFY"}),
    )
    .await;
    let foreign_key_id = text("foreign", &foreign, "KeyId");
    let pending_deletion = create_key(
        &router,
        &json!({"KeySpec": "RSA_2048", "KeyUsage": "SIGN_VERIFY"}),
    )
    .await;
    let pending_deletion_key_id = text("pending deletion", &pending_deletion, "KeyId");
    ok(
        &router,
        "ScheduleKeyDeletion",
        &json!({"KeyId": pending_deletion_key_id, "PendingWindowInDays": 7}),
    )
    .await;

    // Rows: the identifier the request names and the refusal it must answer. They span
    // what has no public half — every family of key material, every key state in which
    // the key holds no readable key material — and the two kinds of identifier that name
    // no key at all. A DISABLED asymmetric key is not among them: it holds its key pair
    // and goes on publishing the public half, which `super::public_key_key_state`
    // asserts over every key state.
    let rows: Vec<(&str, String, &str)> = vec![
        (
            "a symmetric encryption key",
            text("symmetric", &symmetric, "KeyId"),
            "UnsupportedOperationException",
        ),
        (
            "an HMAC key",
            text("hmac", &hmac, "KeyId"),
            "InvalidKeyUsageException",
        ),
        (
            "an asymmetric key pending deletion",
            pending_deletion_key_id.clone(),
            "KMSInvalidStateException",
        ),
        (
            "a key id nothing is bound to",
            "1234abcd-12ab-34cd-56ef-1234567890ab".to_string(),
            "NotFoundException",
        ),
        (
            "an alias nothing is bound to",
            "alias/nothing-here".to_string(),
            "NotFoundException",
        ),
        (
            // An ARN of another service names no key of this endpoint, so it resolves
            // to nothing rather than being read as a KMS ARN with a bad body.
            "an ARN of another service",
            "arn:aws:s3:::my-bucket".to_string(),
            "NotFoundException",
        ),
        (
            "an ARN of this service that is no key or alias ARN",
            format!("arn:aws:kms:{REGION}:{}:thing/mine", engine::emulator_account_id()),
            "InvalidArnException",
        ),
        (
            "a key ARN whose account segment names no account",
            format!("arn:aws:kms:{REGION}:not-an-account:key/{foreign_key_id}"),
            "AccessDeniedException",
        ),
    ];
    for (case, identifier, expected_code) in rows {
        let (status, code, _message) = refused(
            &router,
            REGION,
            "GetPublicKey",
            &json!({"KeyId": identifier}),
        )
        .await;
        assert_eq!(
            (status, code.as_str()),
            (400, expected_code),
            "case {case}: expected HTTP 400 {expected_code}, got {status} {code}"
        );
    }

    // A read that succeeds is still only a report: `GetPublicKey` is not one of the
    // operations a key's last-usage record tracks, so the record stays empty.
    let signing = create_key(
        &router,
        &json!({"KeySpec": "ECC_NIST_P521", "KeyUsage": "SIGN_VERIFY"}),
    )
    .await;
    let signing_key_id = text("last usage", &signing, "KeyId");
    public_key_of(&router, REGION, &signing_key_id).await;
    let last_usage = ok(
        &router,
        "GetKeyLastUsage",
        &json!({"KeyId": signing_key_id}),
    )
    .await;
    assert_eq!(
        last_usage["KeyLastUsage"],
        json!({}),
        "case last usage: downloading the public key is not a tracked use of the key, got \
         {last_usage}"
    );
    // And the key itself is untouched by the read.
    let described = describe(&router, &signing_key_id).await;
    assert_eq!(
        described["KeyState"].as_str().unwrap_or_default(),
        "Enabled",
        "case last usage: reading the public key must leave the key state where it was, \
         got {described}"
    );
}

/// Rule, continued: an ML-DSA KMS key publishes the VERIFICATION key of the key pair it
/// holds, in the same X.509 `SubjectPublicKeyInfo` every other public key of this service
/// is downloaded in — the algorithm named by the identifier registered for that parameter
/// set, and the key itself the raw verification key FIPS 204 encodes.
///
/// A row per `ML_DSA_*` `KeySpec` (`smithy_query(query="shape",shape="KeySpec")`), which is
/// what the rule generalises over: the parameter set decides the identifier and the size of
/// the key and nothing else about the surface changes with it. That the published bytes ARE
/// a verification key of that set is checked through the implementation of the set — the
/// key is decoded and encoded again and must come back byte for byte — rather than against
/// a key written here.
#[tokio::test]
async fn ml_dsa_keys_publish_their_verification_key() {
    let router = router();

    // (KeySpec, the DER object identifier the structure names, the round trip of that
    // parameter set). The identifiers are the NIST Computer Security Objects Register's
    // `id-ml-dsa-44`, `-65` and `-87`, under the `2.16.840.1.101.3.4.3` arc.
    let rows: [MlDsaRow; 3] = [
        ("ML_DSA_44", OID_ML_DSA_44, ml_dsa_round_trip::<ml_dsa::MlDsa44>),
        ("ML_DSA_65", OID_ML_DSA_65, ml_dsa_round_trip::<ml_dsa::MlDsa65>),
        ("ML_DSA_87", OID_ML_DSA_87, ml_dsa_round_trip::<ml_dsa::MlDsa87>),
    ];

    for (key_spec, object_identifier, round_trip) in rows {
        let case = key_spec;
        let metadata = create_key(
            &router,
            &json!({"KeySpec": key_spec, "KeyUsage": "SIGN_VERIFY"}),
        )
        .await;
        let key_id = text(case, &metadata, "KeyId");
        let key_arn = text(case, &metadata, "Arn");

        let answer = public_key_of(&router, REGION, &key_id).await;
        assert_eq!(
            (
                answer["KeyId"].as_str().unwrap_or_default(),
                answer["KeySpec"].as_str().unwrap_or_default(),
                answer["CustomerMasterKeySpec"].as_str().unwrap_or_default(),
                answer["KeyUsage"].as_str().unwrap_or_default(),
            ),
            (key_arn.as_str(), key_spec, key_spec, "SIGN_VERIFY"),
            "case {case}: expected the key's own ARN, spec and usage, got {answer}"
        );
        assert_eq!(
            answer["SigningAlgorithms"],
            json!(["ML_DSA_SHAKE_256"]),
            "case {case}: expected the one ML-DSA signing algorithm, got {answer}"
        );

        let public_key = unb64(case, &answer, "PublicKey");
        assert!(
            (1..=MAX_PUBLIC_KEY_LEN).contains(&public_key.len()),
            "case {case}: expected a PublicKey within the modelled 1..{MAX_PUBLIC_KEY_LEN} \
             bytes, got {}",
            public_key.len()
        );
        assert!(
            contains(&public_key, object_identifier),
            "case {case}: expected the published key to carry the object identifier \
             {object_identifier:02X?}, got {public_key:02X?}"
        );

        // The structure's key is the raw verification key of this parameter set: its own
        // implementation decodes it and encodes it again to exactly these bytes.
        let raw = {
            use spki::der::Decode as _;
            let info = spki::SubjectPublicKeyInfoRef::from_der(&public_key).unwrap_or_else(
                |error| panic!("case {case}: not a SubjectPublicKeyInfo: {error}"),
            );
            info.subject_public_key.raw_bytes().to_vec()
        };
        assert_eq!(
            round_trip(case, &raw),
            raw,
            "case {case}: the published key must be a verification key of this parameter \
             set, got {} bytes",
            raw.len()
        );

        // Reading it is a report: the same bytes come back however the key is named and
        // however often it is asked.
        for identifier in [key_id.as_str(), key_arn.as_str()] {
            let again = public_key_of(&router, REGION, identifier).await;
            assert_eq!(
                unb64(case, &again, "PublicKey"),
                public_key,
                "case {case}: the public key of {identifier} must not change between reads"
            );
        }

        // The key pair belongs to the KEY: another key of the same spec has another one.
        let other = create_key(
            &router,
            &json!({"KeySpec": key_spec, "KeyUsage": "SIGN_VERIFY"}),
        )
        .await;
        let other_key_id = text(case, &other, "KeyId");
        let other_public_key =
            unb64(
                case,
                &public_key_of(&router, REGION, &other_key_id).await,
                "PublicKey",
            );
        assert_ne!(
            other_public_key, public_key,
            "case {case}: two keys of one spec must not share a key pair"
        );
    }
}

/// One row of the ML-DSA table: the `KeySpec`, the DER object identifier the published
/// structure names, and the round trip of that parameter set ([`ml_dsa_round_trip`]).
type MlDsaRow = (&'static str, &'static [u8], fn(&str, &[u8]) -> Vec<u8>);

/// `id-ml-dsa-44`, 2.16.840.1.101.3.4.3.17.
const OID_ML_DSA_44: &[u8] = &[0x06, 0x09, 0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x03, 0x11];
/// `id-ml-dsa-65`, 2.16.840.1.101.3.4.3.18.
const OID_ML_DSA_65: &[u8] = &[0x06, 0x09, 0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x03, 0x12];
/// `id-ml-dsa-87`, 2.16.840.1.101.3.4.3.19.
const OID_ML_DSA_87: &[u8] = &[0x06, 0x09, 0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x03, 0x13];

/// `raw` decoded as a verification key of the parameter set `P` and encoded again, which
/// answers exactly `raw` only for a verification key of that set.
fn ml_dsa_round_trip<P: ml_dsa::MlDsaParams>(case: &str, raw: &[u8]) -> Vec<u8> {
    let encoded = ml_dsa::EncodedVerifyingKey::<P>::try_from(raw).unwrap_or_else(|_| {
        panic!(
            "case {case}: expected a verification key of this parameter set, got {} bytes",
            raw.len()
        )
    });
    ml_dsa::VerifyingKey::<P>::decode(&encoded).encode().to_vec()
}
