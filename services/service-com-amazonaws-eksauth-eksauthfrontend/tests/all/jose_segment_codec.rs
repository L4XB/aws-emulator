// SPDX-License-Identifier: CC0-1.0

//! ONE coding of a JOSE segment, on both sides of a pod identity token exchange.
//!
//! A JWT segment is base64url without padding (RFC 7515 §2, which is RFC 4648 §5 "with
//! all trailing '=' characters omitted"), and this service meets that coding twice: the
//! cluster's Kubernetes API server ENCODES the header, claim set and signature of every
//! token it mints, and `AssumeRoleForPodIdentity` DECODES the header segment of the token
//! a caller presents. Both now run the shared coding
//! (`service_common::jwt::encode_base64url` / `decode_base64url`), reached through this
//! crate's `encode_jwt_segment` / `decode_jwt_segment`, so a segment this service writes
//! and a segment it reads cannot disagree about the alphabet or the padding.
//!
//! The rows span what the coding generalises over — the payload length modulo 3 (which is
//! what decides how many padding characters the canonical form carries), the bytes that
//! make the two substituted characters appear, and every padding form a segment can reach
//! this service in, since the modelled `JwtToken` pattern
//! (`^[A-Za-z0-9-_=]+\.[A-Za-z0-9-_=]+\.[A-Za-z0-9-_=]+$`, `smithy_query` shape
//! `JwtToken`) admits `=`.

use service_com_amazonaws_eksauth_eksauthfrontend::state::{
    decode_jwt_segment, encode_jwt_segment, TOKEN_SIGNING_ALGORITHM,
};

use crate::assume_role_for_pod_identity::{Harness, SEEDS};

/// The seeded cluster whose OIDC provider publishes the signing key these tokens name.
const CLUSTER: &str = SEEDS[0].cluster;

/// The parse refusal `AssumeRoleForPodIdentity` answers for a value whose header segment
/// does not read as a JOSE header, whichever way the reading failed.
const PARSE_MESSAGE: &str = "Failed to parse the token included in the request.";

/// Encoding a segment IS the shared coding: for every payload, the two produce the same
/// characters, and that output carries none of the three characters RFC 4648 §5 leaves
/// out of the alphabet (`+`, `/`) or omits (`=`).
#[test]
fn encoding_a_segment_is_the_shared_coding() {
    // (case, payload) — lengths covering each residue modulo 3, plus a payload holding
    // every byte value, so the `+`/`/` substitutions and the longest padding all occur.
    let rows: &[(&str, Vec<u8>)] = &[
        ("an empty payload", Vec::new()),
        ("one byte", vec![0x41]),
        ("two bytes", vec![0x41, 0x42]),
        (
            "three bytes, the group base64 encodes whole",
            vec![0x41, 0x42, 0x43],
        ),
        ("four bytes", vec![0x41, 0x42, 0x43, 0x44]),
        ("five bytes", vec![0x41, 0x42, 0x43, 0x44, 0x45]),
        ("a digest-sized payload", vec![7_u8; 32]),
        (
            "every byte value, so both substituted characters occur",
            (0_u8..=255).collect(),
        ),
        (
            "a JOSE header object",
            br#"{"alg":"RS256","kid":"k","typ":"JWT"}"#.to_vec(),
        ),
    ];

    for (case, payload) in rows {
        let encoded = encode_jwt_segment(payload);
        assert_eq!(
            encoded,
            ::service_common::jwt::encode_base64url(payload),
            "case {case:?}: expected the shared coding's segment, got {encoded:?}"
        );
        assert!(
            !encoded.contains(['+', '/', '=']),
            "case {case:?}: a JWT segment carries no '+', '/' or padding, got {encoded:?}"
        );
        assert_eq!(
            decode_jwt_segment(&encoded).as_deref(),
            Some(payload.as_slice()),
            "case {case:?}: the segment must read back as the payload, got {encoded:?}"
        );
    }
}

/// Decoding a segment IS the shared coding, over every padding form and alphabet a
/// presented segment can take: the two answer the same bytes, including for the surplus
/// padding the modelled pattern admits and the hand-rolled copy used to refuse.
#[test]
fn decoding_a_segment_is_the_shared_coding() {
    // (case, segment, the bytes it codes) — the expected bytes are RFC 4648 §5 read by
    // hand, not taken from either implementation.
    let rows: &[(&str, &str, Option<&[u8]>)] = &[
        ("an empty segment", "", Some(&[])),
        ("one byte, unpadded", "QQ", Some(b"A")),
        ("two bytes, unpadded", "QUI", Some(b"AB")),
        ("three bytes, which need no padding", "QUJD", Some(b"ABC")),
        ("one byte, canonically padded", "QQ==", Some(b"A")),
        ("two bytes, canonically padded", "QUI=", Some(b"AB")),
        (
            "padding past the canonical form, which the pattern admits",
            "QQ======",
            Some(b"A"),
        ),
        (
            "a surplus-padded segment of arbitrary characters",
            "abcd====",
            Some(&[0x69, 0xb7, 0x1d]),
        ),
        (
            "the two characters base64url substitutes",
            "--__",
            Some(&[0xfb, 0xef, 0xff]),
        ),
        ("a length no base64 string takes", "QQQQQ", None),
        ("characters outside the alphabet", "not base64!", None),
    ];

    for (case, segment, expected) in rows {
        let decoded = decode_jwt_segment(segment);
        assert_eq!(
            decoded.as_deref(),
            *expected,
            "case {case:?}: expected {expected:?} for {segment:?}, got {decoded:?}"
        );
        assert_eq!(
            decoded,
            ::service_common::jwt::decode_base64url(segment),
            "case {case:?}: expected the shared coding's answer for {segment:?}, got \
             {decoded:?}"
        );
    }
}

