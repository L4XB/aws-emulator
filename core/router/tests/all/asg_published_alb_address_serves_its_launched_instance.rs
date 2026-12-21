// SPDX-License-Identifier: CC0-1.0

//! The address an Application Load Balancer publishes in front of the Amazon EC2 instances an
//! Auto Scaling group launched, read and DIALLED by the client that was handed it.
//!
//! RULE: **`LoadBalancer$DNSName` is "the public DNS name of the load balancer" — the one
//! address a client is handed for that load balancer, which the client then connects to and
//! sends its traffic. So the value published is an address a client outside this process
//! addresses AS IT STANDS: a `host:port` whose host names the interface this emulator's
//! listeners are bound on, never a name no resolver on this machine answers and never a host
//! with a port buried inside it. A request dialled to that address is performed by the
//! listener's default `forward` action and answered with the bytes of the registration the
//! group's own checks found `healthy`, whatever `Scheme` the load balancer carries, whatever
//! `Port` its listener declares and whatever port the registration receives traffic on.**
//!
//! The grounds. `LoadBalancer$Scheme` decides which clients may reach a load balancer in a real
//! network ("the nodes of an Internet-facing load balancer have public IP addresses … the nodes
//! of an internal load balancer have only private IP addresses"), and neither scheme changes
//! what a published value has to BE: every client of this emulator reaches a load balancer at
//! the one address this emulator serves it on. `CreateListenerInput$Port` is "the port on which
//! the load balancer is listening", a property of the LISTENER rather than of the address the
//! control plane publishes, and `TargetGroup$Port` is "the port on which the targets receive
//! traffic" — chosen independently of it. `TargetHealth$State` `healthy` is the state of a
//! target the load balancer may send requests to, and `HealthStatus` `Healthy` "means that the
//! instance is healthy and should remain in service", which is what a group whose
//! `HealthCheckType` is `ELB` derives from the load balancer's verdict.
//!
//! What stands behind each registration is the instance's GUEST, and the server in it exists
//! because the launch template's user data started one: "the user data to make available to the
//! instance" is a program the guest RUNS at boot, so a program that installs a web server and
//! starts its unit — or runs the interpreter's own server module — leaves a server listening,
//! serving what that same program wrote.
//!
//! What this suite is beside its siblings. The same rule over an Amazon ECS task's `ip`
//! registration is [`crate::alb_published_address_names_its_own_load_balancer`] — whose reading
//! of a published authority the rows here are judged by rather than keeping a second copy — and
//! [`crate::alb_published_address_forwards_on_each_listener_port`].
//! [`crate::elbv2_serves_an_instance_targets_own_response`] dials a published address in front
//! of an instance a CALLER registered, and
//! [`crate::asg_registered_target_health_verdicts`] drives the verdict a group's own
//! registration reaches and reads the request carried in process. Here the whole ASG + EC2 + ALB
//! data path is exercised at the address the control plane PUBLISHED, over a TCP connection
//! dialled to it, for a registration AUTO SCALING made: the published form, two schemes, a
//! listener port that is not the port the client dials, an answer that is the launched guest's
//! own body, and the health that same traffic's target reports back.
//!
//! Four crates have to agree for the rule to hold, which is why this suite lives here: Amazon
//! EC2 owns the network, the launch template and the security-group rule that lets a check and a
//! forwarded request arrive, Auto Scaling launches the instance and registers it, the guest
//! serves the bytes, and Elastic Load Balancing v2 publishes the address, holds the registration
//! and answers the client.
//!
//! Every clock-owed move — the launch, the load balancer reaching `active`, the registration,
//! the verdict its checks reach — is POLLED for until it holds, never slept for, and the
//! deadline is generous: a row asserts that the move HAPPENS, not how fast this host runs. Every
//! row's resources are stood up before any of them is waited on, so the rows converge beside one
//! another rather than one after the other. Assembling the whole router costs stack, so the
//! suite runs on a sized thread exactly as [`crate::elbv2_network_resolution`] does, whose
//! request plumbing it reuses rather than restating.

