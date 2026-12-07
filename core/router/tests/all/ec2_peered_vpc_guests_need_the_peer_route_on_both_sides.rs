// SPDX-License-Identifier: CC0-1.0

//! TCP between two machines in PEERED VPCs, observed from inside the machines themselves, on
//! the whole assembled emulator a client talks to.
//!
//! RULE under test: a packet between two VPCs joined by an ACTIVE peering connection is carried
//! only while EACH side's route table holds a route to the other's address range through that
//! connection — "to send private IPv4 traffic from your instance to an instance in a peer VPC,
//! you must add a route to the route table" (`CreateRoute`) — so a peer route present on one
//! side only carries nothing in EITHER direction, while the peering connection itself stays
//! `active`, and restoring the route brings traffic back both ways.
//!
//! This suite drives the ASSEMBLED router — every service mounted on one engine, as
//! `core/router/src/lib.rs` assembles it — because the behaviour is derived across three of
//! those services: a client builds the two networks, the peering connection, the routes and the
//! two machines through Amazon EC2, the role each machine runs as through IAM, and then observes
//! the data plane from INSIDE each guest through Systems Manager's Run Command, which is what
//! delivers a program to a guest. Nothing reaches into a state struct: every fact is written and
//! read through the service that owns it, and each observation is what the machine's own `curl`
//! reported.
//!
//! Nothing here waits a fixed time: every span this suite crosses — the move to `running`, the
//! peering's move to `pending-acceptance` and then `active`, the node's registration and the
//! invocation's move off `Pending` — is a stored due instant, so a case LOOKS AGAIN until the
//! condition holds or [`DEADLINE`] passes, and no assertion is made about elapsed time.
//!
//! The rows of the table span what the rule generalises over: WHICH side's route is missing
//! (neither, the requester's, the accepter's) and, for each, the traffic in BOTH directions —
//! so a rule about the pair of route tables is shown not to be a rule about one of them. Each
//! table also holds the DEFAULT route through its own internet gateway, which matches the peer's
//! private address as well: an internet-facing target delivers nothing to an address of a VPC's
//! own private space, so the rows observe what a route DELIVERS rather than which prefix
//! matched.

use std::sync::Arc;
use std::time::{Duration, Instant};

use aws_emulator_router::{build_router, InMemoryEngine};
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::query_wire::{block_of, element, elements, form_encode};

/// Keep this at or above `boot_serve.rs`'s stack: the same assembly runs here.
const BOOT_STACK_SIZE: usize = 64 * 1024 * 1024;

/// The Region every request below is signed for.
const REGION: &str = "us-east-1";

/// The EC2 API version a client sends in an ec2Query body.
const EC2_API_VERSION: &str = "2016-11-15";

/// The IAM API version a client sends in an awsQuery body.
const IAM_API_VERSION: &str = "2010-05-08";

/// The public Systems Manager parameter a client resolves the Amazon Linux 2023 image id
/// through, which is the image both machines are launched from.
const AL2023_PARAMETER: &str =
    "/aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-x86_64";

/// The AWS-managed policy a client attaches to an instance profile's role so the agent in the
/// guest registers the node and takes the commands sent to it.
const SSM_CORE_POLICY: &str = "arn:aws:iam::aws:policy/AmazonSSMManagedInstanceCore";

/// The service principal a role has to admit for Amazon EC2 to act as it on an instance's
/// behalf.
const EC2_PRINCIPAL: &str = "ec2.amazonaws.com";

/// The document Run Command runs a shell script on a Linux node with.
const SHELL_DOCUMENT: &str = "AWS-RunShellScript";

/// The instance state a client's `instance_running` waiter waits for.
const RUNNING: &str = "running";

/// The `PingStatus` of a node whose agent is responding.
const ONLINE: &str = "Online";

/// The invocation status a script that ran to success reports.
const SUCCESS_STATUS: &str = "Success";

/// The statuses an invocation has reached its end in
/// (`smithy_query(query="shape",shape="CommandInvocationStatus")`).
const TERMINAL_STATUSES: &[&str] = &["Success", "Cancelled", "TimedOut", "Failed"];

