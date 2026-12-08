// SPDX-License-Identifier: CC0-1.0

//! The elastic network interface an `awsvpc` task is allocated is ONE Amazon VPC resource on
//! the capacity the ACCOUNT registers too, not only on the infrastructure AWS manages.
//!
//! RULE: whichever capacity an `awsvpc` task runs on and whichever call placed it, the task
//! is "allocated an elastic network interface" (`RegisterTaskDefinition$networkMode`) that is
//! an Amazon VPC resource created in the subnet the launch named — so while the task RUNS its
//! `ElasticNetworkInterface` attachment is `ATTACHED` and the `networkInterfaceId` it reports
//! names an interface Amazon EC2's own `DescribeNetworkInterfaces` returns, whose
//! `PrivateIpAddress`, `SubnetId` and `MacAddress` are the attachment's `privateIPv4Address`,
//! `subnetId` and `macAddress`, in the VPC that subnet belongs to, `in-use` with its
//! `Attachment.Status` `attached`, in exactly the security groups the launch gave it (the
//! VPC's own default group for a launch that named none), holding one of the subnet's
//! addresses; and once the task has STOPPED that interface is gone from Amazon EC2 and its
//! address is back in its subnet.
//!
//! The capacity the account registers is where that rule has a SECOND party: the attach of
//! such a task's interface is completed by the container agent on the host
//! (`SubmitAttachmentStateChanges` is "sent to acknowledge that an attachment changed states",
//! and `ATTACHED` is the one status such a report names), so this suite spans both an agent
//! that reports the attach and a host whose agent never does — and in both the interface the
//! ECS view ends up naming is the interface the EC2 view holds.
//!
//! This suite lives beside the router because the rule spans two services: Amazon ECS places
//! the task, holds the container instance the agent registered and reports the attachment,
//! while Amazon EC2 owns the VPC, the subnet, its address pool and the interface itself. Both
//! are mounted on ONE shared engine here, exactly as the production router mounts them, and
//! every id asserted on is one of the two services minted.
//!
//! The rows differ along what the rule generalises over: the call that placed the task
//! (`StartTask` naming the host, `RunTask` with the `EC2` launch type letting Amazon ECS pick
//! it), whether the host's container agent reports the attach, how many security groups the
//! launch names (one, two, none at all), how many tasks one launch places (one, two) and the
//! size and zone of the subnet the interface is created in (a `/24` and a `/28`, in two
//! zones). Every launch's subnet reaches the registry the image is held in through the
//! network's public NAT gateway, so the capacity under test is what varies rather than whether
//! the task's containers can be fetched at all.
//!
//! Sources: `smithy_query(query="doc", shape="Attachment", member="details")` and
//! `member="status"`, and `smithy_query(query="operation",
//! operation="SubmitAttachmentStateChanges,RegisterContainerInstance,StartTask")` on the ecs
//! model; `smithy_query(query="shape", shape="NetworkInterface")` on the ec2 model for the
//! members joined below.
//!
//! Every wait here is a wait for the CONDITION a client polls for, never for a span of the
//! clock, and nothing reaches into either service's state: every value asserted is a wire
//! answer.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The ONE percent-encoder and element readers this test crate keeps for query suites
// (`all/query_wire.rs`: "Nothing new should write another one — call this module").
use crate::query_wire::{block_contains, block_of, element, elements, form_encode, opt_element};

/// The Region every request below is signed for.
const REGION: &str = "us-west-2";

/// The account id every emulator ARN carries, which an instance identity document has to name
/// for the registration it vouches for to be this caller's.
const ACCOUNT: &str = "000000000000";

/// The EC2 API version a client sends in an ec2Query body.
const EC2_API_VERSION: &str = "2016-11-15";

/// The `X-Amz-Target` prefix of Amazon ECS's `awsJson1_1` operations.
const TARGET_PREFIX: &str = "AmazonEC2ContainerServiceV20141113";

/// The cluster the registered host joins and every launch below runs in, and the `awsvpc`
/// family those launches place.
const CLUSTER: &str = "awsvpcenionhost";
const FAMILY: &str = "awsvpcenionhostfamily";

/// The container the family declares and the image it starts from, held in a PUBLIC registry
/// the network below has a path to.
const CONTAINER: &str = "web";
const IMAGE: &str = "public.ecr.aws/nginx/nginx:latest";

/// A program that stays up, so a task that is RUNNING is still running when its interface is
/// joined to the Amazon EC2 view.
const STAYS_UP: [&str; 3] = ["sh", "-c", "while true; do sleep 1; done"];

