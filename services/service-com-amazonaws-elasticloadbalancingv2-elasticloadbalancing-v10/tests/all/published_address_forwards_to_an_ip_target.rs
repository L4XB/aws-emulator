// SPDX-License-Identifier: CC0-1.0

//! What a client that reads `LoadBalancer$DNSName`, dials it and sends its request is answered
//! with, when what the listener forwards to is the `ip` registration of a workload another
//! service of this emulator runs.
//!
//! The rule under test: **the value a load balancer publishes as its `DNSName` is an AUTHORITY
//! this emulator is reached at as it stands — never a NAME only this emulator's own resolvers
//! answer, and never such a name with the socket's port written into it — and a request a client
//! writes on a connection to that authority is forwarded to a healthy `ip` registration of the
//! action the listener performs and answered with the status and bytes of the server the workload
//! at that address is listening with, on the port the registration receives traffic on, whatever
//! port the listener itself declares and whichever scheme the load balancer carries.**
//!
//! The grounds. `LoadBalancer$DNSName` is "the public DNS name of the load balancer"
//! (`smithy_query(query="shape",shape="LoadBalancer",model_path="services/\
//! service-com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10/smithy-model/\
//! com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10.json")`) — the ONE value a
//! client is handed, and what a client does with it is open a connection, so a host nothing
//! outside this process resolves leaves the load balancer unreachable however well its listeners
//! are configured. `TargetGroup$TargetType` `ip` means "targets are specified by IP address" and
//! `TargetDescription$Port` is "the port on which the target is listening", so the end of a
//! `forward` is the server listening at that `address:port`; and `TargetHealth$State` `healthy`
//! is the state of a target the load balancer may send requests to, so a registration reported
//! healthy is one a request reaches rather than one the load balancer answers [`UNREACHABLE`]
//! for.
//!
//! What this suite adds beside its siblings. `load_balancer_dns_name_form`,
//! `published_dns_name_is_a_host_name` and `a_published_address_is_no_resolvable_name` pin the
//! FORM of the published value and the name kept beside it; `published_dns_name_is_dialled_as_it_stands`
//! and `published_address_by_family_and_scheme` dial it and are answered by a listener's own
//! `fixed-response`, which no target produced. The end none of them tables is the one a client in
//! front of a container-scheduled workload actually reaches: the published authority DIALLED, the
//! `forward` taken, and the WORKLOAD's own answer read back — across the schemes, the listener
//! ports and the registration ports the rule generalises over, with the port the registration
//! names carried in the answer so a forward that reached another port of the same address fails
//! its row.
//!
//! The rows differ along what the rule generalises over: the `Scheme` the load balancer carries
//! (`internal`, `internet-facing`, and a request naming none, whose documented default is the
//! public one), the `Port` the listener declares — which the published authority does not carry,
//! since the core assigns the port of the socket it opened for the load balancer — whether the
//! registration names a PORT of its own or takes the target group's, the shape of the caller's
//! `Name`, and the document asked for (the root of what the workload serves, one deeper inside
//! it, and a path the workload holds nothing at, whose `404` is the TARGET's own status and not
//! the load balancer's).
//!
//! The server behind each registration is published where the service that RUNS a workload
//! publishes one (`service_common::served_http_addresses`), which is the seam the load balancer
//! resolves a registration through; the wire harness (`emulator`, `action`, `call`, `p`) and the
//! readings of a published address (`is_reachable_authority`, `published_host`) are this crate's
//! own, and the dial is its one raw exchange on a published address. Nothing here is timed by the
//! wall clock: the clock-owed moves are placed, every wait looks for its CONDITION under one
//! generous deadline, and no assertion is made on elapsed time.

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use ::service_common::served_http_addresses::{
    AddressAnswer, ServedAddressHandle, ServedAddresses, ServesHttp,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::alb_data_plane::{
    body_of, described_dns_name, ip_target_group, seed_workload_interface, settle,
    WORKLOAD_ADDRESS, WORKLOAD_VPC,
};
use crate::alb_lambda_target_health_check::make_checks_due;
use crate::alb_lambda_target_published_address::exchange;
use crate::load_balancer_dns_name_form::{
    dialable_address, is_reachable_authority, published_host, published_host_and_port,
};
use crate::provisioning_loop::{action, call, emulator, first_text, health_block, members, p};

/// How long a wait gives the condition it looks for, and how long between two looks. Generous on
/// purpose: everything waited for happens in this process, the deadline is only here so a failure
/// is a failure rather than a hang, and nothing below asserts on elapsed time.
const DEADLINE: Duration = Duration::from_secs(120);
const POLL: Duration = Duration::from_millis(50);

/// The state a registration the load balancer may send requests to reads
/// (`TargetHealthStateEnum`), which every row waits for before it dials anything.
const HEALTHY: &str = "healthy";

/// The port the target groups below receive traffic on, which is the port a registration that
/// names none of its own takes ("the port on which the target is listening" defaults to the
/// group's), and the second port the same workload is listening on, for the registrations that
/// name one.
const GROUP_PORT: i32 = 80;
const OWN_PORT: i32 = 8081;

/// The marker the workload's own server writes into every document it serves, so an answer
/// anything else produced fails its row.
const MARKER: &str = "SERVED-BY-THE-WORKLOAD";

/// The media type that server answers with.
const TEXT: &str = "text/plain";

/// The paths the rows ask for: the root of what the workload serves, a document deeper inside it,
/// and a path the workload holds nothing at.
const ROOT_PATH: &str = "/";
const DEEP_PATH: &str = "/pages/deep.html";
const MISSING_PATH: &str = "/pages/not-written.html";

/// The status the workload answers a document it holds with, and the one it answers a path it
/// holds nothing at.
const SERVED: u16 = 200;
const NOT_FOUND: u16 = 404;

/// The status the LOAD BALANCER answers for a target it could not establish a connection to,
/// which no row of a registration reported [`HEALTHY`] may be answered with. Named so a row's
/// message says what the status it got would have meant.
const UNREACHABLE: u16 = 502;

/// The body the workload answers a path it holds nothing at with, which is its own document
/// just as the served ones are: a row asking for that path is answered the target's bytes, not
/// a status the load balancer generated.
const NOTHING_HELD_BODY: &str = "no document here";

/// The server one workload of this emulator is listening with, on ONE of its ports: every
/// document it serves names the port it was reached on, so an answer carries which port of the
/// address the forward connected to.
#[derive(Debug)]
struct Workload {
    port: i32,
}

impl ServesHttp for Workload {
    fn serve(&self, method: &str, path: &str) -> Option<AddressAnswer> {
        // The one path this workload's program never wrote a document at, which its own server
        // answers for — a status of the TARGET, carrying no document of it.
        if path == MISSING_PATH {
            return Some(AddressAnswer {
                status: NOT_FOUND,
                content_type: Some(TEXT.to_string()),
                body: NOTHING_HELD_BODY.as_bytes().to_vec(),
            });
        }
        Some(AddressAnswer {
            status: SERVED,
            content_type: Some(TEXT.to_string()),
            body: format!("{MARKER} {} {method} {path}", self.port).into_bytes(),
        })
    }
}

/// One row: the load balancer it stands up, the listener it answers on, the registration behind
/// it, the document the client asks for and the answer the client must get.
struct Row {
    case: &'static str,
    /// The `Name` the load balancer is created with, and the `Name` of its own target group.
    name: &'static str,
    group: &'static str,
    /// The `Scheme` the request names, and `None` for a request that names none.
    scheme: Option<&'static str>,
    /// The `Port` the listener declares, which the published authority does not carry.
    listener_port: &'static str,
    /// The port the registration names, and `None` for one that takes the group's.
    registration_port: Option<i32>,
    /// The document the client asks for, and the status the target answers it with.
    path: &'static str,
    status: u16,
}

impl Row {
    /// The port the forward connects to: the registration's own where it names one, and the
    /// target group's otherwise — the value the workload's answer has to carry.
    fn served_port(&self) -> i32 {
        self.registration_port.unwrap_or(GROUP_PORT)
    }
}

const ROWS: &[Row] = &[
    Row {
        // "If `scheme` is not specified, the default is internet-facing"
        // (`CreateLoadBalancerInput$Scheme`).
        case: "a load balancer naming no scheme, listening on 80, forwarding to the registration \
               that takes the group's port",
        name: "ip-dial-default",
        group: "ip-dial-default-tg",
        scheme: None,
        listener_port: "80",
        registration_port: None,
        path: ROOT_PATH,
        status: SERVED,
    },
    Row {
        case: "an internal load balancer listening on 8080, forwarding to the registration that \
               names a port of its own",
        name: "ip-dial-internal-8080",
        group: "ip-dial-internal-tg",
        scheme: Some("internal"),
        listener_port: "8080",
        registration_port: Some(OWN_PORT),
        path: DEEP_PATH,
        status: SERVED,
    },
    Row {
        case: "an internet-facing load balancer listening on 9000, asked for a path the workload \
               holds nothing at",
        name: "ip-dial-public-9000",
        group: "ip-dial-public-tg",
        scheme: Some("internet-facing"),
        listener_port: "9000",
        registration_port: None,
        path: MISSING_PATH,
        status: NOT_FOUND,
    },
    Row {
        case: "an internal load balancer with digits in its name, listening on 1234, forwarding \
               to the registration that names a port of its own",
        name: "ip-dial-7-edge-01",
        group: "ip-dial-7-edge-tg",
        scheme: Some("internal"),
        listener_port: "1234",
        registration_port: Some(OWN_PORT),
        path: ROOT_PATH,
        status: SERVED,
    },
];

/// Create the load balancer `row` asks for, and answer its ARN beside the `DNSName` the create
/// published.
async fn load_balancer(router: &MultiServiceRouter, row: &Row) -> (String, String) {
    let mut form = action("CreateLoadBalancer");
    form.push(p("Name", row.name));
    if let Some(scheme) = row.scheme {
        form.push(p("Scheme", scheme));
    }
    form.push(p("Subnets.member.1", "subnet-11111111"));
    form.push(p("Subnets.member.2", "subnet-22222222"));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {:?}: expected 200 from CreateLoadBalancer, got {} body {}",
        row.case, reply.status, reply.body
    );
    let arn = reply
        .text("LoadBalancerArn")
        .unwrap_or_else(|| panic!("case {:?}: no LoadBalancerArn in {}", row.case, reply.body));
    let published = reply
        .text("DNSName")
        .unwrap_or_else(|| panic!("case {:?}: no DNSName in {}", row.case, reply.body));
    (arn, published)
}

