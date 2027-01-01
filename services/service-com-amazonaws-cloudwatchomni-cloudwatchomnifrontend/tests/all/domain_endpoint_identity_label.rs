// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for WHERE a CloudWatchOmni domain's identity sits in the endpoint URLs it
//! publishes — `Domain.domainEndpointUrl` ("The HTTPS endpoint URL for accessing the domain",
//! required) and `Domain.customEndpointUrls` ("Additional endpoint URLs derived from the
//! domain name"), with `Domain.domainId` patterned `^d-[0-9a-z]{1,25}$` and `Domain.name`
//! patterned `^[a-z0-9]+(-[a-z0-9]+)*$` at 3-63 characters
//! (`smithy_query(query="shape",shape="Domain")`) — i.e. each identity is one DNS label
//! already.
//!
//! The RULE this suite asserts: each of those members is an `https` URL whose LEFTMOST HOST
//! LABEL is the identity it belongs to (the domain's id for `domainEndpointUrl`, the domain's
//! name for each `customEndpointUrls` entry) over ONE host suffix shared by both members, with
//! no identity in the path — whatever address the request reached this emulator at. That suffix
//! is the zone the reached address names: its own name where this emulator is reached at a NAME,
//! and the zone RFC 6761 reserves for the loopback interface the core binds its listeners on
//! (`localhost` and every name falling within it) where it is reached at an address literal or
//! at one of AWS's own hosts, neither of which is a zone of this emulator's to name. A domain
//! carrying a name publishes exactly one custom endpoint. It follows that a rename moves only
//! the name-derived address: the id-addressed `domainEndpointUrl`, `domainArn` and `createdAt`
//! are unchanged, and the renamed domain's custom endpoint carries the new name on the address
//! the id endpoint uses.
//!
//! The rows of each table differ along what the rule generalises over: the way a request reaches
//! no address of this emulator's own (no host at all, one of AWS's own hosts, any other named
//! host, an absolute-form target), the addresses that name no zone of their own (an IPv4
//! literal, a bracketed IPv6 literal, the loopback name, each with and without a port), the name
//! shapes a domain carries (the shortest the model admits, a multi-segment hyphenated name, one
//! of the longest it admits) and which of the two members is read. Every assertion names its case
//! and the actual value.

use crate::domain_endpoint_addressing::{
    scheme_and_authority, signed_parts, Omni, DOMAIN_BY_ID_PATH, DOMAIN_BY_NAME_PATH,
    MODELLED_TARGET, REGION, UNSERVED_BASE,
};

use service_com_amazonaws_cloudwatchomni_cloudwatchomnifrontend as omni;

use omni::ops::types::Domain;

/// The requests this suite's rows reach this emulator at, each with the NAME an identity label
/// then sits over.
///
/// A host that names some SERVICE is not an address of this emulator's — the front door's own
/// host reader takes the first label of any name but a loopback one
/// (`emulator_server::service_from_host`) — and a resolver answers no label prefixed to the
/// reserved loopback name or to an address literal, so the name an endpoint carries an identity
/// label in front of is the one this process is SERVED under, which is what every row below
/// reaches. This harness stands the emulator up on no port at all, so that name is the one such
/// a deployment reports for itself ([`UNSERVED_BASE`]).
///
/// Rows: (case, the `Host` header the request carried, the request target, the suffix).
fn reached_names() -> Vec<(&'static str, Option<&'static str>, &'static str, String)> {
    let served_name = scheme_and_authority("the served base", UNSERVED_BASE).1;
    vec![
        (
            "a request carrying no host at all",
            None,
            MODELLED_TARGET,
            served_name.clone(),
        ),
        (
            "a caller that addressed one of AWS's own hosts",
            Some("cloudwatch-omni.us-west-2.amazonaws.com"),
            MODELLED_TARGET,
            served_name.clone(),
        ),
        (
            "a caller that addressed some other named host",
            Some("omni.endpoint.example.test:8443"),
            MODELLED_TARGET,
            served_name.clone(),
        ),
        (
            "an absolute-form target naming one of AWS's own hosts",
            None,
            "https://cloudwatch-omni.us-west-2.amazonaws.com/service/CloudWatchOmniFrontend/operation/Unused",
            served_name,
        ),
    ]
}