use std::sync::Arc;
use std::time::{Duration, Instant};

use aws_emulator_router::{build_router, InMemoryEngine};
use smithy_server_runtime::MultiServiceRouter;

// The reading of a published load-balancer authority the sibling suite states, so "an address a
// client out of this process dials as it stands" means the same thing in both.
use crate::alb_published_address_names_its_own_load_balancer::assert_published_authority;
// The ONE reading of the PORT a published load-balancer address is dialled on that this test
// crate keeps, so no suite carries a second copy of it.
use crate::elbv2_published_address_enforces_its_web_acl::dialable_port;
use crate::elbv2_network_resolution::{
    attach_internet_gateway, ec2_ok, elbv2, form, send, Answer, BOOT_STACK_SIZE,
};
// The ONE element reader this test crate keeps for awsQuery suites (`all/query_wire.rs`:
// "Nothing new should write another one — call this module").
use crate::query_wire::{block_of, element, members_of, opt_element};

/// The API version an awsQuery request naming the Auto Scaling model carries.
const ASG_VERSION: &str = "2011-01-01";

/// The image and instance type every launch template here names; this suite asserts nothing
/// about either.
const IMAGE_ID: &str = "ami-00000000000000001";
const INSTANCE_TYPE: &str = "t3.micro";

/// The health-check schedule every target group below is created with: the shortest cadence
/// `HealthCheckIntervalSeconds` admits ("the range is 5-300") with the smallest run of checks a
/// verdict takes, because what a row asserts is WHICH verdict is reached rather than how long a
/// load balancer takes to reach it.
const CHECK_INTERVAL_SECONDS: &str = "5";
const CHECK_TIMEOUT_SECONDS: &str = "5";
const CHECK_THRESHOLD: &str = "2";

/// `TargetHealthStateEnum`'s value for a target the load balancer may send requests to
/// (`smithy_query(query="shape",shape="TargetHealthStateEnum")`).
const HEALTHY: &str = "healthy";

/// What a group reports for an instance that is in service and whose last reported health is
/// good (`AutoScalingInstanceDetails$LifecycleState`, `$HealthStatus`).
const IN_SERVICE: &str = "InService";
const HEALTHY_INSTANCE: &str = "Healthy";

/// The status the guest's own server answers the document it holds with, which is what the
/// published address must answer with once the registration is healthy.
const OK: u16 = 200;

/// The path every row asks for, which is also the path the group's checks are delivered to.
const SERVED_PATH: &str = "/";

/// The address range the network below is laid out in.
const VPC_BLOCK: &str = "10.75.0.0/16";

/// How long a clock-owed move is waited for before a row gives up — generous, because machine
/// load decides when a row finishes and never whether it passes.
const DEADLINE: Duration = Duration::from_secs(180);

/// How often a wait looks again. The wait is spent INSIDE the runtime that carries these
/// requests, because the checks a target group owes its registrations run there.
const POLL: Duration = Duration::from_millis(100);

/// How long one exchange over a dialled connection is given — generous, for the same reason.
const EXCHANGE_DEADLINE: Duration = Duration::from_secs(60);

/// One row: an Auto Scaling group that launches one instance into a load balancer's target
/// group, whose guest serves a body of its own.
struct Row {
    case: &'static str,
    /// What every resource name of this row is suffixed with, so a failure's message is
    /// unambiguous.
    slug: &'static str,
    /// The `Scheme` the row's load balancer is created with.
    scheme: &'static str,
    /// The guest's own program, as a user-data script: a package's unit started by the init
    /// system, or the interpreter's own server module.
    user_data: &'static str,
    /// The port that program's server listens on, which is the target group's own traffic port
    /// and the port the checks therefore go to.
    target_port: &'static str,
    /// The `Port` the row's listener is created with — not the port the client dials, which is
    /// the one the published address carries.
    listener_port: &'static str,
    /// The body that program writes and its server then serves. No marker is a substring of
    /// another, because a row asserts that the address it dialled answered its OWN guest.
    marker: &'static str,
}

