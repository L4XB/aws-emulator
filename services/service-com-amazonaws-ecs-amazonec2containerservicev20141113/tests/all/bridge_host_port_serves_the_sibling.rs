// SPDX-License-Identifier: CC0-1.0

//! WHERE a task placed on a container instance is reached: the HOST's own address, on the host
//! port its container's mapping was bound to.
//!
//! # The rule under test
//!
//! > A task whose revision does not give it an interface of its own shares the networking of the
//! > container instance it was placed on, so it is reached at THAT instance's private address on
//! > the host port each of its container ports was published under — the declared port where the
//! > mapping names one, an assignment out of the ephemeral range where it does not — and at no
//! > other port of that host and on no other host. A one-shot container of another task on that
//! > estate therefore reaches the sibling by asking the host's address for the published port,
//! > and exits with the status its own client reports for what came back; its task is then
//! > stopped as one whose essential container exited, carrying that status as the container's
//! > `exitCode`.
//!
//! The grounds. `RegisterTaskDefinition$networkMode`: a task of the `awsvpc` mode "is allocated
//! its own elastic network interface", while `PortMapping$hostPort` is "the port number on the
//! container instance to reserve for your container" and says of the `bridge` mode that you "can
//! specify a non-reserved host port for your container port mapping ... or you can omit the
//! `hostPort` (or set it to `0`) ... and your container automatically receives a port in the
//! ephemeral port range for your container instance". `NetworkBinding` is where that pair is
//! reported: "after a task reaches the RUNNING status, manual and automatic host and container
//! port assignments are visible in the `networkBindings` section of `DescribeTasks` API
//! responses". And `ContainerDefinition$essential` is what ends the one-shot client's task: "if
//! the `essential` parameter of a container is marked as `true`, and that container fails or
//! stops for any reason, all other containers that are part of the task are stopped", with
//! `Container$exitCode` "the exit code returned from the container".
//!
//! # What the rows span
//!
//! The table differs along what the rule generalises over: HOW the host port came to be bound (an
//! assignment out of the ephemeral range, and a port the revision declared), WHICH port of the
//! host is asked for (the published one, the container port the program inside the container
//! listens on, and a port nothing on that host holds), and WHICH host is asked (the one running
//! the server, from the other machine of the estate and from that machine itself, and the host
//! that does NOT run it).
//!
//! The evidence is the probing container's OWN exit status, read back through `DescribeTasks`:
//! `0` where its client was answered and curl's "7 Failed to connect to host" where nothing was
//! listening at the address and port it asked. Nothing here reaches into either state struct —
//! the estate is launched through Amazon EC2's own API and every value asserted is read over the
//! Amazon ECS wire — and every clock-owed move is POLLED for until it holds.

use std::collections::BTreeSet;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    create_cluster, ec2_element, ec2_form, emulator_with_ec2, list, ok, poll_until, present_count,
    string, xml_elements, SIGNED_REGION,
};

/// The cluster the whole estate below belongs to.
const CLUSTER: &str = "bridgehostport";

/// The network the two machines are launched into.
const VPC_CIDR: &str = "10.91.0.0/16";
const SUBNET_CIDR: &str = "10.91.0.0/20";

/// The AMI and the instance type every machine below boots. The type decides the capacity the
/// registration reports, so it is one with room for every task of this suite.
const IMAGE_ID: &str = "ami-0123456789abcdef0";
const INSTANCE_TYPE: &str = "m5.large";

/// The image both revisions start from: a reference naming a registry this emulator answers
/// nothing for, so what each container does is its own program's doing and no image's.
const IMAGE: &str = "public.ecr.aws/amazonlinux/amazonlinux:2023";

/// The port the serving container's own program listens on INSIDE the container, and the
/// directory it serves.
const CONTAINER_PORT: i64 = 8080;
const SERVED_ROOT: &str = "/srv/app";

/// The document that program writes where it serves it from.
const SERVED_BODY: &str = "BRIDGE-HOST-PORT-BODY";

/// The host port the revision of the second server DECLARES — "you can specify a non-reserved
/// host port for your container port mapping".
const FIXED_HOST_PORT: i64 = 8090;

