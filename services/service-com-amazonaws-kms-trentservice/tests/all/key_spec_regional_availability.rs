// SPDX-License-Identifier: CC0-1.0

//! Which `KeySpec` a KMS key can be created with in which Region, and which spec a key whose
//! material is IMPORTED may carry — driven end-to-end over the wire (`awsJson1_1`, `POST /`
//! with `X-Amz-Target: TrentService.<Operation>`) through the shared [`super::harness`].
//!
//! Two rules, each asserted over a TABLE:
//!
//! * **R1 — a spec whose own documentation confines it to a partition is offered in that
//!   partition's Regions alone.** "`SM2` (China Regions only)" and "the ML-KEM key specs are
//!   not available in China Regions"
//!   (`smithy_query(query="doc",shape="CreateKeyRequest",member="KeySpec")`), so a request
//!   for one of those specs through an endpoint outside its partition is refused HTTP 400
//!   `UnsupportedOperationException` with `KeySpec <spec> is not supported in this Region`,
//!   and NO key is created — while the same request through a Region that offers the spec
//!   mints the key. Every spec no documentation confines is offered everywhere.
//! * **R2 — `Origin` `EXTERNAL` belongs to a spec whose key material KMS imports.** "You can
//!   import key material for a symmetric encryption KMS key, HMAC KMS key, asymmetric
//!   encryption KMS key, or asymmetric signing KMS key"
//!   (`smithy_query(query="doc",shape="GetParametersForImport")`): pairing that origin with
//!   a spec whose material no import carries — the lattice key pairs, ML-DSA and ML-KEM — is
//!   a combination that cannot hold, refused HTTP 400 `ValidationException` with
//!   `KeySpec <spec> is not supported for Origin EXTERNAL`.
//!
//! The rows span what the rules generalise over: the partition the request is signed for
//! (both China Regions, several commercial ones, and a Region whose name merely contains the
//! China prefix), the specs each rule confines and specs of every family it does not, and —
//! for R2 — each parameter set of the two lattice families beside the families that do
//! import.

use serde_json::json;

use super::harness::{call, error_code, error_message, ok_in, router, text, CHINA_REGION, REGION};

/// How KMS words the refusal of a spec the signed Region does not offer: fixed text around
/// the member and the value the request carried.
fn unoffered(key_spec: &str) -> String {
    format!("KeySpec {key_spec} is not supported in this Region")
}

/// How KMS words the refusal of a spec that cannot hold together with an origin: fixed text
/// around the two values the request carried.
fn unsupported_for_origin(key_spec: &str, origin: &str) -> String {
    format!("KeySpec {key_spec} is not supported for Origin {origin}")
}

/// R1: a partitioned spec is created through the Regions of its own partition and refused
/// through every other one, and a refused create mints nothing.
#[tokio::test]
async fn a_key_spec_is_created_in_the_regions_its_partition_offers_it() {
    let router = router();

    // (case, Region, KeySpec, KeyUsage, whether that Region offers the spec). The rows
    // cross the two partitions with the specs each rule confines and with specs no rule
    // confines — a symmetric key, an HMAC key, an RSA pair and a NIST curve.
    let rows: Vec<(&str, &str, &str, &str, bool)> = vec![
        ("SM2 in a China Region", CHINA_REGION, "SM2", "ENCRYPT_DECRYPT", true),
        ("SM2 in the other China Region", "cn-northwest-1", "SM2", "SIGN_VERIFY", true),
        ("SM2 in the default Region", REGION, "SM2", "ENCRYPT_DECRYPT", false),
        ("SM2 in another commercial Region", "eu-west-1", "SM2", "SIGN_VERIFY", false),
        // A Region whose name merely CONTAINS the China prefix is not in that partition.
        ("SM2 in a Region named after a country", "us-cn-1", "SM2", "KEY_AGREEMENT", false),
        (
            "the smallest ML-KEM in a commercial Region",
            REGION,
            "ML_KEM_512",
            "ENCAPSULATE_DECAPSULATE",
            true,
        ),
        (
            "the largest ML-KEM in a commercial Region",
            "ap-southeast-2",
            "ML_KEM_1024",
            "ENCAPSULATE_DECAPSULATE",
            true,
        ),
        (
            "ML-KEM in a China Region",
            CHINA_REGION,
            "ML_KEM_768",
            "ENCAPSULATE_DECAPSULATE",
            false,
        ),
        // Specs no documentation confines: offered in both partitions.
        ("a symmetric key in a China Region", CHINA_REGION, "SYMMETRIC_DEFAULT", "ENCRYPT_DECRYPT", true),
        ("an HMAC key in a China Region", CHINA_REGION, "HMAC_256", "GENERATE_VERIFY_MAC", true),
        ("an RSA pair in a commercial Region", REGION, "RSA_2048", "SIGN_VERIFY", true),
        ("a NIST curve in a China Region", CHINA_REGION, "ECC_NIST_P256", "SIGN_VERIFY", true),
        ("an ML-DSA pair in a China Region", CHINA_REGION, "ML_DSA_44", "SIGN_VERIFY", true),
    ];

    for (case, region, key_spec, key_usage, offered) in rows {
        let request = json!({"KeySpec": key_spec, "KeyUsage": key_usage, "Description": case});
        let (status, payload) = call(&router, region, "CreateKey", &request).await;
        if offered {
            assert_eq!(
                status, 200,
                "case {case:?}: {region} offers {key_spec}, got {status} with {payload}"
            );
            let metadata = &payload["KeyMetadata"];
            assert_eq!(
                text(case, metadata, "KeySpec"),
                key_spec,
                "case {case:?}: expected the requested KeySpec, got {metadata}"
            );
            // The key belongs to the Region it was created through, which its ARN names.
            let key_id = text(case, metadata, "KeyId");
            let described = ok_in(&router, region, "DescribeKey", &json!({"KeyId": &key_id})).await;
            assert_eq!(
                text(case, &described["KeyMetadata"], "Arn"),
                text(case, metadata, "Arn"),
                "case {case:?}: the key must be readable at the endpoint that created it"
            );
            continue;
        }
        assert_eq!(
            (
                status,
                error_code(&payload).as_str(),
                error_message(&payload).as_str()
            ),
            (
                400,
                "UnsupportedOperationException",
                unoffered(key_spec).as_str()
            ),
            "case {case:?}: expected the refusal to name the member and the spec, got \
             {status} with {payload}"
        );
        // Nothing was minted: the endpoint that refused the spec holds no key of it.
        let listed = ok_in(&router, region, "ListKeys", &json!({})).await;
        let keys = listed["Keys"].as_array().cloned().unwrap_or_default();
        for entry in keys {
            let described = ok_in(
                &router,
                region,
                "DescribeKey",
                &json!({"KeyId": text(case, &entry, "KeyId")}),
            )
            .await;
            assert_ne!(
                text(case, &described["KeyMetadata"], "KeySpec"),
                key_spec,
                "case {case:?}: a refused create must mint no key of that spec, got \
                 {described}"
            );
        }
    }
}

