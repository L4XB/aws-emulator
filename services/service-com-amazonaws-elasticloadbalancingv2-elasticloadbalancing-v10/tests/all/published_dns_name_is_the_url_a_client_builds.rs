// SPDX-License-Identifier: CC0-1.0

//! The value a load balancer publishes as its `DNSName`, written VERBATIM into the URL a client
//! builds from it.
//!
//! The rule under test: **a member that publishes where a client reaches a resource's data plane
//! carries an AUTHORITY of this emulator — so the value a client writes straight into
//! `http://<value>/<path>` parses as a URL whose authority IS that value, whose host is an
//! interface this machine answers at with no name of this emulator's own to resolve first, and
//! whose port is the port of the socket this emulator opened for that resource; the authority that
//! URL recovers is served, and what answers there is the resource the value was published for.**
//!
//! The grounds. `LoadBalancer$DNSName` is "the public DNS name of the load balancer"
//! (`smithy_query(query="shape",shape="LoadBalancer",model_path="services/\
//! service-com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10/smithy-model/\
//! com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10.json")`), and
//! `LoadBalancer$Scheme` describes it as what "is publicly resolvable to the … IP addresses of
//! the nodes": it is the ONE value a client is handed for the load balancer, and the first thing
//! a client does with it is paste it into the URL it is about to fetch. A value that is no URL
//! authority — a host nothing outside this process resolves, a name with a port glued on — is
//! refused by the client's own URL handling before a byte is sent, so the load balancer is
//! unreachable however well its listeners are configured.
//!
//! What this suite adds beside its siblings. `load_balancer_dns_name_form` tables the FORM of the
//! value per family, scheme and Region; `published_dns_name_is_a_host_name` reads the value and
//! the NAME kept beside it together; `published_dns_name_is_dialled_as_it_stands` and
//! `published_address_by_family_and_scheme` dial it, and `published_authority_resolves_and_serves`
//! hands it to this machine's resolver. Every one of them takes the value apart with this crate's
//! own readings and dials loopback itself. The step none of them takes is the client's FIRST one:
//! putting the value into `http://<value>/<path>` and letting a URL parser decide what the host
//! and the port are. This suite parses that URL, asserts the authority it recovered is the
//! published value unchanged, holds its host to being an interface this machine answers at and its
//! port to being the one the CORE bound for that load balancer (read off the store rather than
//! asserted against the listener's declared `Port`), and only then exchanges a request on it — so
//! a published value that is no authority at all fails here before anything is sent.
//!
//! The rows differ along what the rule generalises over: both families whose listeners carry a
//! client's own traffic (the Application family's, which answer the client's request, and the
//! Network family's, which hand the connection on to what their target group selects), both
//! schemes `LoadBalancerSchemeEnum` names, the `Port` each listener declares — which the
//! published value does not carry, so no row's port may appear in it — the shape of the caller's
//! `Name`, and how many subnets the load balancer is placed across. No row asserts a literal host
//! or a literal port: the core assigns the bind interface and the port of every socket it opens.
//!
//! The deployment of this topology (`Family`, `Row`, `Published`, `deploy`, `body_of`) and the dial
//! that holds an authority to accepting a connection (`accepts_a_connection`) are
//! `published_address_by_family_and_scheme`'s, the exchange is the crate's one raw HTTP/1.1
//! exchange on a published address (`alb_desync_mitigation_and_forwarded_for::raw_exchange`), the
//! readings of a published address (`is_reachable_authority`, `published_port`) and of the name
//! kept beside it (`published_host`) are `load_balancer_dns_name_form`'s, and the wire harness is
//! `provisioning_loop`'s; nothing here restates them. What this file holds of its own is the URL
//! round-trip and the port the core bound read off the store. Each wait is bounded by one generous
//! deadline, so a failure is a failure rather than a hang and never a verdict on how fast this host
//! runs.

use std::sync::Arc;

use http::Uri;

use crate::alb_desync_mitigation_and_forwarded_for::raw_exchange;
use crate::load_balancer_dns_name_form::{
    dialable_address, is_reachable_authority, published_host, published_port,
};
use crate::provisioning_loop::emulator;
use crate::published_address_by_family_and_scheme::{
    accepts_a_connection, body_of, deploy, Family, Published, Row,
};
use service_com_amazonaws_elasticloadbalancingv2_elasticloadbalancing_v10::state::ComAmazonawsElasticloadbalancingv2ElasticloadbalancingV10State as ElbState;
use service_common::data_plane_addressing::{addressed_port, addresses_an_aws_endpoint};

/// The path every row asks for, which no rule of any listener matches: the listener's own default
/// action answers it, so the answer is that load balancer's stored configuration and nothing else.
const ASKED_FOR: &str = "/from/a/url";

/// The scheme a client writes ahead of the published value for a plaintext listener.
const SCHEME: &str = "http";

