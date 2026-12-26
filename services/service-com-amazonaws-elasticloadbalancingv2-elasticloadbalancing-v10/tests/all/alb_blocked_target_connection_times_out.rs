// SPDX-License-Identifier: CC0-1.0

//! WHICH status of its own a load balancer answers for a `forward` that reached no target: the
//! two ways a connection fails are two different answers.
//!
//! The rule asserted here: **a connection the load balancer opens to the target it chose that is
//! DISCARDED on the way there goes unanswered until the connection timeout expires, so the load
//! balancer answers its own `504`; a connection the target REFUSES is answered its own `502`.
//! A security group admits traffic and silently drops the rest, so a target no inbound rule of
//! its governing groups admits this load balancer to on the port its registration receives
//! traffic on is the first condition, and a target whose address is there with nothing accepting
//! on that port is the second.**
//!
//! Where the two statuses come from: "the load balancer failed to establish a connection to the
//! target before the connection timeout expired" is what a load balancer's own `HTTP 504: Gateway
//! Timeout` names, and "the load balancer received a TCP RST from the target when attempting to
//! establish a connection" is what its own `HTTP 502: Bad Gateway` names. A security group
//! "controls the traffic that is allowed to reach and leave the resources that it is associated
//! with" and its inbound rules "control the incoming traffic that's allowed to reach the
//! instance" (Amazon VPC User Guide, "Security groups"): what no rule allows never arrives, and
//! nothing on the far side rejects it either — which is why the periodic health check of such a
//! registration is reported as having TIMED OUT (`Target.Timeout`, "Request timed out",
//! `TargetHealth$Reason`) rather than as a check something refused.
//!
//! The rows differ along what the rule generalises over: which of the two conditions holds (the
//! firewall discarding the connection, the target refusing it, neither), how the registration
//! names the target (its instance id, an address an interface of it holds), and which inbound
//! rule the governing group carries (the load balancer's own group on the traffic port, that
//! group on another port, no rule at all). The sibling suites pin the other halves of the same
//! topology: `all/alb_target_security_group_forwarding.rs` spans the firewall configurations
//! themselves, and `all/alb_instance_target.rs` the target's own answer where the connection is
//! made.
//!
//! Everything is driven through the two services' own APIs — EC2 is mounted beside this one on
//! the suite's own engine, so the VPC, the subnets, the security groups, their rules, the
//! instances and the server each instance's user data installed are EC2's own records — and the
//! data-plane requests carry no AWS credential, exactly as a client of the published `DNSName`
//! sends them.

use std::time::{Duration, Instant};

use base64::Engine as _;
use smithy_server_runtime::MultiServiceRouter;

use crate::alb_data_plane::{send, OWN_502_PAGE, OWN_504_PAGE};
use crate::provisioning_loop::{action, call, first_text, p};
use crate::target_security_group_health_check::{ec2_ok, emulator_with_ec2, reported};

/// How long a step waits for a clock-owed move — an instance's to `running`, a load balancer's
/// to `active` — and how often it looks. Generous on purpose: the deadline is only here so a
/// failure is a failure rather than a hang.
const DEADLINE: Duration = Duration::from_secs(120);
const POLL: Duration = Duration::from_millis(25);

/// An AMI id the launches name; nothing here asserts anything about the image.
const AMI: &str = "ami-0123456789abcdef0";

/// The network every row runs in: one VPC and two subnets of it in different zones, which is
/// what an Application Load Balancer is placed across. The zones belong to the Region every
/// request of this crate's suites is signed for.
const VPC_CIDR: &str = "10.83.0.0/16";
const SUBNETS: [(&str, &str); 2] = [
    ("10.83.1.0/24", "us-west-2a"),
    ("10.83.2.0/24", "us-west-2b"),
];

/// The port every target group receives traffic on, which is the port the connection goes to.
const TRAFFIC_PORT: i32 = 80;

/// A port no target group of this suite forwards to, for a rule that admits the load balancer
/// somewhere other than the port the request goes to.
const OTHER_PORT: i32 = 8080;

/// The marker the serving instances' own user-data program writes into the document it serves,
/// so a body anything else produced fails an assertion.
const MARKER: &str = "from-the-target-3b91";

/// The statuses the rows assert: the target's own for a connection that arrived, and the load
/// balancer's own two for the two ways one fails.
const SERVED_STATUS: u16 = 200;
const DISCARDED_STATUS: u16 = 504;
const REFUSED_STATUS: u16 = 502;