/// The `VpcPeeringConnectionStateReason$Code` a peering request waits for its accepter in, and
/// the one it carries traffic in
/// (`smithy_query(query="shape",shape="VpcPeeringConnectionStateReasonCode")`).
const PEERING_PENDING_ACCEPTANCE: &str = "pending-acceptance";
const PEERING_ACTIVE: &str = "active";

/// The port each machine's own program serves on, and the document it serves.
const SERVED_PORT: &str = "8080";
const SERVED_PATH: &str = "nonce";

/// Where each machine's program writes the document it serves.
const DOCUMENT_ROOT: &str = "/srv/app";

/// The status the machine's transfer program exits with when it fetched what it was asked for,
/// and the one it exits with when nothing came back at all — "28  Operation timeout" (the curl
/// manual's exit codes), which is what a client observes for a packet the network dropped.
const FETCHED: i64 = 0;
const TIMED_OUT: i64 = 28;

/// How long a case is given for a condition another component's clock owes.
///
/// Generous on purpose: each span is a stored due instant and nothing sleeps for one, so a case
/// looks again until the condition holds. All this bound is for is that a move that never comes
/// fails instead of hanging; nothing asserts on elapsed time.
const DEADLINE: Duration = Duration::from_secs(180);

/// How long one look-again cycle pauses before polling again. Not a bound on anything.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// One side of the peering: the network a client built and the machine it put in it.
struct Side {
    /// How assertions name this side.
    name: &'static str,
    /// The route table the side's one subnet is associated with, which its peer route goes in.
    route_table: String,
    /// The address range of the VPC on the OTHER side, which the peer route of this side's
    /// table is written for.
    peer_cidr: &'static str,
    /// The machine of this side and the address its own interface answers at.
    instance: String,
    address: &'static str,
    /// The document this machine's own program wrote and serves, which is what a fetch of it
    /// from the other side has to answer with.
    nonce: String,
}

/// A SigV4 `Authorization` header whose credential scope names `signing_name`, which is what
/// routes the request and where its Region comes from; the signature is never checked.
fn authorization(signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}/aws4_request, \
         SignedHeaders=host;x-amz-date, Signature=deadbeef"
    )
}

/// One answer, reduced to what a client branches on.
#[derive(Debug)]
struct Answer {
    status: u16,
    /// The body as the service wrote it, which is what an XML wire is read from.
    text: String,
    /// The same body parsed, for a JSON wire.
    body: Value,
}

/// One request this suite sends: where it goes, and what it carries.
struct Call<'a> {
    /// The signing name whose endpoint it is sent to, which is what routes it.
    signing_name: &'a str,
    content_type: &'a str,
    /// `x-amz-target`, for the RPC wires that carry the operation in a header.
    target: Option<String>,
    body: String,
}

/// One request at `call.signing_name`'s endpoint in [`REGION`].
fn send(router: &MultiServiceRouter, runtime: &tokio::runtime::Runtime, call: Call<'_>) -> Answer {
    let Call {
        signing_name,
        content_type,
        target,
        body,
    } = call;
    let mut builder = http::Request::builder()
        .method("POST")
        .uri(format!("https://{signing_name}.{REGION}.amazonaws.com/"))
        .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
        .header("authorization", authorization(signing_name))
        .header("content-type", content_type);
    if let Some(target) = target {
        builder = builder.header("x-amz-target", target);
    }
    let request = builder
        .body(bytes::Bytes::from(body))
        .expect("a well-formed request");
    let response = runtime.block_on(router.dispatch(request));
    let status = response.status().as_u16();
    let text = String::from_utf8_lossy(response.body()).to_string();
    let body = serde_json::from_str(&text).unwrap_or(Value::Null);
    Answer { status, text, body }
}

