// SPDX-License-Identifier: CC0-1.0

//! ONE predicate, ONE verdict: whether the `kid` a presented token's JOSE header names is
//! a key the ADDRESSED cluster's OIDC provider publishes.
//!
//! The cluster's own verification is where that predicate is decided, and it answers it
//! with a verdict of its own — distinct from the verdict for a value that cluster has no
//! record of issuing, because the two name different things to fix:
//!
//! * a `kid` the addressed cluster does not publish is a defect of the token's HEADER, so
//!   it is reported on the header layer every unresolvable key id is reported on ->
//!   "The token included in the request has invalid header - kid.";
//! * a value whose header DOES name that cluster's key but which the cluster never issued
//!   reached no claim, so it is refused on the rule it broke -> "The service account token
//!   is invalid: it must be a token the cluster issued for the audience …".
//!
//! Both are HTTP 400 `InvalidTokenException`, so what tells them apart — and what a
//! caller can act on — is the message. The suite pins both halves: over the wire, where the
//! messages must stay two sentences, and at the verification seam itself, where the two
//! verdicts must stay two values (no test pinned that seam before, so the catch-all it
//! used to return was invisible).
//!
//! The rows span what the rule generalises over: which cluster issued the token and which
//! one is addressed, whether the addressed cluster happens to hold an association for the
//! identity the token names (so a skipped check would answer success or not-found instead),
//! whether anything issued the value at all, and every other verdict the same seam
//! reaches (a claim, the clock, a value that was altered) — which the key check must not
//! shadow. They are driven over the real request path through the harness
//! `tests/all/assume_role_for_pod_identity.rs` owns.

use std::time::{Duration, SystemTime};

use service_com_amazonaws_eksauth_eksauthfrontend::state::{
    encode_jwt_segment, parse_service_account_token, service_state, ServiceAccountTokenRequest,
    TokenRejection, PODS_AUDIENCE,
};

use crate::assume_role_for_pod_identity::{Harness, Seed, SEEDS};
use crate::rejection_errors::token_for_key;

/// The two seeded clusters: each publishes a key the other one does not.
const CLUSTER: &str = SEEDS[0].cluster;
const OTHER_CLUSTER: &str = SEEDS[3].cluster;

/// The header layer's sentence: the one member the caller must change.
const KID_HEADER_REFUSAL: &str = "The token included in the request has invalid header - kid.";

/// The sentence a value the addressed cluster has no record of issuing is refused with.
fn unissued_refusal() -> String {
    format!(
        "The service account token is invalid: it must be a token the cluster issued for \
         the audience {PODS_AUDIENCE}."
    )
}

/// The cluster a token issued by `cluster` is presented to in these rows: the other
/// seeded cluster, whose OIDC provider publishes a different key.
fn addressed_elsewhere(cluster: &str) -> &'static str {
    if cluster == CLUSTER {
        OTHER_CLUSTER
    } else {
        CLUSTER
    }
}

/// `<status> <shape>`, the message, and the raw body of one exchange attempt. The coral
/// suffix a real service appends to `x-amzn-errortype` names the same shape, so the shape
/// name is what is compared.
async fn attempt(harness: &Harness, cluster: &str, token: &str) -> (String, String, String) {
    let (status, errortype, raw) = harness
        .send(cluster, serde_json::json!({ "token": token }))
        .await;
    let shape = errortype.as_deref().unwrap_or("<no errortype header>");
    let shape = shape.split(':').next().unwrap_or(shape).to_string();
    let parsed: serde_json::Value = serde_json::from_str(&raw).unwrap_or(serde_json::Value::Null);
    let message = parsed["message"].as_str().unwrap_or_default().to_string();
    (format!("{status} {shape}"), message, raw)
}