/// How this suite READS an announced endpoint URL — the same reading a client dialling it
/// does, taken off the URL as written rather than through a parser that normalises the
/// default port away, because the published value is exactly what a client dials.
#[derive(Debug, Clone, PartialEq, Eq)]
struct AnnouncedEndpoint {
    scheme: String,
    authority: String,
    path: String,
}

impl AnnouncedEndpoint {
    /// The leftmost label of the host — where an announced endpoint carries the identity it
    /// belongs to — and the `host[:port]` suffix that label sits on.
    fn label_and_suffix(&self) -> (&str, &str) {
        self.authority
            .split_once('.')
            .unwrap_or((&self.authority, ""))
    }
}

/// `url` read as an announced endpoint.
fn announced_endpoint(case: &str, url: &str) -> AnnouncedEndpoint {
    let (scheme, rest) = url
        .split_once("://")
        .unwrap_or_else(|| panic!("case {case:?}: {url:?} carries no scheme"));
    let (authority, path) = match rest.find('/') {
        Some(end) => (&rest[..end], &rest[end..]),
        None => (rest, ""),
    };
    assert!(
        !authority.is_empty(),
        "case {case:?}: {url:?} names no host"
    );
    AnnouncedEndpoint {
        scheme: scheme.to_string(),
        authority: authority.to_string(),
        path: path.to_string(),
    }
}

/// The single custom endpoint URL `domain` publishes: `customEndpointUrls` holds exactly one
/// entry for a domain that carries a name.
fn the_custom_endpoint(case: &str, domain: &Domain) -> String {
    let urls = domain.custom_endpoint_urls.clone().unwrap_or_default();
    assert_eq!(
        urls.len(),
        1,
        "case {case:?}: a domain carrying a name publishes exactly one custom endpoint, got \
         {urls:?}"
    );
    urls.into_iter().next().unwrap_or_default()
}

/// Assert the whole rule over one reported `domain`: the id is the leftmost label of one
/// endpoint's host, the name the leftmost label of the other's, both over one suffix, and
/// neither carries the identity in its path.
fn assert_identity_is_the_leftmost_host_label(case: &str, domain: &Domain) {
    let id_endpoint = announced_endpoint(case, &domain.domain_endpoint_url);
    let name = domain
        .name
        .clone()
        .unwrap_or_else(|| panic!("case {case:?}: the reported domain carries no name"));
    let custom = the_custom_endpoint(case, domain);
    let name_endpoint = announced_endpoint(case, &custom);

    let (id_label, id_suffix) = id_endpoint.label_and_suffix();
    let (name_label, name_suffix) = name_endpoint.label_and_suffix();
    assert_eq!(
        id_label, domain.domain_id,
        "case {case:?}: the domain endpoint's leftmost host label must be the domain id \
         {:?}, got {id_label:?} in {:?}",
        domain.domain_id, domain.domain_endpoint_url
    );
    assert_eq!(
        name_label, name,
        "case {case:?}: the custom endpoint's leftmost host label must be the domain name \
         {name:?}, got {name_label:?} in {custom:?}"
    );
    assert_eq!(
        name_suffix, id_suffix,
        "case {case:?}: both endpoints must share one suffix, got {:?} and {custom:?}",
        domain.domain_endpoint_url
    );
    assert!(
        !id_suffix.is_empty(),
        "case {case:?}: the identity label must sit on a suffix, got {:?}",
        domain.domain_endpoint_url
    );
    for (member, endpoint, url) in [
        ("domainEndpointUrl", &id_endpoint, &domain.domain_endpoint_url),
        ("customEndpointUrls[0]", &name_endpoint, &custom),
    ] {
        assert_eq!(
            endpoint.scheme, "https",
            "case {case:?}: {member} must be an https URL, got {url:?}"
        );
        for identity in [domain.domain_id.as_str(), name.as_str()] {
            assert!(
                !endpoint.path.contains(identity),
                "case {case:?}: {member}'s path must name no resource identity \
                 ({identity:?}), got {url:?}"
            );
        }
        assert!(
            matches!(endpoint.path.as_str(), "" | "/"),
            "case {case:?}: {member} addresses the root of its own host, got {url:?}"
        );
    }
}

