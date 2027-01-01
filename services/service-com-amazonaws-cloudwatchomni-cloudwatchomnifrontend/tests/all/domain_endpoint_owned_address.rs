// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for the one rule behind every address a CloudWatchOmni domain is announced
//! at: a URL this service hands a caller to OPEN is an address THIS EMULATOR ANSWERS ON.
//!
//! `Domain.domainEndpointUrl` is "The HTTPS endpoint URL for accessing the domain" (required)
//! and each `Domain.customEndpointUrls` entry is "Additional endpoint URLs derived from the
//! domain name" (`smithy_query(query="shape",shape="Domain")`). The model fixes no hostname,
//! so what a client needs of these two members is that dialling them reaches the domain they
//! belong to.
//!
//! The RULE this suite asserts, over every operation that reports a `Domain`: both members are
//! rooted on the suffix the address the request reached this emulator at names — that address's
//! own name, or the zone RFC 6761 reserves for the loopback interface where it names no zone of
//! this emulator's own, with the port it was dialled on — and carry the domain each belongs to as
//! the LEFTMOST HOST LABEL of that host: the domain's id for `domainEndpointUrl` and the domain's
//! name for each `customEndpointUrls` entry, with nothing of either identity in the path. No
//! announced host is a name this service invented, and a fetch of either member, exactly as it
//! was handed out, is served that domain's page.
//!
//! The rows span what the rule generalises over: the shape of the address the request reached
//! (an address, a name, with and without a port, a bracketed IPv6 literal, an absolute-form
//! target, a caller that resolves AWS's own hosts), the name shapes a domain carries (the
//! shortest and one of the longest the model admits, and a multi-segment one), the identity
//! each member carries, and the three operations that report a domain. Every assertion names
//! its case and the actual value.

use crate::domain_endpoint_addressing::{
    announced_authority_of, announced_suffix, assert_announced_on, authority_is_an_address,
    expected_id_endpoint, reached_addresses, scheme_and_authority, signed_parts, Omni,
    MODELLED_TARGET, REGION,
};

use service_com_amazonaws_cloudwatchomni_cloudwatchomnifrontend as omni;

/// The zones a host a response announces may never sit under: the zones AWS publishes its own
/// service endpoints in (`service_common::data_plane_addressing::AWS_ENDPOINT_DNS_SUFFIXES` —
/// the partitions' `dnsSuffix` and the short-form suffixes), plus the zone an earlier shape of
/// this projection invented for itself. A client that dials such a name leaves this emulator.
const ZONES_NO_ANSWER_COMES_FROM: [&str; 5] = [
    "amazonaws.com",
    "amazonaws.com.cn",
    "api.aws",
    "on.aws",
    "cloudwatch-omni.global.app.aws",
];

/// RULE: every operation that reports a domain announces both members on the address the
/// request reached this emulator at, identifying the domain on it, and never on a name this
/// service invented — for every address shape and every name shape.
#[tokio::test]
async fn both_members_are_announced_on_an_address_this_emulator_answers_on() {
    // The model admits a `name` of 3 to 63 characters matching `^[a-z0-9]+(-[a-z0-9]+)*$`
    // (`smithy_query(query="shape",shape="Domain")`), so the rows carry the shortest, a
    // multi-segment one and one of the longest; each is paired with an address this emulator
    // was reached at (every form `reached_addresses` lists).
    let names = [
        "omn".to_string(),
        "omni-owned-address".to_string(),
        format!("omni-{}", "q".repeat(58)),
    ];
    for (index, (case, host, uri, base)) in reached_addresses().into_iter().enumerate() {
        let name = names[index % names.len()].clone();
        // One emulator per row: an account holds at most one domain.
        let omni = Omni::new();
        let parts = signed_parts(host, uri);

        let created = omni.create_domain(&parts, &name).await;
        let case = format!("{case} as {name:?}");
        assert_announced_on(&format!("{case} (CreateDomain)"), &created, &base);
        assert_no_invented_name(&format!("{case} (CreateDomain)"), &created, &base);

        // The read answers the same addresses, so what the create handed out is what a later
        // reader is told the domain is reached at.
        let read = omni.get_domain(&parts, &created.domain_id).await;
        assert_announced_on(&format!("{case} (GetDomain)"), &read, &base);
        assert_eq!(
            (
                read.domain_endpoint_url.as_str(),
                read.custom_endpoint_urls.as_deref()
            ),
            (
                created.domain_endpoint_url.as_str(),
                created.custom_endpoint_urls.as_deref()
            ),
            "case {case:?}: the read must announce what the create handed out, got {read:?}"
        );

        // The patch re-announces on the same address: a rename moves the name-derived member
        // and leaves the id-derived one where it was.
        let renamed_to = format!("{}-moved", &name[..name.len().min(40)]);
        let renamed = omni
            .rename_domain(&parts, &created.domain_id, &renamed_to)
            .await;
        assert_announced_on(&format!("{case} (UpdateDomain)"), &renamed, &base);
        assert_eq!(
            renamed.domain_endpoint_url, created.domain_endpoint_url,
            "case {case:?}: a rename must leave the id-addressed endpoint where it was, got {:?}",
            renamed.domain_endpoint_url
        );
        assert_ne!(
            renamed.custom_endpoint_urls, created.custom_endpoint_urls,
            "case {case:?}: a rename must move the name-derived endpoint, got {:?}",
            renamed.custom_endpoint_urls
        );
    }
}