/// A form body carrying `action`, `version` and the parameters as written.
fn form_body(action: &str, version: &str, parameters: &[(&str, &str)]) -> String {
    let mut body = format!("Action={action}&Version={version}");
    for (name, value) in parameters {
        body.push('&');
        body.push_str(&form_encode(name));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    body
}

/// One ec2Query action of Amazon EC2 that must be served, as its XML body.
fn ec2_ok(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    case: &str,
    action: &str,
    parameters: &[(&str, &str)],
) -> String {
    let answer = send(
        router,
        runtime,
        Call {
            signing_name: "ec2",
            content_type: "application/x-www-form-urlencoded",
            target: None,
            body: form_body(action, EC2_API_VERSION, parameters),
        },
    );
    assert_eq!(
        answer.status, 200,
        "case {case:?}: Amazon EC2 {action} must be served, got {answer:?}"
    );
    answer.text
}

/// One awsQuery action of IAM that must be served.
fn iam_ok(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    case: &str,
    action: &str,
    parameters: &[(&str, &str)],
) {
    let answer = send(
        router,
        runtime,
        Call {
            signing_name: "iam",
            content_type: "application/x-www-form-urlencoded",
            target: None,
            body: form_body(action, IAM_API_VERSION, parameters),
        },
    );
    assert_eq!(
        answer.status, 200,
        "case {case:?}: IAM {action} must be served, got {answer:?}"
    );
}

/// One Systems Manager operation over its awsJson1_1 wire that must be served.
fn ssm_ok(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    case: &str,
    operation: &str,
    body: &Value,
) -> Value {
    let answer = send(
        router,
        runtime,
        Call {
            signing_name: "ssm",
            content_type: "application/x-amz-json-1.1",
            target: Some(format!("AmazonSSM.{operation}")),
            body: body.to_string(),
        },
    );
    assert_eq!(
        answer.status, 200,
        "case {case:?}: Systems Manager {operation} must be served, got {answer:?}"
    );
    answer.body
}

/// A trust policy admitting `principal` and nothing else.
fn trust_policy(principal: &str) -> String {
    format!(
        "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Effect\":\"Allow\",\
         \"Principal\":{{\"Service\":\"{principal}\"}},\"Action\":\"sts:AssumeRole\"}}]}}"
    )
}

/// Build the instance profile both machines run as, the way a client builds one: the agent in
/// each guest registers its node and takes the commands sent to it.
fn create_profile(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    profile: &str,
    role: &str,
) {
    let trust = trust_policy(EC2_PRINCIPAL);
    iam_ok(
        router,
        runtime,
        profile,
        "CreateRole",
        &[("RoleName", role), ("AssumeRolePolicyDocument", &trust)],
    );
    iam_ok(
        router,
        runtime,
        profile,
        "AttachRolePolicy",
        &[("RoleName", role), ("PolicyArn", SSM_CORE_POLICY)],
    );
    iam_ok(
        router,
        runtime,
        profile,
        "CreateInstanceProfile",
        &[("InstanceProfileName", profile)],
    );
    iam_ok(
        router,
        runtime,
        profile,
        "AddRoleToInstanceProfile",
        &[("InstanceProfileName", profile), ("RoleName", role)],
    );
}

/// The image id the public Systems Manager parameter resolves to.
fn image_id(router: &MultiServiceRouter, runtime: &tokio::runtime::Runtime) -> String {
    let answered = ssm_ok(
        router,
        runtime,
        "the image",
        "GetParameter",
        &json!({ "Name": AL2023_PARAMETER }),
    );
    answered["Parameter"]["Value"]
        .as_str()
        .unwrap_or_else(|| panic!("GetParameter must report an image id, got {answered}"))
        .to_string()
}

/// One VPC with one subnet and a route table that subnet is associated with, plus the security
/// group that admits the peer's traffic to the served port.
fn network(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    case: &str,
    cidr: &str,
    subnet_cidr: &str,
    peer_cidr: &str,
) -> (String, String, String, String) {
    let created = ec2_ok(router, runtime, case, "CreateVpc", &[("CidrBlock", cidr)]);
    let vpc = element(&created, "vpcId");
    let created = ec2_ok(
        router,
        runtime,
        case,
        "CreateSubnet",
        &[
            ("VpcId", &vpc),
            ("CidrBlock", subnet_cidr),
            ("AvailabilityZone", &format!("{REGION}a")),
        ],
    );
    let subnet = element(&created, "subnetId");
    let created = ec2_ok(
        router,
        runtime,
        case,
        "CreateRouteTable",
        &[("VpcId", &vpc)],
    );
    let route_table = element(&created, "routeTableId");
    ec2_ok(
        router,
        runtime,
        case,
        "AssociateRouteTable",
        &[("RouteTableId", &route_table), ("SubnetId", &subnet)],
    );
    // The internet gateway and the DEFAULT route through it every such network is built with.
    // It matters to the rows below: `0.0.0.0/0` matches the peer's private address too, so a
    // row that takes the peer route off a table leaves a matching route behind — and an
    // internet-facing target delivers nothing to an address of a VPC's own private space, so
    // what the rows observe is delivery rather than a matching prefix.
    let created = ec2_ok(router, runtime, case, "CreateInternetGateway", &[]);
    let gateway = element(&created, "internetGatewayId");
    ec2_ok(
        router,
        runtime,
        case,
        "AttachInternetGateway",
        &[("InternetGatewayId", &gateway), ("VpcId", &vpc)],
    );
    ec2_ok(
        router,
        runtime,
        case,
        "CreateRoute",
        &[
            ("RouteTableId", &route_table),
            ("DestinationCidrBlock", "0.0.0.0/0"),
            ("GatewayId", &gateway),
        ],
    );
    // The machines are reached on the served port from the peer's range alone, which is what a
    // client opens for peered traffic: "you must also ensure that the security groups ... allow
    // the traffic" (Amazon VPC peering guide).
    let created = ec2_ok(
        router,
        runtime,
        case,
        "CreateSecurityGroup",
        &[
            ("VpcId", &vpc),
            ("GroupName", &format!("{case}-peered")),
            ("GroupDescription", "admits the peer on the served port"),
        ],
    );
    let group = element(&created, "groupId");
    ec2_ok(
        router,
        runtime,
        case,
        "AuthorizeSecurityGroupIngress",
        &[
            ("GroupId", &group),
            ("IpPermissions.1.IpProtocol", "tcp"),
            ("IpPermissions.1.FromPort", SERVED_PORT),
            ("IpPermissions.1.ToPort", SERVED_PORT),
            ("IpPermissions.1.IpRanges.1.CidrIp", peer_cidr),
        ],
    );
    (vpc, subnet, route_table, group)
}

/// The program each machine's guest runs at boot: it writes the document this machine serves and
/// starts a server on the served port, which is what makes the machine observable from the other
/// side at all.
fn user_data(nonce: &str) -> String {
    format!(
        "#!/bin/bash\nmkdir -p {DOCUMENT_ROOT}\n\
         echo {nonce} > {DOCUMENT_ROOT}/{SERVED_PATH}\n\
         python3 -m http.server {SERVED_PORT} --directory {DOCUMENT_ROOT}\n"
    )
}

/// Where one machine is placed and what it runs: the fields of the one launch below, grouped so
/// a caller names each of them.
struct Placement<'a> {
    /// How assertions about this launch name it.
    case: &'a str,
    /// The image the machine is launched from.
    image: &'a str,
    /// The subnet it is placed in and the security group its interface carries.
    subnet: &'a str,
    group: &'a str,
    /// The address its own interface answers at.
    address: &'a str,
    /// The instance profile it runs as, and the program its guest runs at boot.
    profile: &'a str,
    program: &'a str,
}

