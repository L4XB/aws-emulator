// SPDX-License-Identifier: CC0-1.0

//! What a REIMPORT may do to the usages a stored certificate asserts, end to end over the
//! wire (`POST /`, `X-Amz-Target: CertificateManager.ImportCertificate`, awsJson1_1).
//!
//! RULE under test: a request naming an existing `CertificateArn` replaces a certificate
//! other things are already configured against, so the certificate it carries must still
//! SUPPORT every X.509 usage the stored one supports. One that supports fewer Key Usages is
//! refused HTTP 400 `ValidationException` with the fixed sentence naming Key Usages, and one
//! that supports fewer Extended Key Usages with the fixed sentence naming those — except
//! that dropping client authentication is the documented exception and is accepted. A
//! refused reimport writes nothing: the stored certificate keeps its serial and its usages.
//! ACM documents the rule for reimport in its user guide ("Reimport a certificate"); the
//! model states only that the operation answers `ValidationException`
//! (`smithy_query(query="operation", operation="ImportCertificate")`).
//!
//! What a certificate SUPPORTS is the X.509 reading of its extensions and of the KEY they
//! describe:
//!
//! * a certificate carrying no Key Usage extension restricts its key to no purpose and so
//!   supports every one, and so does one whose Extended Key Usage extension is absent or
//!   asserts `anyExtendedKeyUsage` — lifting a restriction keeps everything, while imposing
//!   one on an unrestricted certificate takes purposes away;
//! * a purpose the certified KEY cannot perform is supported by nobody whatever the
//!   extension asserts, so an elliptic-curve certificate — whose key encrypts nothing (RFC
//!   5280 section 4.2.1.3: key and data encipherment are what an RSA key does) — may drop
//!   key encipherment, while an RSA certificate may not.
//!
//! The table spans what the rule generalises over: which extension is narrowed (Key Usage,
//! Extended Key Usage), which purpose goes missing, whether the set shrinks, grows or stays,
//! whether a restriction is imposed or lifted, the one purpose that may be dropped, a
//! purpose outside the TLS pair (email protection), and the KEY FAMILY the dropped purpose
//! is judged against (RSA, elliptic curve). Every certificate is built by `rcgen` —
//! something other than the code under test — and every claim is read back through
//! `DescribeCertificate`.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::certificate_import::{generate_with_key, import, import_body, Blueprint, Generated};
use crate::certificate_lifecycle::{call, error_code, error_message, list_all_arns, router};
use crate::import_material_window_against_the_clock::Key;

/// The sentence a reimport dropping a Key Usage is refused with, as ACM words it: fixed
/// text naming neither the usage nor the certificate.
const MISSING_KEY_USAGES: &str = "New certificate is missing one or more Key Usages supported \
                                  by the currently imported certificate";

/// The sentence a reimport dropping an Extended Key Usage is refused with, fixed for the
/// same reason.
const MISSING_EXTENDED_KEY_USAGES: &str = "New certificate is missing one or more Extended Key \
                                           Usages supported by the currently imported \
                                           certificate";

/// What one row expects of its reimport: served, or refused under one of the two sentences.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Expected {
    /// The reimport replaces the stored certificate.
    Served,
    /// The reimport is refused with this sentence, and nothing is written.
    Refused(&'static str),
}

/// The usages one certificate of a row asserts: the Key Usage purposes and the Extended Key
/// Usage purposes, each empty for an extension the certificate does not carry at all.
struct Usages {
    key: &'static [rcgen::KeyUsagePurpose],
    extended: &'static [rcgen::ExtendedKeyUsagePurpose],
}

/// One row: what it exercises, the key family both its certificates carry, what the stored
/// certificate asserts, what the replacement asserts, and what the reimport must answer.
struct Row {
    case: &'static str,
    family: Family,
    stored: Usages,
    replacement: Usages,
    expected: Expected,
}

/// The key family a row's certificates carry — what decides whether a dropped purpose was a
/// capability at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Family {
    /// An RSA key, which signs AND encrypts.
    Rsa,
    /// An elliptic-curve key, which signs and agrees keys but encrypts nothing.
    EllipticCurve,
}

