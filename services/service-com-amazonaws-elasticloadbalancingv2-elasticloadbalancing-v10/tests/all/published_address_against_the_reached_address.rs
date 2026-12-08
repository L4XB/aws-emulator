// SPDX-License-Identifier: CC0-1.0

//! The address a load balancer publishes, against the address the CREATE REACHED this emulator
//! at.
//!
//! The rule under test: **`LoadBalancer$DNSName` is "the public DNS name of the load balancer",
//! the one address a client is handed and opens a connection to, so what is published is the
//! `host:port` of the socket this emulator opened for that load balancer in the spelling the
//! CALLER THAT WAS HANDED IT can address: the address the core says that socket is dialable at
//! where its bind names one, and the address the caller reached this emulator at where the bind
//! took every address of the machine and names none — always on that socket's own port, and
//! never on the port the control plane was reached at.**
//!
//! Why the reached address is read at all: a published value is dialled as it stands. A socket
//! bound on every address of the machine accepts a connection at each of them and names none, and
//! the loopback address the core reads such a bind as is the CALLER'S OWN loopback for a caller
//! that reached this emulator anywhere else — which reaches nothing of it. The composition is
//! the workspace's one reading of that question
//! (`service_common::data_plane_addressing::published_listener_authority`, whose own table spans
//! the bind forms); what this suite holds is that the SERVICE publishes through it, over the
//! wire, for every address a create can arrive at.
//!
//! The rows span what the rule generalises over: a create that reached this emulator at no
//! address of its own (a host naming the service, which is how every other suite's calls
//! arrive), one that reached it at a loopback address, one that reached it by the loopback NAME,
//! one whose address a front end states in `X-Forwarded-Host`, and one carrying a host of
//! somebody else's altogether. The core binds the socket it opens here on ONE address, which is
//! the bind form that names an address: under it the published value is that socket's own
//! whatever a request states, so no host a caller wrote reaches a client as the load balancer's
//! address. Which address the OTHER bind form publishes — a bind that took every address of the
//! machine, where the reached address is what is handed out — is the shared reading's own table
//! (`service_common::data_plane_addressing`), because the bind is the core's to choose and not a
//! request's.
//!
//! Every row asserts the value on the create's own answer and on what a later
//! `DescribeLoadBalancers` reports, because the published address is STORED rather than
//! recomposed per read: a client that reads it back is handed what the create handed out. No row
//! asserts a literal port — the core assigns it — so what is under test is that the value is an
//! address of this machine, that its port is the socket's and not the control plane's, and that
//! the create's answer and the read agree.
//!
//! The wire harness (`emulator`, `action`, `p`, `call_reaching`) is `provisioning_loop`'s and the
//! reading of a published address (`is_reachable_authority`, `published_port`) is
//! `load_balancer_dns_name_form`'s; nothing here restates either.

use crate::load_balancer_dns_name_form::{
    is_reachable_authority, published_host_and_port, published_port,
};
use crate::provisioning_loop::{action, call_reaching, emulator, p, Reply};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every row signs for.
const REGION: &str = "us-west-2";

/// The port a create in these rows reached this emulator's control plane at — the port the
/// published value must NOT carry, because a load balancer answers on a socket of its own.
const CONTROL_PLANE_PORT: u16 = 9297;

/// One row: the case, the load balancer's `Name`, the headers a create carries to say where it
/// reached this emulator, and a host the published value must never carry.
struct Row {
    case: &'static str,
    name: &'static str,
    headers: &'static [(&'static str, &'static str)],
    /// A host one of those headers states that the socket this emulator bound answers at NO
    /// address of — so under a bind that names one address (the core's here) the published
    /// value carries the socket's own host and never this one.
    never: Option<&'static str>,
}

