// SPDX-License-Identifier: CC0-1.0

//! The address an Application Load Balancer PUBLISHES in front of a `CODE_DEPLOY`-controlled
//! Amazon ECS service, on the emulator a client STARTS: the built binary, on its own port, with
//! request authentication on and every call SigV4-signed — and the load balancer's own address
//! dialled in the clear, as the client that was handed it dials it.
//!
//! RULE: `LoadBalancer$DNSName` is "the public DNS name of the load balancer", so what the
//! control plane publishes there has to be an address the client that was handed it can open a
//! connection to — and a `GET` through the listener that forwards to the group holding the
//! service's task is answered by that task's own container. A client holding `DNSName` therefore
//! needs no further control-plane call: the task's placement, its image fetch, its container's
//! server and the registration that placement owes the target group are all owed by the CLOCK,
//! and the address answers once they are done.
//!
//! The same rule is spanned over the configurations it generalises over — the server the
//! container runs, the ports, the controller, the number of tasks, the health check, the groups —
//! by the suite that owns this topology on a router assembled in process
//! ([`crate::alb_serves_the_ecs_task_sets_body`]). What only a STARTED emulator can show is
//! pinned here, on the one configuration a client actually runs: the per-resource listener a load
//! balancer publishes is a socket only a running process accepts connections on, every call is
//! authenticated and signed rather than waved through, and the moves the baseline needs are
//! carried by that process's own clock rather than by a test's polling.
//!
//! Four crates have to agree for it to hold, which is why the suite lives here: Amazon EC2 owns
//! the network and the security-group rule that lets the load balancer's traffic reach the task,
//! Amazon ECS owns the service, its task set, its task and the server the task's container runs,
//! Elastic Load Balancing v2 holds the listener, the target group and the forward between them,
//! and IAM holds the role the launch is made as.
//!
//! The fixture is this suite's own rather than the one the started-emulator suite for a
//! STANDALONE task keeps ([`crate::alb_fail_open_for_a_standalone_logged_task`]): that topology
//! is a `RunTask` placement the client registers by hand, on its own cluster, ports, role and
//! log group, and what is stood up here is a `CODE_DEPLOY` service whose task set places the
//! task and whose binding registers it. What IS shared is shared: the started emulator itself
//! ([`crate::cfn_deployed_pipeline_on_a_started_emulator::Started`]), the form-wire readers
//! ([`crate::query_wire`]) and the one reading of a published address
//! ([`dialable_port`]).

use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpStream};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::cfn_deployed_pipeline_on_a_started_emulator::Started;
// The ONE reading this test crate keeps of whether an address a load balancer PUBLISHED is one of
// this emulator's own — a `host:port` on the interface the core binds, rather than a name in
// Elastic Load Balancing's zone which resolves to nothing on this machine.
use crate::elbv2_published_address_enforces_its_web_acl::dialable_port;
// The ONE percent-encoder and element readers this test crate keeps for form-wire suites
// (`all/query_wire.rs`: "Nothing new should write another one — call this module").
use crate::query_wire::{element, opt_element};

/// The status every call below must answer.
const OK: u16 = 200;

/// The signing names and wire versions the form-wire calls carry.
const EC2: &str = "ec2";
const EC2_VERSION: &str = "2016-11-15";
const ELB: &str = "elasticloadbalancing";
const ELB_VERSION: &str = "2015-12-01";
const IAM: &str = "iam";
const IAM_VERSION: &str = "2010-05-08";

/// The RPC wires: Amazon ECS's own target prefix and the media type an awsJson1_1 call carries.
const ECS_TARGET_PREFIX: &str = "AmazonEC2ContainerServiceV20141113";
const RPC_MEDIA_TYPE: &str = "application/x-amz-json-1.1";

/// The cluster, the family, the container and the service this suite stands up.
const CLUSTER: &str = "started-bluegreen";
const FAMILY: &str = "startedbluegreen";
const CONTAINER: &str = "app";
const SERVICE: &str = "startedbluegreen";

/// The port the container's server listens on, which is the `containerPort` the binding names and
/// the `Port` its target groups are created with, and the port the listener carries — the
/// listener's is deliberately NOT the container's, because a client addresses the listener.
const CONTAINER_PORT: i64 = 8080;
const LISTENER_PORT: &str = "80";