/// The TLS pair every certificate ACM serves asserts (RFC 5280 section 4.2.1.3).
const TLS_KEY_USAGES: &[rcgen::KeyUsagePurpose] = &[
    rcgen::KeyUsagePurpose::DigitalSignature,
    rcgen::KeyUsagePurpose::KeyEncipherment,
];

/// Digital signature alone: the TLS pair with key encipherment dropped — the purpose an
/// RSA key establishes keys with and an elliptic-curve key cannot perform.
const SIGNATURE_ONLY: &[rcgen::KeyUsagePurpose] = &[rcgen::KeyUsagePurpose::DigitalSignature];

/// Key encipherment alone: the TLS pair with digital signature dropped.
const ENCIPHERMENT_ONLY: &[rcgen::KeyUsagePurpose] = &[rcgen::KeyUsagePurpose::KeyEncipherment];

/// Bulk encryption beside the signature: the other purpose that describes ENCRYPTING with
/// the certified key.
const SIGNATURE_AND_DATA_ENCIPHERMENT: &[rcgen::KeyUsagePurpose] = &[
    rcgen::KeyUsagePurpose::DigitalSignature,
    rcgen::KeyUsagePurpose::DataEncipherment,
];

/// Both sides of the TLS handshake (RFC 5280 section 4.2.1.12).
const SERVER_AND_CLIENT_AUTH: &[rcgen::ExtendedKeyUsagePurpose] = &[
    rcgen::ExtendedKeyUsagePurpose::ServerAuth,
    rcgen::ExtendedKeyUsagePurpose::ClientAuth,
];

/// Server authentication alone: the pair with CLIENT authentication dropped, which is the
/// documented exception.
const SERVER_AUTH_ONLY: &[rcgen::ExtendedKeyUsagePurpose] =
    &[rcgen::ExtendedKeyUsagePurpose::ServerAuth];

/// Client authentication alone: the pair with SERVER authentication dropped, which is not.
const CLIENT_AUTH_ONLY: &[rcgen::ExtendedKeyUsagePurpose] =
    &[rcgen::ExtendedKeyUsagePurpose::ClientAuth];

/// A purpose outside the TLS pair, so the rule is asserted beyond the two purposes ACM
/// itself issues.
const EMAIL_AND_SERVER_AUTH: &[rcgen::ExtendedKeyUsagePurpose] = &[
    rcgen::ExtendedKeyUsagePurpose::EmailProtection,
    rcgen::ExtendedKeyUsagePurpose::ServerAuth,
];

/// The purpose that names every purpose, which an unrestricted certificate asserts.
const ANY_PURPOSE: &[rcgen::ExtendedKeyUsagePurpose] = &[rcgen::ExtendedKeyUsagePurpose::Any];