/// The user data of a row whose target SERVES: it installs the Apache package of the Amazon
/// Linux family, starts its unit and writes the document the rows ask for.
fn serving_user_data() -> String {
    format!(
        "#!/bin/bash\n\
         yum update -y\n\
         yum install -y httpd\n\
         systemctl enable httpd\n\
         echo \"{MARKER}\" > /var/www/html/index.html\n\
         systemctl start httpd\n"
    )
}

/// The user data of a row whose target starts NO server: its guest comes up and runs this, and
/// nothing of it accepts a connection on any port.
fn silent_user_data() -> String {
    "#!/bin/bash\nyum update -y\n".to_string()
}

/// The one inbound rule the security group governing a row's target carries: `None` for a group
/// with no inbound rule at all, else the port range it admits the load balancer's own group on.
type AdmittedPort = Option<i32>;

/// One row: how the target is registered, what it runs, what the firewall governing it admits,
/// and the status the client is therefore answered with.
struct Row {
    case: &'static str,
    /// The row's own name, which names its security group, its target group and its load
    /// balancer.
    name: &'static str,
    /// `instance` to register the target by its instance id, `ip` by its address.
    target_type: &'static str,
    /// The private address the row's instance is launched at, which an `ip` row registers.
    address: &'static str,
    /// Whether the instance's user data starts a server on the traffic port.
    serves: bool,
    /// The port the governing group admits the load balancer's own group on.
    admitted_port: AdmittedPort,
    status: u16,
    /// Whether the client is answered the target's own document.
    serves_its_document: bool,
}

/// The rows, in creation order.
const ROWS: [Row; 5] = [
    Row {
        case: "a connection the firewall admits, to a server that is listening",
        name: "tmo-served",
        target_type: "instance",
        address: "10.83.1.101",
        serves: true,
        admitted_port: Some(TRAFFIC_PORT),
        status: SERVED_STATUS,
        serves_its_document: true,
    },
    Row {
        case: "the recorded configuration: a group with no inbound rule at all discards the \
               connection, so it goes unanswered",
        name: "tmo-norule",
        target_type: "instance",
        address: "10.83.1.102",
        serves: true,
        admitted_port: None,
        status: DISCARDED_STATUS,
        serves_its_document: false,
    },
    Row {
        case: "a group admitting the load balancer on another port discards it just the same",
        name: "tmo-otherport",
        target_type: "instance",
        address: "10.83.1.103",
        serves: true,
        admitted_port: Some(OTHER_PORT),
        status: DISCARDED_STATUS,
        serves_its_document: false,
    },
    Row {
        case: "the same discard for a target registered by its address",
        name: "tmo-addr-norule",
        target_type: "ip",
        address: "10.83.1.104",
        serves: true,
        admitted_port: None,
        status: DISCARDED_STATUS,
        serves_its_document: false,
    },
    Row {
        case: "a connection the firewall admits to a target running no server is refused",
        name: "tmo-silent",
        target_type: "instance",
        address: "10.83.1.105",
        serves: false,
        admitted_port: Some(TRAFFIC_PORT),
        status: REFUSED_STATUS,
        serves_its_document: false,
    },
];

/// The account's network, as the two services read it.
struct Network {
    vpc: String,
    subnets: Vec<String>,
    /// The group every load balancer below is associated with, which is the source a target's
    /// own inbound rule names.
    load_balancer_group: String,
}

/// Create one security group of `vpc` and answer its `GroupId`.
async fn security_group(router: &MultiServiceRouter, vpc: &str, name: &str) -> String {
    let created = ec2_ok(
        router,
        "setup",
        "CreateSecurityGroup",
        &[
            p("VpcId", vpc),
            p("GroupName", name),
            p("GroupDescription", "a group of this suite"),
        ],
    )
    .await;
    reported("setup", &created, "groupId")
}

/// Create the network through EC2's own API: the VPC with the internet gateway an
/// internet-facing load balancer needs, its two subnets, and the group every load balancer
/// below is associated with.
async fn seed_network(router: &MultiServiceRouter) -> Network {
    let created = ec2_ok(router, "setup", "CreateVpc", &[p("CidrBlock", VPC_CIDR)]).await;
    let vpc = reported("setup", &created, "vpcId");
    let gateway = ec2_ok(router, "setup", "CreateInternetGateway", &[]).await;
    let gateway = reported("setup", &gateway, "internetGatewayId");
    ec2_ok(
        router,
        "setup",
        "AttachInternetGateway",
        &[p("InternetGatewayId", &gateway), p("VpcId", &vpc)],
    )
    .await;
    let mut subnets: Vec<String> = Vec::new();
    for (cidr, zone) in SUBNETS {
        let created = ec2_ok(
            router,
            "setup",
            "CreateSubnet",
            &[
                p("VpcId", &vpc),
                p("CidrBlock", cidr),
                p("AvailabilityZone", zone),
            ],
        )
        .await;
        subnets.push(reported("setup", &created, "subnetId"));
    }
    let load_balancer_group = security_group(router, &vpc, "tmo-alb").await;
    Network {
        vpc,
        subnets,
        load_balancer_group,
    }
}

