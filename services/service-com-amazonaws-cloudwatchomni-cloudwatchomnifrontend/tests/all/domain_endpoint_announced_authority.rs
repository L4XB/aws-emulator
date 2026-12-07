// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for the AUTHORITY the two endpoint members of a CloudWatchOmni domain are
//! announced on — `Domain.domainEndpointUrl` ("The HTTPS endpoint URL for accessing the
//! domain", required) and every `Domain.customEndpointUrls` entry ("Additional endpoint URLs
//! derived from the domain name") (`smithy_query(query="shape",shape="Domain")`). The model
//! fixes no hostname, so what is required of these members is that a caller can OPEN them.
//!
//! The RULE this suite asserts: the authority a URL this service hands a caller to fetch later
//! is the authority THAT CALLER REACHED THIS EMULATOR AT, and the domain the URL belongs to is
//! identified on it — as the leftmost host label where that authority is a NAME, and in the
//! reserved local path where it is an ADDRESS, which admits no label in front of it. The
//! announced authority is therefore one this emulator ANSWERS the domain at: the address reads
//! back to the domain it names and a fetch of it is served that domain's page.
//!
//! The rows span what the rule generalises over: the address shapes a client reaches this
//! emulator at (an IPv4 literal with a port, the loopback name on another port, a bracketed
//! IPv6 literal, an address with no port, a second address of the interface), the form the
//! request carried its host in (a `Host` header, an absolute-form target, neither), a caller
//! that addressed a named host instead, and all three operations that report a domain. Every
//! assertion names its case and the actual value.

use crate::domain_endpoint_addressing::{
    authority_is_an_address, expected_endpoint, reached_addresses, scheme_and_authority,
    signed_parts, Omni, DOMAIN_BY_ID_PATH, DOMAIN_BY_NAME_PATH, MODELLED_TARGET, REGION,
};

use service_com_amazonaws_cloudwatchomni_cloudwatchomnifrontend as omni;

use omni::ops::types::Domain;
use omni::state::DomainEndpointRoute;

/// The `host[:port]` and the path `url` carries, as a client dialling it reads them — taken
/// off the URL as written rather than through a parser that normalises the default port away,
/// because the announced value is exactly what a client dials.
fn authority_and_path(case: &str, url: &str) -> (String, String) {
    let rest = url
        .strip_prefix("https://")
        .unwrap_or_else(|| panic!("case {case:?}: both members are documented HTTPS endpoints, got {url:?}"));
    let (authority, path) = match rest.find('/') {
        Some(end) => (&rest[..end], &rest[end..]),
        None => (rest, ""),
    };
    (authority.to_string(), path.to_string())
}

/// Assert the rule over one reported `domain`: each member is announced on the authority of
/// `base` — the address the request reached this emulator at — and identifies its own domain
/// there, as the leftmost label of that authority or in the local path beneath it.
fn assert_rooted_on_the_reached_authority(case: &str, domain: &Domain, base: &str) {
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
    let (_scheme, reached) = scheme_and_authority(case, base);
    for (member, url, identity, addressing_path) in [
        (
            "domainEndpointUrl",
            domain.domain_endpoint_url.clone(),
            domain.domain_id.clone(),
            DOMAIN_BY_ID_PATH,
        ),
        (
            "customEndpointUrls[0]",
            custom[0].clone(),
            name.clone(),
            DOMAIN_BY_NAME_PATH,
        ),
    ] {
        let expected = expected_endpoint(case, base, addressing_path, &identity);
        assert_eq!(
            url, expected,
            "case {case:?}: {member} must be dialled at {expected:?} — the domain identified on \
             the authority the request reached — got {url:?}"
        );
        let (authority, path) = authority_and_path(case, &url);
        match authority_is_an_address(&reached) {
            // An address admits no label, so the authority is the reached one as written and
            // the identity is the last segment of the reserved local path.
            true => {
                assert_eq!(
                    authority, reached,
                    "case {case:?}: {member} must be dialled at the address the request \
                     reached, got {authority:?} in {url:?}"
                );
                assert_eq!(
                    path,
                    format!("{addressing_path}/{identity}"),
                    "case {case:?}: {member} must address the domain in the reserved local \
                     path, got {path:?} in {url:?}"
                );
            }
            // A name takes the identity as its leftmost label, and then the endpoint is one
            // page at the root of that host.
            false => {
                assert_eq!(
                    authority,
                    format!("{identity}.{reached}"),
                    "case {case:?}: {member} must be dialled at the identity in front of the \
                     name the request reached, got {authority:?} in {url:?}"
                );
                assert!(
                    matches!(path.as_str(), "" | "/"),
                    "case {case:?}: {member} addresses the root of its own host, got {path:?} \
                     in {url:?}"
                );
            }
        }
        assert!(
            !authority.contains(REGION),
            "case {case:?}: {member} carries no Region of its own, got {url:?}"
        );
    }
}