/// The rows span what the rule generalises over: both values `LoadBalancerSchemeEnum` names, the
/// two program families that leave a server listening in a guest, the port the registration
/// receives traffic on, and a listener `Port` that differs from the port the client dials.
const ROWS: [Row; 2] = [
    Row {
        case: "an internet-facing load balancer in front of a launched guest on port 80",
        slug: "public",
        scheme: "internet-facing",
        user_data: "#!/bin/bash\nmkdir -p /var/www/html\nyum install -y httpd\n\
                    echo ASG-PUBLISHED-PUBLIC > /var/www/html/index.html\n\
                    systemctl enable --now httpd\n",
        target_port: "80",
        listener_port: "80",
        marker: "ASG-PUBLISHED-PUBLIC",
    },
    Row {
        case: "an internal load balancer whose listener port is not the port the client dials",
        slug: "private",
        scheme: "internal",
        user_data: "#!/bin/bash\nmkdir -p /srv/app\n\
                    echo ASG-PUBLISHED-PRIVATE > /srv/app/index.html\n\
                    python3 -m http.server 8080 --directory /srv/app\n",
        target_port: "8080",
        listener_port: "8080",
        marker: "ASG-PUBLISHED-PRIVATE",
    },
];

/// The body of one control-plane answer that must have been served.
fn served(action: &str, answer: Answer) -> String {
    assert_eq!(
        answer.status, 200,
        "setup: {action} must succeed, got {answer:?}"
    );
    answer.text
}

/// Drive one Elastic Load Balancing v2 action that must succeed, and answer its body.
fn elbv2_ok(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    action: &str,
    params: &[(&str, &str)],
) -> String {
    served(action, elbv2(router, runtime, action, params))
}

/// Drive one Auto Scaling action that must succeed, and answer its body.
fn asg_ok(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    action: &str,
    params: &[(&str, &str)],
) -> String {
    served(
        action,
        send(
            router,
            runtime,
            "autoscaling",
            form(action, ASG_VERSION, params),
        ),
    )
}

/// Wait one [`POLL`] on `runtime`, which drives the emulator's own scheduled work.
fn waited(runtime: &tokio::runtime::Runtime) {
    runtime.block_on(async { tokio::time::sleep(POLL).await });
}

/// One registration as `DescribeTargetHealth` reports it, read inside the member that carries it
/// so no field is paired with another registration's.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Reported {
    /// `TargetDescription$Id` and `$Port`: the target and the port it receives traffic on.
    id: String,
    port: Option<String>,
    /// `TargetHealth$State`, `$Reason` and `$Description`, each absent where the state is
    /// reported without it.
    state: String,
    reason: Option<String>,
    description: Option<String>,
}

/// Every registration the target group `arn` holds right now, as a client reads it.
fn target_health(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    arn: &str,
) -> Vec<Reported> {
    let body = elbv2_ok(
        router,
        runtime,
        "DescribeTargetHealth",
        &[("TargetGroupArn", arn)],
    );
    let descriptions = block_of(&body, "TargetHealthDescriptions").unwrap_or_default();
    members_of(descriptions)
        .into_iter()
        .map(|member| {
            let target = block_of(member, "Target").unwrap_or_default();
            let health = block_of(member, "TargetHealth").unwrap_or_default();
            Reported {
                id: opt_element(target, "Id").unwrap_or_default(),
                port: opt_element(target, "Port"),
                state: opt_element(health, "State").unwrap_or_default(),
                reason: opt_element(health, "Reason"),
                description: opt_element(health, "Description"),
            }
        })
        .collect()
}

/// One instance of an Auto Scaling group, as `DescribeAutoScalingGroups` reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Held {
    instance_id: String,
    lifecycle_state: String,
    health_status: String,
}

