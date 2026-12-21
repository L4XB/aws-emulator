// SPDX-License-Identifier: CC0-1.0

//! The address an Application Load Balancer publishes in front of an `awsvpc` Amazon ECS task,
//! read and dialled by the client that was handed it — whatever `Port` the load balancer's
//! listener declares.
//!
//! RULE: **`LoadBalancer$DNSName` is "the public DNS name of the load balancer", so the value
//! published is an address the client that was handed it ADDRESSES as it stands: a host this
//! emulator answers at — one naming the interface its listeners are bound on — carrying the port
//! of that load balancer's own socket, and never a name no resolver on this machine answers nor a
//! host with a port buried inside it. A request a client sends to that address is performed by the
//! listener's default `forward` action and answered with the bytes of the `ip` registration the
//! group's own checks found `healthy`, whatever `Port` the listener was created with and whatever
//! port the registration receives traffic on.**
//!
//! The grounds. `CreateListenerInput$Port` is "the port on which the load balancer is listening"
//! and a `forward` action names "the target group" a request is sent to, so the Port is a property
//! of the LISTENER and not of the address the control plane publishes: the published value stays
//! the one address of this load balancer either way, and a client handed it is answered by the
//! listener that address reaches. `TargetGroup$Port` is "the port on which the targets receive
//! traffic" — a port of the TARGET, chosen independently of the listener's — and
//! `TargetDescription$Port` is "the port on which the target is listening", which for a task that
//! "use[s] the `awsvpc` network mode [and is] associated with an elastic network interface" is the
//! container port the service's `loadBalancers` binding names. `TargetHealth$State` `healthy` is
//! the state of a target the load balancer may send requests to, so a registration reported
//! healthy is one a request reaches.
//!
//! What this suite is beside its siblings: every other suite of this topology creates its listener
//! on port 80 ([`crate::ecs_alb_serves_its_awsvpc_tasks_container`]'s own front door does), so the
//! rows here are the ones that vary the LISTENER's `Port` and the port the TARGET receives traffic
//! on independently of each other — including both orders of the two differing — while asserting
//! the one thing a published value has to be. That a published address names its OWN load balancer
//! among several is [`crate::alb_published_address_names_its_own_load_balancer`], whose reading of
//! a published authority this suite judges its rows by rather than keeping a second copy, and that
//! each document of a healthy task is served at it is
//! [`crate::alb_published_address_reaches_its_ecs_task`].
//!
//! Three crates have to agree for the rule to hold, which is why this suite lives here: Amazon EC2
//! owns the network and the security-group rule that lets a check and a request arrive, Amazon ECS
//! runs the container that serves the bytes at its task's own address, and Elastic Load Balancing
//! v2 publishes the address, holds the registration and answers the client. Everything is driven
//! through the real operations over ONE shared engine, through the fixtures the suite that owns
//! this topology already keeps, so this suite holds no second copy of the network, the revision or
//! the service.
//!
//! Every clock-owed move — the task's start, the registration it owes, the verdict its checks
//! reach — is POLLED for until it holds, never slept for, and each deadline is the fixture's own
//! generous one: a row asserts that the move HAPPENS, not how fast this host runs. Every row's
//! resources are stood up before any of them is waited on, so the rows converge beside one another
//! rather than one after the other.

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

// The ONE element reader this test crate keeps for awsQuery suites (`all/query_wire.rs`:
// "Nothing new should write another one — call this module").
use crate::query_wire::{element, opt_element};
// The reading of a published load-balancer authority the sibling suite states, so "an address a
// client out of this process dials as it stands" means the same thing in both.
use crate::alb_published_address_names_its_own_load_balancer::{
    assert_published_authority, serving_command_on,
};
// The topology every row runs in belongs to the suite that owns these fixtures, whose own header
// invites a suite standing it up for another rule to call them — including `dialled`, the ONE
// hand-written raw HTTP/1.1 exchange on a published address.
use crate::ecs_alb_serves_its_awsvpc_tasks_container::{
    create_service, dialled, ecs_ok, elbv2, emulator_with_engine, get, healthy_target,
    register_revision,
    reported_health, seed_network, Network, CLUSTER,
};

/// The status the task's own server answers the document it holds with, which is what the
/// published address must answer with once the registration is healthy.
const OK: u16 = 200;

/// The status the LOAD BALANCER answers for a target it cannot establish a connection to — named
/// so a row's message says what the status it got instead would have meant.
const TARGET_UNREACHABLE: u16 = 502;

/// The cadence every row's target group checks its registrations at: a verdict takes a run of
/// checks one interval apart, so the rows ask for the shortest interval
/// `HealthCheckIntervalSeconds` admits ("the range is 5-300") and the health a row waits for
/// arrives well inside the fixture's own poll deadline.
const HEALTH_CHECK_INTERVAL_SECONDS: &str = "5";