/// The directory the container's server serves, and the document it writes there.
const SERVED_DIRECTORY: &str = "/www";
const SERVED_PATH: &str = "/";

/// The bytes the origin revision's container writes and serves, so a body anything else produced
/// fails the assertion.
const ORIGIN_BODY: &str = "STARTED-ORIGIN-REVISION";

/// The network everything below runs in.
const VPC_CIDR: &str = "10.91.0.0/16";
const SUBNET_CIDRS: [(&str, &str); 2] = [
    ("10.91.1.0/24", "us-east-1a"),
    ("10.91.2.0/24", "us-east-1b"),
];

/// The image whose multi-call binary ships the server the container runs.
const IMAGE: &str = "public.ecr.aws/docker/library/busybox:1.36";

/// The names IAM holds the launch's role under, and the principal Amazon ECS assumes it as.
const EXECUTION_ROLE: &str = "started-bluegreen-exec";
const ECS_TASKS_PRINCIPAL: &str = "ecs-tasks.amazonaws.com";
const ASSUME_ROLE: &str = "sts:AssumeRole";

/// The AWS managed policy the Amazon ECS developer guide names for a task execution role.
const EXECUTION_ROLE_POLICY: &str =
    "arn:aws:iam::aws:policy/service-role/AmazonECSTaskExecutionRolePolicy";

/// How long a wait keeps looking for the CONDITION it needs, and how often it looks again.
///
/// Generous on purpose: every wait below waits for a condition — the load balancer active, the
/// body the address answers with — rather than for a span to pass, so the deadline is only the
/// backstop that turns something nothing will ever satisfy into a readable failure.
const DEADLINE: Duration = Duration::from_secs(90);
const LOOK: Duration = Duration::from_millis(100);

/// How long one exchange on the published address waits to connect, to send and to be answered.
const EXCHANGE_TIMEOUT: Duration = Duration::from_secs(10);

/// One form-wire call that must succeed, answered with its body.
fn form(
    emulator: &Started,
    signing_name: &str,
    version: &str,
    action: &str,
    params: &[(&str, &str)],
) -> String {
    let (status, body) = emulator.form_call(signing_name, version, action, params);
    assert_eq!(
        status, OK,
        "setup: expected {OK} from {signing_name} {action}, got {status} with {body}"
    );
    body
}

fn ec2(emulator: &Started, action: &str, params: &[(&str, &str)]) -> String {
    form(emulator, EC2, EC2_VERSION, action, params)
}

fn elbv2(emulator: &Started, action: &str, params: &[(&str, &str)]) -> String {
    form(emulator, ELB, ELB_VERSION, action, params)
}

fn iam(emulator: &Started, action: &str, params: &[(&str, &str)]) -> String {
    form(emulator, IAM, IAM_VERSION, action, params)
}

/// One Amazon ECS call, answered with its status and parsed body.
fn ecs_call(emulator: &Started, operation: &str, body: &Value) -> (u16, Value) {
    let (status, answered) = emulator.rpc(
        "ecs",
        &format!("{ECS_TARGET_PREFIX}.{operation}"),
        RPC_MEDIA_TYPE,
        body,
    );
    let parsed =
        serde_json::from_str(&answered).unwrap_or_else(|_| json!({ "unparsed": answered.clone() }));
    (status, parsed)
}

/// One Amazon ECS call that must succeed, answered with its parsed body.
fn ecs(emulator: &Started, operation: &str, body: &Value) -> Value {
    let (status, parsed) = ecs_call(emulator, operation, body);
    assert_eq!(
        status, OK,
        "setup: expected {OK} from ecs {operation}, got {status} with {parsed}"
    );
    parsed
}

/// The network this suite runs in: a VPC with two subnets, an internet gateway with a default
/// route to it (the route a task's image fetch from a public registry travels over), the load
/// balancer's own security group and the group the task is placed in — whose one inbound rule
/// admits the load balancer's own group on the container's port, which is what lets the
/// forward and the health check arrive.
struct Network {
    vpc: String,
    subnets: Vec<String>,
    load_balancer_group: String,
    task_group: String,
}

