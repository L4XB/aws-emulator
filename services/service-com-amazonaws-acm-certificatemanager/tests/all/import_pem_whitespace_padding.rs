// SPDX-License-Identifier: CC0-1.0

//! How `ImportCertificate` reads the PEM bodies a request carries when they arrive
//! PADDED, over the wire (`POST /`, `X-Amz-Target: CertificateManager.ImportCertificate`,
//! awsJson1_1).
//!
//! RULE: a PEM message is its armor and the base64 between it (RFC 7468 section 2), so the
//! whitespace surrounding that armor is no part of the message — material a client read
//! from a file or a secret store routinely carries a trailing newline, and ACM imports it.
//! The verdict on a body's own `@length` bound is reached FIRST, so padding that takes a
//! member past its modelled maximum is still refused for its LENGTH and not for its
//! encoding.
//!
//! The tables below span what the rule generalises over rather than the one body a trace
//! recorded:
//!
//! * which PEM member carries the padding — the certificate, the private key and the
//!   chain, each of which this operation reads as PEM ("the certificate, private key, and
//!   certificate chain must be PEM-encoded", `ImportCertificate` doc);
//! * the padding forms: trailing newlines (one, and as many as the member's maximum
//!   admits), leading newlines, CRLF endings, and the ASCII blanks (spaces, tabs) a
//!   generator may frame a body with;
//! * the boundary the recording fixes: a key padded to EXACTLY
//!   `PrivateKeyBlob`'s maximum is imported, and the same key one byte past it is refused
//!   with the modelled length clause;
//! * the contrast: a body that is not a PEM message at all stays refused under the
//!   sentence that names what it is not, so trimming admits padding and not junk.
//!
//! Every accepted import is read back through `DescribeCertificate` — a DIFFERENT
//! operation than the write — so an import that stored nothing cannot pass.

use serde_json::{json, Value};

use crate::certificate_import::{blob, generate, Authority, Blueprint, Generated};
use crate::certificate_lifecycle::{call, describe, error_code, error_message, router};

/// `PrivateKeyBlob`'s modelled maximum length
/// (`smithy_query(query="operation", operation="ImportCertificate")`: `len 1..8192`).
const PRIVATE_KEY_MAX: usize = 8192;

/// The sentence ACM answers for a `PrivateKey` body it cannot read as a PEM private key.
const PRIVATE_KEY_NOT_PEM: &str = "The private key is not PEM-encoded or is not valid.";

/// The clause a `PrivateKey` past its modelled maximum is refused with: a blob member, so
/// the position is stated with no value ([`crate::constraint_clause_value_forms`] is that
/// rule's own suite).
fn private_key_too_long() -> String {
    format!(
        "1 validation error detected: Value at 'privateKey' failed to satisfy constraint: \
         Member must have length less than or equal to {PRIVATE_KEY_MAX}"
    )
}

/// One padded-body row: what it exercises, and the two or three bodies to import.
struct Padded {
    what: String,
    certificate: String,
    private_key: String,
    chain: Option<String>,
}

/// The `ImportCertificate` body for one row.
fn import_body(row: &Padded) -> Value {
    let mut body = json!({
        "Certificate": blob(&row.certificate),
        "PrivateKey": blob(&row.private_key),
    });
    if let Some(chain) = &row.chain {
        body["CertificateChain"] = blob(chain);
    }
    body
}

/// The rows the accepting half of the rule is asserted over, built from `generated` — one
/// real certificate and its key — and from `issued`, the same leaf with the authority that
/// signed it, so a padded CHAIN body is a real chain.
fn padded_rows(generated: &Generated, issued: &Generated, authority_pem: &str) -> Vec<Padded> {
    // The recorded body: a key padded with newlines to EXACTLY the member's maximum.
    let at_limit = pad_to(&generated.private_key, PRIVATE_KEY_MAX);
    vec![
        Padded {
            what: "a key with one trailing newline".to_string(),
            certificate: generated.certificate.clone(),
            private_key: format!("{}\n", generated.private_key),
            chain: None,
        },
        Padded {
            what: format!("a key padded with newlines to exactly {PRIVATE_KEY_MAX} bytes"),
            certificate: generated.certificate.clone(),
            private_key: at_limit,
            chain: None,
        },
        Padded {
            what: "a key with leading newlines".to_string(),
            certificate: generated.certificate.clone(),
            private_key: format!("\n\n{}", generated.private_key),
            chain: None,
        },
        Padded {
            what: "a key framed by spaces and tabs".to_string(),
            certificate: generated.certificate.clone(),
            private_key: format!(" \t{} \t\n", generated.private_key.trim_end()),
            chain: None,
        },
        Padded {
            what: "a key padded with CRLF endings".to_string(),
            certificate: generated.certificate.clone(),
            private_key: format!("{}\r\n\r\n", generated.private_key.trim_end()),
            chain: None,
        },
        Padded {
            what: "a certificate with trailing newlines".to_string(),
            certificate: format!("{}\n\n\n", generated.certificate),
            private_key: generated.private_key.clone(),
            chain: None,
        },
        Padded {
            what: "a certificate with leading blanks and a key with trailing newlines"
                .to_string(),
            certificate: format!("\n  {}", generated.certificate),
            private_key: format!("{}\n\n", generated.private_key),
            chain: None,
        },
        Padded {
            what: "a chain with no padding at all (the control)".to_string(),
            certificate: issued.certificate.clone(),
            private_key: issued.private_key.clone(),
            chain: Some(authority_pem.to_string()),
        },
        Padded {
            what: "a chain with one trailing newline".to_string(),
            certificate: issued.certificate.clone(),
            private_key: issued.private_key.clone(),
            chain: Some(format!("{authority_pem}\n")),
        },
        Padded {
            what: "a chain with trailing newlines".to_string(),
            certificate: issued.certificate.clone(),
            private_key: issued.private_key.clone(),
            chain: Some(format!("{authority_pem}\n\n")),
        },
        Padded {
            what: "a chain framed by blanks, beside a padded certificate and key".to_string(),
            certificate: format!("{}\n", issued.certificate),
            private_key: format!("{}\n", issued.private_key),
            chain: Some(format!(" \n{}\t\n", authority_pem.trim_end())),
        },
    ]
}

