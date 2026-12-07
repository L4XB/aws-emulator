// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for the fact that CloudWatchOmni publishes NO zone of its own for a
//! domain's endpoints, and never announces or answers a domain at a host AWS publishes its own
//! service endpoints in.
//!
//! `Domain.domainEndpointUrl` is "The HTTPS endpoint URL for accessing the domain" (required)
//! and each `Domain.customEndpointUrls` entry is "Additional endpoint URLs derived from the
//! domain name" (`smithy_query(query="shape",shape="Domain")`): both are addresses a caller
//! OPENS, and the model fixes no hostname.
//!
//! The RULE this suite asserts: the only addresses an answer announces a domain at are the
//! addresses this emulator is REACHED at — so a name under a zone this service might publish
//! for itself appears in no answer — and a host under a zone AWS publishes its OWN service
//! endpoints in is neither announced nor served, however a client writes it, because such a
//! name is AWS's endpoint and not an address of this emulator's.
//!
//! The rows span what the rule generalises over: the identity shapes the two members carry
//! (the shortest and one of the longest `name` the model admits at 3-63 characters, plus the
//! minted `domainId`), the address and form the request reached this emulator at, the three
//! operations that report a domain, and the ways a client writes a host when it dials one.
//! Every assertion names its case and the actual value.

use crate::domain_endpoint_addressing::{
    assert_announced_on, reached_addresses, signed_parts, Omni, MODELLED_TARGET, REGION,
};

use service_com_amazonaws_cloudwatchomni_cloudwatchomnifrontend as omni;

use omni::ops::types::Domain;

/// Zones no answer of this service may announce a domain endpoint in: the zone an earlier shape
/// of this projection published for itself, which nothing here answers on, and the zone AWS
/// publishes its own service endpoints in
/// (`service_common::data_plane_addressing::AWS_ENDPOINT_DNS_SUFFIXES`), which is AWS's
/// endpoint rather than an address of this emulator's.
const UNANNOUNCED_ZONES: [&str; 2] = [
    "cloudwatch-omni.global.app.aws",
    "cloudwatch-omni.us-west-2.amazonaws.com",
];

/// The zone AWS publishes this service's own endpoints in, for the Region this suite signs
/// for: the host a client that resolves AWS's own names dials, which this emulator answers no
/// domain at.
const AWS_ENDPOINT_HOST: &str = "cloudwatch-omni.us-west-2.amazonaws.com";

/// The two members a `Domain` announces, as (member name, the URL, the identity it carries).
fn announced_endpoints(case: &str, domain: &Domain) -> Vec<(&'static str, String, String)> {
    let name = domain
        .name
        .clone()
        .unwrap_or_else(|| panic!("case {case:?}: the reported domain carries no name"));
    let custom = domain.custom_endpoint_urls.clone().unwrap_or_default();
    assert_eq!(
        custom.len(),
        1,
        "case {case:?}: a domain carrying a name announces exactly one custom endpoint, got \
         {custom:?}"
    );
    vec![
        (
            "domainEndpointUrl",
            domain.domain_endpoint_url.clone(),
            domain.domain_id.clone(),
        ),
        (
            "customEndpointUrls[0]",
            custom.into_iter().next().unwrap_or_default(),
            name,
        ),
    ]
}