/// Every instance the group `name` holds right now, as a client reads it.
fn group_instances(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    name: &str,
) -> Vec<Held> {
    let body = asg_ok(
        router,
        runtime,
        "DescribeAutoScalingGroups",
        &[("AutoScalingGroupNames.member.1", name)],
    );
    // ONE group is asked for, so the answer carries one `Instances` list: read it off the
    // document rather than through the group member that holds it, because a member block of a
    // list whose members carry a list of their OWN reads as truncated ([`members_of`]).
    let instances = block_of(&body, "Instances").unwrap_or_default();
    members_of(instances)
        .into_iter()
        .map(|member| Held {
            instance_id: opt_element(member, "InstanceId").unwrap_or_default(),
            lifecycle_state: opt_element(member, "LifecycleState").unwrap_or_default(),
            health_status: opt_element(member, "HealthStatus").unwrap_or_default(),
        })
        .collect()
}

/// One answered data-plane request: the status and the body, as the wire carries them.
#[derive(Debug, Clone)]
struct Answered {
    status: u16,
    body: String,
}

/// DIAL the address the load balancer published and exchange one request on it, as a client
/// handed that address does: a TCP connection in the clear, HTTP/1.1, closed after the answer,
/// carrying the published authority as the request's `Host` and no AWS credential.
///
/// `None` where the exchange did not complete, so a connection the socket has not accepted yet
/// is one more unmet condition of the row's wait rather than the end of the row: the caller
/// looks again until the deadline, exactly as it does for the verdict and the instance health.
///
/// Only the PORT is taken from the published authority to open the connection, through the ONE
/// reading of a published port this test crate keeps ([`dialable_port`]); the host it names is
/// asserted separately to be one this emulator is bound on, and the core binds its listeners on
/// loopback.
fn dialled(
    runtime: &tokio::runtime::Runtime,
    case: &str,
    published: &str,
    path: &str,
) -> Option<Answered> {
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

    let port = dialable_port(case, published);
    runtime.block_on(async move {
        let mut stream = tokio::time::timeout(
            EXCHANGE_DEADLINE,
            tokio::net::TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port)),
        )
        .await
        .ok()?
        .ok()?;
        let request = format!(
            "GET {path} HTTP/1.1\r\nHost: {published}\r\nAccept: */*\r\nConnection: close\r\n\r\n"
        );
        stream.write_all(request.as_bytes()).await.ok()?;
        let mut answer = Vec::new();
        tokio::time::timeout(EXCHANGE_DEADLINE, stream.read_to_end(&mut answer))
            .await
            .ok()?
            .ok()?;
        let raw = String::from_utf8_lossy(&answer).to_string();
        let status = raw
            .split_whitespace()
            .nth(1)
            .and_then(|code| code.parse::<u16>().ok())?;
        let body = raw
            .split_once("\r\n\r\n")
            .map(|(_, body)| body.to_string())
            .unwrap_or_default();
        Some(Answered { status, body })
    })
}

/// Everything one row stood up, held so every row's resources exist before any of them is waited
/// on.
struct Deployed<'a> {
    row: &'a Row,
    target_group: String,
    group_name: String,
    /// The value the create answered as this load balancer's `DNSName`.
    published: String,
    /// The address this emulator SERVES that load balancer at, which is what a row DIALS: the
    /// published value itself where a client outside this process is handed one, and the address
    /// its published name resolves to otherwise.
    served: String,
    load_balancer: String,
}

// ---------------------------------------------------------------------------
// RULE: the address a load balancer publishes is one a client out of this process dials as it
// stands, and a request dialled to it is answered with the body of the guest the Auto Scaling
// group launched into its target group — whose health the load balancer's own checks then report.
// ---------------------------------------------------------------------------