/// Assert that neither member of `domain` names anything but the address `base` the request
/// reached: that address, the identity it belongs to and nothing else — no Region of its own,
/// and no zone an answer never comes from.
fn assert_no_invented_name(case: &str, domain: &omni::ops::types::Domain, base: &str) {
    let (_scheme, reached) = scheme_and_authority(case, base);
    let announced_on = announced_suffix(case, base);
    let custom = domain.custom_endpoint_urls.clone().unwrap_or_default();
    for url in std::iter::once(&domain.domain_endpoint_url).chain(custom.iter()) {
        for zone in ZONES_NO_ANSWER_COMES_FROM {
            assert!(
                !url.contains(zone) || reached.contains(zone),
                "case {case:?}: an announced URL may not sit under {zone:?} — a client that \
                 dials it leaves this emulator — got {url:?}"
            );
        }
        assert!(
            announced_authority_of(case, url).ends_with(&announced_on),
            "case {case:?}: an announced URL sits on the address the request reached \
             ({reached:?} -> {announced_on:?}), got {url:?}"
        );
        assert!(
            !url.contains(REGION),
            "case {case:?}: an announced URL carries no Region of its own, got {url:?}"
        );
    }
}

/// RULE: the announced address is the SERVED address — a fetch of either member, exactly as it
/// was handed out, renders the stored domain, whether the request that announced it was
/// reached at an address or at a name.
#[tokio::test]
async fn a_fetch_of_either_announced_member_is_served_the_domain() {
    // Rows differ along the shape of the address the create was reached at: an address literal
    // and the reserved loopback name, both of which name the reserved loopback zone as the suffix
    // the identity label sits over, and a request that reached no address of this emulator's own,
    // which is announced the NAME it is served under with the identity as its leading label.
    for (case, host) in [
        ("an address literal", Some("127.0.0.1:9297")),
        ("the reserved loopback name", Some("localhost:19297")),
        ("the name this emulator is served under", None),
    ] {
        let omni = Omni::new();
        let parts = signed_parts(host, MODELLED_TARGET);
        let created = omni.create_domain(&parts, "omni-owned-served").await;
        let name = created
            .name
            .clone()
            .unwrap_or_else(|| panic!("case {case:?}: the create reports its name"));
        let custom = created
            .custom_endpoint_urls
            .clone()
            .unwrap_or_default()
            .first()
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: the create reports a custom endpoint"));

        for (member, url) in [
            ("domainEndpointUrl", created.domain_endpoint_url.clone()),
            ("customEndpointUrls[0]", custom.clone()),
        ] {
            let (status, media_type, body) = omni.fetch("GET", &url).await;
            assert_eq!(
                status, 200,
                "case {case:?}: fetching {member} at {url:?} answered {status}: {body:?}"
            );
            assert!(
                media_type.starts_with("text/html"),
                "case {case:?}: expected a web page at {member}, got content-type {media_type:?}"
            );
            for stated in [created.domain_id.as_str(), name.as_str(), REGION] {
                assert!(
                    body.contains(stated),
                    "case {case:?}: expected the page at {member} to state {stated:?}, got \
                     {body:?}"
                );
            }
        }

        // An address of the same shape naming a domain this emulator does not hold is served
        // no domain: the announced address resolves to the stored record and to nothing else.
        let unknown = created
            .domain_endpoint_url
            .replace(&created.domain_id, "d-nothinghere");
        let (status, _media_type, body) = omni.fetch("GET", &unknown).await;
        assert_ne!(
            status, 200,
            "case {case:?}: fetching {unknown:?} answered {status}: {body:?}"
        );
        assert!(
            !body.contains(REGION),
            "case {case:?}: expected no domain page at {unknown:?}, got {body:?}"
        );

        // And the address this emulator was reached at, with no domain identified on it at
        // all, is not a domain endpoint either.
        let announced_authority = announced_authority_of(case, &created.domain_endpoint_url);
        let bare_authority = announced_authority
            .strip_prefix(&format!("{}.", created.domain_id))
            .unwrap_or(&announced_authority);
        let bare = format!("https://{bare_authority}/");
        let (status, _media_type, body) = omni.fetch("GET", &bare).await;
        assert_ne!(
            status, 200,
            "case {case:?}: fetching {bare:?} answered {status}: {body:?}"
        );
        assert!(
            !body.contains(&created.domain_id),
            "case {case:?}: expected no domain page at {bare:?}, got {body:?}"
        );
    }
}

/// RULE: the identity is the LEFTMOST HOST LABEL of every announced address, over the suffix the
/// address the request reached names — the reached name itself, or the zone RFC 6761 reserves for
/// the loopback interface where that address names no zone of this emulator's own (an address
/// literal, one of AWS's own hosts) — so a client is handed an address it can both open and read
/// the domain off, and never an address literal with a label in front of it.
#[tokio::test]
async fn the_identity_is_the_leftmost_label_over_the_zone_the_reached_address_names() {
    for (case, host, uri, base) in reached_addresses() {
        let omni = Omni::new();
        let parts = signed_parts(host, uri);
        let created = omni.create_domain(&parts, "omni-address-shape").await;
        let (_scheme, reached) = scheme_and_authority(case, &base);
        let url = created.domain_endpoint_url.clone();
        let expected = expected_id_endpoint(case, &base, &created.domain_id);
        assert_eq!(
            url, expected,
            "case {case:?}: expected the domain as the leftmost label over the suffix the \
             request's address names ({expected:?}), got {url:?}"
        );
        assert!(
            !url
                .strip_prefix("https://")
                .is_some_and(|rest| rest.contains('/')),
            "case {case:?}: the identity belongs in the host and never in the path, got {url:?}"
        );
        if authority_is_an_address(&reached) {
            assert!(
                !url.contains(&format!("{}.{reached}", created.domain_id)),
                "case {case:?}: an address literal is no zone a label is announced under, got \
                 {url:?}"
            );
        }
    }
}