/// RULE: no answer announces a domain endpoint in a zone this emulator does not answer on —
/// for every name shape a domain carries, every address the request reached and all three
/// operations that report a domain.
#[tokio::test]
async fn no_answer_announces_a_domain_endpoint_in_a_zone_nothing_answers_on() {
    // The model admits a `name` of 3 to 63 characters matching `^[a-z0-9]+(-[a-z0-9]+)*$`
    // (`smithy_query(query="shape",shape="Domain")`), so the rows carry the shortest, a
    // multi-segment one and one of the longest; each is paired with an address this emulator
    // was reached at (every form `reached_addresses` lists).
    let names = [
        "omn".to_string(),
        "omni-no-zone-of-its-own".to_string(),
        format!("omni-{}", "z".repeat(58)),
    ];
    for (index, (case, host, uri, base)) in reached_addresses().into_iter().enumerate() {
        let name = names[index % names.len()].clone();
        // One emulator per row: an account holds at most one domain.
        let omni = Omni::new();
        let parts = signed_parts(host, uri);

        let created = omni.create_domain(&parts, &name).await;
        let read = omni.get_domain(&parts, &created.domain_id).await;
        let renamed_to = format!("{}-moved", &name[..name.len().min(40)]);
        let renamed = omni
            .rename_domain(&parts, &created.domain_id, &renamed_to)
            .await;

        for (operation, domain) in [
            ("CreateDomain", &created),
            ("GetDomain", &read),
            ("UpdateDomain", &renamed),
        ] {
            let case = format!("{case} as {name:?} ({operation})");
            // The addresses are the reached one, which is the positive half of the rule.
            assert_announced_on(&case, domain, &base);
            for (member, url, _identity) in announced_endpoints(&case, domain) {
                for zone in UNANNOUNCED_ZONES {
                    assert!(
                        !url.contains(zone),
                        "case {case:?}: {member} may not be announced under {zone:?} — a client \
                         that dials it never reaches this emulator — got {url:?}"
                    );
                }
            }
        }
    }
}

/// RULE: a fetch at a host AWS publishes its own service endpoints in is served no domain,
/// however the client writes it, and neither is a host whose leftmost label names no domain
/// this emulator holds — while the address the answer announced is served that domain's page.
#[tokio::test]
async fn a_fetch_at_an_aws_endpoint_host_is_served_no_domain() {
    let omni = Omni::new();
    let parts = signed_parts(Some("127.0.0.1:9297"), MODELLED_TARGET);
    let created = omni.create_domain(&parts, "omni-zone-served").await;
    let name = created
        .name
        .clone()
        .expect("the create reports the name it was given");

    // Rows differ along the host the fetch carries: each identity of the stored domain in front
    // of the host AWS publishes this service's endpoints at — written as a client would, rooted,
    // in upper case and on a dialled port — the AWS host with no identity in front of it, and a
    // label no domain of this emulator answers for, on a name this emulator is reached at.
    let mut rows: Vec<(String, String)> = vec![
        (
            "the AWS endpoint host with no identity in front of it".to_string(),
            AWS_ENDPOINT_HOST.to_string(),
        ),
        (
            "an id this emulator holds no domain under".to_string(),
            "d-nothinghere.localhost:9297".to_string(),
        ),
        (
            "a name this emulator holds no domain under".to_string(),
            "omni-nothing-here.localhost:9297".to_string(),
        ),
    ];
    for identity in [created.domain_id.as_str(), name.as_str()] {
        let announced = format!("{identity}.{AWS_ENDPOINT_HOST}");
        rows.extend([
            (
                format!("{identity:?} in front of AWS's own endpoint host"),
                announced.clone(),
            ),
            (
                format!("{identity:?} in front of it, on a dialled port"),
                format!("{announced}:443"),
            ),
            (
                format!("{identity:?} in front of it, rooted"),
                format!("{announced}."),
            ),
            (
                format!("{identity:?} in front of it, in upper case"),
                announced.to_uppercase(),
            ),
        ]);
    }
    for (case, sent) in &rows {
        let (status, _media_type, body) = omni.fetch_at_host("GET", sent, "/").await;
        assert_ne!(
            status, 200,
            "case {case:?}: a fetch at {sent:?} answered {status}: {body:?}"
        );
        assert!(
            !body.contains(&created.domain_id) && !body.contains(REGION),
            "case {case:?}: expected no domain page at {sent:?}, got {body:?}"
        );
    }

    // While the address the create announced — on the address the request reached — is served
    // that domain's page, so the suite is not merely asserting that nothing is served at all.
    let (status, _media_type, body) = omni.fetch("GET", &created.domain_endpoint_url).await;
    assert_eq!(
        status, 200,
        "case \"the announced endpoint\": fetching {:?} answered {status}: {body:?}",
        created.domain_endpoint_url
    );
    assert!(
        body.contains(&created.domain_id),
        "case \"the announced endpoint\": expected the stored domain's page, got {body:?}"
    );
}