/// Create that network through Amazon EC2 itself, so every id used below is one EC2 minted.
fn seed_network(emulator: &Started) -> Network {
    let vpc = element(&ec2(emulator, "CreateVpc", &[("CidrBlock", VPC_CIDR)]), "vpcId");
    let gateway = element(
        &ec2(emulator, "CreateInternetGateway", &[]),
        "internetGatewayId",
    );
    ec2(
        emulator,
        "AttachInternetGateway",
        &[
            ("InternetGatewayId", gateway.as_str()),
            ("VpcId", vpc.as_str()),
        ],
    );
    let mut subnets = Vec::new();
    for (cidr, zone) in SUBNET_CIDRS {
        subnets.push(element(
            &ec2(
                emulator,
                "CreateSubnet",
                &[
                    ("VpcId", vpc.as_str()),
                    ("CidrBlock", cidr),
                    ("AvailabilityZone", zone),
                ],
            ),
            "subnetId",
        ));
    }
    let route_table = element(
        &ec2(emulator, "CreateRouteTable", &[("VpcId", vpc.as_str())]),
        "routeTableId",
    );
    ec2(
        emulator,
        "CreateRoute",
        &[
            ("RouteTableId", route_table.as_str()),
            ("DestinationCidrBlock", "0.0.0.0/0"),
            ("GatewayId", gateway.as_str()),
        ],
    );
    for subnet in &subnets {
        ec2(
            emulator,
            "AssociateRouteTable",
            &[
                ("RouteTableId", route_table.as_str()),
                ("SubnetId", subnet.as_str()),
            ],
        );
    }
    let group = |name: &str, description: &str| {
        element(
            &ec2(
                emulator,
                "CreateSecurityGroup",
                &[
                    ("GroupName", name),
                    ("GroupDescription", description),
                    ("VpcId", vpc.as_str()),
                ],
            ),
            "groupId",
        )
    };
    let load_balancer_group = group("started-bg-alb", "the load balancers own group");
    let task_group = group("started-bg-tasks", "the group the tasks are placed in");
    ec2(
        emulator,
        "AuthorizeSecurityGroupIngress",
        &[
            ("GroupId", task_group.as_str()),
            ("IpPermissions.1.IpProtocol", "tcp"),
            ("IpPermissions.1.FromPort", &CONTAINER_PORT.to_string()),
            ("IpPermissions.1.ToPort", &CONTAINER_PORT.to_string()),
            (
                "IpPermissions.1.Groups.1.GroupId",
                load_balancer_group.as_str(),
            ),
        ],
    );
    Network {
        vpc,
        subnets,
        load_balancer_group,
        task_group,
    }
}

/// Create the task execution role the revision names — a trust policy that lets Amazon ECS
/// assume it and the managed policy the developer guide names for it — and answer the ARN IAM
/// minted, read out of IAM's own answer rather than built here.
fn execution_role(emulator: &Started) -> String {
    let trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": [ECS_TASKS_PRINCIPAL] },
            "Action": [ASSUME_ROLE],
        }],
    })
    .to_string();
    let created = iam(
        emulator,
        "CreateRole",
        &[
            ("RoleName", EXECUTION_ROLE),
            ("AssumeRolePolicyDocument", trust.as_str()),
        ],
    );
    let arn = element(&created, "Arn");
    iam(
        emulator,
        "AttachRolePolicy",
        &[
            ("RoleName", EXECUTION_ROLE),
            ("PolicyArn", EXECUTION_ROLE_POLICY),
        ],
    );
    arn
}