/// The addresses a create can arrive at.
const ROWS: &[Row] = &[
    Row {
        case: "a create that reached this emulator at no address of its own",
        name: "reached-none",
        headers: &[],
        never: None,
    },
    Row {
        case: "a create that reached a loopback address of this emulator",
        name: "reached-loopback",
        headers: &[("host", "127.0.0.1:9297")],
        never: None,
    },
    Row {
        case: "a create that reached this emulator by the loopback name",
        name: "reached-by-name",
        headers: &[("host", "localhost:9297")],
        never: None,
    },
    Row {
        case: "a create whose address a front end states",
        name: "reached-forwarded",
        headers: &[
            ("host", "127.0.0.1:9297"),
            ("x-forwarded-host", "localhost"),
            ("x-forwarded-port", "9297"),
        ],
        never: None,
    },
    Row {
        case: "a create carrying a host of somebody else's",
        name: "reached-elsewhere",
        headers: &[("host", "alb.example.invalid:443")],
        never: Some("alb.example.invalid"),
    },
];

/// Create the load balancer `row` describes, and answer what the create replied.
async fn create(router: &MultiServiceRouter, row: &Row) -> Reply {
    let mut form = action("CreateLoadBalancer");
    form.push(p("Name", row.name));
    form.push(p("Type", "application"));
    form.push(p("Scheme", "internet-facing"));
    for index in 1..=2 {
        form.push(p(
            &format!("Subnets.member.{index}"),
            &format!("subnet-{index}{index}{index}{index}{index}{index}{index}{index}"),
        ));
    }
    let reply = call_reaching(router, REGION, row.headers, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {:?}: expected the create to be served, got {} body {}",
        row.case, reply.status, reply.body
    );
    reply
}

/// RULE: see the module docs — whatever address a create reached this emulator at, the value it
/// publishes is the `host:port` of that load balancer's own socket, on a host this machine
/// answers at and on that socket's own port, and a later read reports the very same value.
#[tokio::test]
async fn the_published_value_is_the_socket_the_caller_can_address() {
    let (router, _engine) = emulator();
    // Every value seen, so no two load balancers publish the same one however the create
    // arrived.
    let mut seen: Vec<String> = Vec::new();

    for row in ROWS {
        let case = row.case;
        let created = create(&router, row).await;
        let published = created
            .text("DNSName")
            .unwrap_or_else(|| panic!("case {case:?}: no DNSName in {}", created.body));
        let arn = created
            .text("LoadBalancerArn")
            .unwrap_or_else(|| panic!("case {case:?}: no LoadBalancerArn in {}", created.body));

        // An address of this machine: the core's own reading of which hosts it answers at.
        assert!(
            is_reachable_authority(&published),
            "case {case:?}: expected an address a client out of this process can address, got \
             {published:?}"
        );
        // On the SOCKET's port, never the one the control plane was reached at.
        let port = published_port(&published);
        assert_ne!(
            port, CONTROL_PLANE_PORT,
            "case {case:?}: a load balancer answers on a socket of its own, so the published \
             address carries that socket's port rather than the control plane's, got \
             {published:?}"
        );
        // And never a host the request merely STATED: the socket this emulator bound names one
        // address, so that address is what is published whatever a caller wrote.
        let (host, _) = published_host_and_port(&published);
        if let Some(never) = row.never {
            assert_ne!(
                host, never,
                "case {case:?}: expected no host the request stated, got {published:?}"
            );
        }

        // The read reports what the create answered: the value is stored, not recomposed.
        let mut form = action("DescribeLoadBalancers");
        form.push(p("LoadBalancerArns.member.1", &arn));
        let read = call_reaching(&router, REGION, row.headers, &form).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: expected 200 from the read, got {} body {}",
            read.status, read.body
        );
        assert_eq!(
            read.text("DNSName").as_deref(),
            Some(published.as_str()),
            "case {case:?}: a read must report the value the create published, got body {}",
            read.body
        );

        assert!(
            !seen.contains(&published),
            "case {case:?}: every load balancer publishes a value of its own, {published:?} \
             repeated"
        );
        seen.push(published);
    }
}