/// A host port nothing of this estate holds, so nothing answers there.
const UNHELD_HOST_PORT: i64 = 49999;

/// The first port of the range an assignment comes out of: "the default ephemeral port range from
/// 49153 through 65535 ... is used" (`PortMapping$hostPort`).
const EPHEMERAL_FIRST: i64 = 49153;

/// The container of each revision below.
const SERVER_CONTAINER: &str = "server";
const CLIENT_CONTAINER: &str = "client";

/// The families those revisions are registered under: the server whose mapping asks for an
/// assignment, the server whose mapping declares its host port, and the one-shot client.
const DYNAMIC_FAMILY: &str = "bridgedynamicserver";
const FIXED_FAMILY: &str = "bridgefixedserver";
const CLIENT_FAMILY: &str = "bridgeclient";

/// `Task$lastStatus` of a task that has stopped, and of one that is running.
const STOPPED: &str = "STOPPED";
const RUNNING: &str = "RUNNING";

/// `Task$stopCode` of a task whose essential container exited, and the sentence Amazon ECS words
/// for it. Spelled out here rather than imported, so a wrong constant in the implementation
/// cannot make this suite pass.
const ESSENTIAL_CONTAINER_EXITED: &str = "EssentialContainerExited";
const ESSENTIAL_CONTAINER_EXITED_REASON: &str = "Essential container in task exited";

/// The status `curl` exits with for a request that was answered, and the one it exits with when
/// nothing was listening where it asked: "7 Failed to connect to host" (the curl manual's exit
/// codes).
const CURL_ANSWERED: i64 = 0;
const CURL_COULD_NOT_CONNECT: i64 = 7;

/// The status the OTHER client exits with for a connection that got no answer: "4 Network
/// failure" (the GNU Wget manual's exit-status list).
const WGET_NETWORK_FAILURE: i64 = 4;

/// `Container$healthStatus` of a container whose probe passed.
const HEALTHY: &str = "HEALTHY";

/// One machine of the estate: the Amazon EC2 instance, its private address as Amazon EC2 records
/// it, and the container-instance ARN its agent registered.
struct Host {
    private_ipv4: String,
    /// The private DNS name Amazon VPC gives that address, as Amazon EC2 reports it for the
    /// machine.
    private_dns_name: String,
    container_instance_arn: String,
}

/// Every value an `ec2Query` XML body carries for `tag`, deduplicated — an instance's private
/// address is reported both for the instance and for the interface that holds it, and the two are
/// one address.
fn xml_values(xml: &str, tag: &str) -> BTreeSet<String> {
    xml_elements(xml, tag).into_iter().collect()
}