/// R2: `Origin` `EXTERNAL` is refused for a spec whose key material no import carries, and
/// accepted for every family that does import.
#[tokio::test]
async fn an_imported_origin_belongs_to_a_spec_kms_imports_material_for() {
    let router = router();
    let origin = "EXTERNAL";

    // (case, KeySpec, KeyUsage, whether a key of that spec may be created with no material).
    // The refused rows are every parameter set of the two lattice families; the accepted
    // rows are the four kinds `GetParametersForImport` names.
    let rows: Vec<(&str, &str, &str, bool)> = vec![
        ("the smallest ML-DSA pair", "ML_DSA_44", "SIGN_VERIFY", false),
        ("the middle ML-DSA pair", "ML_DSA_65", "SIGN_VERIFY", false),
        ("the largest ML-DSA pair", "ML_DSA_87", "SIGN_VERIFY", false),
        ("the smallest ML-KEM pair", "ML_KEM_512", "ENCAPSULATE_DECAPSULATE", false),
        ("the middle ML-KEM pair", "ML_KEM_768", "ENCAPSULATE_DECAPSULATE", false),
        ("the largest ML-KEM pair", "ML_KEM_1024", "ENCAPSULATE_DECAPSULATE", false),
        ("a symmetric encryption key", "SYMMETRIC_DEFAULT", "ENCRYPT_DECRYPT", true),
        ("an HMAC key", "HMAC_384", "GENERATE_VERIFY_MAC", true),
        ("an asymmetric encryption key", "RSA_2048", "ENCRYPT_DECRYPT", true),
        ("an asymmetric signing key", "ECC_NIST_P384", "SIGN_VERIFY", true),
    ];

    for (case, key_spec, key_usage, importable) in rows {
        let request = json!({
            "Origin": origin,
            "KeySpec": key_spec,
            "KeyUsage": key_usage,
            "Description": case,
        });
        let (status, payload) = call(&router, REGION, "CreateKey", &request).await;
        if importable {
            assert_eq!(
                status, 200,
                "case {case:?}: KMS imports key material for {key_spec}, got {status} with \
                 {payload}"
            );
            // Such a key is created with no material at all, waiting for the import.
            assert_eq!(
                text(case, &payload["KeyMetadata"], "KeyState"),
                "PendingImport",
                "case {case:?}: a key created with no material waits for it, got {payload}"
            );
            continue;
        }
        assert_eq!(
            (
                status,
                error_code(&payload).as_str(),
                error_message(&payload).as_str()
            ),
            (
                400,
                "ValidationException",
                unsupported_for_origin(key_spec, origin).as_str()
            ),
            "case {case:?}: expected the refusal to name the two values the request gave, \
             got {status} with {payload}"
        );
        // The same spec under the origin whose material KMS generates is created, so the
        // refusal is about the pair and not about the spec.
        let generated = ok_in(
            &router,
            REGION,
            "CreateKey",
            &json!({"KeySpec": key_spec, "KeyUsage": key_usage, "Description": case}),
        )
        .await;
        assert_eq!(
            text(case, &generated["KeyMetadata"], "Origin"),
            "AWS_KMS",
            "case {case:?}: the same spec is created with KMS-generated material, got \
             {generated}"
        );
    }
}
