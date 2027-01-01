// SPDX-License-Identifier: CC0-1.0

//! The GRAMMAR of the issuer every cluster-returning response publishes, and that one
//! cluster publishes one issuer however often and through whichever call it is read.
//!
//! RULE under test: `Cluster$identity.oidc.issuer` — "the issuer URL for the OIDC identity
//! provider" (`smithy_query(query="shape", shape="OIDC")`) — is an address a relying party
//! FETCHES: IAM reads `<issuer>/.well-known/openid-configuration` to register the cluster's
//! OpenID Connect provider, and a holder of a projected service account token reads it to
//! verify that token. So the member is an `https` URL whose AUTHORITY is an ADDRESS THIS
//! EMULATOR ANSWERS ON — the `host[:port]` of the endpoint the create reached, with no
//! userinfo, no query, no fragment and no label composed onto the host — and whose PATH is
//! exactly `/id/` and the cluster's 32 UPPER-case hex resource id
//! (`https://oidc.eks.<region>.amazonaws.com/id/<32 hex>` on AWS, a host AWS itself resolves
//! and serves those documents at). A host no client can dial a name or an address at (a
//! wildcard bind, a bracketed IPv6 literal, a host AWS serves its own endpoints at)
//! contributes the name reserved for the loopback interface instead.
//!
//! The value is derived ONCE, by the create, and stored on the record, so every call that
//! answers with a Cluster publishes the same string: this suite reads it back through the
//! reads a client makes (`DescribeCluster`, repeatedly) and through the Cluster projection
//! `DeleteCluster` answers with, because a client registers the issuer it read in one call
//! and then compares it with the one another call reports. The member is reported from the
//! moment the control plane behind the cluster is provisioned, which is why the first read
//! is polled for it.
//!
//! The rows differ along what the rule generalises over: WHERE the endpoint address comes
//! from (the address the create itself reached, and the address this process is served at
//! when the create states none) and the FORM that address takes — a loopback literal with a
//! port, a loopback name on another port, a name an operator serves the emulator under, a
//! bracketed IPv6 literal and a wildcard bind (two hosts no client dials a name at, so
//! the loopback name stands for them) — plus the boundary where this emulator is served
//! nowhere and states no address of its own, where the host such a deployment reports for
//! itself stands.
//!
//! What the two suites beside it cover: `cluster_oidc_provider_documents.rs` the CONTENTS
//! of the documents published under the issuer, and
//! `cluster_oidc_issuer_is_an_address_this_emulator_answers_on.rs` that a fetch of the
//! published URL is served. This one is the GRAMMAR and the STABILITY of the string itself.
//!
//! Nothing here waits a span out: the issuer is read once the control plane is provisioned,
//! which is reached by LOOKING AGAIN through the shared `read_until`.

use serde_json::Value;
use smithy_server_runtime::{EndpointUrl, MultiServiceRouter};

use crate::wire::{call, call_at_host, emulator, encode_label, read_until, Answer};

/// The Region every request here is signed for.
const REGION: &str = "us-west-2";

/// How many characters the `/id/` segment of the issuer carries: the cluster's resource id
/// is 32 hex characters (`https://<endpoint>/id/<32 upper-case hex>` here, which is
/// `https://oidc.eks.<region>.amazonaws.com/id/<32 upper-case hex>` on AWS).
const RESOURCE_ID_LENGTH: usize = 32;