/// Admit the load balancer's own security group on `port` of `group`, as the one inbound rule
/// the row's target carries.
async fn authorize(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
    port: i32,
    network: &Network,
) {
    ec2_ok(
        router,
        case,
        "AuthorizeSecurityGroupIngress",
        &[
            p("GroupId", group),
            p("IpPermissions.1.IpProtocol", "tcp"),
            p("IpPermissions.1.FromPort", &port.to_string()),
            p("IpPermissions.1.ToPort", &port.to_string()),
            p(
                "IpPermissions.1.Groups.1.GroupId",
                &network.load_balancer_group,
            ),
        ],
    )
    .await;
}

/// Launch the row's instance: in its own security group, at its own address, running whatever
/// its user data installs. Answers its instance id.
async fn run_instance(
    router: &MultiServiceRouter,
    row: &Row,
    network: &Network,
    group: &str,
) -> String {
    let user_data = if row.serves {
        serving_user_data()
    } else {
        silent_user_data()
    };
    let launched = ec2_ok(
        router,
        row.case,
        "RunInstances",
        &[
            p("ImageId", AMI),
            p("MinCount", "1"),
            p("MaxCount", "1"),
            p("SubnetId", &network.subnets[0]),
            p("SecurityGroupId.1", group),
            p("PrivateIpAddress", row.address),
            p(
                "UserData",
                &base64::engine::general_purpose::STANDARD.encode(user_data),
            ),
        ],
    )
    .await;
    reported(row.case, &launched, "instanceId")
}

/// Look at the instance until EC2 reports it `running` — the move the launch owes, which is also
/// when its guest comes up and runs its user data.
async fn running(router: &MultiServiceRouter, case: &str, instance: &str) {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let described = ec2_ok(
            router,
            case,
            "DescribeInstances",
            &[p("InstanceId.1", instance)],
        )
        .await;
        let is_running = described.contains("<name>running</name>");
        if is_running || Instant::now() >= deadline {
            assert!(
                is_running,
                "case {case:?}: expected EC2 to report {instance} running, got {described}"
            );
            return;
        }
        ::tokio::time::sleep(POLL).await;
    }
}

/// Create the row's target group — of its own target type, in the network's VPC — and answer its
/// ARN.
async fn target_group(router: &MultiServiceRouter, row: &Row, network: &Network) -> String {
    let mut form = action("CreateTargetGroup");
    form.push(p("Name", row.name));
    form.push(p("Protocol", "HTTP"));
    form.push(p("Port", &TRAFFIC_PORT.to_string()));
    form.push(p("TargetType", row.target_type));
    form.push(p("VpcId", &network.vpc));
    form.push(p("HealthCheckProtocol", "HTTP"));
    form.push(p("HealthCheckPath", "/"));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {:?}: expected 200 from CreateTargetGroup, got {} body {}",
        row.case, reply.status, reply.body
    );
    reply
        .text("TargetGroupArn")
        .unwrap_or_else(|| panic!("case {:?}: no TargetGroupArn in {}", row.case, reply.body))
}

/// Register `id` with the target group `arn` names.
async fn register(router: &MultiServiceRouter, case: &str, arn: &str, id: &str) {
    let mut form = action("RegisterTargets");
    form.push(p("TargetGroupArn", arn));
    form.push(p("Targets.member.1.Id", id));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from RegisterTargets, got {} body {}",
        reply.status, reply.body
    );
}

