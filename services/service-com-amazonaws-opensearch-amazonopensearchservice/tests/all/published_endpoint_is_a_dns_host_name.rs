// SPDX-License-Identifier: CC0-1.0

//! The FORM of every endpoint a domain's descriptor publishes, and that the published one is
//! answered.
//!
//! RULE, one level above the recorded case: **a member that publishes the endpoint a domain's
//! data plane is reached at carries a DNS HOST NAME — two or more dotted labels, no port, no
//! path and no address literal. `DomainStatus$Endpoint`, `$EndpointV2` and every host of
//! `$Endpoints` target `ServiceUrl`, "the domain endpoint to which index and search requests
//! are submitted. For example, `search-imdb-movies-oopcnjfn6ugo.eu-west-1.es.amazonaws.com`"
//! (`smithy_query(query="shape",shape="ServiceUrl")`), and a client uses such a value as the
//! name it is: it hands it to a resolver, writes it as the target of a `CNAME` or a Route 53
//! ALIAS for a custom endpoint, places it in a URL host and a `Host` header, and signs it. A
//! value carrying a port is usable for none of those. The name the control plane PUBLISHES for
//! the public endpoint carries the labels AWS gives that endpoint over the zone this emulator
//! announces its own names in — never a zone AWS serves, which would send a client holding
//! credentials out of the emulated environment — and that name is ANSWERED by the domain it
//! names.**
//!
//! The rows span what the rule generalises over: every access mode a domain publishes an
//! endpoint in (public, public dual-stack, inside a VPC, dual-stack inside a VPC), so every
//! member that carries one is covered; the domain name at both ends of its modelled length
//! (`DomainName`, 3..28); and every reader of a descriptor (the single-domain read and the
//! batch read). The per-domain suffix label and the Region are values, not part of the
//! contract, so what a case asserts is the form and the labels.
//!
//! Every case drives the real wire path — a `restJson1` request through the multi-service
//! router into the mounted service — so what is asserted is what a client sees. The
//! control-plane harness is this crate's own ([`super::domain_lifecycle`]) and the
//! published-endpoint helpers come from [`super::published_domain_address`]; this suite adds no
//! second copy of either.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use super::domain_lifecycle::{settled_domain, Emulator, DEFAULT_ACCESS_KEY_ID, PREFIX, REGION};
use super::published_domain_address::{
    at_address, names_a_host, names_the_domains_endpoint, published_endpoint,
};

/// How many labels the published public endpoint carries when this emulator announces in the
/// loopback zone: `search-<domain>-<suffix>`, the Region, this service's endpoint prefix, and
/// that one-label zone.
const PUBLISHED_LABELS: usize = 4;

/// One access mode to publish an endpoint in: how the domain is created, and which members of
/// its descriptor carry a host once it is up.
struct Row {
    case: &'static str,
    domain: &'static str,
    /// The `VPCOptions` the create carries, if any — a domain is reached inside a VPC exactly
    /// when it holds them.
    vpc_options: Option<Value>,
    /// The `IPAddressType` the create asks for, if any: one of `ipv4` and `dualstack`
    /// (`smithy_query(query="shape",shape="IPAddressType")`), or neither.
    ip_address_type: Option<&'static str>,
    /// The members that carry a host for this domain, sorted — `Endpoints.<key>` for a host of
    /// the VPC-access map.
    members: &'static [&'static str],
}

/// The table: both access modes over the `IPAddressType` values that decide whether a domain
/// has a dual-stack endpoint beside its IPv4 one, and the domain name at both ends of its
/// modelled length (`DomainName`, length 3..28).
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a public domain naming no IPAddressType, at the shortest name",
            domain: "hn1",
            vpc_options: None,
            ip_address_type: None,
            members: &["Endpoint"],
        },
        Row {
            case: "a public dualstack domain, at the longest name",
            domain: "hostname-published-dualstack",
            vpc_options: None,
            ip_address_type: Some("dualstack"),
            members: &["Endpoint", "EndpointV2"],
        },
        Row {
            case: "a domain reached inside a VPC",
            domain: "hostname-vpc",
            vpc_options: Some(json!({
                "SubnetIds": ["subnet-0123456789abcdef0"],
                "SecurityGroupIds": ["sg-0123456789abcdef0"],
            })),
            ip_address_type: Some("ipv4"),
            members: &["Endpoints.vpc"],
        },
        Row {
            case: "a dualstack domain reached inside a VPC",
            domain: "hostname-vpc-dualstack",
            vpc_options: Some(json!({ "SubnetIds": ["subnet-00000000000000001"] })),
            ip_address_type: Some("dualstack"),
            members: &["Endpoints.vpc", "Endpoints.vpcv2"],
        },
    ]
}

