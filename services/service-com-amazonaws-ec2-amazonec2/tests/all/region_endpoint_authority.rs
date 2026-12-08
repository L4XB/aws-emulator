// SPDX-License-Identifier: CC0-1.0

//! `DescribeRegions` reports each Region at the endpoint PUBLISHED for it, whatever address
//! the request reached this emulator at.
//!
//! THE RULE: `Region$Endpoint` is "The Region service endpoint"
//! (`smithy_query(query="doc",shape="Region",member="Endpoint")`), which for this service is
//! the endpoint identity published for the Region — this service's endpoint prefix, the
//! Region's own code and the DNS suffix of the Region's partition
//! (`ec2.us-east-1.amazonaws.com`, the one form the operation's `endpoint` filter doc gives).
//! It is a FACT of the Region, the same for every caller and every call, so no row of a report
//! is derived from the address the request arrived at, and no row carries another row's
//! Region.
//!
//! Each row of the table below differs in the FORM of the address the request reached: an
//! address with a port, a bracketed IPv6 address with a port, a name in the loopback zone
//! with a port, an address naming no port, a request addressed to one of Amazon Web Services'
//! own hosts, and a request stating no host at all. Every form must answer the same published
//! endpoint, which is what says the value is not read off the request. Each form is driven for
//! more than one signed Region, because the rule is about every row of every report rather
//! than about one Region.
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

/// The DNS suffix the endpoints of the commercial partition carry, as the partition metadata
/// publishes it. Every Region reported for a call signed in that partition — which is every
/// call this suite drives ([`SIGNED`]) — carries it.
const COMMERCIAL_DNS_SUFFIX: &str = "amazonaws.com";

/// The endpoint identity published for `region`: this service's endpoint prefix, the Region
/// code and its partition's DNS suffix.
fn published_endpoint(region: &str) -> String {
    format!("ec2.{region}.{COMMERCIAL_DNS_SUFFIX}")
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

/// One row of the table: the case and the address the request arrived at.
struct Reached {
    case: &'static str,
    authority: Option<&'static str>,
}

/// The address forms a request reaches this emulator at. None of them is what the reported
/// endpoint is built from, which is what these rows are here to show.
const REACHED: [Reached; 6] = [
    Reached {
        case: "an address and the port this emulator accepts on",
        authority: Some("127.0.0.1:9297"),
    },
    Reached {
        case: "a bracketed IPv6 address and a port",
        authority: Some("[::1]:8443"),
    },
    Reached {
        case: "a name in the loopback zone and a port",
        authority: Some("localhost:41234"),
    },
    Reached {
        case: "an address naming no port at all",
        authority: Some("127.0.0.1"),
    },
    Reached {
        case: "one of Amazon Web Services' own regional endpoint names",
        authority: Some("ec2.eu-central-1.amazonaws.com"),
    },
    Reached {
        case: "a request stating no host at all",
        authority: None,
    },
];

/// The Regions every call below is signed for: two Regions of the commercial partition, so
/// each claim is about the whole report rather than about the one Region a request was signed
/// for.
const SIGNED: [&str; 2] = ["us-east-1", "eu-west-3"];

/// Every Region reports the endpoint published for it, with its OWN Region code in the
/// endpoint's leading labels — the same value whatever address the request reached.
#[tokio::test]
async fn a_region_reports_its_published_endpoint_whatever_address_the_request_reached() {
    let router = emulator();
    for reached in &REACHED {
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
                    published_endpoint(&region.name),
                    "case {case:?}: expected the endpoint published for the Region, got \
                     {region:?}"
                );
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
/// belongs to.
#[tokio::test]
async fn the_reported_endpoint_selects_its_own_region() {
    let router = emulator();
    for reached in &REACHED {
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
            let (status, filtered) = describe_reached_at(
                &router,
                reached.authority,
                signed,
                &filters(&[("endpoint", &[row.endpoint.as_str()])]),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected 200 from the endpoint filter, got {status} {filtered}"
            );
            assert_eq!(
                reported(&case, &filtered),
                vec![row.clone()],
                "case {case:?}: the reported endpoint {:?} must select exactly its own \
                 Region, got {filtered}",
                row.endpoint
            );
        }
    }
}