/// RULE: every operation that reports a domain announces each endpoint member with its own
/// identity as the leftmost host label over one shared suffix, whatever address the request
/// reached this emulator at and whatever name the domain carries.
#[tokio::test]
async fn an_announced_endpoint_carries_its_identity_as_the_leftmost_host_label() {
    // The longest name the model admits is 63 characters; the shortest is 3.
    let longest_name = format!("omni-{}", "x".repeat(58));
    // Rows pair an address this emulator is reached at (every form `reached_addresses` lists)
    // with a name shape the domain carries, so the rule is asserted over both at once.
    let names = [
        "omn".to_string(),
        "omni-first-domain".to_string(),
        longest_name,
    ];
    for (index, (case, host, uri, authority)) in reached_names().into_iter().enumerate() {
        let name = names[index % names.len()].clone();
        // One emulator per row: an account holds at most one domain.
        let omni = Omni::new();
        let parts = signed_parts(host, uri);
        let created = omni.create_domain(&parts, &name).await;
        let case = format!("{case} as {name:?}");
        assert_identity_is_the_leftmost_host_label(&format!("{case} (CreateDomain)"), &created);

        // The suffix the label sits on is the one the address the request reached names, so
        // the label sits on an address this emulator answers the domain at.
        let endpoint = announced_endpoint(&case, &created.domain_endpoint_url);
        let (_label, announced_suffix) = endpoint.label_and_suffix();
        assert_eq!(
            announced_suffix, authority,
            "case {case:?}: expected the suffix {authority:?}, got {announced_suffix:?} in {:?}",
            created.domain_endpoint_url
        );

        // The read and the patch project the same envelope, so the rule holds through both.
        let fetched = omni.get_domain(&parts, &created.domain_id).await;
        assert_identity_is_the_leftmost_host_label(&format!("{case} (GetDomain)"), &fetched);
        assert_eq!(
            (
                fetched.domain_endpoint_url.as_str(),
                fetched.custom_endpoint_urls.as_deref()
            ),
            (
                created.domain_endpoint_url.as_str(),
                created.custom_endpoint_urls.as_deref()
            ),
            "case {case:?}: the read announces the published addresses, got {fetched:?}"
        );
    }
}

/// RULE: a rename moves ONLY the name-derived address — the id-labelled endpoint, the ARN and
/// the creation instant are unchanged, and the custom endpoint keeps the suffix the id
/// endpoint sits on.
#[tokio::test]
async fn a_rename_moves_only_the_name_derived_endpoint() {
    let omni = Omni::new();
    // A request that reached no address of this emulator's own is announced the NAME it is
    // served under, which is the address an identity label sits in front of.
    let parts = signed_parts(None, MODELLED_TARGET);
    let created = omni.create_domain(&parts, "omni-rename-first").await;
    assert_identity_is_the_leftmost_host_label("the created domain", &created);

    // Rows differ along the shape of the name the domain is renamed to: a short one, a
    // multi-segment hyphenated one, one of the longest the model admits, and back to a short
    // one — each applied to the domain the row before left behind.
    for (case, new_name) in [
        ("a short name", "omn".to_string()),
        (
            "a multi-segment hyphenated name",
            "omni-rename-second-domain".to_string(),
        ),
        ("one of the longest names", format!("omni-{}", "y".repeat(58))),
        ("a short name again", "omni-last".to_string()),
    ] {
        let renamed = omni
            .rename_domain(&parts, &created.domain_id, &new_name)
            .await;
        assert_identity_is_the_leftmost_host_label(case, &renamed);
        assert_eq!(
            renamed.name.as_deref(),
            Some(new_name.as_str()),
            "case {case:?}: the patch did not take the new name, got {:?}",
            renamed.name
        );

        let custom = announced_endpoint(case, &the_custom_endpoint(case, &renamed));
        let id_endpoint = announced_endpoint(case, &renamed.domain_endpoint_url);
        let (custom_label, custom_suffix) = custom.label_and_suffix();
        let (_id_label, id_suffix) = id_endpoint.label_and_suffix();
        assert_eq!(
            custom_label, new_name,
            "case {case:?}: the custom endpoint's leftmost label must be the new name, got \
             {custom_label:?}"
        );
        assert_eq!(
            custom_suffix, id_suffix,
            "case {case:?}: the renamed domain's custom endpoint must keep the id endpoint's \
             suffix, got {custom:?} and {id_endpoint:?}"
        );
        assert_eq!(
            (
                renamed.domain_endpoint_url.as_str(),
                renamed.domain_arn.as_str(),
                renamed.created_at.secs(),
                renamed.domain_id.as_str()
            ),
            (
                created.domain_endpoint_url.as_str(),
                created.domain_arn.as_str(),
                created.created_at.secs(),
                created.domain_id.as_str()
            ),
            "case {case:?}: the rename moved something other than the name-derived endpoint, \
             got {renamed:?}"
        );

        // And the read agrees with the patch, so the moved endpoint is the stored domain's.
        let fetched = omni.get_domain(&parts, &created.domain_id).await;
        assert_eq!(
            (
                fetched.domain_endpoint_url.as_str(),
                fetched.custom_endpoint_urls.as_deref()
            ),
            (
                renamed.domain_endpoint_url.as_str(),
                renamed.custom_endpoint_urls.as_deref()
            ),
            "case {case:?}: the read does not report the renamed domain's endpoints, got \
             {fetched:?}"
        );
    }
}

