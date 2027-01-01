// SPDX-License-Identifier: CC0-1.0

//! The issuer EACH operation that answers with a Cluster announces, dialled back VERBATIM at
//! the authority that very answer named.
//!
//! RULE under test: `Cluster$identity.oidc.issuer` — "the issuer URL for the OIDC identity
//! provider" (`smithy_query(query="shape", shape="OIDC")`) — is the URL its reader
//! FETCHES, and IAM reads the document under it to register the cluster's OpenID Connect
//! provider. So whichever operation answers with a Cluster publishes ONE authority — an
//! ADDRESS THIS EMULATOR ANSWERS ON, the `host[:port]` of the endpoint the create reached —
//! and the provider's documents answer AT that authority: a GET of
//! `<issuer>/.well-known/openid-configuration` addressed as the member published it answers
//! `200` with a document naming that same issuer and advertising a key set under the same
//! authority, and that key set answers `200` too. Before there is a control plane there is no
//! provider, so a cluster announces no identity at all until it has one.
//!
//! The rows differ along what the rule generalises over: WHICH operation answered with the
//! Cluster whose issuer is then dialled — the read path and the teardown path, the two
//! answers a relying party takes the member out of — and the FORM of the address the
//! announcement is rooted at: a loopback literal with a port (announced under the name every
//! resolver answers for that interface), a bracketed IPv6 literal, which no client dials a
//! name at and which is therefore announced under that same name, and a name an operator
//! serves this emulator under.
//!
//! Beside the three suites that share this member: `oidc_issuer_authority_grammar.rs` holds
//! the published STRING to its grammar without fetching it,
//! `cluster_oidc_issuer_is_an_address_this_emulator_answers_on.rs` fetches the issuer the
//! READ announces on an emulator served at each address, and
//! `cluster_oidc_provider_documents.rs` covers the documents' CONTENTS. What this one adds
//! is the pairing of the two halves per OPERATION: the string each separate Cluster-carrying
//! answer published is the one dialled, so an announcement that only one of those answers
//! gets right is a failure here.
//!
//! Nothing waits a span out: the issuer is reported once the control plane behind the cluster
//! is provisioned, which is reached by LOOKING AGAIN through the shared `read_until`.

use serde_json::Value;
use smithy_server_runtime::{EndpointUrl, MultiServiceRouter};

use crate::cluster_oidc_provider_documents::{fetch, DISCOVERY_PATH};
use crate::kubernetes_api::emulator_with_pod_identity;
use crate::wire::{call, call_at_host, encode_label, read_until, Answer};

/// The Region every request here is signed for.
const REGION: &str = "us-west-2";

/// One row: where the announced address comes from, and the `host[:port]` every answer of
/// that cluster must publish its issuer under.
struct Row {
    case: &'static str,
    /// The `host[:port]` the create itself is addressed at, or `None` for a create that
    /// states none, where the address this process is served at decides.
    reached: Option<&'static str>,
    /// The base this emulator is served at, or `None` for one served nowhere of its own.
    served: Option<&'static str>,
    /// The authority the published issuer must carry and be served at.
    authority: &'static str,
}

/// The rows; see the module docs for what they span.
const ROWS: &[Row] = &[
    Row {
        case: "a create addressed at a loopback literal with a port",
        reached: Some("127.0.0.1:45923"),
        served: None,
        authority: "localhost:45923",
    },
    Row {
        case: "a create addressed at a bracketed IPv6 literal, which no client dials a name at",
        reached: Some("[::1]:9443"),
        served: None,
        authority: "localhost:9443",
    },
    Row {
        case: "a create that states no address, on an emulator served under an operator's name",
        reached: None,
        served: Some("https://emulator.test:8443"),
        authority: "emulator.test:8443",
    },
];

/// The smallest `CreateCluster` body this service accepts.
fn minimal_request(name: &str) -> Value {
    serde_json::json!({
        "name": name,
        "roleArn": "arn:aws:iam::000000000000:role/eksClusterRole",
        "resourcesVpcConfig": { "subnetIds": ["subnet-11111111", "subnet-22222222"] },
    })
}

/// `CreateCluster`, addressed at `reached` when the row names one — which endpoint of this
/// emulator the create arrived on is where the announcement is rooted.
async fn create_cluster(router: &MultiServiceRouter, reached: Option<&str>, name: &str) -> Answer {
    let body = minimal_request(name).to_string();
    match reached {
        Some(host) => call_at_host(router, host, REGION, "POST", "/clusters", &body).await,
        None => call(router, REGION, "POST", "/clusters", &body).await,
    }
}

/// `DescribeCluster` — the read path a relying party takes the issuer out of.
async fn describe_cluster(router: &MultiServiceRouter, name: &str) -> Answer {
    call(
        router,
        REGION,
        "GET",
        &format!("/clusters/{}", encode_label(name)),
        "",
    )
    .await
}

/// `DeleteCluster` — the teardown path, which answers with the same Cluster projection and is
/// where a client reads the issuer to deregister the provider it registered.
async fn delete_cluster(router: &MultiServiceRouter, name: &str) -> Answer {
    call(
        router,
        REGION,
        "DELETE",
        &format!("/clusters/{}", encode_label(name)),
        "",
    )
    .await
}

/// The `identity.oidc.issuer` of an answer that carries a Cluster.
fn issuer_of(case: &str, what: &str, answer: &Answer) -> String {
    answer.cluster()["identity"]["oidc"]["issuer"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case:?}: {what} must publish identity.oidc.issuer, got {answer:?}")
        })
        .to_string()
}