/// Launch one machine as `placement` describes it, as the instance id Amazon EC2 answered with.
fn launch(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    placement: Placement<'_>,
) -> String {
    let Placement {
        case,
        image,
        subnet,
        group,
        address,
        profile,
        program,
    } = placement;
    let encoded = aws_smithy_types::base64::encode(program);
    let launched = ec2_ok(
        router,
        runtime,
        case,
        "RunInstances",
        &[
            ("ImageId", image),
            ("MinCount", "1"),
            ("MaxCount", "1"),
            ("InstanceType", "t3.micro"),
            ("SubnetId", subnet),
            ("SecurityGroupId.1", group),
            ("PrivateIpAddress", address),
            ("IamInstanceProfile.Name", profile),
            ("UserData", encoded.as_str()),
        ],
    );
    element(&launched, "instanceId")
}

/// Look again until Amazon EC2 reports `instance_id` running, and then until Systems Manager
/// reports it as a managed node whose agent is responding.
fn when_managed(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    case: &str,
    instance_id: &str,
) {
    let until = Instant::now() + DEADLINE;
    loop {
        let described = ec2_ok(
            router,
            runtime,
            case,
            "DescribeInstances",
            &[("InstanceId.1", instance_id)],
        );
        let state = block_of(&described, "instanceState").unwrap_or_default();
        if elements(state, "name").iter().any(|name| name == RUNNING) {
            break;
        }
        assert!(
            Instant::now() < until,
            "case {case:?}: expected Amazon EC2 to report {instance_id} {RUNNING}"
        );
        std::thread::sleep(POLL_INTERVAL);
    }
    loop {
        let reported = ssm_ok(
            router,
            runtime,
            case,
            "DescribeInstanceInformation",
            &json!({ "Filters": [{ "Key": "InstanceIds", "Values": [instance_id] }] }),
        );
        let online = reported["InstanceInformationList"]
            .as_array()
            .is_some_and(|listed| {
                listed
                    .iter()
                    .any(|node| node["PingStatus"].as_str() == Some(ONLINE))
            });
        if online {
            break;
        }
        assert!(
            Instant::now() < until,
            "case {case:?}: expected {instance_id} to become a managed node reporting {ONLINE}"
        );
        std::thread::sleep(POLL_INTERVAL);
    }
}