/// The instance the agent registers reports itself as, and the id it was launched under.
const INSTANCE_TYPE: &str = "t3.micro";
const INSTANCE_ID: &str = "i-0e1c5a7b9d3f6a2b4";

/// The container-agent capabilities a host that runs `awsvpc` tasks publishes, which is what
/// `TaskDefinition$requiresAttributes` of such a revision asks of it.
const TASK_ENI_ATTRIBUTE: &str = "ecs.capability.task-eni";
const DOCKER_REMOTE_API_ATTRIBUTE: &str = "com.amazonaws.ecs.capability.docker-remote-api.1.18";

/// `Attachment$type` of the interface an `awsvpc` task is allocated, from that member's own
/// doc ("such as `ElasticNetworkInterface`, `Service Connect`, and
/// `AmazonElasticBlockStorage`").
const ELASTIC_NETWORK_INTERFACE: &str = "ElasticNetworkInterface";

/// The `Attachment$status` of an attachment whose resource is in place, and the one status an
/// agent's report names. Spelled out here rather than imported, so a wrong constant in the
/// implementation cannot make a row pass.
const ATTACHMENT_ATTACHED: &str = "ATTACHED";

/// The `Task$lastStatus` values the rows wait for.
const RUNNING: &str = "RUNNING";
const STOPPED: &str = "STOPPED";

/// The `ContainerInstance$status` a host that has registered reports.
const ACTIVE: &str = "ACTIVE";

/// `NetworkInterface$Status` of an interface something holds, and `Attachment$Status` of the
/// attachment that holds it, as the Amazon EC2 model spells them.
const INTERFACE_STATUS_IN_USE: &str = "in-use";
const EC2_ATTACHMENT_ATTACHED: &str = "attached";

/// `NetworkInterface$InterfaceType` of an ordinary elastic network interface, as opposed to
/// the `efa`, `trunk` and `branch` kinds the same member reports.
const INTERFACE_TYPE: &str = "interface";

/// The code a `DescribeNetworkInterfaces` for an id the account holds no interface for
/// answers.
const INTERFACE_NOT_FOUND: &str = "InvalidNetworkInterfaceID.NotFound";

/// The destination of a default route.
const INTERNET_DESTINATION: &str = "0.0.0.0/0";

/// How long one wait keeps looking for the condition it waits on, and how long it leaves
/// between looks. Generous on purpose: the attach of a task on registered capacity waits for
/// the agent that completes it, so what is waited for is the CONDITION and the deadline is
/// only there so a convergence that never happens fails the case instead of hanging it.
/// Nothing here asserts on elapsed time.
const DEADLINE: Duration = Duration::from_secs(90);
const LOOK_AGAIN_AFTER: Duration = Duration::from_millis(100);

/// One emulator carrying Amazon EC2 and Amazon ECS over ONE shared engine, as the production
/// router mounts them.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_ecs_amazonec2containerservicev20141113::EmulatedService::new(engine),
    );
    router
}

/// A SigV4 `Authorization` header whose credential scope names `signing_name`, which is what
/// routes the request here; the signature is never checked.
fn authorization(signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}\
         /aws4_request, SignedHeaders=host, Signature=0000"
    )
}