/// The path every row asks for, which is also the path the group's checks are delivered to.
const SERVED_PATH: &str = "/";

/// One row: a load balancer whose listener declares `listener_port`, in front of a service whose
/// container — and whose registration — receives traffic on `target_port`.
struct Row {
    case: &'static str,
    /// The names this row's own resources take, so a failure's message is unambiguous.
    family: &'static str,
    group_name: &'static str,
    load_balancer_name: &'static str,
    service_name: &'static str,
    /// The `Port` the row's listener is created with: "the port on which the load balancer is
    /// listening".
    listener_port: &'static str,
    /// The port the row's container serves on, which is the `containerPort` its revision declares,
    /// the port its binding names and its target group's own.
    target_port: i64,
    /// The bytes the row's own container writes and serves, so a body anything else produced
    /// fails the row. No marker is a substring of another, because a row asserts that the address
    /// it dialled answered its OWN service and no other row's.
    marker: &'static str,
}

/// The rows vary the two ports independently: the pairing every sibling suite already runs
/// (listener 80) with a target on another port, the reverse (a listener on another port in front of
/// a target on 80), and both on the same non-default port.
///
/// Both ports of every row sit inside the range the fixture's own security-group rule authorizes
/// from the load balancers' group (`80`-`8080`), which is what lets a check and a forwarded
/// request arrive at all.
const ROWS: [Row; 3] = [
    Row {
        case: "a listener on port 80 forwarding to a target on port 8080",
        family: "listenereighty",
        group_name: "listener-80-group",
        load_balancer_name: "listener-80-lb",
        service_name: "listenereighty",
        listener_port: "80",
        target_port: 8080,
        marker: "LISTENER-PORT-EIGHTY",
    },
    Row {
        case: "a listener on port 8080 forwarding to a target on port 80",
        family: "listenerhigh",
        group_name: "listener-8080-group",
        load_balancer_name: "listener-8080-lb",
        service_name: "listenerhigh",
        listener_port: "8080",
        target_port: 80,
        marker: "LISTENER-PORT-HIGH",
    },
    Row {
        case: "a listener and its target both on port 8080",
        family: "listenerboth",
        group_name: "listener-both-group",
        load_balancer_name: "listener-both-lb",
        service_name: "listenerboth",
        listener_port: "8080",
        target_port: 8080,
        marker: "LISTENER-PORT-BOTH",
    },
];

/// Create `row`'s `ip` target group on its target port, its internet-facing load balancer, and the
/// listener that declares `row`'s own `Port` and forwards to that group — and answer the group's
/// ARN with the address the load balancer published.
///
/// The fixture's own front door creates its listener on port 80; what varies here is that `Port`,
/// so the three calls are made with it rather than around it.
async fn front_door_on_its_listener_port(
    router: &MultiServiceRouter,
    network: &Network,
    row: &Row,
) -> (String, String) {
    let created = elbv2(
        router,
        "CreateTargetGroup",
        &[
            ("Name", row.group_name),
            ("Protocol", "HTTP"),
            ("Port", &row.target_port.to_string()),
            ("TargetType", "ip"),
            ("VpcId", network.vpc.as_str()),
            ("HealthCheckProtocol", "HTTP"),
            ("HealthCheckPath", SERVED_PATH),
            (
                "HealthCheckIntervalSeconds",
                HEALTH_CHECK_INTERVAL_SECONDS,
            ),
        ],
    )
    .await;
    let group = opt_element(&created, "TargetGroupArn")
        .unwrap_or_else(|| panic!("case {:?}: no TargetGroupArn in {created}", row.case));
    let balanced = elbv2(
        router,
        "CreateLoadBalancer",
        &[
            ("Name", row.load_balancer_name),
            ("Type", "application"),
            ("Scheme", "internet-facing"),
            ("Subnets.member.1", network.subnets[0].as_str()),
            ("Subnets.member.2", network.subnets[1].as_str()),
            (
                "SecurityGroups.member.1",
                network.load_balancer_group.as_str(),
            ),
        ],
    )
    .await;
    let load_balancer = element(&balanced, "LoadBalancerArn");
    let published = element(&balanced, "DNSName");
    elbv2(
        router,
        "CreateListener",
        &[
            ("LoadBalancerArn", load_balancer.as_str()),
            ("Protocol", "HTTP"),
            ("Port", row.listener_port),
            ("DefaultActions.member.1.Type", "forward"),
            ("DefaultActions.member.1.TargetGroupArn", group.as_str()),
        ],
    )
    .await;
    (group, published)
}

