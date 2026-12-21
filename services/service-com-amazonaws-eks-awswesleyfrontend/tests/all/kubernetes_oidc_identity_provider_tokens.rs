// SPDX-License-Identifier: CC0-1.0

//! A value an associated identity provider did not SIGN, presented at the Kubernetes API
//! server a cluster publishes.
//!
//! The RULE under test: **a value presented at that address authenticates nobody unless an
//! identity provider the cluster's control plane associated really signed it — the key set
//! the issuer publishes is read and the token verified against it — so a claim set alone is
//! not a credential: a cluster that associated no provider at all, an issuer no
//! configuration of the cluster carries, a configuration whose association has not
//! completed, an issuer that publishes no key set this emulator can read, a value that is
//! no token, an unsecured one and one presented under an algorithm no signature is checked
//! under are each refused `401 Unauthorized`.**
//!
//! The suite asserts that over a TABLE whose rows differ along which part of the presented
//! value, or of the cluster's own state, says so. The POSITIVE half of the rule — the
//! identity a token the provider DID sign is served as, the claims and prefixes it is read
//! under, and the RBAC decision taken over it — needs a provider that mints tokens and
//! publishes the keys they are verified against, which is a second service, so it lives in
//! the router's own target
//! (`core/router/tests/all/eks_cluster_api_admits_an_associated_identity_providers_id_token.rs`).
//!
//! The control plane is driven over the same `MultiServiceRouter` the production binary
//! mounts, and the client is the raw, kubeconfig-built one `kubernetes_api.rs` dials with —
//! so what is asserted is what a `kubectl` configured with such a token observes.

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};

use crate::certificate_authority::REGION;
use crate::kubernetes_api::{base64url, dial_with, ApiAnswer, Kubeconfig};
use crate::kubernetes_cluster_resources::published_cluster;
use crate::wire::{call, encode_label};
use service_com_amazonaws_eks_awswesleyfrontend::state::{
    ComAmazonawsEksAwswesleyfrontendState, CONFIG_STATUS_CREATING,
};
use smithy_server_runtime::MultiServiceRouter;

/// How long a polled condition is given before the case fails. Generous: the one span
/// these cases wait out is the service's own association span, and nothing here measures
/// elapsed time.
const DEADLINE: Duration = Duration::from_secs(60);

/// How often a polled condition is looked at again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The namespace the reads below address.
const NAMESPACE: &str = "default";

/// The client the provider issues its tokens for, which is the `clientId` every
/// configuration here is associated with — "this is also known as audience"
/// (`OidcIdentityProviderConfigRequest$clientId`).
const CLIENT_ID: &str = "kubernetes-cluster-clients";

/// The issuer the cluster of this suite associates, and one it never did.
const ASSOCIATED_ISSUER: &str = "https://oidc.example.com/realms/platform";
const UNKNOWN_ISSUER: &str = "https://another.example.com";

/// The collection every row reads, which the published `view` ClusterRole may read — so a
/// row that is refused is refused for the credential it presented and not for the verb.
fn config_maps_path() -> String {
    format!("/api/v1/namespaces/{NAMESPACE}/configmaps")
}

/// The instant `offset` seconds from now, as a JWT NumericDate.
fn unix_seconds(offset: i64) -> i64 {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|since| i64::try_from(since.as_secs()).unwrap_or(i64::MAX))
        .unwrap_or_default();
    now + offset
}

/// A compact token of `claims`, written under the algorithm `algorithm` and carrying
/// `signature` as its third segment — the two parts of a token that say it was SIGNED at
/// all.
fn signed_token(algorithm: &str, claims: &Value, signature: &str) -> String {
    let header = json!({ "alg": algorithm, "kid": "oidc-signing-key-1", "typ": "JWT" });
    format!(
        "{}.{}.{}",
        base64url(header.to_string().as_bytes()),
        base64url(claims.to_string().as_bytes()),
        base64url(signature.as_bytes())
    )
}

/// The claim set of an ID token of `issuer`, issued for [`CLIENT_ID`] and inside its own
/// window — everything an issuer's token carries except the signature of the issuer itself.
fn claims(issuer: &str) -> Value {
    json!({
        "iss": issuer,
        "aud": CLIENT_ID,
        "exp": unix_seconds(3_600),
        "iat": unix_seconds(-60),
        "sub": "engineer-1",
        "email": "engineer-1@example.com",
    })
}

/// A well-formed ID token of `issuer`, signed by nobody this emulator can ask about.
fn unverifiable_token(issuer: &str) -> String {
    signed_token("RS256", &claims(issuer), "a-signature-nothing-published")
}