/// One ec2Query action, as its HTTP status and its XML body.
async fn ec2_call(
    router: &MultiServiceRouter,
    action: &str,
    params: &[(&str, &str)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version={EC2_API_VERSION}");
    for (name, value) in params {
        body.push('&');
        body.push_str(&form_encode(name));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("ec2.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization("ec2"))
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}

/// One ec2Query action that must be served, as its XML body.
async fn ec2(router: &MultiServiceRouter, action: &str, params: &[(&str, &str)]) -> String {
    let (status, body) = ec2_call(router, action, params).await;
    assert_eq!(
        status, 200,
        "EC2 {action} must answer 200, got {status} with {body}"
    );
    body
}

/// One Amazon ECS call over its `awsJson1_1` wire, as its HTTP status and parsed body.
async fn ecs(router: &MultiServiceRouter, operation: &str, body: Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("ecs.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("{TARGET_PREFIX}.{operation}"))
        .header("authorization", authorization("ecs"))
        .body(Bytes::from(
            serde_json::to_vec(&body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let parsed = if payload.is_empty() {
        json!({})
    } else {
        serde_json::from_slice(&payload)
            .unwrap_or_else(|_| json!({ "__unparsed": String::from_utf8_lossy(&payload) }))
    };
    (status, parsed)
}

/// One Amazon ECS call that must be served, as its body.
async fn ecs_ok(router: &MultiServiceRouter, operation: &str, body: Value, case: &str) -> Value {
    let (status, parsed) = ecs(router, operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected ECS {operation} to answer 200, got {status} with {parsed}"
    );
    parsed
}

/// One subnet of the network, with the block it was created with: the block the interface's
/// address has to come out of.
struct Subnet {
    id: String,
    cidr_block: String,
}

/// The network every launch below places into, as Amazon EC2 holds it.
struct Network {
    vpc: String,
    /// The subnets the rows place their tasks into.
    subnets: Vec<Subnet>,
    groups: Vec<String>,
    /// The VPC's own default security group: the group a launch that names none runs under.
    default_group: String,
}

/// The blocks and zones the task subnets are carved out of — two sizes in two zones — and the
/// public subnet the NAT gateway itself sits in, which no task is placed into so that no row's
/// address bookkeeping is a question about the gateway's address too.
const TASK_SUBNET_BLOCKS: [(&str, &str); 2] = [("10.91.1.0/24", "us-west-2a"), ("10.91.2.0/28", "us-west-2b")];
const NAT_SUBNET_BLOCK: (&str, &str) = ("10.91.9.0/24", "us-west-2a");

/// Build the network through Amazon EC2's OWN operations: a VPC with an internet gateway and a
/// default route to it, a public NAT gateway in a subnet of its own, the task subnets with a
/// route table of their own carrying their default route to that gateway, and two security
/// groups of that VPC.
///
/// The NAT gateway is the PATH the tasks' images are fetched over ("with a public NAT gateway,
/// internet-bound traffic from a private subnet can be routed to the NAT gateway" —
/// `CreateNatGateway`), which is what lets every row place a task with no public address and
/// still have its containers come up.
async fn ec2_network(router: &MultiServiceRouter) -> Network {
    let vpc = element(
        &ec2(router, "CreateVpc", &[("CidrBlock", "10.91.0.0/16")]).await,
        "vpcId",
    );
    let internet_gateway = element(
        &ec2(router, "CreateInternetGateway", &[]).await,
        "internetGatewayId",
    );
    ec2(
        router,
        "AttachInternetGateway",
        &[
            ("InternetGatewayId", internet_gateway.as_str()),
            ("VpcId", vpc.as_str()),
        ],
    )
    .await;
    let main_table = element(
        &ec2(
            router,
            "DescribeRouteTables",
            &[("Filter.1.Name", "vpc-id"), ("Filter.1.Value.1", vpc.as_str())],
        )
        .await,
        "routeTableId",
    );
    ec2(
        router,
        "CreateRoute",
        &[
            ("RouteTableId", main_table.as_str()),
            ("DestinationCidrBlock", INTERNET_DESTINATION),
            ("GatewayId", internet_gateway.as_str()),
        ],
    )
    .await;
    let nat_subnet = element(
        &ec2(
            router,
            "CreateSubnet",
            &[
                ("VpcId", vpc.as_str()),
                ("CidrBlock", NAT_SUBNET_BLOCK.0),
                ("AvailabilityZone", NAT_SUBNET_BLOCK.1),
            ],
        )
        .await,
        "subnetId",
    );
    let allocation = element(
        &ec2(router, "AllocateAddress", &[]).await,
        "allocationId",
    );
    let nat_gateway = element(
        &ec2(
            router,
            "CreateNatGateway",
            &[
                ("SubnetId", nat_subnet.as_str()),
                ("AllocationId", allocation.as_str()),
            ],
        )
        .await,
        "natGatewayId",
    );
    let private_table = element(
        &ec2(router, "CreateRouteTable", &[("VpcId", vpc.as_str())]).await,
        "routeTableId",
    );
    ec2(
        router,
        "CreateRoute",
        &[
            ("RouteTableId", private_table.as_str()),
            ("DestinationCidrBlock", INTERNET_DESTINATION),
            ("NatGatewayId", nat_gateway.as_str()),
        ],
    )
    .await;
    let mut subnets = Vec::new();
    for (cidr_block, zone) in TASK_SUBNET_BLOCKS {
        let id = element(
            &ec2(
                router,
                "CreateSubnet",
                &[
                    ("VpcId", vpc.as_str()),
                    ("CidrBlock", cidr_block),
                    ("AvailabilityZone", zone),
                ],
            )
            .await,
            "subnetId",
        );
        ec2(
            router,
            "AssociateRouteTable",
            &[
                ("RouteTableId", private_table.as_str()),
                ("SubnetId", id.as_str()),
            ],
        )
        .await;
        subnets.push(Subnet {
            id,
            cidr_block: cidr_block.to_string(),
        });
    }
    let mut groups = Vec::new();
    for name in ["awsvpc-host-one", "awsvpc-host-two"] {
        groups.push(element(
            &ec2(
                router,
                "CreateSecurityGroup",
                &[
                    ("VpcId", vpc.as_str()),
                    ("GroupName", name),
                    ("GroupDescription", "the tasks of a launch onto registered capacity"),
                ],
            )
            .await,
            "groupId",
        ));
    }
    let default_group = element(
        &ec2(
            router,
            "DescribeSecurityGroups",
            &[
                ("Filter.1.Name", "vpc-id"),
                ("Filter.1.Value.1", vpc.as_str()),
                ("Filter.2.Name", "group-name"),
                ("Filter.2.Value.1", "default"),
            ],
        )
        .await,
        "groupId",
    );
    Network {
        vpc,
        subnets,
        groups,
        default_group,
    }
}

/// An EC2 instance identity document, as the container agent reads it from the instance
/// metadata service of the machine it runs on.
fn identity_document() -> String {
    json!({
        "accountId": ACCOUNT,
        "instanceId": INSTANCE_ID,
        "region": REGION,
        "instanceType": INSTANCE_TYPE,
        "availabilityZone": format!("{REGION}a"),
    })
    .to_string()
}

/// The ARN of an attachment of this account, the form an agent reports one under.
fn attachment_arn(id: &str) -> String {
    format!("arn:aws:ecs:{REGION}:{ACCOUNT}:attachment/{id}")
}

/// Create the cluster, register the host's container agent into it the way the agent itself
/// does, and register the one `awsvpc` revision every launch below places. Answers the
/// container instance's ARN.
async fn seed_ecs(router: &MultiServiceRouter) -> String {
    ecs_ok(
        router,
        "CreateCluster",
        json!({ "clusterName": CLUSTER }),
        "setup",
    )
    .await;
    let registered = ecs_ok(
        router,
        "RegisterContainerInstance",
        json!({
            "cluster": CLUSTER,
            "instanceIdentityDocument": identity_document(),
            // A registration presents the document's signature beside it; nothing here signs
            // anything, so this is base64 text of a signature's shape.
            "instanceIdentityDocumentSignature": "ZXhhbXBsZQ".repeat(35),
            // The capabilities a host that runs `awsvpc` tasks publishes.
            "attributes": [
                { "name": TASK_ENI_ATTRIBUTE },
                { "name": DOCKER_REMOTE_API_ATTRIBUTE },
            ],
        }),
        "setup",
    )
    .await;
    let host = registered["containerInstance"]["containerInstanceArn"]
        .as_str()
        .unwrap_or_else(|| panic!("expected a registered container instance, got {registered}"))
        .to_string();
    assert_eq!(
        registered["containerInstance"]["status"].as_str(),
        Some(ACTIVE),
        "expected the registered host to be {ACTIVE}, got {registered}"
    );
    ecs_ok(
        router,
        "RegisterTaskDefinition",
        json!({
            "family": FAMILY,
            "networkMode": "awsvpc",
            "requiresCompatibilities": ["EC2"],
            "containerDefinitions": [{
                "name": CONTAINER,
                "image": IMAGE,
                "cpu": 64,
                "memory": 128,
                "essential": true,
                "command": STAYS_UP,
            }],
        }),
        "setup",
    )
    .await;
    host
}

/// Which call placed the task of one row onto the cluster's registered capacity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Placement {
    /// `StartTask`, which names the container instance to place on.
    StartTask,
    /// `RunTask` with the `EC2` launch type, which "runs your tasks on Amazon EC2 instances
    /// registered to your cluster" and lets Amazon ECS pick which one.
    RunTaskOnEc2,
}

/// One row of the table: the launch's own shape.
struct Row {
    case: &'static str,
    placement: Placement,
    /// Which of the network's task subnets the launch places into.
    subnet: usize,
    /// How many of the network's security groups the launch names, or `None` when it leaves
    /// the member out entirely.
    security_groups: Option<usize>,
    /// Whether the host's container agent reports the attach it completed.
    agent_reports_attach: bool,
    /// How many tasks this one launch places.
    tasks: i64,
}

/// The rows: they differ along the call that placed the task, whether the agent on the host
/// reports the attach, the number of security groups the launch names, how many tasks one
/// launch places, and the subnet (size and zone) the interface is created in.
const ROWS: [Row; 3] = [
    Row {
        case: "StartTask onto the named host, the agent reporting the attach, one security group",
        placement: Placement::StartTask,
        subnet: 0,
        security_groups: Some(1),
        agent_reports_attach: true,
        tasks: 1,
    },
    // No container agent runs on a host of this emulator, so a row whose agent never reports
    // the attach is a host whose report Amazon ECS waits out and then stands in for — which is
    // why such a task still comes up. What the row is about is the interface the two views end
    // up naming, not who completed the attach.
    Row {
        case: "StartTask onto the named host with no agent report, in a /28 of another zone, \
               two security groups",
        placement: Placement::StartTask,
        subnet: 1,
        security_groups: Some(2),
        agent_reports_attach: false,
        tasks: 1,
    },
    Row {
        case: "RunTask with the EC2 launch type placing two tasks and naming no security group",
        placement: Placement::RunTaskOnEc2,
        subnet: 0,
        security_groups: None,
        agent_reports_attach: false,
        tasks: 2,
    },
];

impl Row {
    /// The security groups the interface must sit in: the ones the launch named, and the VPC's
    /// own default group for a launch that named none.
    fn expected_groups(&self, network: &Network) -> Vec<String> {
        match self.security_groups {
            Some(count) => network.groups[..count].to_vec(),
            None => vec![network.default_group.clone()],
        }
    }

    /// The `networkConfiguration` this launch carries, with only the members it names.
    fn network_configuration(&self, network: &Network) -> Value {
        let mut awsvpc = json!({ "subnets": [network.subnets[self.subnet].id.clone()] });
        if self.security_groups.is_some() {
            awsvpc["securityGroups"] = json!(self.expected_groups(network));
        }
        json!({ "awsvpcConfiguration": awsvpc })
    }

    /// The request this row places its tasks with, and the operation it places them through.
    fn placement_request(&self, network: &Network, host: &str, index: usize) -> (&'static str, Value) {
        match self.placement {
            Placement::StartTask => (
                "StartTask",
                json!({
                    "cluster": CLUSTER,
                    "taskDefinition": FAMILY,
                    "containerInstances": vec![host.to_string(); self.tasks as usize],
                    "networkConfiguration": self.network_configuration(network),
                    "startedBy": format!("host-eni-row-{index}"),
                }),
            ),
            Placement::RunTaskOnEc2 => (
                "RunTask",
                json!({
                    "cluster": CLUSTER,
                    "taskDefinition": FAMILY,
                    "count": self.tasks,
                    "launchType": "EC2",
                    "networkConfiguration": self.network_configuration(network),
                    "startedBy": format!("host-eni-row-{index}"),
                }),
            ),
        }
    }
}

/// The `availableIpAddressCount` Amazon EC2 reports for one subnet.
async fn available_addresses(router: &MultiServiceRouter, subnet: &str) -> i64 {
    let body = ec2(router, "DescribeSubnets", &[("SubnetId.1", subnet)]).await;
    let reported = element(&body, "availableIpAddressCount");
    reported.parse().unwrap_or_else(|_| {
        panic!("expected an integer availableIpAddressCount for {subnet}, got {reported:?}")
    })
}

/// The task's `ElasticNetworkInterface` attachment, as the view reports it.
fn interface_attachment(task: &Value) -> Option<&Value> {
    task["attachments"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|attachment| attachment["type"].as_str() == Some(ELASTIC_NETWORK_INTERFACE))
}

/// One `Attachment$details` entry of that attachment, by name.
fn detail(task: &Value, name: &str) -> Option<String> {
    interface_attachment(task)
        .into_iter()
        .flat_map(|attachment| attachment["details"].as_array().into_iter().flatten())
        .find(|entry| entry["name"].as_str() == Some(name))
        .and_then(|entry| entry["value"].as_str())
        .map(str::to_string)
}

/// The `ElasticNetworkInterface` attachment's own `status`.
fn attachment_status(task: &Value) -> Option<String> {
    interface_attachment(task)
        .and_then(|attachment| attachment["status"].as_str())
        .map(str::to_string)
}

/// `DescribeTasks` for the tasks `arns`, as the task views it reports.
async fn describe_tasks(router: &MultiServiceRouter, arns: &[String], case: &str) -> Vec<Value> {
    let described = ecs_ok(
        router,
        "DescribeTasks",
        json!({ "cluster": CLUSTER, "tasks": arns }),
        case,
    )
    .await;
    described["tasks"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// Look again at `DescribeTasks` until every task satisfies `holds`, and answer the views it
/// reported then. The CONDITION is polled for; nothing waits out a fixed span.
async fn poll_tasks_until(
    router: &MultiServiceRouter,
    arns: &[String],
    case: &str,
    description: &str,
    holds: impl Fn(&Value) -> bool,
) -> Vec<Value> {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let tasks = describe_tasks(router, arns, case).await;
        if tasks.len() == arns.len() && tasks.iter().all(&holds) {
            return tasks;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: {description} never came about for {} task(s); the last \
             DescribeTasks reported {tasks:?}",
            arns.len()
        );
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
}

/// One network interface as Amazon EC2 describes it, reduced to the members this rule joins.
#[derive(Debug)]
struct Interface {
    private_ip_address: String,
    subnet_id: String,
    mac_address: String,
    vpc_id: String,
    status: String,
    attachment_status: String,
    groups: Vec<String>,
    interface_type: String,
}

/// `DescribeNetworkInterfaces` for ONE id: the interface it reports, or `None` when EC2 holds
/// no such interface (which it says with [`INTERFACE_NOT_FOUND`] rather than an empty 200).
///
/// Read one interface at a time on purpose: an ec2Query answer nests `<item>` lists inside
/// each interface (its groups, its addresses), so a reader over the whole answer would tear
/// one interface into several. The interface's OWN `status` and `privateIpAddress` are read
/// past the attachment block, which carries members of those names too.
async fn describe_interface(
    router: &MultiServiceRouter,
    network_interface_id: &str,
    case: &str,
) -> Option<Interface> {
    let (status, body) = ec2_call(
        router,
        "DescribeNetworkInterfaces",
        &[("NetworkInterfaceId.1", network_interface_id)],
    )
    .await;
    if status != 200 {
        assert_eq!(
            (status, element(&body, "Code").as_str()),
            (400, INTERFACE_NOT_FOUND),
            "case {case:?}: an id EC2 holds no interface for is refused {INTERFACE_NOT_FOUND}, \
             got {status} with {body}"
        );
        return None;
    }
    let item = block_of(&body, "networkInterfaceSet").unwrap_or_else(|| {
        panic!("case {case:?}: no <networkInterfaceSet> in the describe answer {body}")
    });
    let attachment = block_of(item, "attachment").unwrap_or_else(|| {
        panic!("case {case:?}: the interface {network_interface_id} reports no attachment in {item}")
    });
    // Everything past the attachment block is the interface's own, which is where its `status`
    // and `privateIpAddress` are read from.
    let own = item
        .split_once("</attachment>")
        .map(|(_, rest)| rest)
        .unwrap_or(item);
    Some(Interface {
        private_ip_address: opt_element(own, "privateIpAddress").unwrap_or_default(),
        subnet_id: opt_element(own, "subnetId").unwrap_or_default(),
        mac_address: opt_element(own, "macAddress").unwrap_or_default(),
        vpc_id: opt_element(own, "vpcId").unwrap_or_default(),
        status: opt_element(own, "status").unwrap_or_default(),
        attachment_status: opt_element(attachment, "status").unwrap_or_default(),
        groups: elements(own, "groupId"),
        interface_type: opt_element(own, "interfaceType").unwrap_or_default(),
    })
}

#[tokio::test]
async fn an_awsvpc_task_on_registered_capacity_holds_the_interface_ec2_reports() {
    let router = emulator();
    let network = ec2_network(&router).await;
    let host = seed_ecs(&router).await;

    // What each task subnet had free before anything ran in it: the count every assertion
    // below is relative to, so no row depends on how many addresses a block holds.
    let mut free_before: Vec<i64> = Vec::new();
    for subnet in &network.subnets {
        free_before.push(available_addresses(&router, &subnet.id).await);
    }

    // Every row's launch is made first, so the interfaces are created and attached
    // concurrently rather than one row's wait after another's.
    let mut launched: Vec<Vec<String>> = Vec::new();
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let (operation, request) = row.placement_request(&network, &host, index);
        let placed = ecs_ok(&router, operation, request, case).await;
        let failures = placed["failures"].as_array().cloned().unwrap_or_default();
        assert!(
            failures.is_empty(),
            "case {case:?}: expected {operation} to place every task, got failures {failures:?}"
        );
        let tasks = placed["tasks"].as_array().cloned().unwrap_or_default();
        assert_eq!(
            i64::try_from(tasks.len()).unwrap_or_default(),
            row.tasks,
            "case {case:?}: expected {} task(s) to be placed, got {placed}",
            row.tasks
        );
        // Each task was placed on the cluster's registered capacity, which is what makes the
        // attach of its interface the AGENT's to complete.
        for task in &tasks {
            assert_eq!(
                task["containerInstanceArn"].as_str(),
                Some(host.as_str()),
                "case {case:?}: expected the task to be placed on the registered host, got {task}"
            );
        }
        // The agent on the host completes the attach and reports it, for the rows whose agent
        // does: the one state change `SubmitAttachmentStateChanges` sends.
        if row.agent_reports_attach {
            for task in &tasks {
                let attachment = interface_attachment(task).cloned().unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: expected the placement to report the task's elastic \
                         network interface attachment, got {task}"
                    )
                });
                let id = attachment["id"].as_str().unwrap_or_default();
                assert!(
                    !id.is_empty(),
                    "case {case:?}: expected the attachment to carry its id, got {attachment}"
                );
                let acknowledged = ecs_ok(
                    &router,
                    "SubmitAttachmentStateChanges",
                    json!({
                        "cluster": CLUSTER,
                        "attachments": [{
                            "attachmentArn": attachment_arn(id),
                            "status": ATTACHMENT_ATTACHED,
                        }],
                    }),
                    case,
                )
                .await;
                assert!(
                    acknowledged["acknowledgment"].as_str().is_some(),
                    "case {case:?}: expected the agent's report to be acknowledged, got \
                     {acknowledged}"
                );
            }
        }
        launched.push(
            tasks
                .iter()
                .filter_map(|task| task["taskArn"].as_str())
                .map(str::to_string)
                .collect(),
        );
    }

    // Then every task is waited for until it RUNS with its interface attached, and the EC2
    // view of that interface is joined to what the attachment reported.
    let mut interfaces_of_row: Vec<Vec<String>> = Vec::new();
    let mut every_address: Vec<String> = Vec::new();
    let mut every_interface: Vec<String> = Vec::new();
    for (row, arns) in ROWS.iter().zip(&launched) {
        let case = row.case;
        let subnet = &network.subnets[row.subnet];
        let tasks = poll_tasks_until(
            &router,
            arns,
            case,
            "every task running with its interface attached",
            |task| {
                task["lastStatus"].as_str() == Some(RUNNING)
                    && attachment_status(task).as_deref() == Some(ATTACHMENT_ATTACHED)
                    && detail(task, "networkInterfaceId").is_some()
            },
        )
        .await;

        let mut row_interfaces = Vec::new();
        for task in &tasks {
            let reported_id = detail(task, "networkInterfaceId").unwrap_or_default();
            let reported_subnet = detail(task, "subnetId").unwrap_or_default();
            let reported_mac = detail(task, "macAddress").unwrap_or_default();
            let reported_address = detail(task, "privateIPv4Address").unwrap_or_default();
            // Each of the four details is REPORTED, so the join below compares values rather
            // than one absent member against another.
            for (name, value) in [
                ("networkInterfaceId", reported_id.as_str()),
                ("subnetId", reported_subnet.as_str()),
                ("macAddress", reported_mac.as_str()),
                ("privateIPv4Address", reported_address.as_str()),
            ] {
                assert!(
                    !value.is_empty(),
                    "case {case:?}: expected the attachment to report {name}, got {task}"
                );
            }
            // A MAC address is six colon-separated hexadecimal pairs.
            let mac_pairs: Vec<&str> = reported_mac.split(':').collect();
            assert!(
                mac_pairs.len() == 6
                    && mac_pairs
                        .iter()
                        .all(|pair| pair.len() == 2
                            && pair.chars().all(|digit| digit.is_ascii_hexdigit())),
                "case {case:?}: expected a MAC address of six hexadecimal pairs, got \
                 {reported_mac:?}"
            );
            assert_eq!(
                reported_subnet, subnet.id,
                "case {case:?}: the attachment reports the subnet the launch named, got \
                 {reported_subnet:?}"
            );

            // The join: the id in the attachment is an interface EC2 returns.
            let held = describe_interface(&router, &reported_id, case)
                .await
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: ECS reports networkInterfaceId {reported_id:?} for the \
                         {RUNNING} task, but EC2 has no such interface"
                    )
                });
            assert_eq!(
                (
                    held.private_ip_address.as_str(),
                    held.subnet_id.as_str(),
                    held.mac_address.as_str(),
                ),
                (
                    reported_address.as_str(),
                    reported_subnet.as_str(),
                    reported_mac.as_str(),
                ),
                "case {case:?}: EC2's view of {reported_id} must agree with the attachment's \
                 three interface details, got {held:?}"
            );
            assert_eq!(
                held.vpc_id, network.vpc,
                "case {case:?}: the interface sits in the VPC the subnet belongs to, got {held:?}"
            );
            assert_eq!(
                (held.status.as_str(), held.attachment_status.as_str()),
                (INTERFACE_STATUS_IN_USE, EC2_ATTACHMENT_ATTACHED),
                "case {case:?}: an interface a running task holds is in use and attached, got \
                 {held:?}"
            );
            assert_eq!(
                held.groups,
                row.expected_groups(&network),
                "case {case:?}: expected the groups {:?} the launch runs under, got {held:?}",
                row.expected_groups(&network)
            );
            // `NetworkInterface$InterfaceType` of a task's interface is the ordinary kind, as
            // opposed to the `efa`, `trunk` and `branch` kinds the same member reports.
            // Whether an interface of a task on the account's OWN capacity is additionally
            // reported as one "being managed by Amazon Web Services"
            // (`NetworkInterface$RequesterManaged`) is not part of this rule, so nothing here
            // pins it.
            assert_eq!(
                held.interface_type, INTERFACE_TYPE,
                "case {case:?}: the interface is of the ordinary kind, got {held:?}"
            );
            assert!(
                block_contains(&subnet.cidr_block, &held.private_ip_address),
                "case {case:?}: expected an address out of the subnet's block {}, got {held:?}",
                subnet.cidr_block
            );
            every_address.push(held.private_ip_address.clone());
            every_interface.push(reported_id.clone());
            row_interfaces.push(reported_id);
        }
        interfaces_of_row.push(row_interfaces);
    }

    // No two tasks on the host were handed one interface or one address: each is its own
    // resource.
    let distinct_interfaces: BTreeSet<&String> = every_interface.iter().collect();
    assert_eq!(
        distinct_interfaces.len(),
        every_interface.len(),
        "case \"every task on the host\": each task holds its own interface, got \
         {every_interface:?}"
    );
    let distinct_addresses: BTreeSet<&String> = every_address.iter().collect();
    assert_eq!(
        distinct_addresses.len(),
        every_address.len(),
        "case \"every task on the host\": each interface holds its own address, got \
         {every_address:?}"
    );

    // The addresses those interfaces hold came OUT of their subnets: one per running task.
    let mut running_in_subnet: BTreeMap<usize, i64> = BTreeMap::new();
    for row in &ROWS {
        *running_in_subnet.entry(row.subnet).or_default() += row.tasks;
    }
    for (index, subnet) in network.subnets.iter().enumerate() {
        let running = running_in_subnet.get(&index).copied().unwrap_or(0);
        let expected = free_before[index] - running;
        let free_now = available_addresses(&router, &subnet.id).await;
        assert_eq!(
            free_now, expected,
            "case \"the subnet {} holding {running} task(s)\": expected {expected} addresses \
             free while they run, got {free_now}",
            subnet.id
        );
    }

    // Then the tasks are stopped, and the interfaces created for them go with them: the ids
    // stop resolving in EC2 and the addresses are back in their subnets.
    for (row, arns) in ROWS.iter().zip(&launched) {
        for arn in arns {
            ecs_ok(
                &router,
                "StopTask",
                json!({ "cluster": CLUSTER, "task": arn, "reason": "the suite is done" }),
                row.case,
            )
            .await;
        }
    }
    for (row, arns) in ROWS.iter().zip(&launched) {
        poll_tasks_until(&router, arns, row.case, "every task stopped", |task| {
            task["lastStatus"].as_str() == Some(STOPPED)
        })
        .await;
    }
    let deadline = Instant::now() + DEADLINE;
    loop {
        let mut still_held = Vec::new();
        for id in &every_interface {
            if describe_interface(&router, id, "the stopped tasks")
                .await
                .is_some()
            {
                still_held.push(id.clone());
            }
        }
        if still_held.is_empty() {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case \"the stopped tasks\": expected every task interface to be deleted, EC2 still \
             holds {still_held:?}"
        );
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
        // The ECS clock is what tears the interfaces down, so it is driven while waiting.
        for arns in &launched {
            describe_tasks(&router, arns, "the stopped tasks").await;
        }
    }
    for (index, subnet) in network.subnets.iter().enumerate() {
        let free_now = available_addresses(&router, &subnet.id).await;
        assert_eq!(
            free_now, free_before[index],
            "case \"the stopped tasks\": expected {} to have its addresses back, got {free_now} \
             against {} before the tasks ran",
            subnet.id, free_before[index]
        );
    }
    // And the host they ran on is still the cluster's capacity: releasing the interfaces took
    // nothing else down with them.
    let described = ecs_ok(
        &router,
        "DescribeContainerInstances",
        json!({ "cluster": CLUSTER, "containerInstances": [host.clone()] }),
        "the stopped tasks",
    )
    .await;
    assert_eq!(
        described["containerInstances"][0]["status"].as_str(),
        Some(ACTIVE),
        "case \"the stopped tasks\": expected the host to stay {ACTIVE}, got {described}"
    );
    // Each row's launch held exactly one interface per task it placed, which is what the
    // address bookkeeping above was counted against.
    for (row, interfaces) in ROWS.iter().zip(&interfaces_of_row) {
        assert_eq!(
            i64::try_from(interfaces.len()).unwrap_or_default(),
            row.tasks,
            "case {:?}: expected one interface per placed task, got {interfaces:?}",
            row.case
        );
    }
}