/// Create the cluster and a network, launch TWO machines into that cluster the documented way,
/// and answer them once their agents have registered them — in the order their private addresses
/// sort in, so the two are told apart by what Amazon EC2 holds rather than by the order a listing
/// happened to answer.
async fn estate(router: &MultiServiceRouter, case: &str) -> Vec<Host> {
    use ::base64::Engine as _;

    create_cluster(router, CLUSTER, case).await;
    let vpc = ec2_element(
        &ec2_form(router, "CreateVpc", &[("CidrBlock", VPC_CIDR)], case).await,
        "vpcId",
        case,
    );
    let subnet = ec2_element(
        &ec2_form(
            router,
            "CreateSubnet",
            &[
                ("VpcId", vpc.as_str()),
                ("CidrBlock", SUBNET_CIDR),
                ("AvailabilityZone", format!("{SIGNED_REGION}a").as_str()),
            ],
            case,
        )
        .await,
        "subnetId",
        case,
    );
    // "The agent runs on the instance, so the cluster it joins is the one the launch put in the
    // instance's user data": the documented line, base64 as a launch carries it.
    let user_data = ::base64::engine::general_purpose::STANDARD.encode(format!(
        "#!/bin/bash\necho ECS_CLUSTER={CLUSTER} >> /etc/ecs/ecs.config\n"
    ));
    // Each machine as Amazon EC2 minted it: its instance id, which the registration its agent
    // makes names too, beside the private address that instance holds and the private DNS name
    // Amazon VPC gives it.
    let mut machines: Vec<(String, String, String)> = Vec::new();
    for _ in 0..2 {
        let instance_id = ec2_element(
            &ec2_form(
                router,
                "RunInstances",
                &[
                    ("ImageId", IMAGE_ID),
                    ("InstanceType", INSTANCE_TYPE),
                    ("SubnetId", subnet.as_str()),
                    ("MinCount", "1"),
                    ("MaxCount", "1"),
                    ("UserData", user_data.as_str()),
                ],
                case,
            )
            .await,
            "instanceId",
            case,
        );
        let described = ec2_form(
            router,
            "DescribeInstances",
            &[("InstanceId.1", instance_id.as_str())],
            case,
        )
        .await;
        let held = xml_values(&described, "privateIpAddress");
        assert_eq!(
            held.len(),
            1,
            "case {case:?}: expected the launched machine to hold one private address, got \
             {held:?}"
        );
        let address = held
            .into_iter()
            .next()
            .unwrap_or_else(|| panic!("case {case:?}: the set holds one address"));
        let dns_name = ec2_element(&described, "privateDnsName", case);
        machines.push((instance_id, address, dns_name));
    }
    // In the order their addresses sort in, so the two machines are told apart by what Amazon EC2
    // holds rather than by the order a listing happened to answer.
    machines.sort_by(|left, right| left.1.cmp(&right.1));

    // The agents register on their own clock, so the cluster is POLLED for the capacity.
    let listed = poll_until(
        case,
        "both launched machines to register as container-instance capacity",
        || {
            ok(
                router,
                "ListContainerInstances",
                json!({ "cluster": CLUSTER }),
                case,
            )
        },
        |body| {
            body["containerInstanceArns"]
                .as_array()
                .is_some_and(|arns| arns.len() == 2)
        },
    )
    .await;
    let arns: Vec<String> = list(&listed, "containerInstanceArns", case)
        .into_iter()
        .filter_map(|value| value.as_str().map(str::to_string))
        .collect();
    let described = ok(
        router,
        "DescribeContainerInstances",
        json!({ "cluster": CLUSTER, "containerInstances": arns }),
        case,
    )
    .await;
    let mut hosts: Vec<Host> = Vec::new();
    for (instance_id, address, dns_name) in &machines {
        // WHICH registration is this machine's: the one whose Amazon EC2 instance it is.
        let registration = list(&described, "containerInstances", case)
            .into_iter()
            .find(|held| held["ec2InstanceId"].as_str() == Some(instance_id.as_str()))
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected a registration for the machine {instance_id}, got \
                     {described}"
                )
            });
        hosts.push(Host {
            private_ipv4: address.clone(),
            private_dns_name: dns_name.clone(),
            container_instance_arn: string(&registration, "containerInstanceArn", case),
        });
    }
    hosts
}

/// The program a SERVING container runs: it writes the document where it serves it from and then
/// runs the interpreter's own HTTP server module over that directory, which is a server that does
/// not return — so the container stays up and its task stays `RUNNING`.
fn server_command() -> Value {
    json!([
        "/bin/sh",
        "-c",
        format!(
            "mkdir -p {SERVED_ROOT} && echo {SERVED_BODY} > {SERVED_ROOT}/index.html && \
             python3 -m http.server {CONTAINER_PORT} --directory {SERVED_ROOT}"
        ),
    ])
}

/// Register one `bridge` revision of `family` whose single essential container publishes
/// [`CONTAINER_PORT`], with `host_port` where the revision declares one and the member left out
/// where it does not, carrying `health_check` when the case gives it one.
async fn register_server(
    router: &MultiServiceRouter,
    family: &str,
    host_port: Option<i64>,
    health_check: Option<Value>,
    case: &str,
) {
    let mut mapping = json!({ "containerPort": CONTAINER_PORT, "protocol": "tcp" });
    if let Some(port) = host_port {
        mapping["hostPort"] = json!(port);
    }
    let mut container = json!({
        "name": SERVER_CONTAINER,
        "image": IMAGE,
        "memory": 128,
        "essential": true,
        "command": server_command(),
        "portMappings": [mapping],
    });
    if let Some(check) = health_check {
        container["healthCheck"] = check;
    }
    ok(
        router,
        "RegisterTaskDefinition",
        json!({
            "family": family,
            "networkMode": "bridge",
            "requiresCompatibilities": ["EC2"],
            "containerDefinitions": [container],
        }),
        case,
    )
    .await;
}