/// RULE: the create, the read and the patch all announce both endpoint members on the
/// authority the request reached this emulator at, whatever shape that address has and
/// whichever way the request carried it.
#[tokio::test]
async fn every_announced_endpoint_is_rooted_on_the_reached_authority() {
    // Rows pair the request's host (as a header, in an absolute-form target, or absent) with
    // the base its answer must therefore sit on — see [`reached_addresses`].
    for (case, host, uri, base) in reached_addresses() {
        // One emulator per row: an account holds at most one domain, so each row creates its
        // own.
        let omni = Omni::new();
        let parts = signed_parts(host, uri);
        let created = omni.create_domain(&parts, "omni-reached-address").await;
        assert_rooted_on_the_reached_authority(
            &format!("{case} (CreateDomain)"),
            &created,
            &base,
        );

        let fetched = omni.get_domain(&parts, &created.domain_id).await;
        assert_rooted_on_the_reached_authority(&format!("{case} (GetDomain)"), &fetched, &base);

        let renamed = omni
            .rename_domain(&parts, &created.domain_id, "omni-reached-renamed")
            .await;
        assert_rooted_on_the_reached_authority(
            &format!("{case} (UpdateDomain)"),
            &renamed,
            &base,
        );
    }
}

/// RULE: the authority an endpoint is announced on is one this emulator ANSWERS the domain at
/// — an announced HOST reads back to the identity it names and a fetch carrying it is served
/// that domain's page — for every address this emulator is reached at by a name.
#[tokio::test]
async fn an_announced_host_is_one_this_emulator_answers_the_domain_at() {
    // Rows differ along the NAME the request reached this emulator at, which is the suffix the
    // identity label sits on: the loopback name on the bound port, the loopback name on another
    // port, and the loopback name with no port at all. A host that names some SERVICE is not an
    // address of this emulator's (`emulator_server::service_from_host` takes the first label of
    // any name but a loopback one), so a loopback name is the name a client reaches it at.
    for (case, host) in [
        ("the loopback name on the bound port", "localhost:9297"),
        ("the loopback name on another port", "localhost:19297"),
        ("the loopback name with no port", "localhost"),
    ] {
        let omni = Omni::new();
        let parts = signed_parts(Some(host), MODELLED_TARGET);
        let created = omni.create_domain(&parts, "omni-suffix-reaches").await;
        let (authority, _path) = authority_and_path(case, &created.domain_endpoint_url);
        assert_eq!(
            authority,
            format!("{}.{host}", created.domain_id),
            "case {case:?}: expected the identity in front of the reached name, got \
             {authority:?}"
        );

        // The announced host reads back to the domain its label names, and the fetch a client
        // holding it sends — the host in a `Host` header, at the root of that host — is
        // answered that domain's page.
        let route = omni::state::domain_endpoint_host_route(&authority);
        assert_eq!(
            route,
            Some(DomainEndpointRoute::ByIdentityLabel(
                created.domain_id.as_str()
            )),
            "case {case:?}: the announced host must read back to {:?}, got {route:?}",
            created.domain_id
        );
        let (status, media_type, body) = omni.fetch_at_host("GET", &authority, "/").await;
        assert_eq!(
            status, 200,
            "case {case:?}: a fetch at {authority:?} answered {status}: {body:?}"
        );
        assert!(
            media_type.starts_with("text/html"),
            "case {case:?}: expected a web page at {authority:?}, got content-type {media_type:?}"
        );
        assert!(
            body.contains(&created.domain_id),
            "case {case:?}: expected the page at {authority:?} to state the stored domain, got \
             {body:?}"
        );
    }
}

/// RULE: the announced address is the SERVED address — a fetch of the URL exactly as the
/// create handed it out reaches the stored domain, for each member and whichever address the
/// creating request was reached at.
#[tokio::test]
async fn a_fetch_of_the_announced_url_as_handed_out_reaches_the_stored_domain() {
    // Rows differ along the address the creating request arrived at, which is the address the
    // announced URL therefore sits on — an address and a name, with and without a port.
    for (case, host) in [
        ("an IPv4 literal with a port", "127.0.0.1:9297"),
        ("the loopback name on another port", "localhost:19297"),
        ("an address with no port", "127.0.0.1"),
        ("the loopback name with no port", "localhost"),
    ] {
        let omni = Omni::new();
        let parts = signed_parts(Some(host), MODELLED_TARGET);
        let created = omni.create_domain(&parts, "omni-fetch-announced").await;
        let custom = created
            .custom_endpoint_urls
            .clone()
            .unwrap_or_default()
            .first()
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: the create reports a custom endpoint"));
        for (member, url) in [
            ("domainEndpointUrl", created.domain_endpoint_url.clone()),
            ("customEndpointUrls[0]", custom),
        ] {
            assert!(
                url.contains(host),
                "case {case:?}: {member} must be announced on the address the request reached, \
                 got {url:?}"
            );
            let (status, media_type, body) = omni.fetch("GET", &url).await;
            assert_eq!(
                status, 200,
                "case {case:?}: fetching {member} at {url:?} answered {status}: {body:?}"
            );
            assert!(
                media_type.starts_with("text/html"),
                "case {case:?}: expected a web page at {member}, got content-type {media_type:?}"
            );
            for stated in [created.domain_id.as_str(), REGION] {
                assert!(
                    body.contains(stated),
                    "case {case:?}: expected the page at {member} to state {stated:?}, got \
                     {body:?}"
                );
            }
        }
    }
}