/// Register [`WORKLOAD_ADDRESS`] with the target group `arn` names, naming the port `row` asks
/// for where it asks for one.
async fn register(router: &MultiServiceRouter, row: &Row, arn: &str) {
    let mut form = action("RegisterTargets");
    form.push(p("TargetGroupArn", arn));
    form.push(p("Targets.member.1.Id", WORKLOAD_ADDRESS));
    if let Some(port) = row.registration_port {
        form.push(p("Targets.member.1.Port", &port.to_string()));
    }
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {:?}: expected 200 from RegisterTargets, got {} body {}",
        row.case, reply.status, reply.body
    );
}

/// Create the listener `row` declares, whose DEFAULT action forwards to `group` — the action a
/// request no rule of the listener matches is answered by.
async fn listener(router: &MultiServiceRouter, row: &Row, lb_arn: &str, group: &str) {
    let mut form = action("CreateListener");
    form.push(p("LoadBalancerArn", lb_arn));
    form.push(p("Protocol", "HTTP"));
    form.push(p("Port", row.listener_port));
    form.push(p("DefaultActions.member.1.Type", "forward"));
    form.push(p("DefaultActions.member.1.TargetGroupArn", group));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {:?}: expected 200 from CreateListener, got {} body {}",
        row.case, reply.status, reply.body
    );
}