/// Associate an OIDC identity provider with `cluster` and wait for the association to
/// complete, which is when the cluster trusts the issuer.
async fn associated_provider(
    router: &MultiServiceRouter,
    case: &str,
    cluster: &str,
    name: &str,
    issuer: &str,
) {
    let associated = call(
        router,
        REGION,
        "POST",
        &format!(
            "/clusters/{}/identity-provider-configs/associate",
            encode_label(cluster)
        ),
        &json!({
            "oidc": {
                "identityProviderConfigName": name,
                "issuerUrl": issuer,
                "clientId": CLIENT_ID,
            },
        })
        .to_string(),
    )
    .await;
    assert_eq!(
        associated.status, 200,
        "case {case:?}: expected the association to be accepted, got {associated:?}"
    );
    let deadline = Instant::now() + DEADLINE;
    loop {
        let described = call(
            router,
            REGION,
            "POST",
            &format!(
                "/clusters/{}/identity-provider-configs/describe",
                encode_label(cluster)
            ),
            &json!({ "identityProviderConfig": { "type": "oidc", "name": name } }).to_string(),
        )
        .await;
        if described.body["identityProviderConfig"]["oidc"]["status"] == json!("ACTIVE") {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the clock owes {name:?} ACTIVE, got {described:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// One read of the collection above, presenting `token` as the bearer credential.
async fn as_token(config: &Kubeconfig, case: &str, token: &str) -> ApiAnswer {
    dial_with(
        config,
        case,
        "GET",
        &config_maps_path(),
        "application/json",
        Some(&format!("Bearer {token}")),
        None,
    )
    .await
}

#[tokio::test]
async fn a_value_an_associated_provider_did_not_sign_authenticates_nobody() {
    // A cluster that has associated NO provider at all: there is no issuer whose tokens it
    // trusts, so even a well-formed one names nobody.
    let (_router, _engine, bare) = published_cluster("oidc-unassociated").await;
    let answered = as_token(
        &bare,
        "a cluster that associated no provider at all",
        &unverifiable_token(ASSOCIATED_ISSUER),
    )
    .await;
    assert_eq!(
        answered.status, 401,
        "case \"a cluster that associated no provider at all\": expected the request to \
         authenticate nobody, got {answered:?}"
    );

    let cluster = "oidc-refusal-cluster";
    let (router, engine, config) = published_cluster(cluster).await;
    associated_provider(
        &router,
        "the associated provider",
        cluster,
        "corporate",
        ASSOCIATED_ISSUER,
    )
    .await;

    // (the case, the value presented)
    let rows: [(&str, String); 5] = [
        (
            "an issuer that publishes no key set this emulator can read",
            unverifiable_token(ASSOCIATED_ISSUER),
        ),
        (
            "an issuer no configuration of this cluster carries",
            unverifiable_token(UNKNOWN_ISSUER),
        ),
        (
            // The algorithms a provider signs an ID token under are the ones a signature is
            // verifiable under; a symmetric one is not among them.
            "a token presented under an algorithm no signature is checked under",
            signed_token("HS256", &claims(ASSOCIATED_ISSUER), "a-shared-secret-tag"),
        ),
        (
            "an unsecured token no issuer signed at all",
            signed_token("RS256", &claims(ASSOCIATED_ISSUER), ""),
        ),
        (
            "a value that is no token at all",
            "not-a-json-web-token".to_string(),
        ),
    ];
    for (case, presented) in rows {
        let answered = as_token(&config, case, &presented).await;
        assert_eq!(
            answered.status, 401,
            "case {case:?}: expected the request to authenticate nobody, got {answered:?}"
        );
    }

    // And a configuration whose association has NOT completed is a provider the cluster does
    // not trust yet. The configuration is taken back to the status the associate leaves it
    // in through this crate's own `state` module, the way the sibling suites write what
    // another service reports — so the case is decided by the status rather than by how fast
    // the host ran.
    {
        let store = engine.state::<ComAmazonawsEksAwswesleyfrontendState>();
        let mut guard = store.lock();
        let record = guard
            .clusters
            .get_mut(&(REGION.to_string(), cluster.to_string()))
            .and_then(|cluster| cluster.identity_provider_configs.get_mut("corporate"))
            .expect("setup: the configuration was associated above");
        record.status = CONFIG_STATUS_CREATING.to_string();
        record.active_at = None;
    }
    let case = "a configuration still associating";
    let answered = as_token(&config, case, &unverifiable_token(ASSOCIATED_ISSUER)).await;
    assert_eq!(
        answered.status, 401,
        "case {case:?}: a provider the cluster does not trust yet authenticates nobody, got \
         {answered:?}"
    );
}