/// RULE: an announced endpoint is one this emulator SERVES at the address it announced — a
/// credentialed fetch of either member renders the stored domain, an address of the same shape
/// naming no domain of this emulator renders none, a fetch presenting no credential is answered
/// the challenge instead, and after a rename the new address is served where the old one no
/// longer is.
#[tokio::test]
async fn an_announced_endpoint_is_served_from_the_stored_domain() {
    let omni = Omni::new();
    // As above: the label form is what a request reaching no address of this emulator's own is
    // announced, and this suite is about that label.
    let parts = signed_parts(None, MODELLED_TARGET);
    let created = omni.create_domain(&parts, "omni-host-served").await;
    let first_custom = the_custom_endpoint("the created domain", &created);

    // Rows differ along which announced endpoint is opened: the id-labelled one and the
    // name-labelled one.
    for (case, url) in [
        ("the id-labelled endpoint", created.domain_endpoint_url.clone()),
        ("the name-labelled endpoint", first_custom.clone()),
    ] {
        let (status, media_type, body) = omni.fetch("GET", &url).await;
        assert_eq!(
            status, 200,
            "case {case:?}: fetching {url:?} answered {status}: {body:?}"
        );
        assert!(
            media_type.starts_with("text/html"),
            "case {case:?}: expected a web page, got content-type {media_type:?}"
        );
        for stated in [created.domain_id.as_str(), REGION] {
            assert!(
                body.contains(stated),
                "case {case:?}: expected the page to state {stated:?}, got {body:?}"
            );
        }
    }

    // An address of the same shape naming no domain of this emulator renders no domain.
    let unknown = created
        .domain_endpoint_url
        .replace(&created.domain_id, "d-nothinghere");
    let (status, _media_type, body) = omni.fetch("GET", &unknown).await;
    assert_ne!(
        status, 200,
        "case \"an id naming no domain\": fetching {unknown:?} answered {status}: {body:?}"
    );
    assert!(
        !body.contains(REGION),
        "case \"an id naming no domain\": expected no domain page, got {body:?}"
    );

    // The same addresses fetched with NO credential are answered the challenge instead: a
    // domain is reached through an authenticated session, so holding the address is not
    // admission to the domain.
    for (case, url) in [
        ("the id-labelled endpoint", created.domain_endpoint_url.clone()),
        ("the name-labelled endpoint", first_custom.clone()),
    ] {
        let (status, _media_type, body) = omni.fetch_unsigned("GET", &url).await;
        assert_eq!(
            status, 403,
            "case {case:?}: an unsigned fetch of {url:?} answered {status}: {body:?}"
        );
        for stated in [created.domain_id.as_str(), REGION] {
            assert!(
                !body.contains(stated),
                "case {case:?}: the challenge must state nothing of the store ({stated:?}), got \
                 {body:?}"
            );
        }
    }

    // After a rename the NEW name's address is served and the old one is not: the custom
    // endpoint really moved, rather than both addresses answering.
    let renamed = omni
        .rename_domain(&parts, &created.domain_id, "omni-host-moved")
        .await;
    let moved_custom = the_custom_endpoint("the renamed domain", &renamed);
    let (status, _media_type, body) = omni.fetch("GET", &moved_custom).await;
    assert_eq!(
        status, 200,
        "case \"the renamed domain's custom endpoint\": fetching {moved_custom:?} answered \
         {status}: {body:?}"
    );
    assert!(
        body.contains(&created.domain_id),
        "case \"the renamed domain's custom endpoint\": expected the page to state the domain, \
         got {body:?}"
    );
    let (status, _media_type, body) = omni.fetch("GET", &first_custom).await;
    assert_ne!(
        status, 200,
        "case \"the endpoint the rename moved away from\": fetching {first_custom:?} answered \
         {status}: {body:?}"
    );
    assert!(
        !body.contains(REGION),
        "case \"the endpoint the rename moved away from\": expected no domain page, got {body:?}"
    );
}

