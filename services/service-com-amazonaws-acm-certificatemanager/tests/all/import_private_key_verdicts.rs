// SPDX-License-Identifier: CC0-1.0

//! What ACM answers for the `PrivateKey` an `ImportCertificate` carries, over `POST /`
//! with `X-Amz-Target: CertificateManager.ImportCertificate` (awsJson1_1).
//!
//! RULE under test: the PEM that member carried is judged as a private key on its own
//! body, before the certificate's key material is read, and each verdict has its own
//! sentence under HTTP 400 `ValidationException` — a body that is not a private key at all
//! (text framing no PEM message, a PEM of another type, content that does not decode as a
//! key, and the encrypted key the operation's guidelines exclude) is refused as a PEM that
//! was not a private key, while a body that IS a private key of a family ACM reports no
//! certificate's key under is refused as a private key of an invalid type. A key that is a
//! supported type but another pair's is a different verdict again, about whether the key
//! matches the certificate.
//!
//! Every call goes through [`MultiServiceRouter::dispatch`], the path the emulator serves
//! real traffic on, and every refusal is read back against the store, so a refusal that
//! quietly stored a certificate cannot pass.

use serde_json::{json, Value};

use crate::certificate_import::{blob, generate, import, import_body, Blueprint, Generated};
use crate::certificate_lifecycle::{call, error_code, error_message, list_all_arns, router};

/// The sentence for a `PrivateKey` body that is not a private key at all.
const NOT_A_PRIVATE_KEY: &str = "Passed PEM was not a private key.";

/// The sentence for a `PrivateKey` body that IS a private key, of a family ACM reports no
/// certificate's key under.
const NOT_A_VALID_PRIVATE_KEY_TYPE: &str = "Passed PEM was not a private key of a valid type.";

/// The sentence for a readable private key of a supported family that belongs to another
/// key pair.
const KEY_MISMATCH: &str = "Key provided does not match the certificate.";

/// The `ImportCertificate` body carrying `certificate` as the leaf and `private_key` as
/// the key.
fn material(certificate: &str, private_key: &str) -> Value {
    json!({ "Certificate": blob(certificate), "PrivateKey": blob(private_key) })
}

/// The same key framed as an ENCRYPTED private key (RFC 7468 section 11), which is a PEM
/// message of a type that frames enciphered bytes rather than a key.
fn encrypted(generated: &Generated) -> String {
    format!(
        "-----BEGIN ENCRYPTED PRIVATE KEY-----\n{}\n-----END ENCRYPTED PRIVATE KEY-----\n",
        aws_smithy_types::base64::encode(generated.private_key.as_bytes())
    )
}

/// RULE: each verdict about the `PrivateKey` body has its own sentence, and nothing is
/// stored for a refused import.
#[tokio::test]
async fn the_private_key_pem_is_judged_on_its_own_body() {
    // A certificate whose key ACM does report a certificate under, so every row's verdict
    // is about the KEY the request carried beside it.
    let leaf = generate(&Blueprint {
        common_name: Some("key-verdicts.example.com"),
        ..Blueprint::default()
    });
    // A certificate and key of a family ACM reports no certificate under, imported
    // together: the KEY is read first, so the verdict is the one about the key's type.
    let ed25519 = generate(&Blueprint {
        common_name: Some("ed25519.key-verdicts.example.com"),
        algorithm: &rcgen::PKCS_ED25519,
        ..Blueprint::default()
    });
    // A readable private key of a supported family, belonging to another pair.
    let other_pair =
        rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).expect("a P-256 key pair");

    // Rows differ along the FORM the body takes and which verdict it earns.
    let rows: &[(&str, Value, &str)] = &[
        (
            "a body framing no PEM message at all",
            material(&leaf.certificate, "this is not a key"),
            NOT_A_PRIVATE_KEY,
        ),
        (
            "a PEM message of another type",
            material(&leaf.certificate, &leaf.certificate),
            NOT_A_PRIVATE_KEY,
        ),
        (
            "a PRIVATE KEY block whose content does not decode as a key",
            material(
                &leaf.certificate,
                "-----BEGIN PRIVATE KEY-----\nZm9v\n-----END PRIVATE KEY-----\n",
            ),
            NOT_A_PRIVATE_KEY,
        ),
        (
            "the key framed as an encrypted private key",
            material(&leaf.certificate, &encrypted(&leaf)),
            NOT_A_PRIVATE_KEY,
        ),
        (
            "an Ed25519 key, with the Ed25519 certificate it belongs to",
            import_body(&ed25519),
            NOT_A_VALID_PRIVATE_KEY_TYPE,
        ),
        (
            "an Ed25519 key beside a certificate whose key ACM does report",
            material(&leaf.certificate, &ed25519.private_key),
            NOT_A_VALID_PRIVATE_KEY_TYPE,
        ),
        (
            "a readable key of a supported family, from another pair",
            material(&leaf.certificate, &other_pair.serialize_pem()),
            KEY_MISMATCH,
        ),
    ];

    for (case, body, expected) in rows {
        let router = router();
        let (status, response) = call(&router, "ImportCertificate", body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the import to be refused, got {status} {response}"
        );
        assert_eq!(
            error_code(&response),
            "ValidationException",
            "case {case:?}: expected ValidationException, got {response}"
        );
        assert_eq!(
            &error_message(&response),
            expected,
            "case {case:?}: expected the sentence for that verdict, got {response}"
        );
        let stored = list_all_arns(&router, &json!({})).await;
        assert!(
            stored.is_empty(),
            "case {case:?}: a refused import stores no certificate, got {stored:?}"
        );
    }

    // The control: the same leaf with the key it really does belong to is imported, so no
    // row above passes because imports are refused in general.
    let router = router();
    let arn = import(&router, "the matching key", &import_body(&leaf)).await;
    let (status, response) = call(
        &router,
        "DescribeCertificate",
        &json!({ "CertificateArn": arn }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the imported certificate must be readable back, got {status} {response}"
    );
    assert_eq!(
        response["Certificate"]["DomainName"].as_str(),
        Some("key-verdicts.example.com"),
        "the stored certificate must be the one imported, got {response}"
    );
}
