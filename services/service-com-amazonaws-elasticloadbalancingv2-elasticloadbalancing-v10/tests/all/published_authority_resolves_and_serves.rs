// SPDX-License-Identifier: CC0-1.0

//! The value a load balancer publishes as its `DNSName`, RESOLVED by this machine and served at
//! the address the resolver answers with.
//!
//! The rule under test: **`LoadBalancer$DNSName` is "the public DNS name of the load balancer",
//! and what a client does with it is RESOLVE it and send the load balancer its traffic — so the
//! value published is an authority this machine's resolver answers with an address of the
//! interface this emulator's listeners are bound on, on the port that load balancer's own socket
//! accepts a connection at, and the listeners of the load balancer that published it answer
//! there. A value whose host nothing on this machine resolves is an address no client can act
//! on, whatever else is true of it.**
//!
//! The grounds. `LoadBalancer$DNSName` is documented as the public DNS name of the load balancer,
//! and `LoadBalancer$Scheme` as deciding which clients reach it ("the DNS name of an
//! Internet-facing load balancer is publicly resolvable to the public IP addresses of the
//! nodes"), which makes the value an ADDRESS and not a label: a client resolves exactly what it
//! was handed and opens a connection to what the resolver answered. `DescribeLoadBalancers`
//! reports the stored load balancer, so a read reports the address the create published.
//!
//! What this suite is beside its siblings. `load_balancer_dns_name_form` judges the FORM of the
//! published value over every family, scheme and Region, and `published_address_by_family_and_scheme`
//! holds that the value is served and metered — but both, and every other suite in this crate
//! that reaches a published address, take only the PORT out of it and dial loopback
//! (`alb_desync_mitigation_and_forwarded_for::raw_exchange`: "Only the PORT is taken from the
//! published authority"). The axis none of them covers is the one a client exercises first: the
//! HOST half, handed to this machine's resolver. A published host that resolves nowhere is
//! refused before a byte is sent, and no assertion in this crate would see it. Each row here
//! resolves the whole published authority through `tokio::net::lookup_host`, holds every answer to
//! the loopback interface the core binds its listeners on and to the port the authority names,
//! and only then dials that port and asserts what answers. The assembled emulator's suite for a
//! load balancer fronted by a Route 53 alias reads a published host the same way
//! (`core/router/tests/all/route53_alias_fronted_alb_https_listener.rs`, for an HTTPS listener
//! behind a record set); what this suite adds is that reading inside THIS crate, over the
//! plaintext listeners every family and scheme publishes an address for, with no other service
//! mounted to supply a name.
//!
//! The rows span what the rule generalises over: both families whose listeners carry a client's
//! own traffic, both schemes `LoadBalancerSchemeEnum` names, and listener `Port`s differing from
//! each other and from the port of the socket the published authority names — a `Port` is "the
//! port on which the load balancer is listening", a property of the LISTENER, so none of them may
//! change what the published value resolves to. Every row is stood up on ONE emulator and each
//! Application row asserts the body its OWN listener holds, so an address another load balancer
//! answers fails its row.
//!
//! The deployment, the per-row body and the dial are `published_address_by_family_and_scheme`'s
//! own (`deploy`, `body_of`, `accepts_a_connection`), the exchange is the crate's one raw HTTP/1.1
//! exchange on a published address and the clock-owed move to `active` is placed inside `deploy`
//! rather than slept for: what this suite holds of its own is the resolution and what it proves.
//! Each wait is bounded by one generous deadline, so a failure is a failure rather than a hang and
//! never a verdict on how fast this host runs.

use std::net::SocketAddr;
use std::time::Duration;

use crate::alb_desync_mitigation_and_forwarded_for::raw_exchange;
// The crate's one deployment of this topology, and its one dial that holds an address to
// accepting a connection.
use crate::published_address_by_family_and_scheme::{
    accepts_a_connection, body_of, deploy, Family, Published, Row,
};
// One reading of a published authority for the whole crate: "an address a client out of this
// process dials as it stands", and its host and port.
use crate::load_balancer_dns_name_form::{
    dialable_address, is_reachable_authority, published_host_and_port,
};
use crate::provisioning_loop::{action, call, emulator, p};

/// How long one resolution may take. Generous on purpose: the deadline is here only so a failure
/// is a failure rather than a hang.
const BUDGET: Duration = Duration::from_secs(60);

/// The path every Application row asks for, which no rule of its listener matches: the listener's
/// own default action is what answers it.
const ASKED_FOR: &str = "/resolved";

/// Both families against both schemes, with a listener `Port` of its own per row — including the
/// port every sibling suite already runs, so a row that only changed the port is not the only
/// evidence here.
const ROWS: &[Row] = &[
    Row {
        case: "an internet-facing application load balancer listening on 80",
        name: "resolved-app-public",
        family: Family::Application,
        scheme: "internet-facing",
        listener_port: "80",
        subnets: 2,
    },
    Row {
        case: "an internal application load balancer listening on 8080",
        name: "resolved-app-private",
        family: Family::Application,
        scheme: "internal",
        listener_port: "8080",
        subnets: 2,
    },
    Row {
        case: "an internet-facing network load balancer listening on 9000",
        name: "resolved-net-public",
        family: Family::Network,
        scheme: "internet-facing",
        listener_port: "9000",
        subnets: 1,
    },
    Row {
        case: "an internal network load balancer listening on 1234",
        name: "resolved-net-private",
        family: Family::Network,
        scheme: "internal",
        listener_port: "1234",
        subnets: 3,
    },
];