/// RULE: an address that names no zone of this emulator's own — an address literal, or the name
/// RFC 6761 reserves for the loopback interface the core binds its listeners on — carries the
/// identity as the leftmost label over that RESERVED ZONE, with the port the request was dialled
/// on, because that zone covers the reserved name and every name under it; and the same page is
/// answered under this service's own plane path on the address the request reached, for a client
/// that resolves nothing but the endpoint it is configured with.
#[tokio::test]
async fn an_address_naming_no_zone_carries_the_identity_over_the_reserved_loopback_zone() {
    // Rows differ along the shape of the address the request reached: an IPv4 literal with and
    // without a port, another address of the interface, a bracketed IPv6 literal, and the
    // reserved loopback name with and without a port.
    for (case, host, suffix) in [
        ("an IPv4 literal with a port", "127.0.0.1:9297", "localhost:9297"),
        ("an IPv4 literal with no port", "127.0.0.1", "localhost"),
        (
            "another address of the interface",
            "127.0.0.2:19297",
            "localhost:19297",
        ),
        ("a bracketed IPv6 literal", "[::1]:443", "localhost:443"),
        (
            "the reserved loopback name on a port",
            "localhost:19297",
            "localhost:19297",
        ),
        ("the reserved loopback name with no port", "localhost", "localhost"),
    ] {
        let omni = Omni::new();
        let parts = signed_parts(Some(host), MODELLED_TARGET);
        let created = omni.create_domain(&parts, "omni-no-label-here").await;
        let name = created
            .name
            .clone()
            .unwrap_or_else(|| panic!("case {case:?}: the create reports its name"));
        let custom = the_custom_endpoint(case, &created);
        assert_identity_is_the_leftmost_host_label(case, &created);
        for (member, url, expected, local_path) in [
            (
                "domainEndpointUrl",
                created.domain_endpoint_url.clone(),
                format!("https://{}.{suffix}", created.domain_id),
                format!("{DOMAIN_BY_ID_PATH}/{}", created.domain_id),
            ),
            (
                "customEndpointUrls[0]",
                custom.clone(),
                format!("https://{name}.{suffix}"),
                format!("{DOMAIN_BY_NAME_PATH}/{name}"),
            ),
        ] {
            assert_eq!(
                url, expected,
                "case {case:?}: {member} must carry its identity as the leftmost label over the \
                 zone that address names ({expected:?}), got {url:?}"
            );

            // The address it announces is one this emulator answers that domain at, and so is
            // the plane path on the address the request itself reached.
            for (addressing, opened) in [
                ("the announced address", url.clone()),
                ("the local plane path", format!("https://{host}{local_path}")),
            ] {
                let (status, media_type, body) = omni.fetch("GET", &opened).await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: fetching {member} at {addressing} {opened:?} answered \
                     {status}: {body:?}"
                );
                assert!(
                    media_type.starts_with("text/html"),
                    "case {case:?}: expected a web page at {addressing} for {member}, got \
                     content-type {media_type:?}"
                );
                assert!(
                    body.contains(&created.domain_id),
                    "case {case:?}: expected the page at {addressing} for {member} to state the \
                     stored domain, got {body:?}"
                );
            }
        }
    }
}