/// Register the `awsvpc`, Fargate-compatible revision whose container writes `body` as the
/// document its server answers with and then runs that server in the FOREGROUND — which is what
/// keeps the task running and what answers both the forward and the health check — and answer
/// its ARN.
fn register_revision(emulator: &Started, role: &str, body: &str) -> String {
    let program = format!(
        "mkdir -p {SERVED_DIRECTORY}\n\
         echo {body} > {SERVED_DIRECTORY}/index.html\n\
         exec httpd -f -p {CONTAINER_PORT} -h {SERVED_DIRECTORY}\n"
    );
    let registered = ecs(
        emulator,
        "RegisterTaskDefinition",
        &json!({
            "family": FAMILY,
            "networkMode": "awsvpc",
            "requiresCompatibilities": ["FARGATE"],
            "cpu": "256",
            "memory": "512",
            "executionRoleArn": role,
            "containerDefinitions": [{
                "name": CONTAINER,
                "image": IMAGE,
                "command": ["/bin/sh", "-c", program],
                "portMappings": [{ "containerPort": CONTAINER_PORT, "protocol": "tcp" }],
            }],
        }),
    );
    registered["taskDefinition"]["taskDefinitionArn"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: no taskDefinitionArn in {registered}"))
        .to_string()
}

/// Create one `ip` target group of the container's port in `network`'s VPC and answer its ARN.
fn target_group(emulator: &Started, network: &Network, name: &str) -> String {
    let created = elbv2(
        emulator,
        "CreateTargetGroup",
        &[
            ("Name", name),
            ("Protocol", "HTTP"),
            ("Port", &CONTAINER_PORT.to_string()),
            ("TargetType", "ip"),
            ("VpcId", network.vpc.as_str()),
            ("HealthCheckProtocol", "HTTP"),
            ("HealthCheckPath", SERVED_PATH),
        ],
    );
    opt_element(&created, "TargetGroupArn")
        .unwrap_or_else(|| panic!("setup: no TargetGroupArn for {name} in {created}"))
}

/// Look at the load balancer until it reports `State.Code` `active`, which is when its listener
/// serves traffic on the address it published.
fn wait_until_active(emulator: &Started, name: &str) {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let body = elbv2(
            emulator,
            "DescribeLoadBalancers",
            &[("Names.member.1", name)],
        );
        if body.contains("<Code>active</Code>") {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "setup: the load balancer never became active, last answer {body}"
        );
        std::thread::sleep(LOOK);
    }
}

/// One exchange on the address the load balancer published: a connection in the clear, HTTP/1.1,
/// closed after the one request — what a client handed that address sends. The whole answer, head
/// and body, as the wire carried it.
///
/// Only the PORT is taken from the published value, because the core binds the socket it opens for
/// a load balancer on loopback; that the published HOST is one this machine answers at is asserted
/// by the reading that takes the port ([`dialable_port`]).
fn exchange(case: &str, published: &str, path: &str) -> std::io::Result<String> {
    let port = dialable_port(case, published);
    let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port))?;
    stream.set_read_timeout(Some(EXCHANGE_TIMEOUT))?;
    stream.set_write_timeout(Some(EXCHANGE_TIMEOUT))?;
    let request = format!(
        "GET {path} HTTP/1.1\r\nHost: {published}\r\nAccept: */*\r\nConnection: close\r\n\r\n"
    );
    stream.write_all(request.as_bytes())?;
    let mut answer = Vec::new();
    stream.read_to_end(&mut answer)?;
    Ok(String::from_utf8_lossy(&answer).to_string())
}

/// The BODY of one answer: what follows the blank line that ends its header block.
fn body_of(answered: &str) -> &str {
    answered
        .split_once("\r\n\r\n")
        .or_else(|| answered.split_once("\n\n"))
        .map_or(answered, |(_, body)| body)
}

/// What the control plane says about the registrations and the task sets behind the address, for
/// the message of a wait that gave up: a failure then names what the services hold rather than
/// only the answer the client got.
fn reported(emulator: &Started, group: &str) -> String {
    let health = elbv2(
        emulator,
        "DescribeTargetHealth",
        &[("TargetGroupArn", group)],
    );
    let task_sets = ecs(
        emulator,
        "DescribeTaskSets",
        &json!({ "cluster": CLUSTER, "service": SERVICE }),
    );
    let tasks = ecs(
        emulator,
        "ListTasks",
        &json!({ "cluster": CLUSTER, "serviceName": SERVICE }),
    );
    format!("target health {health}; task sets {task_sets}; tasks {tasks}")
}

