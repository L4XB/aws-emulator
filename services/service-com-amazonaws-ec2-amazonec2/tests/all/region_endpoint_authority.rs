// SPDX-License-Identifier: CC0-1.0

//! `DescribeRegions` reports each Region at an endpoint THIS EMULATOR SERVES, in the zone the
//! request reached it in.
//!
//! THE RULE: `Region$Endpoint` is "The Region service endpoint"
//! (`smithy_query(query="doc",shape="Region",member="Endpoint")`) — the address a client that
//! picked that Region then sends its requests to. A value a response names for a client to
//! RESOLVE AND DIAL has to lead back to this process, so it is announced in the zone this
//! emulator answers in (`ec2.us-east-1.localhost` for a caller that reached an address), with
//! the Region's own code in its leading labels so each Region is still announced an endpoint of
//! its own. A report naming the host Amazon Web Services publishes for the Region would send
//! that client out of the emulated estate — to genuine infrastructure, or to a name that
//! resolves nowhere near this process — so no row of a report ever carries one; the published
//! identity is what the `endpoint` FILTER matches beside the announced name, which the suite's
//! second test drives.
//!
//! Each row of the table below differs in the FORM of the address the request reached: an
//! address with a port, a bracketed IPv6 address with a port, a name in the loopback zone with
//! a port, an address naming no port, a request addressed to one of Amazon Web Services' own
//! hosts, and a request stating no host at all. A row that reached an address of this process
//! is announced in the loopback zone — the interface the core binds its listeners on, which an
//! address names no zone of its own for — and a row that addressed a host AWS serves, or no
//! host at all, in the zone of the base this process is served at: what the value follows is
//! the address the request arrived at, never a literal. Each form is driven for more than one
//! signed Region, because the rule is about every row of every report rather than about one
//! Region.
//!
//! Region ORDER is deliberately not asserted: "the order of the elements in the response,
//! including those within nested structures, might vary. Applications should not assume the
//! elements appear in a particular order" (`DescribeRegions`).

use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{API_VERSION, filters, form_encode};

/// The emulator the tests drive, as [`super::ec2_query::emulator`] builds it. This
/// operation reports facts of a partition and stores nothing, so the engine handle it
/// hands back is not needed here.
fn emulator() -> MultiServiceRouter {
    super::ec2_query::emulator().0
}

/// The DNS zone a resolver answers with the loopback interface, which is the zone this
/// emulator announces a name of its own in when the address a request reached it at names no
/// zone of its own (`service_common::data_plane_addressing::LOOPBACK_ZONE`).
const LOOPBACK_ZONE: &str = "localhost";

/// The DNS suffixes Amazon Web Services publishes ITS OWN regional endpoints under, one per
/// partition of the AWS SDK partition metadata. No reported endpoint may name a host under one
/// of them: such a name resolves nowhere near this process, or at genuine infrastructure.
const AWS_ENDPOINT_SUFFIXES: [&str; 6] = [
    "amazonaws.com",
    "amazonaws.com.cn",
    "c2s.ic.gov",
    "sc2s.sgov.gov",
    "csp.hci.ic.gov",
    "cloud.adc-e.uk",
];

/// The endpoint this emulator announces for `region` in `zone`: this service's endpoint prefix
/// and the Region's own code under the zone the request reached this process in.
fn announced_endpoint(region: &str, zone: &str) -> String {
    format!("ec2.{region}.{zone}")
}

/// The endpoint identity Amazon Web Services publishes for `region`: this service's endpoint
/// prefix, the Region code and its partition's DNS suffix — the value the `endpoint` filter
/// matches beside the announced name, and never the value a report carries.
fn published_endpoint(region: &str) -> String {
    format!("ec2.{region}.{}", AWS_ENDPOINT_SUFFIXES[0])
}

/// One `DescribeRegions` body: the action, the API version a client sends, and `params`.
fn form_body(params: &[(String, String)]) -> String {
    let mut body = format!("Action=DescribeRegions&Version={API_VERSION}");
    for (name, value) in params {
        body.push('&');
        body.push_str(name);
        body.push('=');
        body.push_str(&form_encode(value));
    }
    body
}

/// One `DescribeRegions` call signed for `region` that ARRIVED at `authority` — the `Host` a
/// client addressed this emulator by — or carrying no `Host` at all, which is the request
/// whose absolute-form target names one of Amazon Web Services' own endpoints.
async fn describe_reached_at(
    router: &MultiServiceRouter,
    authority: Option<&str>,
    region: &str,
    params: &[(String, String)],
) -> (u16, String) {
    let headers: Vec<(&str, &str)> = authority
        .map(|host| vec![("host", host)])
        .unwrap_or_default();
    let (status, _content_type, body) =
        super::ec2_query::call_raw(router, region, &headers, &form_body(params)).await;
    (status, body)
}

/// One Region of a `DescribeRegions` response: its code and the endpoint reported for it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Reported {
    name: String,
    endpoint: String,
}

/// Every Region a `DescribeRegions` body reports, in the order the response carried them.
///
/// A Region is an element that has a `<regionName>` child, read through the document rather
/// than off the text, so a member is never read out of a shape that merely shares its name.
fn reported(case: &str, body: &str) -> Vec<Reported> {
    let parsed = super::wire::document(case, body);
    let rows: Vec<Reported> = parsed
        .descendants()
        .filter(|node| node.is_element() && super::wire::child(*node, "regionName").is_some())
        .map(|node| {
            let member = |name: &str| {
                super::wire::child_text(node, name)
                    .unwrap_or_else(|| panic!("case {case:?}: no <{name}> in a Region: {body}"))
            };
            Reported {
                name: member("regionName"),
                // `Region$Endpoint` is on the wire as `regionEndpoint`.
                endpoint: member("regionEndpoint"),
            }
        })
        .collect();
    assert!(
        !rows.is_empty(),
        "case {case:?}: expected a Region in the report, got {body}"
    );
    rows
}