/// Register the one-shot CLIENT revision: a `bridge` revision publishing no port of its own,
/// whose essential container's program each row overrides.
async fn register_client(router: &MultiServiceRouter, case: &str) {
    ok(
        router,
        "RegisterTaskDefinition",
        json!({
            "family": CLIENT_FAMILY,
            "networkMode": "bridge",
            "requiresCompatibilities": ["EC2"],
            "containerDefinitions": [{
                "name": CLIENT_CONTAINER,
                "image": IMAGE,
                "memory": 128,
                "essential": true,
                "command": ["/bin/sh", "-c", "true"],
            }],
        }),
        case,
    )
    .await;
}

/// Place ONE task of `family` on the container instance `host` names, with `command` overriding
/// `container`'s own where the case gives one, and answer the task's ARN.
async fn start_on(
    router: &MultiServiceRouter,
    host: &Host,
    family: &str,
    container: &str,
    command: Option<Value>,
    case: &str,
) -> String {
    let mut request = json!({
        "cluster": CLUSTER,
        "taskDefinition": family,
        "containerInstances": [host.container_instance_arn.clone()],
    });
    if let Some(command) = command {
        request["overrides"] = json!({
            "containerOverrides": [{ "name": container, "command": command }],
        });
    }
    let body = ok(router, "StartTask", request, case).await;
    assert_eq!(
        list(&body, "failures", case),
        Vec::<Value>::new(),
        "case {case:?}: expected the start to place the task on the host it named, got {body}"
    );
    let tasks = list(&body, "tasks", case);
    assert_eq!(
        tasks.len(),
        1,
        "case {case:?}: expected exactly one task started, got {body}"
    );
    string(&tasks[0], "taskArn", case)
}

/// The task as `DescribeTasks` reports it now.
async fn describe(router: &MultiServiceRouter, task_arn: &str, case: &str) -> Value {
    let body = ok(
        router,
        "DescribeTasks",
        json!({ "cluster": CLUSTER, "tasks": [task_arn] }),
        case,
    )
    .await;
    list(&body, "tasks", case)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: expected the task {task_arn} back, got {body}"))
}

/// The host ports the containers of a described task report being bound to.
fn bound_host_ports(task: &Value) -> Vec<i64> {
    task["containers"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|container| container["networkBindings"].as_array().into_iter().flatten())
        .filter_map(|binding| binding["hostPort"].as_i64())
        .collect()
}

/// Start the server of `family` on `host` and answer the ONE host port its mapping was bound to,
/// waiting until the task is `RUNNING` and reports that binding — "after a task reaches the
/// RUNNING status, manual and automatic host and container port assignments are visible in the
/// `networkBindings` section".
async fn serving_port(
    router: &MultiServiceRouter,
    host: &Host,
    family: &str,
    case: &str,
) -> i64 {
    let task_arn = start_on(router, host, family, SERVER_CONTAINER, None, case).await;
    let settled = poll_until(
        case,
        "the serving task to report RUNNING with the host port its mapping was bound to",
        || describe(router, &task_arn, case),
        |task| {
            task["lastStatus"].as_str() == Some(RUNNING) && !bound_host_ports(task).is_empty()
        },
    )
    .await;
    let bound = bound_host_ports(&settled);
    assert_eq!(
        bound.len(),
        1,
        "case {case:?}: expected one binding for the one mapping the revision declares, got \
         {bound:?} in {settled}"
    );
    bound[0]
}

/// The program a PROBING container runs: one request to `address` on `port`, whose own exit status
/// is the container's — the shell exits with the status of the last command it ran.
fn probe_command(address: &str, port: i64) -> Value {
    json!([
        "/bin/sh",
        "-c",
        format!("curl -s -f -o /dev/null --max-time 5 http://{address}:{port}/index.html"),
    ])
}