/// RULE: the address `LoadBalancer$DNSName` publishes is one the client that was handed it can
/// dial, and a `GET` through the listener is answered by the container of the task the production
/// target group holds — with no further control-plane call behind it, on the emulator a client
/// starts.
#[test]
fn a_started_published_address_answers_with_its_code_deploy_task_sets_body() {
    let emulator = Started::start();
    let case = "a CODE_DEPLOY service's task set behind the address its load balancer published";
    let network = seed_network(&emulator);
    let role = execution_role(&emulator);
    ecs(&emulator, "CreateCluster", &json!({ "clusterName": CLUSTER }));
    let revision = register_revision(&emulator, &role, ORIGIN_BODY);

    // The front door: the pair of groups a blue/green deployment moves traffic between, and the
    // listener that carries the production traffic to the first of them.
    let blue = target_group(&emulator, &network, "started-bg-blue");
    let _green = target_group(&emulator, &network, "started-bg-green");
    let load_balancer = "started-bg-alb";
    let created = elbv2(
        &emulator,
        "CreateLoadBalancer",
        &[
            ("Name", load_balancer),
            ("Type", "application"),
            ("Scheme", "internet-facing"),
            ("Subnets.member.1", network.subnets[0].as_str()),
            ("Subnets.member.2", network.subnets[1].as_str()),
            (
                "SecurityGroups.member.1",
                network.load_balancer_group.as_str(),
            ),
        ],
    );
    let published = element(&created, "DNSName");
    let load_balancer_arn = element(&created, "LoadBalancerArn");
    elbv2(
        &emulator,
        "CreateListener",
        &[
            ("LoadBalancerArn", load_balancer_arn.as_str()),
            ("Protocol", "HTTP"),
            ("Port", LISTENER_PORT),
            ("DefaultActions.member.1.Type", "forward"),
            ("DefaultActions.member.1.TargetGroupArn", blue.as_str()),
        ],
    );
    // The address a client is handed has to be one it can address at all, which is what the
    // reading that takes its port asserts.
    let port = dialable_port(case, &published);
    assert!(
        port > 0,
        "case {case:?}: the published address {published:?} must carry the port its socket \
         answers on"
    );
    wait_until_active(&emulator, load_balancer);

    // The service whose deployments CodeDeploy drives, and the task set a caller installs beside
    // the one its create made: both bind the production group on the container's port.
    let network_configuration = json!({
        "awsvpcConfiguration": {
            "subnets": network.subnets,
            "securityGroups": [network.task_group],
            "assignPublicIp": "ENABLED",
        }
    });
    let load_balancers = json!([{
        "targetGroupArn": blue,
        "containerName": CONTAINER,
        "containerPort": CONTAINER_PORT,
    }]);
    ecs(
        &emulator,
        "CreateService",
        &json!({
            "cluster": CLUSTER,
            "serviceName": SERVICE,
            "taskDefinition": revision,
            "desiredCount": 1,
            "launchType": "FARGATE",
            "deploymentController": { "type": "CODE_DEPLOY" },
            "networkConfiguration": network_configuration,
            "loadBalancers": load_balancers,
        }),
    );
    ecs(
        &emulator,
        "CreateTaskSet",
        &json!({
            "cluster": CLUSTER,
            "service": SERVICE,
            "taskDefinition": revision,
            "launchType": "FARGATE",
            "networkConfiguration": network_configuration,
            "loadBalancers": load_balancers,
            "scale": { "unit": "PERCENT", "value": 100 },
        }),
    );

    // The cause this suite is here for: the client dials the address it was handed and reads the
    // body the task behind the production group serves. Nothing of the control plane is called
    // while it waits — every move it is waiting for is owed by the emulator's own clock.
    let deadline = Instant::now() + DEADLINE;
    let last = loop {
        let answered =
            exchange(case, &published, SERVED_PATH).unwrap_or_else(|error| format!("{error}"));
        if answered.starts_with("HTTP/1.1 200") && body_of(&answered).trim() == ORIGIN_BODY {
            break answered;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected http://{published}{SERVED_PATH} to answer HTTP 200 with \
             {ORIGIN_BODY:?}, got {answered:?}; the control plane reports {}; the emulator's \
             log:\n{}",
            reported(&emulator, &blue),
            emulator.log()
        );
        std::thread::sleep(LOOK);
    };
    assert_eq!(
        body_of(&last).trim(),
        ORIGIN_BODY,
        "case {case:?}: the published address answers with the task's own document"
    );
}