/// A `CreateDomain` body for one row.
fn create_body(row: &Row) -> Value {
    let mut body = json!({
        "DomainName": row.domain,
        "ClusterConfig": { "InstanceType": "t3.small.search", "InstanceCount": 1 },
        "EBSOptions": { "EBSEnabled": true, "VolumeType": "gp3", "VolumeSize": 10 },
    });
    if let Some(vpc_options) = &row.vpc_options {
        body["VPCOptions"] = vpc_options.clone();
    }
    if let Some(ip_address_type) = row.ip_address_type {
        body["IPAddressType"] = json!(ip_address_type);
    }
    body
}

/// Every member of `status` that carries an endpoint host, as `(member, host)` sorted by
/// member: the public endpoint, its dual-stack twin, and each host of the VPC-access map.
///
/// A member present but not a string fails the case rather than being skipped, so a malformed
/// answer cannot read as an absent host.
fn published_hosts(status: &Value, case: &str) -> Vec<(String, String)> {
    let mut found: Vec<(String, String)> = Vec::new();
    for member in ["Endpoint", "EndpointV2"] {
        match &status[member] {
            Value::Null => {}
            Value::String(host) => found.push((member.to_string(), host.clone())),
            other => panic!("case {case:?}: expected {member} to be a string, got {other:?}"),
        }
    }
    match &status["Endpoints"] {
        Value::Null => {}
        Value::Object(map) => {
            for (key, host) in map {
                let host = host.as_str().unwrap_or_else(|| {
                    panic!("case {case:?}: expected a host under Endpoints[{key:?}], got {host:?}")
                });
                found.push((format!("Endpoints.{key}"), host.to_string()));
            }
        }
        other => panic!("case {case:?}: expected an Endpoints map or none, got {other:?}"),
    }
    found.sort();
    found
}

/// `DescribeDomains` over one domain — the BATCH reader of a descriptor, so a case can hold
/// both readers to the same rule.
async fn described_in_batch(emulator: &Emulator, domain: &str) -> Value {
    let answer = emulator
        .call(
            "POST",
            &format!("{PREFIX}/opensearch/domain-info"),
            Some(json!({ "DomainNames": [domain] })),
        )
        .await;
    assert_eq!(
        answer.status, 200,
        "case DescribeDomains({domain:?}): expected 200, got {} with {:?}",
        answer.status, answer.body
    );
    answer.body["DomainStatusList"][0].clone()
}

/// RULE: every member that publishes an endpoint carries a DNS host name, and the one
/// published for the public endpoint carries AWS's own labels for it over the zone this
/// emulator announces in — the same value on every reader and on every read.
#[tokio::test]
async fn every_published_endpoint_is_a_dns_host_name() {
    let emulator = Emulator::new();
    let table = rows();

    // Every domain is created before the one wait below, so the provisioning spans the clock
    // owes the rows overlap instead of running end to end.
    for row in &table {
        let created = emulator.create(create_body(row)).await;
        assert_eq!(
            created.status, 200,
            "case {:?}: expected 200 from CreateDomain, got {} with {:?}",
            row.case, created.status, created.body
        );
    }

    let mut public_endpoints: BTreeSet<String> = BTreeSet::new();
    for row in &table {
        let case = row.case;
        settled_domain(&emulator, row.domain).await;
        let read = emulator.describe(row.domain).await;
        let status = read.body["DomainStatus"].clone();
        let published = published_hosts(&status, case);
        let members: Vec<&str> = published.iter().map(|(member, _)| member.as_str()).collect();
        assert_eq!(
            members, row.members,
            "case {case:?}: expected the members {:?} to publish a host, got {published:?}",
            row.members
        );

        for (member, host) in &published {
            assert!(
                names_a_host(host),
                "case {case:?} ({member}): expected a dotted DNS host name with no port and no \
                 path, got {host:?}"
            );
            assert!(
                !host.contains(':') && !host.contains('/') && !host.contains("://"),
                "case {case:?} ({member}): a host name carries no port, no path and no scheme, \
                 got {host:?}"
            );
            assert!(
                host.parse::<std::net::IpAddr>().is_err(),
                "case {case:?} ({member}): a host name is no address literal, got {host:?}"
            );
            if member != "Endpoint" {
                continue;
            }
            // The PUBLISHED public endpoint: AWS's own labels for that endpoint — the
            // `search-` prefix, the domain's name and the per-domain suffix, then the Region
            // and this service's endpoint prefix — over the zone this emulator announces its
            // own names in, and never a zone AWS serves.
            assert!(
                names_the_domains_endpoint(host, row.domain),
                "case {case:?}: expected the labels AWS gives this endpoint over the zone this \
                 emulator announces in, got {host:?}"
            );
            assert!(
                !::service_common::data_plane_addressing::addresses_an_aws_endpoint(host),
                "case {case:?}: a zone Amazon Web Services serves is never published, got \
                 {host:?}"
            );
            let labels: Vec<&str> = host.split('.').collect();
            assert_eq!(
                labels.len(),
                PUBLISHED_LABELS,
                "case {case:?}: expected search-<domain>-<suffix>.<region>.es.<zone>, got \
                 {host:?}"
            );
            let suffix = labels[0]
                .strip_prefix(&format!("search-{}-", row.domain))
                .unwrap_or_default();
            assert!(
                !suffix.is_empty(),
                "case {case:?}: expected a per-domain suffix label, got {host:?}"
            );
            public_endpoints.insert(host.clone());
        }

        // A read does not move the value, and the batch reader publishes the same hosts: a
        // caller that stored what one reader told it keeps a name that still resolves.
        let again = emulator.describe(row.domain).await;
        assert_eq!(
            published_hosts(&again.body["DomainStatus"], case),
            published,
            "case {case:?}: expected two reads to publish the same hosts"
        );
        assert_eq!(
            published_hosts(&described_in_batch(&emulator, row.domain).await, case),
            published,
            "case {case:?} (DescribeDomains): expected the batch reader to publish the same \
             hosts"
        );
    }

    // And no two domains publish one name: the name is what identifies the domain.
    let publishing: Vec<&Row> = table
        .iter()
        .filter(|row| row.members.contains(&"Endpoint"))
        .collect();
    assert_eq!(
        public_endpoints.len(),
        publishing.len(),
        "case \"every public domain\": expected one name per domain, got {public_endpoints:?}"
    );
}