/// The rows the retention rule is asserted over.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the same usages",
            family: Family::Rsa,
            stored: Usages {
                key: TLS_KEY_USAGES,
                extended: SERVER_AND_CLIENT_AUTH,
            },
            replacement: Usages {
                key: TLS_KEY_USAGES,
                extended: SERVER_AND_CLIENT_AUTH,
            },
            expected: Expected::Served,
        },
        Row {
            case: "key encipherment dropped from an RSA certificate",
            family: Family::Rsa,
            stored: Usages {
                key: TLS_KEY_USAGES,
                extended: SERVER_AND_CLIENT_AUTH,
            },
            replacement: Usages {
                key: SIGNATURE_ONLY,
                extended: SERVER_AND_CLIENT_AUTH,
            },
            expected: Expected::Refused(MISSING_KEY_USAGES),
        },
        Row {
            case: "key encipherment dropped from an elliptic-curve certificate",
            family: Family::EllipticCurve,
            stored: Usages {
                key: TLS_KEY_USAGES,
                extended: SERVER_AND_CLIENT_AUTH,
            },
            replacement: Usages {
                key: SIGNATURE_ONLY,
                extended: SERVER_AND_CLIENT_AUTH,
            },
            expected: Expected::Served,
        },
        Row {
            case: "data encipherment dropped from an RSA certificate",
            family: Family::Rsa,
            stored: Usages {
                key: SIGNATURE_AND_DATA_ENCIPHERMENT,
                extended: SERVER_AND_CLIENT_AUTH,
            },
            replacement: Usages {
                key: SIGNATURE_ONLY,
                extended: SERVER_AND_CLIENT_AUTH,
            },
            expected: Expected::Refused(MISSING_KEY_USAGES),
        },
        Row {
            case: "data encipherment dropped from an elliptic-curve certificate",
            family: Family::EllipticCurve,
            stored: Usages {
                key: SIGNATURE_AND_DATA_ENCIPHERMENT,
                extended: SERVER_AND_CLIENT_AUTH,
            },
            replacement: Usages {
                key: SIGNATURE_ONLY,
                extended: SERVER_AND_CLIENT_AUTH,
            },
            expected: Expected::Served,
        },
        Row {
            case: "digital signature dropped from an RSA certificate",
            family: Family::Rsa,
            stored: Usages {
                key: TLS_KEY_USAGES,
                extended: SERVER_AND_CLIENT_AUTH,
            },
            replacement: Usages {
                key: ENCIPHERMENT_ONLY,
                extended: SERVER_AND_CLIENT_AUTH,
            },
            expected: Expected::Refused(MISSING_KEY_USAGES),
        },
        Row {
            case: "digital signature dropped from an elliptic-curve certificate",
            family: Family::EllipticCurve,
            stored: Usages {
                key: SIGNATURE_ONLY,
                extended: SERVER_AND_CLIENT_AUTH,
            },
            replacement: Usages {
                key: ENCIPHERMENT_ONLY,
                extended: SERVER_AND_CLIENT_AUTH,
            },
            expected: Expected::Refused(MISSING_KEY_USAGES),
        },
        Row {
            case: "a Key Usage added",
            family: Family::Rsa,
            stored: Usages {
                key: SIGNATURE_ONLY,
                extended: SERVER_AND_CLIENT_AUTH,
            },
            replacement: Usages {
                key: TLS_KEY_USAGES,
                extended: SERVER_AND_CLIENT_AUTH,
            },
            expected: Expected::Served,
        },
        Row {
            case: "the Key Usage restriction lifted entirely",
            family: Family::Rsa,
            stored: Usages {
                key: TLS_KEY_USAGES,
                extended: SERVER_AND_CLIENT_AUTH,
            },
            replacement: Usages {
                key: &[],
                extended: SERVER_AND_CLIENT_AUTH,
            },
            expected: Expected::Served,
        },
        Row {
            case: "a Key Usage restriction imposed on an unrestricted certificate",
            family: Family::EllipticCurve,
            stored: Usages {
                key: &[],
                extended: SERVER_AND_CLIENT_AUTH,
            },
            replacement: Usages {
                key: SIGNATURE_ONLY,
                extended: SERVER_AND_CLIENT_AUTH,
            },
            expected: Expected::Refused(MISSING_KEY_USAGES),
        },
        Row {
            case: "server authentication dropped",
            family: Family::EllipticCurve,
            stored: Usages {
                key: SIGNATURE_ONLY,
                extended: SERVER_AND_CLIENT_AUTH,
            },
            replacement: Usages {
                key: SIGNATURE_ONLY,
                extended: CLIENT_AUTH_ONLY,
            },
            expected: Expected::Refused(MISSING_EXTENDED_KEY_USAGES),
        },
        Row {
            case: "client authentication dropped, the documented exception",
            family: Family::EllipticCurve,
            stored: Usages {
                key: SIGNATURE_ONLY,
                extended: SERVER_AND_CLIENT_AUTH,
            },
            replacement: Usages {
                key: SIGNATURE_ONLY,
                extended: SERVER_AUTH_ONLY,
            },
            expected: Expected::Served,
        },
        Row {
            case: "a purpose outside the TLS pair dropped",
            family: Family::EllipticCurve,
            stored: Usages {
                key: SIGNATURE_ONLY,
                extended: EMAIL_AND_SERVER_AUTH,
            },
            replacement: Usages {
                key: SIGNATURE_ONLY,
                extended: SERVER_AUTH_ONLY,
            },
            expected: Expected::Refused(MISSING_EXTENDED_KEY_USAGES),
        },
        Row {
            case: "an Extended Key Usage added",
            family: Family::EllipticCurve,
            stored: Usages {
                key: SIGNATURE_ONLY,
                extended: SERVER_AUTH_ONLY,
            },
            replacement: Usages {
                key: SIGNATURE_ONLY,
                extended: EMAIL_AND_SERVER_AUTH,
            },
            expected: Expected::Served,
        },
        Row {
            case: "the Extended Key Usage restriction lifted entirely",
            family: Family::EllipticCurve,
            stored: Usages {
                key: SIGNATURE_ONLY,
                extended: SERVER_AND_CLIENT_AUTH,
            },
            replacement: Usages {
                key: SIGNATURE_ONLY,
                extended: &[],
            },
            expected: Expected::Served,
        },
        Row {
            case: "an unrestricted certificate replaced by one asserting every purpose",
            family: Family::EllipticCurve,
            stored: Usages {
                key: SIGNATURE_ONLY,
                extended: &[],
            },
            replacement: Usages {
                key: SIGNATURE_ONLY,
                extended: ANY_PURPOSE,
            },
            expected: Expected::Served,
        },
        Row {
            case: "an Extended Key Usage restriction imposed on an unrestricted certificate",
            family: Family::EllipticCurve,
            stored: Usages {
                key: SIGNATURE_ONLY,
                extended: &[],
            },
            replacement: Usages {
                key: SIGNATURE_ONLY,
                extended: SERVER_AND_CLIENT_AUTH,
            },
            expected: Expected::Refused(MISSING_EXTENDED_KEY_USAGES),
        },
    ]
}