/// One row of the table: the case, the address the request arrived at, and the zone the
/// endpoints it is answered with must be announced in.
struct Reached {
    case: &'static str,
    authority: Option<&'static str>,
    zone: String,
}

/// The zone a call that states no host of its own is announced in: the suites run the service
/// in process on no port at all, where the base a later request addresses is
/// `smithy_server_runtime::UNSERVED_URL_BASE` — a host RFC 6761 reserves so that nothing
/// resolves it — and the zone of an announced name is that base's own host.
fn unserved_zone() -> &'static str {
    let base = smithy_server_runtime::UNSERVED_URL_BASE;
    base.split_once("://")
        .map_or(base, |(_, authority)| authority)
}

/// The address forms a request reaches this emulator at, each with the zone a name of this
/// emulator's own is announced in for it.
fn reached_rows() -> Vec<Reached> {
    let loopback = |case: &'static str, authority: &'static str| Reached {
        case,
        authority: Some(authority),
        zone: LOOPBACK_ZONE.to_string(),
    };
    vec![
        loopback(
            "an address and the port this emulator accepts on",
            "127.0.0.1:9297",
        ),
        loopback("a bracketed IPv6 address and a port", "[::1]:8443"),
        loopback("a name in the loopback zone and a port", "localhost:41234"),
        loopback("an address naming no port at all", "127.0.0.1"),
        // A host AWS serves is no endpoint of this emulator's, so such a caller is answered
        // names in the zone of the base this process is served at rather than under the host
        // it addressed.
        Reached {
            case: "one of Amazon Web Services' own regional endpoint names",
            authority: Some("ec2.eu-central-1.amazonaws.com"),
            zone: unserved_zone().to_string(),
        },
        Reached {
            case: "a request stating no host at all",
            authority: None,
            zone: unserved_zone().to_string(),
        },
    ]
}

/// The Regions every call below is signed for: two Regions of the commercial partition, so
/// each claim is about the whole report rather than about the one Region a request was signed
/// for.
const SIGNED: [&str; 2] = ["us-east-1", "eu-west-3"];

/// Every Region reports the endpoint this emulator announces for it — its OWN Region code in
/// the endpoint's leading labels, under the zone the request reached this process in — and
/// never a host Amazon Web Services serves.
#[tokio::test]
async fn a_region_reports_an_endpoint_this_emulator_serves() {
    let router = emulator();
    for reached in reached_rows() {
        for signed in SIGNED {
            let case = format!("{} signed for {signed}", reached.case);
            let (status, body) = describe_reached_at(&router, reached.authority, signed, &[]).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected 200, got {status} {body}"
            );
            let rows = reported(&case, &body);
            for region in &rows {
                assert_eq!(
                    region.endpoint,
                    announced_endpoint(&region.name, &reached.zone),
                    "case {case:?}: expected the endpoint announced in {:?}, got {region:?}",
                    reached.zone
                );
                for suffix in AWS_ENDPOINT_SUFFIXES {
                    assert!(
                        !region.endpoint.ends_with(suffix),
                        "case {case:?}: a reported endpoint must not name a host AWS serves, \
                         got {region:?}"
                    );
                }
            }
            // Two Regions never report one endpoint: the Region's own code is what a client
            // tells one Region's endpoint from another's by.
            let mut endpoints: Vec<String> = rows
                .iter()
                .map(|region| region.endpoint.clone())
                .collect();
            let reported_count = endpoints.len();
            endpoints.sort();
            endpoints.dedup();
            assert_eq!(
                endpoints.len(),
                reported_count,
                "case {case:?}: every Region must report an endpoint of its own, got \
                 {endpoints:?}"
            );
        }
    }
}

/// The value a Region was reported at selects that Region through the `endpoint` filter, so
/// a client can ask about the endpoint it was handed and be answered the one Region it
/// belongs to — and so does the endpoint identity AWS publishes for it, the form that
/// filter's own doc gives.
#[tokio::test]
async fn the_reported_endpoint_selects_its_own_region() {
    let router = emulator();
    for reached in reached_rows() {
        for signed in SIGNED {
            let case = format!("{} signed for {signed}", reached.case);
            let (status, body) = describe_reached_at(&router, reached.authority, signed, &[]).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected 200, got {status} {body}"
            );
            // The Region the report carries LAST, so the row under test is not the one a
            // request signed for that Region would report first.
            let row = reported(&case, &body)
                .into_iter()
                .next_back()
                .expect("a reported Region");
            for form in [row.endpoint.clone(), published_endpoint(&row.name)] {
                let (status, filtered) = describe_reached_at(
                    &router,
                    reached.authority,
                    signed,
                    &filters(&[("endpoint", &[form.as_str()])]),
                )
                .await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected 200 from the endpoint filter on {form:?}, got \
                     {status} {filtered}"
                );
                assert_eq!(
                    reported(&case, &filtered),
                    vec![row.clone()],
                    "case {case:?}: the endpoint {form:?} must select exactly its own Region, \
                     got {filtered}"
                );
            }
        }
    }
}