/// The `Port` the target group `arn` receives traffic on, as a client reads it — the port a
/// registration that names none of its own takes.
///
/// Read back rather than restated: the group is created through the crate's own shared helper
/// ([`ip_target_group`]), so a row that expects the group's port asserts the port the group
/// really holds and a change in that helper fails loudly here instead of silently moving what
/// the rows expect.
async fn group_port(router: &MultiServiceRouter, case: &str, arn: &str) -> i32 {
    let mut form = action("DescribeTargetGroups");
    form.push(p("TargetGroupArns.member.1", arn));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from DescribeTargetGroups, got {} body {}",
        reply.status, reply.body
    );
    reply
        .text("Port")
        .and_then(|port| port.parse().ok())
        .unwrap_or_else(|| panic!("case {case:?}: no Port in {}", reply.body))
}

/// The state every registration of the target group `arn` reads right now, as a client reads it.
async fn health(router: &MultiServiceRouter, case: &str, arn: &str) -> Vec<String> {
    let mut form = action("DescribeTargetHealth");
    form.push(p("TargetGroupArn", arn));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from DescribeTargetHealth, got {} body {}",
        reply.status, reply.body
    );
    members(&reply.body, "TargetHealthDescriptions")
        .iter()
        .map(|description| {
            // The health's own block, because the administrative override beside it carries
            // members of the same names.
            first_text(&health_block(description), "State").unwrap_or_default()
        })
        .collect()
}