/// The authority of an announced `https` URL and the path under it, read the way a relying
/// party that dials the member and appends the discovery path reads them.
fn authority_and_path(case: &str, what: &str, issuer: &str) -> (String, String) {
    let rest = issuer.strip_prefix("https://").unwrap_or_else(|| {
        panic!("case {case:?}: {what} must publish an https URL, got {issuer:?}")
    });
    let slash = rest.find('/').unwrap_or_else(|| {
        panic!("case {case:?}: {what} must publish a URL carrying a path, got {issuer:?}")
    });
    (rest[..slash].to_string(), rest[slash..].to_string())
}

/// Hold ONE announced issuer to the rule: it names `authority`, and both documents of the
/// provider it names answer there when dialled exactly as published.
///
/// The key set is held to being SERVED under the same authority and to having the shape of a
/// key set; WHICH keys it carries belongs to the cluster's provider rather than to its
/// address, so that is `cluster_oidc_provider_documents.rs`'s subject and the one assertion
/// this suite makes about it is made of the live cluster by the caller.
async fn assert_announced_and_served(
    router: &MultiServiceRouter,
    case: &str,
    what: &str,
    issuer: &str,
    authority: &str,
) -> Value {
    let (announced, path) = authority_and_path(case, what, issuer);
    assert_eq!(
        announced, authority,
        "case {case:?}: {what} must announce an address this emulator answers on, got \
         {issuer:?}"
    );
    assert!(
        path.starts_with("/id/"),
        "case {case:?}: {what} must publish the issuer under /id/<id>, got {issuer:?}"
    );

    // Dialled VERBATIM: the member's own URL, which is what a relying party following it
    // sends, must answer the provider's discovery document for that very issuer.
    let discovery = fetch(router, case, &format!("{issuer}{DISCOVERY_PATH}")).await;
    assert_eq!(
        discovery.status, 200,
        "case {case:?}: the issuer {what} announced must serve its discovery document, got \
         {discovery:?}"
    );
    assert_eq!(
        discovery.body["issuer"],
        Value::String(issuer.to_string()),
        "case {case:?}: the document must name the issuer it was fetched under, got {:?}",
        discovery.body
    );

    // ...and the key set it advertises must sit under the SAME authority and answer there,
    // because that is the second fetch every token verifier makes.
    let jwks_uri = discovery.body["jwks_uri"]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: the document must advertise a jwks_uri, got {:?}",
                discovery.body
            )
        })
        .to_string();
    assert!(
        jwks_uri.starts_with(&format!("https://{authority}/")) && jwks_uri.starts_with(issuer),
        "case {case:?}: the key set of the issuer {what} announced must sit under it, got \
         {jwks_uri:?}"
    );
    let key_set = fetch(router, case, &jwks_uri).await;
    assert_eq!(
        key_set.status, 200,
        "case {case:?}: the advertised key set must be served at {jwks_uri}, got {key_set:?}"
    );
    assert!(
        key_set.body["keys"].is_array(),
        "case {case:?}: the address advertised as the key set must answer one, got {:?}",
        key_set.body
    );
    key_set.body
}

/// RULE: see the module docs — every answer that carries a Cluster announces one authority,
/// an address this emulator answers on, and the provider it announces is served under it.
#[tokio::test]
async fn every_cluster_answers_issuer_is_served_at_the_authority_it_announces() {
    for (index, row) in ROWS.iter().enumerate() {
        let Row {
            case,
            reached,
            served,
            authority,
        } = row;
        let (case, authority) = (*case, *authority);
        let (mut router, _engine) = emulator_with_pod_identity();
        if let Some(base) = served {
            router.set_url_base(
                EndpointUrl::parse(base).expect("the test base is a bare https URL"),
            );
        }
        let name = format!("issuer-served-{index}");

        let created = create_cluster(&router, *reached, &name).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected 200 from CreateCluster, got {created:?}"
        );
        // A cluster with no control plane yet has no provider to serve, so it announces no
        // identity at all rather than an address nothing answers at.
        assert!(
            created.cluster()["identity"].is_null(),
            "case {case:?}: a cluster still being created announces no identity, got {created:?}"
        );

        // The READ path: the issuer that answer published, dialled as it published it.
        let described = read_until(
            case,
            "the cluster to report the identity its control plane issues tokens under",
            || describe_cluster(&router, &name),
            |answer| answer.cluster()["identity"]["oidc"]["issuer"].is_string(),
        )
        .await;
        let from_read = issuer_of(case, "DescribeCluster", &described);
        let published_keys =
            assert_announced_and_served(&router, case, "DescribeCluster", &from_read, authority)
                .await;
        // The provider of a LIVE cluster publishes the one key its Kubernetes API server signs
        // projected tokens with, so what answers at the announced address is that cluster's own
        // key set rather than an empty document.
        assert!(
            published_keys["keys"]
                .as_array()
                .is_some_and(|keys| keys.len() == 1),
            "case {case:?}: the key set served under the announced issuer carries the cluster's \
             one signing key, got {published_keys:?}"
        );

        // The TEARDOWN path: the Cluster the delete answers with publishes the same string,
        // and that string is served too — a client that deregisters the provider it
        // registered reads the member out of THIS answer.
        let deleted = delete_cluster(&router, &name).await;
        assert_eq!(
            deleted.status, 200,
            "case {case:?}: expected 200 from DeleteCluster, got {deleted:?}"
        );
        let from_delete = issuer_of(case, "DeleteCluster", &deleted);
        assert_eq!(
            from_delete, from_read,
            "case {case:?}: DeleteCluster must publish the issuer the cluster announced, got \
             {from_delete:?}"
        );
        assert_announced_and_served(&router, case, "DeleteCluster", &from_delete, authority).await;
    }
}
