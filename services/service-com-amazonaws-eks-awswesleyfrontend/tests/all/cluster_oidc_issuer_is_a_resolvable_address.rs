// SPDX-License-Identifier: CC0-1.0

//! That the URL a cluster publishes as its OpenID Connect issuer is one THIS EMULATOR
//! SERVES the provider's documents at, whichever way the client addressed the create.
//!
//! RULE under test: `Cluster$identity.oidc.issuer` — "the issuer URL for the OIDC identity
//! provider" (`smithy_query(query="shape", shape="OIDC")`) — is a URL whoever holds it
//! FETCHES: IAM reads `<issuer>/.well-known/openid-configuration` to register the cluster's
//! provider, and a holder of a projected service account token reads it to verify that token
//! offline. Its authority is therefore an ADDRESS THIS EMULATOR ANSWERS ON — the
//! `host[:port]` of the endpoint the create reached — and the documents beneath it are served
//! by PATH, so the URL this emulator publishes is one a relying party reaches the provider's
//! metadata at. Two things cannot appear in that authority:
//!
//! * a label composed onto the host this process answers on, because a resolver answers the
//!   names a zone reserves and not labels somebody prepended to them — such a URL fails name
//!   resolution before a request is sent;
//! * a host AWS serves its OWN endpoints at, which would send a relying party at genuine
//!   AWS infrastructure instead of at this deployment.
//!
//! The rows differ along what the rule generalises over — HOW the create reached this
//! emulator and WHICH address this process is served at: a loopback literal with a port, the
//! loopback name on another port, a bracketed IPv6 literal (no host a client dials a name
//! at), an operator's own name, the wildcard bind (which names no one interface), and a
//! client that resolved Amazon EKS's own regional host, whose create carries no address of
//! this emulator at all, so the address this process is served at stands.
//!
//! Each row is checked twice over: the authority is held to the form above — parsed, not
//! compared against a literal, so the check is the rule and not one recorded string — and
//! then the published URL is DIALLED verbatim, anonymously, as a relying party following an
//! issuer does.
//!
//! What the suites beside it cover: `oidc_issuer_authority_grammar.rs` the exact string each
//! cluster-returning response publishes and its stability across reads,
//! `cluster_oidc_provider_documents.rs` the CONTENTS of the two documents, and
//! `cluster_oidc_issuer_is_an_address_this_emulator_answers_on.rs` the fetch per served base.
//! This one is that the ANNOUNCED URL itself is the one served.
//!
//! Nothing here waits a span out: the issuer is reported once the control plane behind the
//! cluster is provisioned, which is reached by LOOKING AGAIN through the shared `read_until`.

use smithy_server_runtime::{EndpointUrl, MultiServiceRouter};

use crate::cluster_oidc_provider_documents::{fetch, DISCOVERY_PATH};
use crate::wire::{call, call_at_host, emulator, encode_label, read_until, Answer};

/// The Region every request here is signed for.
const REGION: &str = "us-west-2";

/// The zones AWS publishes its own service endpoints under, written out here rather than
/// imported so a wrong list in the implementation cannot make this suite pass.
const AWS_ENDPOINT_ZONES: [&str; 4] = [".amazonaws.com", ".amazonaws.com.cn", ".api.aws", ".on.aws"];

/// One row: how the create reached this emulator, where this process is served, and the
/// authority the published issuer must carry.
struct Row {
    case: &'static str,
    /// The `host[:port]` the create is addressed at, or `None` for a create that states none.
    reached: Option<&'static str>,
    /// The base this emulator is served at, or `None` for one served nowhere.
    served: Option<&'static str>,
    /// The authority the published issuer must carry.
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
        reached: Some("localhost:39355"),
        served: None,
        authority: "localhost:39355",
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
        case: "a create by a client that resolved Amazon EKS's own regional host",
        reached: Some("eks.us-west-2.amazonaws.com"),
        served: Some("https://127.0.0.1:19297"),
        authority: "localhost:19297",
    },
];

/// The smallest `CreateCluster` body this service accepts.
fn minimal_request(name: &str) -> serde_json::Value {
    serde_json::json!({
        "name": name,
        "roleArn": "arn:aws:iam::000000000000:role/eksClusterRole",
        "resourcesVpcConfig": { "subnetIds": ["subnet-11111111", "subnet-22222222"] },
    })
}