/// The same request written with the OTHER client, the one the images that ship no `curl` have:
/// "if `-` is used as file, documents will be printed to standard output" (the GNU Wget manual).
fn downloader_probe_command(address: &str, port: i64) -> Value {
    json!([
        "/bin/sh",
        "-c",
        format!("wget -q -T 5 -O- http://{address}:{port}/index.html"),
    ])
}

/// Run ONE probe from `host` and answer the status its container exited with, waiting until the
/// one-shot task has STOPPED — the status it exited with is what such a task carries.
async fn probed(
    router: &MultiServiceRouter,
    host: &Host,
    address: &str,
    port: i64,
    case: &str,
) -> Option<i64> {
    probed_with(router, host, probe_command(address, port), case).await
}

/// The same, for a probe whose program the case writes itself.
async fn probed_with(
    router: &MultiServiceRouter,
    host: &Host,
    command: Value,
    case: &str,
) -> Option<i64> {
    let task_arn = start_on(
        router,
        host,
        CLIENT_FAMILY,
        CLIENT_CONTAINER,
        Some(command),
        case,
    )
    .await;
    let settled = poll_until(
        case,
        "the one-shot probing task to reach STOPPED once its essential container exited",
        || describe(router, &task_arn, case),
        |task| task["lastStatus"].as_str() == Some(STOPPED),
    )
    .await;
    // Such a task is stopped BECAUSE that container exited, and says so.
    assert_eq!(
        string(&settled, "stopCode", case),
        ESSENTIAL_CONTAINER_EXITED,
        "case {case:?}: expected the stop code of an essential container's exit, got {settled}"
    );
    assert_eq!(
        string(&settled, "stoppedReason", case),
        ESSENTIAL_CONTAINER_EXITED_REASON,
        "case {case:?}: expected the reason Amazon ECS words for that code, got {settled}"
    );
    let container = list(&settled, "containers", case)
        .into_iter()
        .find(|held| held["name"].as_str() == Some(CLIENT_CONTAINER))
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected the probing container back, got {settled}")
        });
    present_count(&container, "exitCode", case)
}

/// WHICH machine of the estate a row asks, and which it asks ABOUT.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Which {
    /// The machine running the server whose mapping asked for an assignment.
    Dynamic,
    /// The machine running the server whose mapping declared its host port.
    Fixed,
}

/// WHICH port a row asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Port {
    /// The host port the server's mapping was bound to on that machine.
    Published,
    /// The container port the program inside the container listens on, which is not a port of
    /// the host.
    Container,
    /// A port nothing of the estate holds.
    Unheld,
    /// The host port the OTHER machine's server declared, which the machine being asked holds
    /// nothing on.
    OtherMachinesDeclared,
}

/// One row: whose address is asked, for which port, from which machine, and the status the
/// probing client must exit with.
struct Row {
    case: &'static str,
    /// The machine whose address the probe asks.
    asks: Which,
    port: Port,
    /// The machine the probe RUNS on.
    from: Which,
    exits_with: i64,
}

/// The rows span what the rule generalises over: how the host port came to be bound (an
/// assignment, a declared port), which port of the host is asked for (the published one, the
/// container port, one nothing holds), and which machine is asked (the one serving, from the other
/// machine and from itself, and the one not serving).
const ROWS: &[Row] = &[
    Row {
        case: "the assigned host port of the sibling, asked from the other machine",
        asks: Which::Dynamic,
        port: Port::Published,
        from: Which::Fixed,
        exits_with: CURL_ANSWERED,
    },
    Row {
        case: "that same published port, asked from the machine that runs it",
        asks: Which::Dynamic,
        port: Port::Published,
        from: Which::Dynamic,
        exits_with: CURL_ANSWERED,
    },
    Row {
        case: "the declared host port of the other server, asked from the other machine",
        asks: Which::Fixed,
        port: Port::Published,
        from: Which::Dynamic,
        exits_with: CURL_ANSWERED,
    },
    Row {
        case: "the container port the program listens on, at the host's address",
        asks: Which::Dynamic,
        port: Port::Container,
        from: Which::Fixed,
        exits_with: CURL_COULD_NOT_CONNECT,
    },
    Row {
        case: "a port nothing of the estate holds, at the host's address",
        asks: Which::Dynamic,
        port: Port::Unheld,
        from: Which::Fixed,
        exits_with: CURL_COULD_NOT_CONNECT,
    },
    Row {
        case: "the declared host port, asked of the machine that does not run that server",
        asks: Which::Dynamic,
        port: Port::OtherMachinesDeclared,
        from: Which::Fixed,
        exits_with: CURL_COULD_NOT_CONNECT,
    },
];