/// One certificate asserting `usages` under `common_name`, carrying `key`, built by `rcgen`.
///
/// Every certificate carries the name as a DNS subject alternative name as well, which is
/// what makes the generator write the extension block at all — so a row that asks for Key
/// Usages and no key purposes really does get a Key Usage extension.
fn certificate(common_name: &str, key: &rcgen::KeyPair, usages: &Usages) -> Generated {
    let names = [common_name];
    generate_with_key(
        &Blueprint {
            common_name: Some(common_name),
            dns_names: &names,
            key_usage_purposes: usages.key,
            extended_key_usages: usages.extended,
            ..Blueprint::default()
        },
        key,
    )
}

/// `DescribeCertificate`'s detail for `arn`, requiring success.
async fn describe(router: &MultiServiceRouter, case: &str, arn: &str) -> Value {
    let (status, response) = call(
        router,
        "DescribeCertificate",
        &json!({ "CertificateArn": arn }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeCertificate must answer 200, got {status} {response}"
    );
    response["Certificate"].clone()
}

/// What the record reports about the certificate stored at `arn`: its serial and the two
/// usage sets a consumer configures against.
async fn reported_usages(router: &MultiServiceRouter, case: &str, arn: &str) -> Value {
    let detail = describe(router, case, arn).await;
    json!({
        "Serial": detail["Serial"].clone(),
        "KeyUsages": detail["KeyUsages"].clone(),
        "ExtendedKeyUsages": detail["ExtendedKeyUsages"].clone(),
    })
}

/// Every key type this suite stores a certificate under, named for `ListCertificates`'
/// `Includes.keyTypes`, whose default is narrower than the families below.
const KEY_TYPES: &[&str] = &["RSA_2048", "EC_prime256v1"];

/// RULE: a reimport may not narrow the usages the stored certificate supports.
#[tokio::test]
async fn a_reimport_may_not_narrow_the_stored_certificates_usages() {
    let router = router();
    // One key pair per family, reused by every row of that family: a certificate's key is
    // no part of what the rule turns on, and an RSA pair is expensive to mint.
    let rsa = Key::Rsa2048.pair();
    let elliptic_curve = Key::EcP256.pair();
    let mut stored_arns: Vec<String> = Vec::new();

    for (index, row) in rows().into_iter().enumerate() {
        let key = match row.family {
            Family::Rsa => &rsa,
            Family::EllipticCurve => &elliptic_curve,
        };
        // A certificate of this row's own, so no row's verdict can be explained by
        // another's.
        let name = format!("retention-{index}.example.com");
        let stored = certificate(&name, key, &row.stored);
        let arn = import(&router, row.case, &import_body(&stored)).await;
        stored_arns.push(arn.clone());
        let before = reported_usages(&router, row.case, &arn).await;

        let replacement = certificate(&name, key, &row.replacement);
        let mut body = import_body(&replacement);
        body["CertificateArn"] = json!(arn);
        let (status, response) = call(&router, "ImportCertificate", &body).await;

        match row.expected {
            Expected::Served => {
                assert_eq!(
                    status, 200,
                    "case {:?}: the replacement keeps every usage the key supports and must be \
                     served, got {status} {response}",
                    row.case
                );
                let after = reported_usages(&router, row.case, &arn).await;
                assert_eq!(
                    after["Serial"],
                    json!(replacement.serial),
                    "case {:?}: a served reimport stores the replacement, got {after}",
                    row.case
                );
            }
            Expected::Refused(sentence) => {
                assert_eq!(
                    status, 400,
                    "case {:?}: a narrowing reimport must be refused 400, got {status} {response}",
                    row.case
                );
                let code = error_code(&response);
                assert_eq!(
                    code, "ValidationException",
                    "case {:?}: expected ValidationException, got {code:?} in {response}",
                    row.case
                );
                let message = error_message(&response);
                assert_eq!(
                    message, sentence,
                    "case {:?}: expected the sentence {sentence:?}, got {message:?}",
                    row.case
                );
                let after = reported_usages(&router, row.case, &arn).await;
                assert_eq!(
                    after, before,
                    "case {:?}: a refused reimport must leave the stored serial and usages \
                     untouched, got {after}",
                    row.case
                );
            }
        }
    }

    // Every row replaced its own certificate rather than minting a second one.
    let mut listed = list_all_arns(&router, &json!({ "Includes": { "keyTypes": KEY_TYPES } })).await;
    listed.sort();
    stored_arns.sort();
    assert_eq!(
        listed, stored_arns,
        "case \"the whole table\": each row must hold exactly its own certificate, got {listed:?}"
    );
}

/// RULE (the boundary of it): the retention rule is about REPLACING a certificate, so the
/// very material a reimport is refused for is accepted as a NEW import, which mints its own
/// ARN and leaves the narrowed certificate stored under it.
#[tokio::test]
async fn the_rule_applies_to_a_replacement_and_not_to_a_new_import() {
    let router = router();
    let case = "a narrowed certificate imported fresh";
    let name = "fresh-narrowing.example.com";
    let key = Key::EcP256.pair();
    let stored = certificate(
        name,
        &key,
        &Usages {
            key: SIGNATURE_ONLY,
            extended: SERVER_AND_CLIENT_AUTH,
        },
    );
    let arn = import(&router, case, &import_body(&stored)).await;

    let narrowed = certificate(
        name,
        &key,
        &Usages {
            key: SIGNATURE_ONLY,
            extended: CLIENT_AUTH_ONLY,
        },
    );
    // Onto the stored ARN: refused.
    let mut replacement = import_body(&narrowed);
    replacement["CertificateArn"] = json!(arn);
    let (status, response) = call(&router, "ImportCertificate", &replacement).await;
    assert_eq!(
        status, 400,
        "case {case:?}: the same material must be refused as a replacement, got {status} \
         {response}"
    );

    // Naming no ARN: a certificate of its own.
    let fresh = import(&router, case, &import_body(&narrowed)).await;
    assert_ne!(
        fresh, arn,
        "case {case:?}: a new import mints its own ARN, got {fresh}"
    );
    let detail = describe(&router, case, &fresh).await;
    assert_eq!(
        detail["Serial"].as_str(),
        Some(narrowed.serial.as_str()),
        "case {case:?}: the new import stores the certificate it carried, got {detail}"
    );
    let stored_detail = describe(&router, case, &arn).await;
    assert_eq!(
        stored_detail["Serial"].as_str(),
        Some(stored.serial.as_str()),
        "case {case:?}: the certificate the reimport was refused for must stand, got \
         {stored_detail}"
    );
}