/// The MINT side, end to end: every segment of a token a cluster issues — which the
/// signer encodes with the shared coding — is read back by this crate's decode, re-encodes
/// to exactly the characters the signer wrote, and the token is exchanged for credentials
/// over the real request path.
#[tokio::test]
async fn a_minted_token_is_coded_and_read_by_the_same_coding() {
    let harness = Harness::seeded();

    for seed in SEEDS {
        let token = harness.token(seed);
        let segments: Vec<&str> = token.split('.').collect();
        assert_eq!(
            segments.len(),
            3,
            "case {seed:?}: a minted token is three segments, got {}",
            segments.len()
        );

        for (index, segment) in segments.iter().enumerate() {
            let bytes = decode_jwt_segment(segment).unwrap_or_else(|| {
                panic!("case {seed:?}: segment {index} must be base64url, got {segment:?}")
            });
            assert_eq!(
                decode_jwt_segment(segment),
                ::service_common::jwt::decode_base64url(segment),
                "case {seed:?}: segment {index} must read the same either way, got \
                 {segment:?}"
            );
            assert_eq!(
                encode_jwt_segment(&bytes),
                *segment,
                "case {seed:?}: segment {index} must re-encode to what the signer wrote, \
                 got {segment:?}"
            );
        }

        // The header the signer wrote reads as the JOSE header the cluster signs with.
        let header: serde_json::Value = serde_json::from_slice(
            &decode_jwt_segment(segments[0]).expect("the header segment is base64url"),
        )
        .expect("the header segment is JSON");
        assert_eq!(
            (header["alg"].as_str(), header["kid"].as_str()),
            (
                Some(TOKEN_SIGNING_ALGORITHM),
                Some(harness.signing_key_id(seed.cluster).as_str())
            ),
            "case {seed:?}: the header must name the cluster's algorithm and key, got \
             {header}"
        );

        let (status, body) = harness.assume(seed.cluster, &token).await;
        assert_eq!(
            status, 200,
            "case {seed:?}: a token coded by the shared coding is exchanged, got \
             {status} {body}"
        );
        assert_eq!(
            body["subject"],
            serde_json::json!({
                "namespace": seed.namespace,
                "serviceAccount": seed.service_account,
            }),
            "case {seed:?}: the subject must come from the token's own record, got {}",
            body["subject"]
        );
    }
}

/// The READ side, end to end: a presented header segment written by this crate's encode is
/// read through the operation at the layer its CONTENT deserves — and a header segment
/// that is not base64url of a JSON object is the one parse refusal, whichever way the
/// reading of it failed.
#[tokio::test]
async fn a_presented_header_is_read_through_the_shared_coding() {
    let harness = Harness::seeded();
    let key_id = harness.signing_key_id(CLUSTER);
    let claims = encode_jwt_segment(r#"{"sub":"system:serviceaccount:default:my-sa"}"#);
    let signature = encode_jwt_segment([7_u8; 32]);

    // A header segment the shared coding reads as the cluster's own JOSE header: the parse
    // is past, so whatever refuses the value is not the parse.
    let readable = encode_jwt_segment(
        serde_json::json!({
            "alg": TOKEN_SIGNING_ALGORITHM,
            "kid": key_id,
            "typ": "JWT",
        })
        .to_string(),
    );
    let (status, body) = harness
        .assume(CLUSTER, &format!("{readable}.{claims}.{signature}"))
        .await;
    assert_eq!(
        status, 400,
        "case \"a readable header for a token nobody issued\": expected the token refusal, \
         got {status} {body}"
    );
    assert_ne!(
        body["message"].as_str(),
        Some(PARSE_MESSAGE),
        "case \"a readable header for a token nobody issued\": a header the coding reads \
         is not refused on the parse, got {}",
        body["message"]
    );

    // (case, header segment) — segments the reading cannot turn into a JSON object, each
    // in a padding form the modelled pattern admits.
    let unreadable: &[(&str, String)] = &[
        (
            "a header segment that is not JSON",
            encode_jwt_segment("not json at all"),
        ),
        (
            "a header segment that is a JSON array",
            encode_jwt_segment(r#"["alg","kid"]"#),
        ),
        (
            "a surplus-padded segment of arbitrary characters",
            "abcd====".to_string(),
        ),
        (
            "a header object cut short, then padded",
            format!("{}=", &readable[..readable.len() - 2]),
        ),
    ];

    for (case, header) in unreadable {
        let (status, body) = harness
            .assume(CLUSTER, &format!("{header}.{claims}.{signature}"))
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the token refusal, got {status} {body}"
        );
        assert_eq!(
            body["message"].as_str(),
            Some(PARSE_MESSAGE),
            "case {case:?}: expected the one parse refusal, got {}",
            body["message"]
        );
    }
}