/// OVER THE WIRE: a token whose `kid` names a key the addressed cluster does not publish
/// is answered on the header layer, whichever cluster issued it and whatever the addressed
/// cluster holds for the identity it names.
#[tokio::test]
async fn a_kid_the_addressed_cluster_does_not_publish_is_the_kid_header_refusal() {
    let harness = Harness::seeded();

    // (case, token, the cluster the request addresses)
    let mut rows: Vec<(String, String, &str)> = Vec::new();
    for seed in SEEDS {
        let addressed = addressed_elsewhere(seed.cluster);
        rows.push((
            format!(
                "the {}/{} token of {} presented to {addressed}",
                seed.namespace, seed.service_account, seed.cluster
            ),
            harness.token(seed),
            addressed,
        ));
    }
    // A value nothing issued, carrying the key id the OTHER cluster really publishes: the
    // key id resolves against the key material the SERVICE holds, so only the addressed
    // cluster's own verification can refuse it — and it refuses it on the header, not as a
    // value it never issued.
    for cluster in [CLUSTER, OTHER_CLUSTER] {
        let elsewhere = addressed_elsewhere(cluster);
        rows.push((
            format!("an unissued value carrying {elsewhere}'s published kid, sent to {cluster}"),
            token_for_key(&harness.signing_key_id(elsewhere)),
            cluster,
        ));
    }
    // A key id in the form every key id takes that NO cluster publishes: the same
    // predicate, so the same sentence.
    for cluster in [CLUSTER, OTHER_CLUSTER] {
        rows.push((
            format!("a key id no cluster publishes, sent to {cluster}"),
            token_for_key(&encode_jwt_segment([0x5a_u8; 32])),
            cluster,
        ));
    }

    for (case, token, cluster) in &rows {
        let (verdict, message, body) = attempt(&harness, cluster, token).await;
        assert_eq!(
            verdict, "400 InvalidTokenException",
            "case {case:?}: expected the modelled token refusal, got {verdict:?} {body}"
        );
        assert_eq!(
            message, KID_HEADER_REFUSAL,
            "case {case:?}: expected the kid header refusal, got {message:?}"
        );
        // `token` is @sensitive: no part of the presented value may come back.
        assert!(
            !body.contains(token.as_str()),
            "case {case:?}: the token value reached the response {body}"
        );
    }
}

/// OVER THE WIRE, the other half: a value carrying the ADDRESSED cluster's own published
/// `kid` is judged against that cluster's record instead, so it gets the other sentence —
/// and a token the cluster really issued still exchanges, so the single check refuses
/// nothing it should admit.
#[tokio::test]
async fn the_addressed_cluster_s_own_kid_is_judged_against_its_record_instead() {
    let harness = Harness::seeded();

    for seed in SEEDS {
        let case = format!(
            "an unissued value carrying {}'s own kid, for {}/{}",
            seed.cluster, seed.namespace, seed.service_account
        );
        let unissued = token_for_key(&harness.signing_key_id(seed.cluster));
        let (verdict, message, body) = attempt(&harness, seed.cluster, &unissued).await;
        assert_eq!(
            verdict, "400 InvalidTokenException",
            "case {case:?}: expected the modelled token refusal, got {verdict:?} {body}"
        );
        assert_eq!(
            message,
            unissued_refusal(),
            "case {case:?}: expected the unissued-value refusal, got {message:?}"
        );
        assert_ne!(
            message, KID_HEADER_REFUSAL,
            "case {case:?}: the two refusals must stay two sentences, got {message:?}"
        );

        let issued = harness.token(seed);
        let (status, parsed) = harness.assume(seed.cluster, &issued).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the token {} really issued must still exchange, got \
             {status} {parsed}",
            seed.cluster
        );
    }
}

/// A token request for `seed` with the audience and window stated, so a row can present a
/// token that is defective at a layer BEYOND the key id.
fn token_request(
    seed: &Seed,
    audience: &[&str],
    issued_at: SystemTime,
    expires_at: SystemTime,
) -> ServiceAccountTokenRequest {
    let mut request =
        ServiceAccountTokenRequest::for_pod(seed.namespace, seed.service_account, seed.pod);
    request.audience = audience.iter().map(|value| value.to_string()).collect();
    request.issued_at = issued_at;
    request.expires_at = expires_at;
    request
}