/// The `DNSName` a later `DescribeLoadBalancers` reports for the load balancer `arn` names.
async fn described_address(
    router: &::smithy_server_runtime::MultiServiceRouter,
    case: &str,
    arn: &str,
) -> String {
    let mut form = action("DescribeLoadBalancers");
    form.push(p("LoadBalancerArns.member.1", arn));
    let read = call(router, &form).await;
    assert_eq!(
        read.status, 200,
        "case {case:?}: expected the read to be served, got {} body {}",
        read.status, read.body
    );
    read.text("DNSName")
        .unwrap_or_else(|| panic!("case {case:?}: no DNSName in {read_body}", read_body = read.body))
}

/// Every address THIS MACHINE'S RESOLVER answers `published` with — the step a client takes before
/// it sends anything, and the one a published host nothing resolves fails at.
///
/// Each answer is held to what a published address must resolve to: the LOOPBACK interface the
/// core binds its listeners on unless the operator names another address, on the port the
/// authority itself names. So the port answered here is the port of this emulator's own socket,
/// and dialling it is dialling the address the resolver gave.
///
/// `pub(crate)` so a suite that drives the SAME step in front of something else — the web ACL a
/// published address is protected by (`crate::web_acl_on_the_published_address`) — resolves a
/// published value exactly the way this one does, rather than writing a second reading of it.
pub(crate) async fn resolved_loopback_port(case: &str, published: &str) -> u16 {
    let answered = tokio::time::timeout(BUDGET, tokio::net::lookup_host(published))
        .await
        .unwrap_or_else(|_| panic!("case {case:?}: resolving {published:?} did not finish"))
        .unwrap_or_else(|error| {
            panic!(
                "case {case:?}: expected {published:?} to name a host this machine resolves, got \
                 {error}"
            )
        });
    let addresses: Vec<SocketAddr> = answered.collect();
    assert!(
        !addresses.is_empty(),
        "case {case:?}: expected {published:?} to resolve to an address, got none"
    );
    let (_host, named_port) = published_host_and_port(published);
    for address in &addresses {
        assert!(
            address.ip().is_loopback(),
            "case {case:?}: expected {published:?} to resolve to the interface this emulator's \
             listeners are bound on, got {address}"
        );
        assert_eq!(
            Some(address.port()),
            named_port,
            "case {case:?}: expected {published:?} to resolve on the port it names, got {address}"
        );
    }
    addresses[0].port()
}

/// RULE: see the module docs — every published `DNSName` is an authority this machine resolves to
/// the interface the core bound, on the port of the load balancer's own socket, which accepts a
/// connection and is served by the listeners of the load balancer that published it; and a later
/// read reports the same authority.
#[tokio::test]
async fn each_published_authority_resolves_on_this_machine_and_serves_its_own_load_balancer() {
    let (router, engine) = emulator();

    let mut deployed: Vec<Published> = Vec::new();
    for row in ROWS {
        deployed.push(deploy(&router, &engine, row).await);
    }

    for (row, published) in ROWS.iter().zip(deployed.iter()) {
        let case = row.case;
        // The address of this emulator's own this load balancer is SERVED at, by the crate's one
        // reading of a published value: the value itself where a client outside this process is
        // handed one, and the address its published name resolves to otherwise.
        let served = dialable_address(&engine, &published.address);
        assert!(
            is_reachable_authority(&served),
            "case {case:?}: expected an address of this emulator a client out of this process \
             dials as it stands, got {served:?}"
        );

        // A read reports the authority the create published: it is stored, not recomposed.
        let reported = described_address(&router, case, &published.arn).await;
        assert_eq!(
            reported, published.address,
            "case {case:?}: expected the read to report the address the create published, got \
             {reported:?}"
        );

        // What a client does with it, in order: resolve the whole authority, then open a
        // connection to what the resolver answered.
        let port = resolved_loopback_port(case, &served).await;
        accepts_a_connection(row, port).await;

        // An Application listener answers the client's own request, so its rows assert the answer
        // that load balancer's OWN listener holds, sent with the whole published authority as the
        // request's `Host` exactly as a client that read it does. A Network listener hands the
        // connection on to what its target group selects, so an answer of its own would be no
        // listener's: its rows rest on the connection accepted above.
        if row.family == Family::Application {
            let request = format!(
                "GET {ASKED_FOR} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n\r\n",
                published.address
            );
            let (status, raw) = raw_exchange(case, &served, &request).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the resolved address to answer this load balancer's own \
                 action, got {status} in {raw:?}"
            );
            let answered = raw
                .split_once("\r\n\r\n")
                .map(|(_head, body)| body.to_string())
                .unwrap_or_else(|| panic!("case {case:?}: no head and body in {raw:?}"));
            assert_eq!(
                answered,
                body_of(row),
                "case {case:?}: expected the body this load balancer's own listener holds, got \
                 {answered:?}"
            );
        }
    }

    // No two load balancers published the same authority: each client is handed the address of the
    // load balancer it asked for, which is what makes resolving one of them meaningful at all.
    for (first, left) in ROWS.iter().zip(deployed.iter()) {
        for (second, right) in ROWS.iter().zip(deployed.iter()) {
            if first.name == second.name {
                continue;
            }
            assert_ne!(
                left.address, right.address,
                "case {:?} and {:?}: expected an address of its own per load balancer, both \
                 published {:?}",
                first.case, second.case, left.address
            );
        }
    }
}