/// `CreateCluster`, addressed at `reached` when the row names one: WHICH endpoint the create
/// arrived on is half of what the rule is about.
async fn create_cluster(router: &MultiServiceRouter, reached: Option<&str>, name: &str) -> Answer {
    let body = minimal_request(name).to_string();
    match reached {
        Some(host) => call_at_host(router, host, REGION, "POST", "/clusters", &body).await,
        None => call(router, REGION, "POST", "/clusters", &body).await,
    }
}

/// The issuer the cluster `name` announces, read once its control plane reports an identity.
async fn announced_issuer(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    let described = read_until(
        case,
        "the cluster to report the identity its control plane issues tokens under",
        || async {
            call(
                router,
                REGION,
                "GET",
                &format!("/clusters/{}", encode_label(name)),
                "",
            )
            .await
        },
        |answer| answer.cluster()["identity"]["oidc"]["issuer"].is_string(),
    )
    .await;
    described.cluster()["identity"]["oidc"]["issuer"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the cluster must announce an issuer"))
        .to_string()
}

/// The authority and the path of an `https` URL.
fn authority_and_path(case: &str, issuer: &str) -> (String, String) {
    let rest = issuer.strip_prefix("https://").unwrap_or_else(|| {
        panic!("case {case:?}: the issuer must be an https URL, got {issuer:?}")
    });
    let slash = rest
        .find('/')
        .unwrap_or_else(|| panic!("case {case:?}: the issuer must carry a path, got {issuer:?}"));
    (rest[..slash].to_string(), rest[slash..].to_string())
}

/// Hold one published authority to the rule: it is an address of this deployment — a host
/// AWS serves no endpoint at, with at most the port this process answers on — and nothing a
/// dialler would have to repair.
fn assert_the_authority_is_an_address_of_this_deployment(
    case: &str,
    issuer: &str,
    authority: &str,
) {
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (authority, None),
    };
    assert!(
        !host.is_empty(),
        "case {case:?}: the issuer names the host this emulator answers on, got {issuer:?}"
    );
    for zone in AWS_ENDPOINT_ZONES {
        assert!(
            !host.to_ascii_lowercase().ends_with(zone),
            "case {case:?}: the issuer must not name a host AWS serves its own endpoints at, \
             got {issuer:?}"
        );
    }
    if let Some(port) = port {
        assert!(
            port.parse::<u16>().is_ok(),
            "case {case:?}: the issuer's port is the one this process answers on, got \
             {issuer:?}"
        );
    }
    // What is left is a `host[:port]` a client dials: no credential, and no brackets a
    // dialler would have to strip.
    for forbidden in ['@', '?', '#', '[', ']'] {
        assert!(
            !authority.contains(forbidden),
            "case {case:?}: the issuer's authority must carry no {forbidden:?}, got {issuer:?}"
        );
    }
}

/// RULE: see the module docs — the published issuer carries an address this emulator answers
/// on, and a client dialling that URL verbatim is served the provider's discovery document.
#[tokio::test]
async fn the_published_issuer_is_the_url_this_emulator_serves_the_provider_at() {
    for (index, row) in ROWS.iter().enumerate() {
        let Row {
            case,
            reached,
            served,
            authority,
        } = row;
        let case = *case;
        let mut router = emulator();
        if let Some(base) = served {
            router.set_url_base(
                EndpointUrl::parse(base).expect("the test base is a bare https URL"),
            );
        }
        let name = format!("issuer-address-{index}");

        let created = create_cluster(&router, *reached, &name).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected 200 from CreateCluster, got {created:?}"
        );
        let issuer = announced_issuer(&router, case, &name).await;

        let (published, path) = authority_and_path(case, &issuer);
        assert_eq!(
            published, *authority,
            "case {case:?}: the issuer must be published under an address this emulator \
             answers on, got {issuer:?}"
        );
        assert_the_authority_is_an_address_of_this_deployment(case, &issuer, &published);
        assert!(
            path.starts_with("/id/"),
            "case {case:?}: a cluster's issuer is published under /id/<id>, got {issuer:?}"
        );

        // And it is FETCHABLE exactly as published: a relying party appends the one path
        // OpenID Connect Discovery defines to the member and dials it, with no credential of
        // any kind.
        let discovery = fetch(&router, case, &format!("{issuer}{DISCOVERY_PATH}")).await;
        assert_eq!(
            discovery.status, 200,
            "case {case:?}: the published issuer must serve its discovery document, got \
             {discovery:?}"
        );
        assert_eq!(
            discovery.body["issuer"],
            serde_json::Value::String(issuer.clone()),
            "case {case:?}: the document must name the issuer it was fetched under, got {:?}",
            discovery.body
        );
    }
}