/// What a later read reports as `row`'s load balancer's `DNSName`, asked of the service by that
/// load balancer's NAME — so the answer is the stored record's rather than the create's reply.
async fn read_published(router: &MultiServiceRouter, row: &Row) -> String {
    let read = elbv2(
        router,
        "DescribeLoadBalancers",
        &[("Names.member.1", row.load_balancer_name)],
    )
    .await;
    opt_element(&read, "DNSName")
        .unwrap_or_else(|| panic!("case {:?}: no DNSName in {read}", row.case))
}

/// Everything one row stood up: the group holding its registration and the address its load
/// balancer published.
struct Deployed<'a> {
    row: &'a Row,
    group: String,
    published: String,
}

/// RULE: see the module docs — every row's published value is an address a client out of this
/// process dials as it stands, and a request sent there is answered by the healthy `ip`
/// registration behind that row's listener, whatever `Port` that listener declares.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_published_address_is_served_whatever_port_its_listener_declares() {
    let (router, engine) = emulator_with_engine();
    let network = seed_network(&router).await;
    ecs_ok(&router, "CreateCluster", json!({ "clusterName": CLUSTER })).await;

    // Every row is stood up before any of them is waited on, so the clock-owed moves of the three
    // run beside one another.
    let mut deployed: Vec<Deployed<'_>> = Vec::new();
    for row in &ROWS {
        let case = row.case;
        let command = serving_command_on(row.marker, row.target_port);
        let borrowed: Vec<&str> = command.iter().map(String::as_str).collect();
        let revision = register_revision(&router, row.family, row.target_port, &borrowed).await;
        let (group, published) = front_door_on_its_listener_port(&router, &network, row).await;
        // The address is judged the moment the create answers it: a value no client could address
        // is the one thing a published address must never be, whatever the listener declares.
        assert_published_authority(case, &engine, &published);
        create_service(
            &router,
            &network,
            row.service_name,
            &revision,
            &group,
            row.target_port,
        )
        .await;
        deployed.push(Deployed {
            row,
            group,
            published,
        });
    }

    for entry in &deployed {
        let row = entry.row;
        let case = row.case;
        // A load balancer forwards only to a registration its own checks found healthy, so the row
        // waits for that verdict before it sends anything.
        let registered = healthy_target(&router, case, &entry.group, row.service_name).await;

        // The registration receives traffic on the TARGET's own port, which the listener's `Port`
        // does not change.
        let reported = reported_health(&router, &entry.group).await;
        let expected_port = row.target_port.to_string();
        let named: Vec<(&str, &str)> = reported
            .iter()
            .map(|health| (health.id.as_str(), health.port.as_str()))
            .collect();
        assert_eq!(
            named,
            vec![(registered.as_str(), expected_port.as_str())],
            "case {case:?}: the registration names the task's own address on the port the target \
             receives traffic on, got {reported:?}"
        );

        // The value is STORED, not recomposed: a later read reports exactly what the create
        // answered, so the address a client reads out of a describe is the dialable one.
        let read = read_published(&router, row).await;
        assert_eq!(
            read, entry.published,
            "case {case:?}: a read must report the value the create published ({:?}), got {read:?}",
            entry.published
        );
        assert_published_authority(case, &engine, &read);

        // DIALLED, as the client handed that address does: a connection in the clear to the
        // authority itself.
        let answered = dialled(case, &entry.published, SERVED_PATH).await;
        assert_eq!(
            (answered.status, answered.body.trim()),
            (OK, row.marker),
            "case {case:?}: expected {OK} with {:?} from the dialled {}, got {} with {:?} (a \
             {TARGET_UNREACHABLE} would be the load balancer's own answer for a target it cannot \
             connect to, which a healthy registration must never earn)",
            row.marker,
            entry.published,
            answered.status,
            answered.body
        );

        // And the same address carried as the request's `Host` is answered by the same listener:
        // the published value is one address, however the client reaches it.
        let host_style = get(&router, &entry.published, SERVED_PATH).await;
        assert_eq!(
            (host_style.status, host_style.body.trim()),
            (OK, row.marker),
            "case {case:?}: expected {OK} with {:?} for the published authority sent as the Host, \
             got {} with {:?}",
            row.marker,
            host_style.status,
            host_style.body
        );

        // Each address answers the service behind ITS OWN listener, not another row's.
        for other in &ROWS {
            if other.marker == row.marker {
                continue;
            }
            assert!(
                !answered.body.contains(other.marker),
                "case {case:?}: {} must answer the service behind its own listener, it answered \
                 {:?} with {:?} in it",
                entry.published,
                answered.body,
                other.marker
            );
        }
    }
}