/// Send `commands` to the guest of `instance_id` as one shell script and look again until the
/// invocation has reached a terminal status, answering the whole `GetCommandInvocation` report.
fn ran_in_guest(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    case: &str,
    instance_id: &str,
    commands: &[String],
) -> Value {
    let sent = ssm_ok(
        router,
        runtime,
        case,
        "SendCommand",
        &json!({
            "DocumentName": SHELL_DOCUMENT,
            "InstanceIds": [instance_id],
            "Parameters": { "commands": commands },
        }),
    );
    let command_id = sent["Command"]["CommandId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: SendCommand must mint a command id, got {sent}"))
        .to_string();
    let until = Instant::now() + DEADLINE;
    loop {
        let reported = ssm_ok(
            router,
            runtime,
            case,
            "GetCommandInvocation",
            &json!({ "CommandId": command_id, "InstanceId": instance_id }),
        );
        if reported["Status"]
            .as_str()
            .is_some_and(|status| TERMINAL_STATUSES.contains(&status))
        {
            return reported;
        }
        assert!(
            Instant::now() < until,
            "case {case:?}: expected the invocation of {command_id} to reach a terminal status, \
             last read {reported}"
        );
        std::thread::sleep(POLL_INTERVAL);
    }
}

/// What one fetch a machine's own program made came to: the status its transfer program exited
/// with and the document it got back.
#[derive(Debug)]
struct Fetch {
    status: i64,
    document: String,
}