/// `body` followed by as many newlines as it takes to reach exactly `bytes` bytes.
fn pad_to(body: &str, bytes: usize) -> String {
    let padding = bytes.saturating_sub(body.len());
    format!("{body}{}", "\n".repeat(padding))
}

/// RULE: every padded body above is IMPORTED, and the record it stores reports the
/// certificate the request carried — read back through `DescribeCertificate`.
#[tokio::test]
async fn a_padded_pem_body_is_imported() {
    let router = router();
    let generated = generate(&Blueprint {
        common_name: Some("padded.example.com"),
        ..Blueprint::default()
    });
    let authority = Authority::root("Padded Authority", (2020, 2100));
    let issued = authority.issues(&Blueprint {
        common_name: Some("padded-chain.example.com"),
        ..Blueprint::default()
    });

    for row in padded_rows(&generated, &issued, &authority.pem) {
        let body = import_body(&row);
        let (status, response) = call(&router, "ImportCertificate", &body).await;
        assert_eq!(
            status, 200,
            "case {:?}: whitespace around the armor is no part of the PEM, so the import \
             must be served, got {status} {response}",
            row.what
        );
        let arn = response["CertificateArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {:?}: no CertificateArn in {response}", row.what))
            .to_string();

        // The stored record is the certificate the request carried: the leaf's own serial
        // and the imported type, read through a different operation than the write.
        let detail = describe(&router, &arn).await;
        let expected_serial = if row.chain.is_some() {
            &issued.serial
        } else {
            &generated.serial
        };
        assert_eq!(
            detail["Serial"].as_str(),
            Some(expected_serial.as_str()),
            "case {:?}: expected the imported certificate's own serial, got {detail}",
            row.what
        );
        assert_eq!(
            detail["Type"].as_str(),
            Some("IMPORTED"),
            "case {:?}: expected an IMPORTED certificate, got {detail}",
            row.what
        );
    }
}

/// RULE (the other half): the LENGTH verdict comes first, and trimming admits padding and
/// not junk — a key padded one byte past `PrivateKeyBlob`'s maximum is refused with the
/// modelled length clause, and a body that frames no PEM private key at all keeps the
/// sentence naming what it is not.
#[tokio::test]
async fn padding_past_the_maximum_is_refused_for_its_length() {
    let router = router();
    let generated = generate(&Blueprint {
        common_name: Some("over-padded.example.com"),
        ..Blueprint::default()
    });
    let at_limit = pad_to(&generated.private_key, PRIVATE_KEY_MAX);

    // (what it exercises, the private-key body, the whole message it must answer with)
    let rows: Vec<(String, String, String)> = vec![
        (
            format!("a key one byte past {PRIVATE_KEY_MAX}"),
            format!("{at_limit}\n"),
            private_key_too_long(),
        ),
        (
            "a key padded far past the maximum".to_string(),
            pad_to(&generated.private_key, PRIVATE_KEY_MAX * 2),
            private_key_too_long(),
        ),
        (
            "whitespace alone, framing no PEM message".to_string(),
            "\n \t\n".to_string(),
            PRIVATE_KEY_NOT_PEM.to_string(),
        ),
        (
            "padding around text that is no PEM message".to_string(),
            "\n\nnot a private key at all\n\n".to_string(),
            PRIVATE_KEY_NOT_PEM.to_string(),
        ),
        (
            "padding around a PEM body whose content is not a key".to_string(),
            "\n-----BEGIN PRIVATE KEY-----\nZm9v\n-----END PRIVATE KEY-----\n\n".to_string(),
            PRIVATE_KEY_NOT_PEM.to_string(),
        ),
    ];

    for (what, private_key, expected) in rows {
        let (status, response) = call(
            &router,
            "ImportCertificate",
            &json!({
                "Certificate": blob(&generated.certificate),
                "PrivateKey": blob(&private_key),
            }),
        )
        .await;
        assert_eq!(
            (status, error_code(&response).as_str()),
            (400, "ValidationException"),
            "case {what:?}: expected 400 ValidationException, got {status} {response}"
        );
        let stated = error_message(&response);
        assert_eq!(
            stated, expected,
            "case {what:?}: expected {expected:?}, got {stated:?}"
        );
    }

    // And the key at the bound is still imported, so the refusals above are the bound's
    // doing rather than the padding's.
    let (status, response) = call(
        &router,
        "ImportCertificate",
        &json!({
            "Certificate": blob(&generated.certificate),
            "PrivateKey": blob(&at_limit),
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case a key at the bound: expected the import to be served, got {status} {response}"
    );
}