/// The status an Application row's own `fixed-response` action answers with.
const OK: u16 = 200;

/// Both families whose listeners carry a client's traffic, against both schemes, with a listener
/// `Port` and a `Name` shape of its own per row.
const ROWS: &[Row] = &[
    Row {
        case: "an internet-facing application load balancer listening on 80",
        name: "url-app-public",
        family: Family::Application,
        scheme: "internet-facing",
        listener_port: "80",
        subnets: 2,
    },
    Row {
        case: "an internal application load balancer listening on 8080",
        name: "url-app-private",
        family: Family::Application,
        scheme: "internal",
        listener_port: "8080",
        subnets: 2,
    },
    Row {
        case: "an internal application load balancer with digits in its name on 443",
        name: "url-app-7-edge-03",
        family: Family::Application,
        scheme: "internal",
        listener_port: "443",
        subnets: 3,
    },
    Row {
        case: "an internet-facing network load balancer listening on 9000",
        name: "url-net-public",
        family: Family::Network,
        scheme: "internet-facing",
        listener_port: "9000",
        subnets: 1,
    },
    Row {
        case: "an internal network load balancer listening on 1234",
        name: "url-net-private",
        family: Family::Network,
        scheme: "internal",
        listener_port: "1234",
        subnets: 3,
    },
];

/// The HOST and the PORT a client's own URL handling recovers from `http://<published><path>` —
/// the first thing a client handed `published` does with it, and the step a value that is no
/// authority fails at.
///
/// Everything the URL is held to is held to here: it parses at all, its scheme is the one the
/// client wrote, its authority is the published value UNCHANGED (so the value carried no scheme,
/// no path and nothing a parser had to move), its path is the one the client asked for, and the
/// host it carries is never a host of AWS's own, which resolves nowhere near this process or,
/// worse, at genuine AWS infrastructure. A value carrying a PORT is also held to being an
/// interface this machine answers at with no name of this emulator's own to resolve first
/// ([`is_reachable_authority`], the crate's one reading of such an address); a value carrying
/// none is the NAME the load balancer publishes, which a client resolves before it dials.
///
/// Answers the host the URL carries and the port it names, where it names one.
fn url_host_and_port(case: &str, published: &str) -> (String, Option<u16>) {
    let written = format!("{SCHEME}://{published}{ASKED_FOR}");
    let url: Uri = written.parse().unwrap_or_else(|error| {
        panic!("case {case:?}: expected {written:?} to be a URL a client can fetch, got {error}")
    });
    assert_eq!(
        url.scheme_str(),
        Some(SCHEME),
        "case {case:?}: expected the scheme the client wrote in {written:?}"
    );
    let authority = url
        .authority()
        .unwrap_or_else(|| panic!("case {case:?}: no authority in {written:?}"))
        .as_str()
        .to_string();
    assert_eq!(
        authority, published,
        "case {case:?}: expected the published value to BE the URL's authority, got {authority:?}"
    );
    assert_eq!(
        url.path(),
        ASKED_FOR,
        "case {case:?}: expected the path the client asked for in {written:?}"
    );
    // A published value carrying a PORT is an authority a client reaches with no name of this
    // emulator's own to resolve: a name only this emulator's own resolvers answer leads a client
    // outside this process nowhere, whatever zone it sits in.
    let port = url.port_u16();
    if port.is_some() {
        assert!(
            is_reachable_authority(&authority),
            "case {case:?}: expected an authority a client reaches without resolving a name of \
             this emulator's own, got {authority:?}"
        );
    }
    let host = url
        .host()
        .unwrap_or_else(|| panic!("case {case:?}: no host in {written:?}"))
        .to_string();
    assert!(
        !addresses_an_aws_endpoint(&host),
        "case {case:?}: expected no host of AWS's own, got {host:?}"
    );
    if let Some(port) = port {
        assert_eq!(
            port,
            published_port(published),
            "case {case:?}: expected one reading of the port of {published:?}"
        );
    }
    // An IPv6 literal is written in brackets inside an authority and dialled without them.
    let dialable = host.trim_matches(|bracket| bracket == '[' || bracket == ']');
    (dialable.to_string(), port)
}

/// The PORT of the socket the core BOUND for the load balancer served at `published`, read off the
/// one store the control plane writes
/// ([`service_com_amazonaws_elasticloadbalancingv2_elasticloadbalancing_v10::state::LoadBalancerRecord::served_authority`],
/// "the `host:port` this emulator SERVES this load balancer at … the socket the create opened for
/// it").
///
/// The POSITIVE reading of what the published port must be: a listener's own `Port` is "the port on
/// which the load balancer is listening", a property of the LISTENER, so the address the control
/// plane publishes carries the SOCKET's port whatever any listener declares.
fn bound_port(engine: &Arc<engine::InMemoryEngine>, case: &str, published: &str) -> u16 {
    let state = engine.state::<ElbState>();
    let store = state.lock();
    let served = store
        .load_balancers
        .values()
        .find(|record| record.dns_name == published)
        .map(|record| record.served_authority.clone())
        .unwrap_or_else(|| panic!("case {case:?}: no load balancer is served at {published:?}"));
    addressed_port(Some(&served))
        .and_then(|port| u16::try_from(port).ok())
        .unwrap_or_else(|| {
            panic!("case {case:?}: the socket this emulator bound, {served:?}, carries no port")
        })
}