/// One row: where the endpoint host comes from and which authority the issuer must carry.
struct Row {
    case: &'static str,
    /// The `host[:port]` the create itself is addressed at, or `None` for a create that
    /// states none — in which case the address this process is served at decides.
    reached: Option<&'static str>,
    /// The base this emulator is served at, or `None` for one served nowhere.
    served: Option<&'static str>,
    /// The authority — the `host[:port]` this emulator answers on — the published issuer
    /// must carry.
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
        case: "a create addressed at the loopback name on another port",
        reached: Some("localhost:9297"),
        served: None,
        authority: "localhost:9297",
    },
    Row {
        case: "a create addressed at a bracketed IPv6 literal",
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
    Row {
        case: "a create that states no address, on an emulator bound to the wildcard address",
        reached: None,
        served: Some("https://0.0.0.0:9297"),
        authority: "localhost:9297",
    },
    Row {
        case: "a create that states no address, on an emulator served nowhere at all",
        reached: None,
        served: None,
        authority: "emulator.invalid",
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

/// `CreateCluster`, addressed at `reached` when the row names one — WHICH endpoint the
/// create arrived on is half of what the rule is about, and the shared harness states none.
async fn create_cluster(router: &MultiServiceRouter, reached: Option<&str>, name: &str) -> Answer {
    let body = minimal_request(name).to_string();
    match reached {
        Some(host) => call_at_host(router, host, REGION, "POST", "/clusters", &body).await,
        None => call(router, REGION, "POST", "/clusters", &body).await,
    }
}

/// `DescribeCluster`.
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

/// `DeleteCluster`, which answers with the same Cluster projection.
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

/// Hold one published issuer to the grammar: scheme, authority and path, each read the way
/// a relying party that dials the member and appends the discovery path reads it.
fn assert_grammar(case: &str, what: &str, issuer: &str, authority: &str) {
    let rest = issuer.strip_prefix("https://").unwrap_or_else(|| {
        panic!("case {case:?}: {what} publishes an https URL, got {issuer:?}")
    });
    let slash = rest.find('/').unwrap_or_else(|| {
        panic!("case {case:?}: {what} publishes a URL carrying a path, got {issuer:?}")
    });
    let (published_authority, path) = rest.split_at(slash);
    assert_eq!(
        published_authority, authority,
        "case {case:?}: {what} must publish the authority {authority:?}, got {issuer:?}"
    );
    // The authority is a `host[:port]` and nothing else: no credential a URL of this member
    // may not carry, and no bracketed literal, which the loopback name stands for instead.
    for forbidden in ['@', '?', '#', '[', ']'] {
        assert!(
            !published_authority.contains(forbidden),
            "case {case:?}: {what} must publish an authority carrying no {forbidden:?}, got \
             {issuer:?}"
        );
    }
    assert!(
        !issuer.contains('?') && !issuer.contains('#'),
        "case {case:?}: {what} must publish no query and no fragment, got {issuer:?}"
    );
    // The PATH: `/id/` and the cluster's 32 UPPER-case hex resource id, and nothing after it.
    let resource_id = path.strip_prefix("/id/").unwrap_or_else(|| {
        panic!("case {case:?}: {what} publishes the issuer under /id/<id>, got {issuer:?}")
    });
    let upper_case_hex = resource_id
        .bytes()
        .all(|byte| byte.is_ascii_digit() || (byte.is_ascii_uppercase() && byte.is_ascii_hexdigit()));
    assert!(
        resource_id.len() == RESOURCE_ID_LENGTH && upper_case_hex,
        "case {case:?}: {what} must publish /id/ and {RESOURCE_ID_LENGTH} upper-case hex \
         characters, got {resource_id:?}"
    );
}

/// RULE: see the module docs — every cluster-returning response publishes an address this
/// emulator answers on over the `/id/<32 upper-case hex>` path, and publishes the same
/// string every time.
#[tokio::test]
async fn every_cluster_response_publishes_an_address_this_emulator_answers_on() {
    for (index, row) in ROWS.iter().enumerate() {
        let Row {
            case,
            reached,
            served,
            authority,
        } = row;
        let (case, authority) = (*case, *authority);
        let mut router = emulator();
        if let Some(base) = served {
            router.set_url_base(
                EndpointUrl::parse(base).expect("the test base is a bare https URL"),
            );
        }
        let name = format!("issuer-grammar-{index}");

        // The create stores the issuer; the member is reported from the moment the control
        // plane behind the cluster is provisioned, so the first read is polled for it.
        let created = create_cluster(&router, *reached, &name).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected 200 from CreateCluster, got {created:?}"
        );

        // THREE reads agree, and each one answers the same string: a client that registered
        // the issuer compares it against what a later read reports.
        let described = read_until(
            case,
            "the cluster to report the identity its control plane issues tokens under",
            || describe_cluster(&router, &name),
            |answer| answer.cluster()["identity"]["oidc"]["issuer"].is_string(),
        )
        .await;
        let published = issuer_of(case, "DescribeCluster", &described);
        assert_grammar(case, "DescribeCluster", &published, authority);
        for attempt in 0..2 {
            let again = describe_cluster(&router, &name).await;
            let value = issuer_of(case, "DescribeCluster", &again);
            assert_eq!(
                value, published,
                "case {case:?}: read {attempt} of DescribeCluster must report the same issuer, \
                 got {value:?}"
            );
            assert_grammar(case, "DescribeCluster", &value, authority);
        }

        // And the DELETE's Cluster projection carries it too, so a client that deregisters
        // the matching provider from the delete response has the string it registered.
        let deleted = delete_cluster(&router, &name).await;
        assert_eq!(
            deleted.status, 200,
            "case {case:?}: expected 200 from DeleteCluster, got {deleted:?}"
        );
        let on_delete = issuer_of(case, "DeleteCluster", &deleted);
        assert_eq!(
            on_delete, published,
            "case {case:?}: DeleteCluster must report the issuer the cluster was created \
             with, got {on_delete:?}"
        );
        assert_grammar(case, "DeleteCluster", &on_delete, authority);
    }
}