/// What `cluster`'s verification answers for `token`: who it names, or the verdict it was
/// refused on.
fn verdict_of(harness: &Harness, cluster: &str, token: &str) -> Result<String, TokenRejection> {
    let headers = parse_service_account_token(token).expect("the row presents a readable JWT");
    let state = service_state(&*harness.engine).expect("the engine carries this service's state");
    let guard = state.lock();
    guard
        .cluster(cluster)
        .unwrap_or_else(|| panic!("cluster {cluster} is seeded"))
        .verify_service_account_token(token, &headers, SystemTime::now())
        .map(|identity| format!("{}/{}", identity.namespace, identity.service_account))
}

/// AT THE SEAM: every verdict the verification reaches is its own value, so the key
/// publication failure is told apart from a value the cluster never issued — and from the
/// claim and clock verdicts it must not shadow.
#[test]
fn the_verification_seam_answers_a_distinct_verdict_for_an_unpublished_key() {
    let harness = Harness::seeded();
    let seed = &SEEDS[0];
    let elsewhere = addressed_elsewhere(seed.cluster);
    let other_seed = &SEEDS[3];
    let now = SystemTime::now();
    let hour = Duration::from_secs(60 * 60);

    // A token this cluster issued whose characters were changed: its header still names
    // this cluster's key, so the altered VALUE is what fails.
    let altered = {
        let issued = harness.token(seed);
        let mut segments: Vec<&str> = issued.split('.').collect();
        let signature = encode_jwt_segment([0x11_u8; 32]);
        segments.pop();
        format!("{}.{signature}", segments.join("."))
    };

    // (case, cluster, token, the verdict the seam must reach)
    let rows: Vec<(&str, &str, String, Result<String, TokenRejection>)> = vec![
        (
            "the token this cluster issued",
            seed.cluster,
            harness.token(seed),
            Ok(format!("{}/{}", seed.namespace, seed.service_account)),
        ),
        (
            "a token the other cluster issued for the same identity",
            seed.cluster,
            harness.token(other_seed),
            Err(TokenRejection::UnpublishedKey),
        ),
        (
            "an unissued value carrying the other cluster's published kid",
            seed.cluster,
            token_for_key(&harness.signing_key_id(elsewhere)),
            Err(TokenRejection::UnpublishedKey),
        ),
        (
            "an unissued value carrying a key id no cluster publishes",
            seed.cluster,
            token_for_key(&encode_jwt_segment([0x5a_u8; 32])),
            Err(TokenRejection::UnpublishedKey),
        ),
        (
            "an unissued value carrying this cluster's own kid",
            seed.cluster,
            token_for_key(&harness.signing_key_id(seed.cluster)),
            Err(TokenRejection::Invalid),
        ),
        (
            "a token this cluster issued whose characters were changed",
            seed.cluster,
            altered,
            Err(TokenRejection::Invalid),
        ),
        (
            "a token this cluster issued to another audience",
            seed.cluster,
            harness.token_request(
                seed.cluster,
                token_request(seed, &["sts.amazonaws.com"], now, now + hour),
            ),
            Err(TokenRejection::WRONG_AUDIENCE),
        ),
        (
            "a token this cluster issued whose window has closed",
            seed.cluster,
            harness.token_request(
                seed.cluster,
                token_request(seed, &[PODS_AUDIENCE], now - hour, now - Duration::from_secs(60)),
            ),
            Err(TokenRejection::Expired),
        ),
        (
            "a token this cluster issued whose window has not opened",
            seed.cluster,
            harness.token_request(
                seed.cluster,
                token_request(seed, &[PODS_AUDIENCE], now + hour, now + hour + hour),
            ),
            Err(TokenRejection::NOT_YET_ISSUED),
        ),
    ];

    for (case, cluster, token, expected) in &rows {
        let actual = verdict_of(&harness, cluster, token);
        assert_eq!(
            actual, *expected,
            "case {case:?} against cluster {cluster:?}: expected {expected:?}, got {actual:?}"
        );
    }

    // The two refusals a `kid` and a value reach are two values, which is the distinction
    // the header layer and the record layer are reported from.
    assert_ne!(
        TokenRejection::UnpublishedKey,
        TokenRejection::Invalid,
        "an unpublished key and a value the cluster never issued are different refusals"
    );
}