/// Fetch `http://<host>:<served port>/<served path>` from inside the guest of `instance_id`, the
/// way a probe shipped to a machine does, and report what the machine's own client answered.
fn fetched_in_guest(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    case: &str,
    instance_id: &str,
    host: &str,
) -> Fetch {
    let script: Vec<String> = vec![
        "set +e".to_string(),
        format!("BODY=$(curl -s http://{host}:{SERVED_PORT}/{SERVED_PATH})"),
        "echo RC:$?".to_string(),
        "echo BODY:$BODY".to_string(),
    ];
    let report = ran_in_guest(router, runtime, case, instance_id, &script);
    assert_eq!(
        report["Status"].as_str(),
        Some(SUCCESS_STATUS),
        "case {case:?}: the probe script itself must run to success, got {report}"
    );
    let output = report["StandardOutputContent"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let status = output
        .lines()
        .find_map(|line| line.strip_prefix("RC:"))
        .and_then(|value| value.trim().parse::<i64>().ok())
        .unwrap_or_else(|| {
            panic!("case {case:?}: the probe must report the client's exit status, got {output:?}")
        });
    let document = output
        .lines()
        .find_map(|line| line.strip_prefix("BODY:"))
        .unwrap_or_default()
        .trim()
        .to_string();
    Fetch { status, document }
}

/// The `VpcPeeringConnectionStateReason$Code` Amazon EC2 reports for `connection` right now.
fn peering_state(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    case: &str,
    connection: &str,
) -> String {
    let described = ec2_ok(
        router,
        runtime,
        case,
        "DescribeVpcPeeringConnections",
        &[("VpcPeeringConnectionId.1", connection)],
    );
    elements(&described, "code").first().cloned().unwrap_or_default()
}

/// Look again until Amazon EC2 reports `connection` in `wanted`.
fn peering_reaches(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    case: &str,
    connection: &str,
    wanted: &str,
) {
    let until = Instant::now() + DEADLINE;
    loop {
        let code = peering_state(router, runtime, case, connection);
        if code == wanted {
            return;
        }
        assert!(
            Instant::now() < until,
            "case {case:?}: expected the peering {connection} to reach {wanted}, last read \
             {code:?}"
        );
        std::thread::sleep(POLL_INTERVAL);
    }
}

/// Write the peer route of `side` into its own route table: the route a client adds to send
/// private traffic to the peer VPC through the peering connection.
fn add_peer_route(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    case: &str,
    side: &Side,
    connection: &str,
) {
    ec2_ok(
        router,
        runtime,
        case,
        "CreateRoute",
        &[
            ("RouteTableId", &side.route_table),
            ("DestinationCidrBlock", side.peer_cidr),
            ("VpcPeeringConnectionId", connection),
        ],
    );
}

/// Take it off again, which is the one change each row of the table below makes.
fn delete_peer_route(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    case: &str,
    side: &Side,
) {
    ec2_ok(
        router,
        runtime,
        case,
        "DeleteRoute",
        &[
            ("RouteTableId", &side.route_table),
            ("DestinationCidrBlock", side.peer_cidr),
        ],
    );
}

/// RULE: a peer route on BOTH route tables is what carries traffic between two peered VPCs —
/// with both present each machine fetches the other's own document, and with either one missing
/// nothing comes back in EITHER direction while the peering connection stays `active`.
#[test]
fn a_peer_route_is_needed_on_both_sides_for_traffic_either_way() {
    std::thread::Builder::new()
        .name("dpeer-both-sides".to_string())
        .stack_size(BOOT_STACK_SIZE)
        .spawn(|| {
            let engine: Arc<InMemoryEngine> = Arc::new(InMemoryEngine::new());
            let mut router = build_router(engine);
            router.set_request_authentication(false);
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_time()
                .build()
                .expect("a current-thread runtime");
            let case = "peered machines";

            create_profile(&router, &runtime, "dpeer-node", "dpeer-node-role");
            let image = image_id(&router, &runtime);

            let (left_vpc, left_subnet, left_table, left_group) = network(
                &router,
                &runtime,
                "left",
                "10.61.0.0/16",
                "10.61.1.0/24",
                "10.62.0.0/16",
            );
            let (right_vpc, right_subnet, right_table, right_group) = network(
                &router,
                &runtime,
                "right",
                "10.62.0.0/16",
                "10.62.1.0/24",
                "10.61.0.0/16",
            );

            // The peering connection itself: a request the accepter's owner answers, which is
            // what joins the two networks.
            let created = ec2_ok(
                &router,
                &runtime,
                case,
                "CreateVpcPeeringConnection",
                &[("VpcId", &left_vpc), ("PeerVpcId", &right_vpc)],
            );
            let connection = element(&created, "vpcPeeringConnectionId");
            peering_reaches(
                &router,
                &runtime,
                case,
                &connection,
                PEERING_PENDING_ACCEPTANCE,
            );
            ec2_ok(
                &router,
                &runtime,
                case,
                "AcceptVpcPeeringConnection",
                &[("VpcPeeringConnectionId", &connection)],
            );
            peering_reaches(&router, &runtime, case, &connection, PEERING_ACTIVE);

            let left_nonce = "left-nonce-6101".to_string();
            let right_nonce = "right-nonce-6201".to_string();
            let left_instance = launch(
                &router,
                &runtime,
                Placement {
                    case: "left",
                    image: &image,
                    subnet: &left_subnet,
                    group: &left_group,
                    address: "10.61.1.10",
                    profile: "dpeer-node",
                    program: &user_data(&left_nonce),
                },
            );
            let right_instance = launch(
                &router,
                &runtime,
                Placement {
                    case: "right",
                    image: &image,
                    subnet: &right_subnet,
                    group: &right_group,
                    address: "10.62.1.10",
                    profile: "dpeer-node",
                    program: &user_data(&right_nonce),
                },
            );
            let left = Side {
                name: "left",
                route_table: left_table,
                peer_cidr: "10.62.0.0/16",
                instance: left_instance,
                address: "10.61.1.10",
                nonce: left_nonce,
            };
            let right = Side {
                name: "right",
                route_table: right_table,
                peer_cidr: "10.61.0.0/16",
                instance: right_instance,
                address: "10.62.1.10",
                nonce: right_nonce,
            };
            // Both machines come up on their own clock, so each is waited for after both were
            // launched rather than one after the other.
            when_managed(&router, &runtime, left.name, &left.instance);
            when_managed(&router, &runtime, right.name, &right.instance);

            // The barrier every leg below depends on: each machine's own program started its
            // server, which a fetch over its own loopback interface is what shows.
            for side in [&left, &right] {
                let own = fetched_in_guest(
                    &router,
                    &runtime,
                    side.name,
                    &side.instance,
                    "127.0.0.1",
                );
                assert_eq!(
                    own.status, FETCHED,
                    "case {:?}: the machine must answer its own listener, got {own:?}",
                    side.name
                );
                assert_eq!(
                    own.document, side.nonce,
                    "case {:?}: the machine must serve the document its own program wrote, got \
                     {own:?}",
                    side.name
                );
            }

            add_peer_route(&router, &runtime, case, &left, &connection);
            add_peer_route(&router, &runtime, case, &right, &connection);

            // The rows: which side's peer route is missing. Each row is observed in BOTH
            // directions, because the rule is about the PAIR of route tables.
            let rows: [(&str, Option<&Side>); 3] = [
                ("both peer routes present", None),
                ("only the accepter's peer route", Some(&left)),
                ("only the requester's peer route", Some(&right)),
            ];
            for (row, without) in rows {
                if let Some(side) = without {
                    delete_peer_route(&router, &runtime, row, side);
                }
                for (from, to) in [(&left, &right), (&right, &left)] {
                    let leg = format!("{row}: {} -> {}", from.name, to.name);
                    let fetch = fetched_in_guest(
                        &router,
                        &runtime,
                        &leg,
                        &from.instance,
                        to.address,
                    );
                    if without.is_none() {
                        assert_eq!(
                            fetch.status, FETCHED,
                            "case {leg:?}: expected the peer's document to be fetched, got \
                             {fetch:?}"
                        );
                        assert_eq!(
                            fetch.document, to.nonce,
                            "case {leg:?}: expected the peer's own document, got {fetch:?}"
                        );
                    } else {
                        assert_eq!(
                            fetch.status, TIMED_OUT,
                            "case {leg:?}: expected nothing to come back, got {fetch:?}"
                        );
                        assert_eq!(
                            fetch.document, "",
                            "case {leg:?}: expected no document at all, got {fetch:?}"
                        );
                    }
                }
                // Whatever the route tables hold, the peering connection itself is untouched.
                let code = peering_state(&router, &runtime, row, &connection);
                assert_eq!(
                    code, PEERING_ACTIVE,
                    "case {row:?}: the peering must stay {PEERING_ACTIVE}, got {code:?}"
                );
                if let Some(side) = without {
                    add_peer_route(&router, &runtime, row, side, &connection);
                }
            }

            // Restoring the last row's route brings traffic back both ways, which is what makes
            // the rows above a statement about the routes rather than about the machines.
            for (from, to) in [(&left, &right), (&right, &left)] {
                let leg = format!("restored: {} -> {}", from.name, to.name);
                let fetch =
                    fetched_in_guest(&router, &runtime, &leg, &from.instance, to.address);
                assert_eq!(
                    fetch.status, FETCHED,
                    "case {leg:?}: expected traffic to be carried again, got {fetch:?}"
                );
                assert_eq!(
                    fetch.document, to.nonce,
                    "case {leg:?}: expected the peer's own document, got {fetch:?}"
                );
            }
        })
        .expect("a sized thread")
        .join()
        .expect("the suite thread");
}