/// RULE: a task placed on a container instance is reached at that instance's own address on the
/// host port its container's mapping was bound to — and at no other port of it and on no other
/// machine — and the one-shot container that asks exits with the status its client reports, which
/// is what stops its task.
#[tokio::test]
async fn a_bridge_task_is_reached_at_its_hosts_address_on_the_host_port_it_was_bound_to() {
    let case = "two bridge servers on a two-machine estate";
    let router = emulator_with_ec2();
    let hosts = estate(&router, case).await;
    assert_eq!(
        hosts.len(),
        2,
        "case {case:?}: expected the estate to hold two machines, got {}",
        hosts.len()
    );
    let (dynamic_host, fixed_host) = (&hosts[0], &hosts[1]);

    register_server(&router, DYNAMIC_FAMILY, None, None, case).await;
    register_server(&router, FIXED_FAMILY, Some(FIXED_HOST_PORT), None, case).await;
    register_client(&router, case).await;

    // "You can omit the `hostPort` (or set it to `0`) ... and your container automatically
    // receives a port in the ephemeral port range": the assignment is a port of that range and
    // not the container port.
    let assigned = serving_port(&router, dynamic_host, DYNAMIC_FAMILY, case).await;
    assert!(
        assigned >= EPHEMERAL_FIRST && assigned != CONTAINER_PORT,
        "case {case:?}: expected an assignment out of the ephemeral range, got {assigned}"
    );
    // "You can specify a non-reserved host port for your container port mapping": a mapping that
    // names one is bound to exactly it.
    let declared = serving_port(&router, fixed_host, FIXED_FAMILY, case).await;
    assert_eq!(
        declared, FIXED_HOST_PORT,
        "case {case:?}: expected the declared host port to be the port bound, got {declared}"
    );

    for row in ROWS {
        let case = row.case;
        let (host, published) = match row.asks {
            Which::Dynamic => (dynamic_host, assigned),
            Which::Fixed => (fixed_host, declared),
        };
        let port = match row.port {
            Port::Published => published,
            Port::Container => CONTAINER_PORT,
            Port::Unheld => UNHELD_HOST_PORT,
            Port::OtherMachinesDeclared => declared,
        };
        let from = match row.from {
            Which::Dynamic => dynamic_host,
            Which::Fixed => fixed_host,
        };
        let exited = probed(&router, from, &host.private_ipv4, port, case).await;
        assert_eq!(
            exited,
            Some(row.exits_with),
            "case {case:?}: expected the probing container of a task asking {}:{port} to exit \
             with {}, got {exited:?}",
            host.private_ipv4,
            row.exits_with
        );
    }
}