/// Look at the target group `arn` until every registration it holds reads [`HEALTHY`].
///
/// Each look first places the instant the next check of every registration is owed at
/// ([`make_checks_due`]): the verdict is a RUN of the group's own checks and those checks are the
/// clock's to make, so what this waits for is the checks rather than a cadence passing on this
/// host.
///
/// `pub(crate)` so every suite that dials a published address in front of an `ip` registration
/// waits for that registration the same way, rather than keeping a second copy of this loop.
pub(crate) async fn healthy(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    case: &str,
    arn: &str,
) {
    let deadline = Instant::now() + DEADLINE;
    loop {
        make_checks_due(engine);
        let reported = health(router, case, arn).await;
        let settled = !reported.is_empty() && reported.iter().all(|state| state == HEALTHY);
        if settled || Instant::now() >= deadline {
            assert!(
                settled,
                "case {case:?}: expected every registration to reach {HEALTHY}, got {reported:?}"
            );
            return;
        }
        ::tokio::time::sleep(POLL).await;
    }
}

/// Hold the value the load balancer published to leading to THIS emulator: the NAME Elastic Load
/// Balancing's own form gives it, which this emulator serves at an address of its own and which
/// every client of such a load balancer resolves, or an address a client DIALS as it stands — and
/// never the name with the socket's port written into it, which is neither.
///
/// `pub(crate)` so every suite that holds a published value to leading to this emulator asks that
/// question the same way.
pub(crate) fn is_an_address_of_this_emulator(
    case: &str,
    engine: &Arc<engine::InMemoryEngine>,
    published: &str,
) {
    let name = published_host(engine, published);
    assert!(
        !name.is_empty(),
        "case {case:?}: expected the load balancer that published {published:?} to be given a \
         name of its own"
    );
    if published == name {
        // The NAME it publishes, which this emulator serves at an address of its own: a client
        // inside the emulated network resolves the name and reaches that address.
        assert!(
            is_reachable_authority(&dialable_address(engine, published)),
            "case {case:?}: expected this emulator to serve {published:?} at an address a client \
             can dial"
        );
        return;
    }
    assert!(
        is_reachable_authority(published),
        "case {case:?}: expected an address a client that reads DNSName can dial as it stands, \
         got {published:?}"
    );
    let (host, port) = published_host_and_port(published);
    let port = port.unwrap_or_else(|| {
        panic!("case {case:?}: the published address {published:?} carries no port to dial")
    });
    assert!(
        host != name,
        "case {case:?}: expected the published address to carry an interface of this emulator \
         rather than the name {name:?}, got {host:?} in {published:?}"
    );
    assert_ne!(
        published,
        format!("{name}:{port}"),
        "case {case:?}: expected the published value to be an address of this emulator, got the \
         name it is given with the socket's port written into it"
    );
}