/// The domain whose published name the serving rows address, and a second one so an answer
/// could not be the only domain a single-domain store leaves no choice about.
const SERVED: [&str; 2] = ["hostname-served-first", "hostname-served-second"];

/// RULE: the name the control plane publishes is ANSWERED by the domain it names — the whole
/// path of the request stays the client's, and a name of the same shape that names no domain
/// of this store is answered by nothing.
#[tokio::test]
async fn the_published_host_name_is_answered_by_the_domain_it_names() {
    let emulator = Emulator::new();
    let account = ::engine::emulator_account_id();
    for domain in SERVED {
        let created = emulator
            .create(json!({
                "DomainName": domain,
                "ClusterConfig": { "InstanceType": "t3.small.search", "InstanceCount": 1 },
                "EBSOptions": { "EBSEnabled": true, "VolumeType": "gp3", "VolumeSize": 10 },
            }))
            .await;
        assert_eq!(
            created.status, 200,
            "case \"CreateDomain({domain:?})\": expected 200, got {} with {:?}",
            created.status, created.body
        );
    }

    for domain in SERVED {
        settled_domain(&emulator, domain).await;
        let host = published_endpoint(&emulator, domain, domain).await;

        // The banner at the ROOT of the published name is this domain's own cluster: the name
        // resolved the domain rather than any domain.
        let banner = at_address(&emulator, &host, DEFAULT_ACCESS_KEY_ID, "GET", "/", None).await;
        assert_eq!(
            (banner.status, banner.body["cluster_name"].as_str()),
            (200, Some(format!("{account}:{domain}").as_str())),
            "case {domain:?}: expected the published name {host:?} to answer this domain's own \
             cluster, got {} with {:?}",
            banner.status,
            banner.body
        );

        // And a document written through it reads back through it: the name is the whole
        // address, with every path segment the client's own.
        let written = at_address(
            &emulator,
            &host,
            DEFAULT_ACCESS_KEY_ID,
            "PUT",
            "/catalog/_doc/1",
            Some(json!({ "title": domain })),
        )
        .await;
        assert!(
            matches!(written.status, 200 | 201),
            "case {domain:?}: expected the write at {host:?} to be taken, got {} with {:?}",
            written.status,
            written.body
        );
        let read = at_address(
            &emulator,
            &host,
            DEFAULT_ACCESS_KEY_ID,
            "GET",
            "/catalog/_doc/1",
            None,
        )
        .await;
        assert_eq!(
            read.body["_source"]["title"].as_str(),
            Some(domain),
            "case {domain:?}: expected the document to read back through {host:?}, got {} with \
             {:?}",
            read.status,
            read.body
        );
    }

    // A name OF THE SAME SHAPE that names no domain of this store is answered by nothing: the
    // published name reaches the domain because the store holds it, not because of its shape.
    let zone = ::service_common::data_plane_addressing::LOOPBACK_ZONE;
    let absent = format!("search-hostname-absent-a1b2c3d4e5f6.{REGION}.es.{zone}");
    let answered = at_address(&emulator, &absent, DEFAULT_ACCESS_KEY_ID, "GET", "/", None).await;
    assert!(
        !(200..300).contains(&answered.status),
        "case \"a name no domain publishes\": expected it to reach no data plane, got {} with \
         {:?}",
        answered.status,
        answered.body
    );
}