#[test]
fn a_published_address_serves_the_guest_an_auto_scaling_group_launched() {
    std::thread::Builder::new()
        .name("asg-published-address-serves".to_string())
        .stack_size(BOOT_STACK_SIZE)
        .spawn(|| {
            let engine: Arc<InMemoryEngine> = Arc::new(InMemoryEngine::new());
            let mut router = build_router(Arc::clone(&engine));
            router.set_request_authentication(false);
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("a current-thread runtime");

            // The network every row runs in, created through Amazon EC2 itself: one VPC with two
            // subnets, and the internet gateway an internet-facing load balancer needs.
            let vpc = element(
                &ec2_ok(&router, &runtime, "CreateVpc", &[("CidrBlock", VPC_BLOCK)]),
                "vpcId",
            );
            let mut subnets: Vec<String> = Vec::new();
            for (block, zone) in [("10.75.1.0/24", "us-west-2a"), ("10.75.2.0/24", "us-west-2b")] {
                subnets.push(element(
                    &ec2_ok(
                        &router,
                        &runtime,
                        "CreateSubnet",
                        &[
                            ("VpcId", vpc.as_str()),
                            ("CidrBlock", block),
                            ("AvailabilityZone", zone),
                        ],
                    ),
                    "subnetId",
                ));
            }
            attach_internet_gateway(&router, &runtime, &vpc);

            // The group every load balancer is associated with, and the group the launched
            // instances carry: a check and a forwarded request arrive only where an inbound rule
            // names both the port and the load balancer performing them.
            let balancer_group = element(
                &ec2_ok(
                    &router,
                    &runtime,
                    "CreateSecurityGroup",
                    &[
                        ("GroupName", "asgpublished-balancers"),
                        ("GroupDescription", "the load balancers of this suite"),
                        ("VpcId", vpc.as_str()),
                    ],
                ),
                "groupId",
            );
            let instances_group = element(
                &ec2_ok(
                    &router,
                    &runtime,
                    "CreateSecurityGroup",
                    &[
                        ("GroupName", "asgpublished-guests"),
                        ("GroupDescription", "the ports the launched guests serve on"),
                        ("VpcId", vpc.as_str()),
                    ],
                ),
                "groupId",
            );
            // Each DISTINCT port is admitted once — a rule a group already carries is refused as
            // a duplicate.
            let ports: std::collections::BTreeSet<&str> =
                ROWS.iter().map(|row| row.target_port).collect();
            for port in ports {
                ec2_ok(
                    &router,
                    &runtime,
                    "AuthorizeSecurityGroupIngress",
                    &[
                        ("GroupId", instances_group.as_str()),
                        ("IpPermissions.1.IpProtocol", "tcp"),
                        ("IpPermissions.1.FromPort", port),
                        ("IpPermissions.1.ToPort", port),
                        ("IpPermissions.1.Groups.1.GroupId", balancer_group.as_str()),
                    ],
                );
            }

            // Every row's launch template, target group, load balancer, listener and scaling
            // group are created FIRST, so the launches and the checks of all of them run on the
            // one clock instead of one row waiting out the next row's setup.
            let mut deployed: Vec<Deployed<'_>> = Vec::new();
            for row in &ROWS {
                let case = row.case;
                let template = format!("asgpublished-{}-lt", row.slug);
                let encoded = aws_smithy_types::base64::encode(row.user_data);
                ec2_ok(
                    &router,
                    &runtime,
                    "CreateLaunchTemplate",
                    &[
                        ("LaunchTemplateName", template.as_str()),
                        ("LaunchTemplateData.ImageId", IMAGE_ID),
                        ("LaunchTemplateData.InstanceType", INSTANCE_TYPE),
                        // `RequestLaunchTemplateData$SecurityGroupIds` travels as its own
                        // `xmlName`, `SecurityGroupId`, which is what an ec2Query client sends.
                        ("LaunchTemplateData.SecurityGroupId.1", instances_group.as_str()),
                        ("LaunchTemplateData.UserData", encoded.as_str()),
                    ],
                );

                let group_label = format!("asgpublished-{}-tg", row.slug);
                let target_group = element(
                    &elbv2_ok(
                        &router,
                        &runtime,
                        "CreateTargetGroup",
                        &[
                            ("Name", group_label.as_str()),
                            ("Protocol", "HTTP"),
                            ("Port", row.target_port),
                            ("VpcId", vpc.as_str()),
                            ("TargetType", "instance"),
                            ("HealthCheckProtocol", "HTTP"),
                            ("HealthCheckPath", SERVED_PATH),
                            ("HealthCheckIntervalSeconds", CHECK_INTERVAL_SECONDS),
                            ("HealthCheckTimeoutSeconds", CHECK_TIMEOUT_SECONDS),
                            ("HealthyThresholdCount", CHECK_THRESHOLD),
                            ("UnhealthyThresholdCount", CHECK_THRESHOLD),
                        ],
                    ),
                    "TargetGroupArn",
                );

                let balancer_name = format!("asgpublished-{}-alb", row.slug);
                let created = elbv2_ok(
                    &router,
                    &runtime,
                    "CreateLoadBalancer",
                    &[
                        ("Name", balancer_name.as_str()),
                        ("Type", "application"),
                        ("Scheme", row.scheme),
                        ("Subnets.member.1", subnets[0].as_str()),
                        ("Subnets.member.2", subnets[1].as_str()),
                        ("SecurityGroups.member.1", balancer_group.as_str()),
                    ],
                );
                let load_balancer = element(&created, "LoadBalancerArn");
                let published = element(&created, "DNSName");
                // The FORM first: a value a client cannot address is the one thing a published
                // address must never be, whatever else the data path then does with it — and the
                // address this emulator serves the load balancer at is what the row dials.
                let served = assert_published_authority(case, &engine, &published);

                elbv2_ok(
                    &router,
                    &runtime,
                    "CreateListener",
                    &[
                        ("LoadBalancerArn", load_balancer.as_str()),
                        ("Protocol", "HTTP"),
                        ("Port", row.listener_port),
                        ("DefaultActions.member.1.Type", "forward"),
                        ("DefaultActions.member.1.TargetGroupArn", target_group.as_str()),
                    ],
                );

                let group_name = format!("asgpublished-{}-asg", row.slug);
                asg_ok(
                    &router,
                    &runtime,
                    "CreateAutoScalingGroup",
                    &[
                        ("AutoScalingGroupName", group_name.as_str()),
                        ("MinSize", "1"),
                        ("MaxSize", "1"),
                        ("DesiredCapacity", "1"),
                        ("LaunchTemplate.LaunchTemplateName", template.as_str()),
                        ("VPCZoneIdentifier", subnets[0].as_str()),
                        ("TargetGroupARNs.member.1", target_group.as_str()),
                        // The load balancer's verdict IS this group's instance health.
                        ("HealthCheckType", "ELB"),
                    ],
                );

                deployed.push(Deployed {
                    row,
                    target_group,
                    group_name,
                    published,
                    served,
                    load_balancer,
                });
            }

            // No two load balancers publish the same value: one address shared by both would
            // leave nothing in a request dialled there to say which of them its client was
            // handed it for.
            let mut seen: Vec<&str> = Vec::new();
            for entry in &deployed {
                assert!(
                    !seen.contains(&entry.published.as_str()),
                    "case {:?}: every load balancer publishes an address of its own, {:?} \
                     repeated",
                    entry.row.case,
                    entry.published
                );
                seen.push(&entry.published);
            }

            for entry in &deployed {
                let row = entry.row;
                let case = row.case;
                // The launch, the registration, the guest's boot and the checks are all
                // clock-owed: the row waits for the CONDITION — an answer dialled at the
                // published address carrying this row's own body, the verdict behind it and the
                // instance health that follows — rather than for a span, and reports what it
                // last read.
                let deadline = Instant::now() + DEADLINE;
                let (reported, held, answered) = loop {
                    let reported = target_health(&router, &runtime, &entry.target_group);
                    let held = group_instances(&router, &runtime, &entry.group_name);
                    let answered = dialled(&runtime, case, &entry.served, SERVED_PATH);
                    let settled = reported.len() == 1
                        && reported[0].state == HEALTHY
                        && held.len() == 1
                        && held[0].lifecycle_state == IN_SERVICE
                        && held[0].health_status == HEALTHY_INSTANCE
                        && answered
                            .as_ref()
                            .is_some_and(|answered| {
                                answered.status == OK && answered.body.trim() == row.marker
                            });
                    if settled || Instant::now() >= deadline {
                        break (reported, held, answered);
                    }
                    waited(&runtime);
                };

                let answered = answered.unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: the published address {} never carried an exchange to \
                         completion before the deadline",
                        entry.published
                    )
                });
                // The answer the dialled client got is the launched guest's own body, and no
                // other row's.
                assert_eq!(
                    (answered.status, answered.body.trim()),
                    (OK, row.marker),
                    "case {case:?}: expected {OK} with {:?} dialled at {}, got {} with {:?}",
                    row.marker,
                    entry.published,
                    answered.status,
                    answered.body
                );
                for other in &ROWS {
                    if other.marker == row.marker {
                        continue;
                    }
                    assert!(
                        !answered.body.contains(other.marker),
                        "case {case:?}: {} must answer its own load balancer's guest, it \
                         answered {:?} with {:?} in it",
                        entry.published,
                        answered.body,
                        other.marker
                    );
                }

                // The registration that answered it is the one the group made, reported healthy
                // on the port its traffic goes to — and "if the target state is healthy, a
                // reason code is not provided".
                assert_eq!(
                    reported.len(),
                    1,
                    "case {case:?}: the group registers exactly the one instance its capacity \
                     asks for, got {reported:?}"
                );
                assert_eq!(
                    reported[0].state, HEALTHY,
                    "case {case:?}: expected the served target to be reported {HEALTHY}, got \
                     {reported:?}"
                );
                assert_eq!(
                    reported[0].reason, None,
                    "case {case:?}: a healthy target carries no reason code, got {reported:?}"
                );
                assert_eq!(
                    reported[0].description, None,
                    "case {case:?}: a healthy target carries no description, got {reported:?}"
                );
                assert_eq!(
                    reported[0].port.as_deref(),
                    Some(row.target_port),
                    "case {case:?}: the registration receives traffic on the group's own port, \
                     got {reported:?}"
                );
                assert_eq!(
                    held.len(),
                    1,
                    "case {case:?}: the group holds exactly the one instance its capacity asks \
                     for, got {held:?}"
                );
                assert_eq!(
                    held[0].instance_id, reported[0].id,
                    "case {case:?}: the registration names the instance the group launched, got \
                     {held:?} against {reported:?}"
                );
                assert_eq!(
                    (
                        held[0].lifecycle_state.as_str(),
                        held[0].health_status.as_str()
                    ),
                    (IN_SERVICE, HEALTHY_INSTANCE),
                    "case {case:?}: an ELB-health-checked group reports the verdict of the load \
                     balancer that served the request, got {held:?}"
                );

                // And the value is STORED, not recomposed: a later read reports exactly what the
                // create published, which is the address the client just dialled.
                let read = elbv2_ok(
                    &router,
                    &runtime,
                    "DescribeLoadBalancers",
                    &[("LoadBalancerArns.member.1", entry.load_balancer.as_str())],
                );
                let reread = opt_element(&read, "DNSName");
                assert_eq!(
                    reread.as_deref(),
                    Some(entry.published.as_str()),
                    "case {case:?}: a read must report the value the create published, got body \
                     {read}"
                );
                assert_published_authority(case, &engine, &entry.published);
            }
        })
        .expect("the sized thread")
        .join()
        .expect("the suite ran");
}