/// Create the row's Application Load Balancer across the network's subnets, in the network's own
/// security group, with an HTTP listener on the traffic port forwarding to `tg_arn`. Answers its
/// ARN and the name it published.
async fn load_balancer(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    network: &Network,
    tg_arn: &str,
) -> (String, String) {
    let mut form = action("CreateLoadBalancer");
    form.push(p("Name", name));
    for (index, subnet) in network.subnets.iter().enumerate() {
        form.push(p(&format!("Subnets.member.{}", index + 1), subnet));
    }
    form.push(p("SecurityGroups.member.1", &network.load_balancer_group));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from CreateLoadBalancer, got {} body {}",
        reply.status, reply.body
    );
    let arn = reply
        .text("LoadBalancerArn")
        .unwrap_or_else(|| panic!("case {case:?}: no LoadBalancerArn in {}", reply.body));
    let dns_name = reply
        .text("DNSName")
        .unwrap_or_else(|| panic!("case {case:?}: no DNSName in {}", reply.body));
    let mut form = action("CreateListener");
    form.push(p("LoadBalancerArn", &arn));
    form.push(p("Protocol", "HTTP"));
    form.push(p("Port", &TRAFFIC_PORT.to_string()));
    form.push(p("DefaultActions.member.1.Type", "forward"));
    form.push(p("DefaultActions.member.1.TargetGroupArn", tg_arn));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from CreateListener, got {} body {}",
        reply.status, reply.body
    );
    (arn, dns_name)
}

/// Look at the load balancer until it reports `State.Code` `active`.
async fn active(router: &MultiServiceRouter, case: &str, arn: &str) {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let mut form = action("DescribeLoadBalancers");
        form.push(p("LoadBalancerArns.member.1", arn));
        let reply = call(router, &form).await;
        let code = first_text(&reply.body, "Code").unwrap_or_default();
        if code == "active" || Instant::now() >= deadline {
            assert_eq!(
                code, "active",
                "case {case:?}: expected the load balancer to reach active, got {code:?} in {}",
                reply.body
            );
            return;
        }
        ::tokio::time::sleep(POLL).await;
    }
}

/// RULE: a `forward` whose connection to the chosen target is DISCARDED by the firewall
/// governing it goes unanswered and earns the load balancer's own 504, while one the target
/// REFUSES — its address there, nothing accepting on the registered port — earns its own 502.
#[tokio::test]
async fn a_discarded_connection_times_out_where_a_refused_one_is_a_bad_gateway() {
    let router = emulator_with_ec2();
    let network = seed_network(&router).await;

    // Every row's own security group, its one inbound rule and the instance that group governs —
    // launched BEFORE any load balancer is placed, so each instance holds the address its row
    // registers rather than one a load balancer's own interface took.
    let mut instances: Vec<String> = Vec::new();
    for row in &ROWS {
        let group = security_group(&router, &network.vpc, row.name).await;
        if let Some(port) = row.admitted_port {
            authorize(&router, row.case, &group, port, &network).await;
        }
        instances.push(run_instance(&router, row, &network, &group).await);
    }
    // The rest of every row is written before anything waits, so the spans the launches and the
    // load balancers owe run at the same time.
    let mut deployed: Vec<String> = Vec::new();
    let mut load_balancers: Vec<String> = Vec::new();
    for (row, instance) in ROWS.iter().zip(instances.iter()) {
        let target_group_arn = target_group(&router, row, &network).await;
        // "if the target type is instance, specify an instance ID" and "if the target type is
        // ip, specify an IP address" (`TargetDescription$Id`): one workload, named the way the
        // row's own group names it.
        let target_id = if row.target_type == "ip" {
            row.address.to_string()
        } else {
            instance.clone()
        };
        register(&router, row.case, &target_group_arn, &target_id).await;
        let (arn, dns_name) = load_balancer(
            &router,
            row.case,
            &format!("{}-lb", row.name),
            &network,
            &target_group_arn,
        )
        .await;
        load_balancers.push(arn);
        deployed.push(dns_name);
    }
    for (row, instance) in ROWS.iter().zip(instances.iter()) {
        running(&router, row.case, instance).await;
    }
    for (row, arn) in ROWS.iter().zip(load_balancers.iter()) {
        active(&router, row.case, arn).await;
    }

    for (row, dns_name) in ROWS.iter().zip(deployed.iter()) {
        let answered = send(&router, "GET", dns_name, "/", &[]).await;
        assert_eq!(
            answered.status, row.status,
            "case {:?}: expected the status {}, got {} body {:?}",
            row.case, row.status, answered.status, answered.body
        );
        let body = answered.body.trim_end().to_string();
        if row.serves_its_document {
            assert_eq!(
                body, MARKER,
                "case {:?}: expected the target's own document {MARKER:?}, got {body:?}",
                row.case
            );
        } else {
            // The load balancer answered this itself, so what the client reads is the load
            // balancer's OWN error page for that status rather than any document of the
            // target's.
            let page = match row.status {
                DISCARDED_STATUS => OWN_504_PAGE,
                _ => OWN_502_PAGE,
            };
            assert_eq!(
                body,
                page.trim_end(),
                "case {:?}: a status the load balancer answered itself carries its own error \
                 page, got {body:?}",
                row.case
            );
        }
    }
}