/// RULE, over the FORM the request is written in: the same workload is reached whichever client a
/// container's program asks with and whichever name of that host it addresses — the private
/// address Amazon EC2 records for the machine, and the private DNS name Amazon VPC gives that
/// address — while a port of it nothing published answers neither client.
///
/// `wget`'s own statuses are its own: "4 Network failure" for a connection that got no answer (the
/// GNU Wget manual's exit-status list), where `curl` reports "7 Failed to connect to host".
#[tokio::test]
async fn a_probe_reaches_the_published_port_however_it_addresses_the_host() {
    let case = "one published port, asked for in each form";
    let router = emulator_with_ec2();
    let hosts = estate(&router, case).await;
    assert_eq!(
        hosts.len(),
        2,
        "case {case:?}: expected the estate to hold two machines, got {}",
        hosts.len()
    );
    let (server_host, client_host) = (&hosts[0], &hosts[1]);
    register_server(&router, DYNAMIC_FAMILY, None, None, case).await;
    register_client(&router, case).await;
    let published = serving_port(&router, server_host, DYNAMIC_FAMILY, case).await;

    for (form, command, expected) in [
        (
            "the downloader, at the host's address on the published port",
            downloader_probe_command(&server_host.private_ipv4, published),
            CURL_ANSWERED,
        ),
        (
            "the downloader, at a port nothing published",
            downloader_probe_command(&server_host.private_ipv4, UNHELD_HOST_PORT),
            WGET_NETWORK_FAILURE,
        ),
        (
            "the private DNS name of the host, on the published port",
            probe_command(&server_host.private_dns_name, published),
            CURL_ANSWERED,
        ),
        (
            "the downloader at that same name",
            downloader_probe_command(&server_host.private_dns_name, published),
            CURL_ANSWERED,
        ),
        (
            "the retry loop a probe written for a server that may still be coming up uses",
            json!([
                "/bin/sh",
                "-c",
                format!(
                    "for i in $(seq 1 3); do wget -q -T 5 -O- \
                     http://{}:{published}/index.html && exit 0; sleep 1; done; exit 1",
                    server_host.private_ipv4
                ),
            ]),
            CURL_ANSWERED,
        ),
        (
            "the same loop written with a counter the utility that evaluates one keeps",
            json!([
                "/bin/sh",
                "-c",
                format!(
                    "i=0; while [ $i -lt 3 ]; do wget -q -T 5 -O- \
                     http://{}:{published}/index.html && exit 0; i=$(expr $i + 1); sleep 1; \
                     done; exit 1",
                    server_host.private_ipv4
                ),
            ]),
            CURL_ANSWERED,
        ),
        (
            "the client's short flags written as one word",
            json!([
                "/bin/sh",
                "-c",
                format!(
                    "curl -fsS -o /dev/null http://{}:{published}/index.html",
                    server_host.private_ipv4
                ),
            ]),
            CURL_ANSWERED,
        ),
        (
            "the document piped into the filter that looks for the marker",
            json!([
                "/bin/sh",
                "-c",
                format!(
                    "wget -q -O- http://{}:{published}/index.html | grep -q {SERVED_BODY}",
                    server_host.private_ipv4
                ),
            ]),
            CURL_ANSWERED,
        ),
    ] {
        let exited = probed_with(&router, client_host, command, form).await;
        assert_eq!(
            exited,
            Some(expected),
            "case {form:?}: expected the probing container to exit with {expected}, got \
             {exited:?}"
        );
    }
}

/// RULE, the other side of the same pair: the container port a bridge container's program listens
/// on is reached from INSIDE that container at its own loopback — which is where the probe Amazon
/// ECS runs in it asks — so a container serving the document its health check names is reported
/// `HEALTHY`.
///
/// `HealthCheck$command`'s own example is written exactly this way: `[ "CMD-SHELL", "curl -f
/// http://localhost/ || exit 1" ]`.
#[tokio::test]
async fn a_bridge_container_answers_the_probe_ecs_runs_inside_it_on_its_container_port() {
    let case = "a bridge container probed on its own container port";
    let router = emulator_with_ec2();
    let hosts = estate(&router, case).await;
    let family = "bridgeprobedserver";
    register_server(
        &router,
        family,
        None,
        Some(json!({
            "command": [
                "CMD-SHELL",
                format!("curl -f http://localhost:{CONTAINER_PORT}/index.html || exit 1"),
            ],
            "interval": 5,
            "timeout": 2,
            "retries": 2,
        })),
        case,
    )
    .await;
    let task_arn = start_on(&router, &hosts[0], family, SERVER_CONTAINER, None, case).await;
    let settled = poll_until(
        case,
        "the serving container to be reported healthy by the probe run inside it",
        || describe(&router, &task_arn, case),
        |task| {
            task["containers"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|container| container["healthStatus"].as_str() == Some(HEALTHY))
        },
    )
    .await;
    assert_eq!(
        settled["lastStatus"].as_str(),
        Some(RUNNING),
        "case {case:?}: expected the serving task to still be running, got {settled}"
    );
}