/// RULE: see the module docs — the value published is an address of this emulator, and a request
/// dialled to it is answered by the server the healthy `ip` registration's workload is listening
/// with, on the port that registration receives traffic on.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_published_address_is_dialled_and_answered_by_the_ip_targets_own_server() {
    let (router, engine) = emulator();
    // The address every registration below names belongs to an interface of the account, so a
    // check of it is one this emulator holds something behind.
    seed_workload_interface(&engine);

    // The workload's own servers, listening for the whole run on the two ports the rows register:
    // published where the service that RUNS a workload publishes one, before any health is waited
    // for, so each registration is one the load balancer chooses a target among.
    let addresses = ServedAddresses::of(&*engine).expect("the shared engine vends the records");
    let _listening: Vec<ServedAddressHandle> = [GROUP_PORT, OWN_PORT]
        .into_iter()
        .map(|port| addresses.publish(WORKLOAD_ADDRESS, port, Arc::new(Workload { port })))
        .collect();

    // Every row's load balancer is stood up before anything is dialled, so each address is dialled
    // with the other rows' load balancers live beside it and can answer for no other one.
    let mut deployed: Vec<(String, String, String)> = Vec::new();
    for row in ROWS {
        let (lb_arn, published) = load_balancer(&router, row).await;
        let group = ip_target_group(&router, row.group, WORKLOAD_VPC).await;
        // The port the group receives traffic on is the one a registration naming none takes,
        // so it is read off the group rather than assumed.
        let held = group_port(&router, row.case, &group).await;
        assert_eq!(
            held, GROUP_PORT,
            "case {:?}: the rows that take the group's port expect it to receive traffic on \
             {GROUP_PORT}, got {held}",
            row.case
        );
        register(&router, row, &group).await;
        listener(&router, row, &lb_arn, &group).await;
        // The move to `active` the clock owes the load balancer, and the instants its checks are
        // owed at: placed rather than slept for.
        settle(&engine, &lb_arn, SystemTime::now() - Duration::from_secs(1));
        deployed.push((lb_arn, published, group));
    }

    for (row, (lb_arn, published, group)) in ROWS.iter().zip(deployed.iter()) {
        let case = row.case;
        // The ONE value a client is handed: the create's and a later read's agree on it, and it is
        // an address of this emulator rather than a name only this emulator resolves.
        let reported = described_dns_name(&router, case, lb_arn).await;
        assert_eq!(
            &reported, published,
            "case {case:?}: the create and a later read must publish one value, got {published:?} \
             then {reported:?}"
        );
        is_an_address_of_this_emulator(case, &engine, published);

        // The registration the listener forwards to is one the load balancer's own checks found
        // healthy, which is what the rule is about.
        healthy(&router, &engine, case, group).await;

        // The request, written on a real connection to the address this emulator serves the load
        // balancer at, carrying the value it published as the `Host`.
        let answered = exchange(case, &dialable_address(&engine, published), row.path).await;
        assert_eq!(
            answered.status, row.status,
            "case {case:?}: expected the target's own HTTP {} from the published address, got {} \
             in {:?} (a {UNREACHABLE} would be the load balancer's own answer for a target it \
             could not connect to, which a registration reported {HEALTHY} must never earn)",
            row.status, answered.status, answered.raw
        );

        let body = body_of(case, &answered.raw);
        if row.status != SERVED {
            assert_eq!(
                body, NOTHING_HELD_BODY,
                "case {case:?}: expected the bytes the workload answers a path it holds nothing \
                 at with, got {body:?}"
            );
            assert!(
                !body.contains(MARKER),
                "case {case:?}: a status the workload answered for a path it holds nothing at \
                 carries no document of it, got {body:?}"
            );
            continue;
        }
        // The answer is the WORKLOAD's own document: its marker, the port the registration
        // receives traffic on, and the request the load balancer forwarded.
        assert_eq!(
            body,
            format!("{MARKER} {} GET {}", row.served_port(), row.path),
            "case {case:?}: expected the document of the server listening at {WORKLOAD_ADDRESS} on \
             {}, got {body:?}",
            row.served_port()
        );
    }

    // Serving those requests moved nothing: every registration still reads the state the client
    // read as proof the path was wired.
    for (row, (_lb_arn, _published, group)) in ROWS.iter().zip(deployed.iter()) {
        let reported = health(&router, row.case, group).await;
        assert!(
            !reported.is_empty() && reported.iter().all(|state| state == HEALTHY),
            "case {:?}: serving a request must leave the registration as it was, got {reported:?}",
            row.case
        );
    }
}