// ---------------------------------------------------------------------------
// RULE: see the module docs — the published value is the authority of the URL a client builds
// from it, and that authority answers for the load balancer that published it.
// ---------------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn every_published_dns_name_is_the_authority_of_the_url_a_client_builds_from_it() {
    let (router, engine) = emulator();

    // Every row is stood up before anything is fetched, so each URL is built with the other rows'
    // load balancers live beside it.
    let mut deployed: Vec<Published> = Vec::new();
    for row in ROWS {
        deployed.push(deploy(&router, &engine, row).await);
    }

    for (row, published) in ROWS.iter().zip(deployed.iter()) {
        let case = row.case;
        let address = published.address.as_str();
        // The NAME Elastic Load Balancing's own form gives the load balancer, which is the value
        // itself for a load balancer every client of which is one inside the emulated network and
        // a value of its own — never the URL's host — for one that publishes an address.
        let name = published_host(&engine, address);
        assert!(
            !name.is_empty(),
            "case {case:?}: expected this load balancer to be given a name of its own"
        );
        let served = dialable_address(&engine, address);
        assert!(
            is_reachable_authority(&served),
            "case {case:?}: expected this emulator to serve the load balancer at an address a \
             client dials as it stands, got {served:?}"
        );

        let (host, url_port) = url_host_and_port(case, address);
        let port = published_port(&served);
        match url_port {
            Some(url_port) => {
                assert!(
                    host != name,
                    "case {case:?}: expected the URL to carry an address rather than the name \
                     {name:?}, got {host:?}"
                );
                assert_eq!(
                    url_port, port,
                    "case {case:?}: expected the URL to name the port this emulator serves the \
                     load balancer on"
                );
            }
            // The URL a client builds from a published NAME carries that name and no port: it
            // resolves the name and dials the address this emulator serves the load balancer at.
            None => assert_eq!(
                host, name,
                "case {case:?}: expected the URL to carry the name the load balancer publishes"
            ),
        }
        // The address the CORE bound for this load balancer is what the published port names: a
        // listener's own `Port` is the LISTENER's property, so no row's declared port decides the
        // address the control plane published.
        assert_eq!(
            port,
            bound_port(&engine, case, address),
            "case {case:?}: expected the port of the socket this emulator opened for this load \
             balancer in {served:?}"
        );

        match row.family {
            // An Application listener answers the client's own request, so the row asserts the
            // answer that load balancer's OWN default action holds — a URL that reached another
            // load balancer, or this emulator's front door, answers something else. The authority
            // the URL carries IS the published value, held to that above, so the crate's own
            // exchange on that value is the exchange with the host and port the URL recovered.
            Family::Application => {
                let request = format!(
                    "GET {ASKED_FOR} HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\n\r\n"
                );
                let (status, raw) = raw_exchange(case, &served, &request).await;
                assert_eq!(
                    status, OK,
                    "case {case:?}: expected HTTP {OK} from {served}, got {status} in {raw:?}"
                );
                let answered = raw
                    .split_once("\r\n\r\n")
                    .map(|(_head, body)| body.to_string())
                    .unwrap_or_else(|| panic!("case {case:?}: no head and body in {raw:?}"));
                assert_eq!(
                    answered,
                    body_of(row),
                    "case {case:?}: expected the body of the load balancer that published \
                     {address}, got {answered:?}"
                );
                for other in ROWS {
                    assert!(
                        other.name == row.name || !raw.contains(&body_of(other)),
                        "case {case:?}: {address} must answer its own load balancer, it answered \
                         {raw:?} with {:?} in it",
                        body_of(other)
                    );
                }
            }
            // A Network listener hands the connection it accepts to what its target group selects,
            // so an answer of its own would be no listener's: the row rests on the authority the
            // URL recovered accepting the connection.
            Family::Network => accepts_a_connection(row, port).await,
        }
    }

    // No two load balancers publish the same authority: one URL shared by all of them would leave
    // nothing in a request addressed there to say which load balancer its client was handed it for.
    for (first, left) in ROWS.iter().zip(deployed.iter()) {
        for (second, right) in ROWS.iter().zip(deployed.iter()) {
            assert!(
                first.name == second.name || left.address != right.address,
                "case {:?} and {:?}: expected an authority of its own per load balancer, both \
                 published {:?}",
                first.case,
                second.case,
                left.address
            );
        }
    }
}
