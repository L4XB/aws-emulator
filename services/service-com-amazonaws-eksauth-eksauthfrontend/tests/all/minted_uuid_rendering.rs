// SPDX-License-Identifier: CC0-1.0

//! ONE rendering of a minted UUID, on both values this service writes one into.
//!
//! This crate mints a version-4 UUID twice: the random tail of the session name in
//! `assumedRoleUser.assumeRoleId` (`eks-<clustername>-<podname>-<random UUID>`, as the
//! model documents the member), and the `jti` claim of every projected service account
//! token the emulated cluster issues. Both now take their LAYOUT from
//! `service_common::uuid_from_random_bytes` — the workspace's one rendering of 16 opaque
//! bytes as such a UUID — over this crate's own minted bytes, so the version and variant
//! bits and the `8-4-4-4-12` group boundaries are spelled out in a single place.
//!
//! Each row is proved by RE-RENDERING: the value's own 32 hexadecimal digits are read back
//! as 16 bytes and handed to the shared renderer, which must write exactly the value
//! again. That is the test that the text came out of that renderer's image rather than out
//! of a second copy of the masks. The rows span the class the rule generalises over — the
//! cluster, namespace, service account and pod the value is minted for, both values a
//! minted UUID appears in, and repeated mints for one pod.

use service_com_amazonaws_eksauth_eksauthfrontend::state::decode_jwt_segment;

use crate::assume_role_for_pod_identity::{Harness, Seed, SEEDS};

/// The 16 bytes behind a UUID written in the canonical hyphenated form: five groups of
/// `8-4-4-4-12` lowercase hexadecimal digits, which is the only form the shared renderer
/// writes. `None` for anything else, so a value in another form fails its case rather
/// than being re-rendered from a guess.
fn uuid_bytes(value: &str) -> Option<[u8; 16]> {
    let groups: Vec<&str> = value.split('-').collect();
    if !groups.iter().map(|group| group.len()).eq([8, 4, 4, 4, 12]) {
        return None;
    }
    let digits = groups.concat();
    if !digits
        .bytes()
        .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
    {
        return None;
    }
    let mut bytes = [0_u8; 16];
    for (index, byte) in bytes.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&digits[index * 2..index * 2 + 2], 16).ok()?;
    }
    Some(bytes)
}

/// Assert that `value` is a UUID the shared renderer could have written: it reads back as
/// 16 bytes, re-renders to exactly itself, and carries the version-4 and variant bits that
/// renderer writes (version 4 in the high nibble of byte 6, variant `0b10` in the high
/// bits of byte 8 — RFC 9562 §4.1-4.2, which is what `uuid::Builder::from_random_bytes`
/// sets).
fn assert_shared_rendering(case: &str, value: &str) {
    let bytes = uuid_bytes(value).unwrap_or_else(|| {
        panic!("case {case:?}: expected a canonical lowercase hyphenated UUID, got {value:?}")
    });
    let rendered = ::service_common::uuid_from_random_bytes(bytes);
    assert_eq!(
        rendered, value,
        "case {case:?}: expected the shared renderer's text for the value's own bytes, got \
         {rendered:?}"
    );
    assert_eq!(
        bytes[6] >> 4,
        4,
        "case {case:?}: expected version 4 in {value:?}, got {:#x}",
        bytes[6]
    );
    assert_eq!(
        bytes[8] >> 6,
        0b10,
        "case {case:?}: expected the RFC 9562 variant in {value:?}, got {:#x}",
        bytes[8]
    );
}

/// The random tail of the session name in `assumedRoleUser.assumeRoleId`, for a successful
/// exchange of `seed`'s token over the real request path.
async fn session_name_uuid(harness: &Harness, seed: &Seed) -> String {
    let token = harness.token(seed);
    let (status, body) = harness.assume(seed.cluster, &token).await;
    assert_eq!(
        status, 200,
        "case {seed:?}: expected HTTP 200, got {status} {body}"
    );
    let assume_role_id = body["assumedRoleUser"]["assumeRoleId"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let session_name = assume_role_id
        .split_once(':')
        .unwrap_or_else(|| panic!("case {seed:?}: no role id in {assume_role_id:?}"))
        .1;
    let prefix = format!("eks-{}-{}-", seed.cluster, seed.pod);
    session_name
        .strip_prefix(&prefix)
        .unwrap_or_else(|| {
            panic!("case {seed:?}: expected session name {prefix}<uuid>, got {session_name:?}")
        })
        .to_string()
}

/// The `jti` claim of a token `seed`'s cluster issues — the other value this crate mints a
/// UUID into.
fn token_jti(harness: &Harness, seed: &Seed) -> String {
    let token = harness.token(seed);
    let segments: Vec<&str> = token.split('.').collect();
    assert_eq!(
        segments.len(),
        3,
        "case {seed:?}: a minted token is three segments, got {token:?}"
    );
    let claims: serde_json::Value = serde_json::from_slice(
        &decode_jwt_segment(segments[1])
            .unwrap_or_else(|| panic!("case {seed:?}: the claim segment is base64url")),
    )
    .unwrap_or_else(|_| panic!("case {seed:?}: the claim segment is JSON"));
    claims["jti"]
        .as_str()
        .unwrap_or_else(|| panic!("case {seed:?}: a minted token carries a jti, got {claims}"))
        .to_string()
}

/// Both minted UUIDs, for every seeded association: each is in the shared renderer's
/// image, and the operation still answers 200 for every row.
#[tokio::test]
async fn every_minted_uuid_is_the_shared_rendering_of_its_own_bytes() {
    let harness = Harness::seeded();

    for seed in SEEDS {
        let session_uuid = session_name_uuid(&harness, seed).await;
        assert_shared_rendering(
            &format!("the session name of {seed:?}"),
            &session_uuid,
        );

        let jti = token_jti(&harness, seed);
        assert_shared_rendering(&format!("the jti of a token for {seed:?}"), &jti);
    }
}

/// Minting is still per call, not derived from the request: two exchanges for the same pod
/// render two different UUIDs, and two tokens for it carry two different `jti` claims —
/// each of them in the shared renderer's image.
#[tokio::test]
async fn two_mints_for_one_pod_render_different_uuids() {
    let harness = Harness::seeded();
    let seed = &SEEDS[0];

    let first = session_name_uuid(&harness, seed).await;
    let second = session_name_uuid(&harness, seed).await;
    assert_shared_rendering("the first session name of a repeated exchange", &first);
    assert_shared_rendering("the second session name of a repeated exchange", &second);
    assert_ne!(
        first, second,
        "case \"a repeated exchange for one pod\": expected two different session UUIDs, got \
         {first:?} twice"
    );

    let first_jti = token_jti(&harness, seed);
    let second_jti = token_jti(&harness, seed);
    assert_shared_rendering("the jti of the first of two tokens", &first_jti);
    assert_shared_rendering("the jti of the second of two tokens", &second_jti);
    assert_ne!(
        first_jti, second_jti,
        "case \"two tokens for one pod\": expected two different jti claims, got \
         {first_jti:?} twice"
    );
}
