// SPDX-License-Identifier: CC0-1.0

//! What an Application Load Balancer in front of an Amazon ECS service answers when the task's
//! container decides the directory its server serves by CHANGING into it.
//!
//! RULE: a shell program a container's `command` carries may change where it is working —
//! POSIX words `cd` as "change the working directory" — and the change holds for the REST of the
//! program, so a server it then starts with no directory of its own serves the directory it
//! changed to. `LoadBalancer$targetGroupArn` names the target group "associated with a service or
//! task set" and `LoadBalancer$DNSName` is "the public DNS name of the load balancer", so the
//! address the control plane published answers with the document that server holds — the very
//! bytes the program wrote there, and nothing generated in their place.
//!
//! Why it lives here: four crates have to agree for it to hold. Amazon EC2 owns the network the
//! task is placed in and the address its interface holds, Amazon ECS owns the service, the task
//! and the program its container runs, Elastic Load Balancing v2 holds the listener, the target
//! group and the forward between them, and IAM holds the role the launch is made as. A program
//! whose `cd` is not performed ends its `&&` chain there: no server is started, the registered
//! target answers nothing, and the published address serves no document at all — which is what a
//! client of such a service observes.
//!
//! The rows differ along what the rule generalises over: HOW the served directory is decided (a
//! `cd` to an absolute path, a `cd` walked relative to the directory the container declares, and
//! the invocation naming the directory itself — which must give the same answer), the directory
//! and the PORT the server listens on, the network the task is placed in (one the caller built
//! and the account's own default network), and a program whose `cd` names a path the container
//! holds a FILE at, which serves nothing — the row that fails if the chain is not stopped.
//!
//! The semantics of the utility itself — the operand forms, the variables it publishes and the
//! sentences it writes — are pinned in the crate that owns the session that performs it
//! (`services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/tests/all/container_changed_directory.rs`).

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The ONE percent-encoder and element readers this test crate keeps for form-wire suites
// (`all/query_wire.rs`: "Nothing new should write another one — call this module").
use crate::query_wire::{element, elements, form_encode, opt_element};

/// The region every request below is signed for.
const REGION: &str = "us-east-1";

/// The API versions the form-wire requests carry.
const EC2_API_VERSION: &str = "2016-11-15";
const ELB_VERSION: &str = "2015-12-01";
const IAM_VERSION: &str = "2010-05-08";

/// The names every row stands its topology up under. Each row runs on an engine of its own, so
/// one set of names serves them all.
const CLUSTER: &str = "cdserved";
const FAMILY: &str = "cdservedfamily";
const CONTAINER: &str = "app";
const SERVICE: &str = "cdserved";
const TARGET_GROUP: &str = "cdserved-tg";
const LOAD_BALANCER: &str = "cdserved-alb";
const EXECUTION_ROLE: &str = "cdserved-exec";

/// The port the listener a client addresses carries, which is deliberately not the container's.
const LISTENER_PORT: i64 = 80;

/// The image whose container runs a program of its own rather than a server the image ships.
const IMAGE: &str = "public.ecr.aws/amazonlinux/amazonlinux:2023";

/// The network a row that builds one of its own runs in.
const VPC_CIDR: &str = "10.82.0.0/16";
const SUBNET_CIDRS: [(&str, &str); 2] = [
    ("10.82.1.0/24", "us-east-1a"),
    ("10.82.2.0/24", "us-east-1b"),
];

/// How long a wait keeps looking for the CONDITION it needs, and how often it looks again.
///
/// Generous on purpose: every wait below waits for a condition — the task running, the document
/// arriving through the listener — rather than for a span to pass, so the deadline only turns
/// something nothing will ever satisfy into a readable failure.
const DEADLINE: Duration = Duration::from_secs(90);
const POLL: Duration = Duration::from_millis(50);

/// Where the row's task is placed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Network {
    /// A VPC the row builds, with an internet gateway and a default route to it — the route a
    /// task's image fetch from a public registry travels over.
    Built,
    /// The account's own default VPC and two of its default subnets, which the row creates
    /// nothing in.
    Default,
}

/// How the row's program decides the directory its server serves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Root {
    /// It changes into the directory by its absolute path and names none to the server.
    Changed,
    /// It changes into it by a path relative to the directory the container declares.
    ChangedRelative,
    /// It names the directory to the server itself and changes nowhere.
    Named,
    /// It changes into a path the container holds a FILE at, so the change fails and the chain
    /// written after it never starts a server.
    ChangedIntoAFile,
}

/// One row: the program its container runs and what the published address must then answer.
struct Row {
    case: &'static str,
    network: Network,
    root: Root,
    /// The directory the document is written in and the server serves.
    directory: &'static str,
    /// `ContainerDefinition$workingDirectory`, where the row declares one.
    working_directory: Option<&'static str>,
    /// The port the container's server listens on, which the binding and the target group name.
    port: i64,
    /// The bytes the program writes, which are the bytes the address must answer with — exactly,
    /// because the program writes them with no newline of its own.
    body: &'static str,
    /// Whether the address must answer that document at all.
    serves: bool,
}

const ROWS: [Row; 4] = [
    Row {
        case: "a program that changes into the directory its server then serves",
        network: Network::Built,
        root: Root::Changed,
        directory: "/srv",
        working_directory: None,
        port: 8080,
        body: "origin-revision",
        serves: true,
    },
    Row {
        case: "a program that walks there relative to the directory its container declares",
        network: Network::Default,
        root: Root::ChangedRelative,
        directory: "/var/www",
        working_directory: Some("/var"),
        port: 9000,
        body: "relative-revision",
        serves: true,
    },
    Row {
        case: "a program that names the directory to the server itself",
        network: Network::Built,
        root: Root::Named,
        directory: "/opt/site",
        working_directory: None,
        port: 8080,
        body: "named-revision",
        serves: true,
    },
    Row {
        case: "a program whose change names a path the container holds a file at",
        network: Network::Built,
        root: Root::ChangedIntoAFile,
        directory: "/holder",
        working_directory: None,
        port: 8080,
        body: "unreached-revision",
        serves: false,
    },
];

impl Row {
    /// The program this row's container runs: it writes the row's bytes as the document its
    /// server answers `/` with, decides the directory that server serves the way the row names,
    /// and then runs the server in the FOREGROUND — which is what keeps the task running and
    /// what answers the load balancer's forward.
    fn program(&self) -> String {
        let (directory, port, body) = (self.directory, self.port, self.body);
        match self.root {
            Root::Changed => format!(
                "mkdir -p {directory} && echo -n {body} > {directory}/index.html && \
                 cd {directory} && exec python3 -m http.server {port}"
            ),
            Root::ChangedRelative => {
                // The last segment of the directory, reached from the one the container declares.
                let segment = directory.rsplit('/').next().unwrap_or(directory);
                format!(
                    "mkdir -p {directory} && echo -n {body} > {directory}/index.html && \
                     cd {segment} && exec python3 -m http.server {port}"
                )
            }
            Root::Named => format!(
                "mkdir -p {directory} && echo -n {body} > {directory}/index.html && \
                 exec python3 -m http.server {port} --directory {directory}"
            ),
            Root::ChangedIntoAFile => format!(
                "echo -n {body} > {directory} && cd {directory} && \
                 exec python3 -m http.server {port}"
            ),
        }
    }
}

/// The emulator as it is ASSEMBLED, on one engine: what this suite drives is a request no one
/// service answers alone, and a request addressed to a load balancer's own address must still
/// have exactly one claimant among all of them.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = aws_emulator_router::build_router(engine);
    router.set_request_authentication(false);
    router
}

/// One form body: the action, the version and the parameters.
fn form(action: &str, version: &str, params: &[(&str, &str)]) -> String {
    let mut body = format!("Action={action}&Version={version}");
    for (name, value) in params {
        body.push('&');
        body.push_str(&form_encode(name));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    body
}

/// Send one form-encoded request to the service `signing_name` addresses.
async fn send(router: &MultiServiceRouter, signing_name: &str, body: String) -> (u16, String) {
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{signing_name}.{REGION}.amazonaws.com/"))
        .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    (
        response.status().as_u16(),
        String::from_utf8_lossy(response.body()).to_string(),
    )
}

/// Drive one ec2Query action that must succeed.
async fn ec2(router: &MultiServiceRouter, action: &str, params: &[(&str, &str)]) -> String {
    let (status, body) = send(router, "ec2", form(action, EC2_API_VERSION, params)).await;
    assert_eq!(
        status, 200,
        "setup: EC2 {action} must succeed, got {status} with {body}"
    );
    body
}

/// Drive one awsQuery action against the ELBv2 model that must succeed.
async fn elbv2(router: &MultiServiceRouter, action: &str, params: &[(&str, &str)]) -> String {
    let (status, body) = send(
        router,
        "elasticloadbalancingv2",
        form(action, ELB_VERSION, params),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: ELBv2 {action} must succeed, got {status} with {body}"
    );
    body
}

/// Drive one awsQuery action against the IAM model that must succeed.
async fn iam(router: &MultiServiceRouter, action: &str, params: &[(&str, &str)]) -> String {
    let (status, body) = send(router, "iam", form(action, IAM_VERSION, params)).await;
    assert_eq!(
        status, 200,
        "setup: IAM {action} must succeed, got {status} with {body}"
    );
    body
}

/// One Amazon ECS call that must succeed.
async fn ecs(router: &MultiServiceRouter, operation: &str, body: Value) -> Value {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("ecs.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            format!("AmazonEC2ContainerServiceV20141113.{operation}"),
        )
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDCHANGEDDIRECTORY/20260101/{REGION}\
                 /ecs/aws4_request, SignedHeaders=host;x-amz-target, Signature=00"
            ),
        )
        .body(Bytes::from(
            serde_json::to_vec(&body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let parsed: Value = match payload.is_empty() {
        true => json!({}),
        false => serde_json::from_slice(&payload)
            .unwrap_or_else(|_| json!({ "__unparsed": String::from_utf8_lossy(&payload) })),
    };
    assert_eq!(
        status, 200,
        "setup: ECS {operation} answered {status} with {parsed}"
    );
    parsed
}

/// The network one row runs in: the subnets its task and its load balancer sit in, the VPC they
/// belong to, and the pair of security groups a deployment arranges — clients reach the load
/// balancer, and the load balancer's own group reaches the task.
struct Placed {
    vpc: String,
    subnets: Vec<String>,
    load_balancer_group: String,
    task_group: String,
}

/// Stand that network up through Amazon EC2's own API, so every id used below is one EC2 minted.
async fn seed_network(router: &MultiServiceRouter, row: &Row) -> Placed {
    let (vpc, subnets) = match row.network {
        Network::Built => built_network(router).await,
        Network::Default => default_network(router).await,
    };
    let group = |name: &'static str, description: &'static str, vpc: String| async move {
        element(
            &ec2(
                router,
                "CreateSecurityGroup",
                &[
                    ("GroupName", name),
                    ("GroupDescription", description),
                    ("VpcId", vpc.as_str()),
                ],
            )
            .await,
            "groupId",
        )
    };
    let load_balancer_group = group("cdserved-alb-group", "the clients", vpc.clone()).await;
    let task_group = group("cdserved-task-group", "the task", vpc.clone()).await;
    admit(router, &load_balancer_group, None, "0.0.0.0/0").await;
    admit(
        router,
        &task_group,
        Some(load_balancer_group.as_str()),
        "0.0.0.0/0",
    )
    .await;
    Placed {
        vpc,
        subnets,
        load_balancer_group,
        task_group,
    }
}

/// Admit every TCP port into `group`, from the security group `source` where the row's
/// arrangement names one and from the address range otherwise.
async fn admit(
    router: &MultiServiceRouter,
    group: &str,
    source: Option<&str>,
    cidr: &str,
) {
    let mut params: Vec<(&str, &str)> = vec![
        ("GroupId", group),
        ("IpPermissions.1.IpProtocol", "tcp"),
        ("IpPermissions.1.FromPort", "0"),
        ("IpPermissions.1.ToPort", "65535"),
    ];
    match source {
        Some(source) => params.push(("IpPermissions.1.Groups.1.GroupId", source)),
        None => params.push(("IpPermissions.1.IpRanges.1.CidrIp", cidr)),
    }
    ec2(router, "AuthorizeSecurityGroupIngress", &params).await;
}

/// A VPC of the caller's own with two subnets, an internet gateway and a default route to it.
async fn built_network(router: &MultiServiceRouter) -> (String, Vec<String>) {
    let vpc = element(
        &ec2(router, "CreateVpc", &[("CidrBlock", VPC_CIDR)]).await,
        "vpcId",
    );
    let mut subnets = Vec::new();
    for (cidr, zone) in SUBNET_CIDRS {
        subnets.push(element(
            &ec2(
                router,
                "CreateSubnet",
                &[
                    ("VpcId", vpc.as_str()),
                    ("CidrBlock", cidr),
                    ("AvailabilityZone", zone),
                ],
            )
            .await,
            "subnetId",
        ));
    }
    let gateway = element(
        &ec2(router, "CreateInternetGateway", &[]).await,
        "internetGatewayId",
    );
    ec2(
        router,
        "AttachInternetGateway",
        &[
            ("InternetGatewayId", gateway.as_str()),
            ("VpcId", vpc.as_str()),
        ],
    )
    .await;
    let table = element(
        &ec2(router, "CreateRouteTable", &[("VpcId", vpc.as_str())]).await,
        "routeTableId",
    );
    ec2(
        router,
        "CreateRoute",
        &[
            ("RouteTableId", table.as_str()),
            ("DestinationCidrBlock", "0.0.0.0/0"),
            ("GatewayId", gateway.as_str()),
        ],
    )
    .await;
    for subnet in &subnets {
        ec2(
            router,
            "AssociateRouteTable",
            &[
                ("RouteTableId", table.as_str()),
                ("SubnetId", subnet.as_str()),
            ],
        )
        .await;
    }
    (vpc, subnets)
}

/// The account's DEFAULT VPC and two of its default subnets, as its own records report them.
async fn default_network(router: &MultiServiceRouter) -> (String, Vec<String>) {
    let vpc = element(
        &ec2(
            router,
            "DescribeVpcs",
            &[("Filter.1.Name", "isDefault"), ("Filter.1.Value.1", "true")],
        )
        .await,
        "vpcId",
    );
    let described = ec2(
        router,
        "DescribeSubnets",
        &[
            ("Filter.1.Name", "vpc-id"),
            ("Filter.1.Value.1", vpc.as_str()),
            ("Filter.2.Name", "default-for-az"),
            ("Filter.2.Value.1", "true"),
        ],
    )
    .await;
    let subnets: Vec<String> = elements(&described, "subnetId").into_iter().take(2).collect();
    assert_eq!(
        subnets.len(),
        2,
        "setup: the default VPC holds a default subnet per zone, got {described}"
    );
    (vpc, subnets)
}

/// The trust policy a task execution role carries, and the managed policy the Amazon ECS
/// developer guide names for it.
const EXECUTION_ROLE_TRUST: &str = r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"Service":"ecs-tasks.amazonaws.com"},"Action":"sts:AssumeRole"}]}"#;
const EXECUTION_ROLE_POLICY: &str =
    "arn:aws:iam::aws:policy/service-role/AmazonECSTaskExecutionRolePolicy";

/// Create the task execution role the revision names, and answer the ARN IAM minted.
async fn execution_role(router: &MultiServiceRouter) -> String {
    let created = iam(
        router,
        "CreateRole",
        &[
            ("RoleName", EXECUTION_ROLE),
            ("AssumeRolePolicyDocument", EXECUTION_ROLE_TRUST),
        ],
    )
    .await;
    let arn = element(&created, "Arn");
    iam(
        router,
        "AttachRolePolicy",
        &[
            ("RoleName", EXECUTION_ROLE),
            ("PolicyArn", EXECUTION_ROLE_POLICY),
        ],
    )
    .await;
    arn
}

/// One request a CLIENT of the load balancer sends to the value the control plane published.
async fn client_get(router: &MultiServiceRouter, dns_name: &str, path: &str) -> (u16, String) {
    let request = http::Request::builder()
        .method("GET")
        .uri(format!("http://{dns_name}{path}"))
        .header("host", dns_name)
        .body(Bytes::new())
        .expect("a well-formed data-plane request");
    let response = router.dispatch(request).await;
    (
        response.status().as_u16(),
        String::from_utf8_lossy(response.body()).to_string(),
    )
}

/// What the control plane says about the task and its registration, for the message of a wait
/// that gave up: a failure then names what the services hold rather than only the answer the
/// client got.
async fn reported(router: &MultiServiceRouter, group: &str) -> String {
    let health = elbv2(
        router,
        "DescribeTargetHealth",
        &[("TargetGroupArn", group)],
    )
    .await;
    let services = ecs(
        router,
        "DescribeServices",
        json!({ "cluster": CLUSTER, "services": [SERVICE] }),
    )
    .await;
    let listed = ecs(
        router,
        "ListTasks",
        json!({ "cluster": CLUSTER, "serviceName": SERVICE }),
    )
    .await;
    let arns: Vec<String> = listed["taskArns"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|arn| arn.as_str().map(str::to_string))
        .collect();
    let tasks = match arns.is_empty() {
        true => json!({}),
        false => {
            ecs(
                router,
                "DescribeTasks",
                json!({ "cluster": CLUSTER, "tasks": arns }),
            )
            .await
        }
    };
    format!("target health {health}; services {services}; tasks {tasks}")
}

/// Stand up one row's topology and answer the address its load balancer published, beside the
/// target group its production listener forwards to.
async fn install(router: &MultiServiceRouter, row: &Row) -> (String, String) {
    let placed = seed_network(router, row).await;
    let role = execution_role(router).await;
    ecs(router, "CreateCluster", json!({ "clusterName": CLUSTER })).await;
    let mut container = json!({
        "name": CONTAINER,
        "image": IMAGE,
        "essential": true,
        "command": ["/bin/sh", "-c", row.program()],
        "portMappings": [{ "containerPort": row.port, "protocol": "tcp" }],
    });
    if let Some(directory) = row.working_directory {
        container["workingDirectory"] = json!(directory);
    }
    let registered = ecs(
        router,
        "RegisterTaskDefinition",
        json!({
            "family": FAMILY,
            "networkMode": "awsvpc",
            "requiresCompatibilities": ["FARGATE"],
            "cpu": "256",
            "memory": "512",
            "executionRoleArn": role,
            "containerDefinitions": [container],
        }),
    )
    .await;
    let revision = registered["taskDefinition"]["taskDefinitionArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {:?}: no taskDefinitionArn in {registered}", row.case))
        .to_string();
    let group = opt_element(
        &elbv2(
            router,
            "CreateTargetGroup",
            &[
                ("Name", TARGET_GROUP),
                ("Protocol", "HTTP"),
                ("Port", &row.port.to_string()),
                ("TargetType", "ip"),
                ("VpcId", placed.vpc.as_str()),
                ("HealthCheckProtocol", "HTTP"),
                ("HealthCheckPath", "/"),
            ],
        )
        .await,
        "TargetGroupArn",
    )
    .unwrap_or_else(|| panic!("case {:?}: no TargetGroupArn", row.case));
    let created = elbv2(
        router,
        "CreateLoadBalancer",
        &[
            ("Name", LOAD_BALANCER),
            ("Type", "application"),
            ("Scheme", "internet-facing"),
            ("Subnets.member.1", placed.subnets[0].as_str()),
            ("Subnets.member.2", placed.subnets[1].as_str()),
            (
                "SecurityGroups.member.1",
                placed.load_balancer_group.as_str(),
            ),
        ],
    )
    .await;
    let dns_name = element(&created, "DNSName");
    let load_balancer = element(&created, "LoadBalancerArn");
    elbv2(
        router,
        "CreateListener",
        &[
            ("LoadBalancerArn", load_balancer.as_str()),
            ("Protocol", "HTTP"),
            ("Port", &LISTENER_PORT.to_string()),
            ("DefaultActions.member.1.Type", "forward"),
            ("DefaultActions.member.1.TargetGroupArn", group.as_str()),
        ],
    )
    .await;
    ecs(
        router,
        "CreateService",
        json!({
            "cluster": CLUSTER,
            "serviceName": SERVICE,
            "taskDefinition": revision,
            "desiredCount": 1,
            "launchType": "FARGATE",
            "networkConfiguration": {
                "awsvpcConfiguration": {
                    "subnets": placed.subnets,
                    "securityGroups": [placed.task_group],
                    "assignPublicIp": "ENABLED",
                }
            },
            "loadBalancers": [{
                "targetGroupArn": group,
                "containerName": CONTAINER,
                "containerPort": row.port,
            }],
        }),
    )
    .await;
    (dns_name, group)
}

/// RULE: the address the control plane published answers with the document the task's container
/// wrote in the directory its server serves — however that directory was decided — and answers
/// no document at all for a program whose change of directory failed, because the chain written
/// after it starts no server.
#[tokio::test]
async fn the_published_address_serves_the_directory_the_program_changed_into() {
    for row in &ROWS {
        let router = emulator();
        let (dns_name, group) = install(&router, row).await;
        let case = row.case;
        if row.serves {
            let deadline = Instant::now() + DEADLINE;
            let last = loop {
                let answered = client_get(&router, &dns_name, "/").await;
                if answered == (200, row.body.to_string()) {
                    break answered;
                }
                assert!(
                    Instant::now() < deadline,
                    "case {case:?}: expected http://{dns_name}/ to answer 200 with {:?}, got \
                     {answered:?}; the control plane reports {}",
                    row.body,
                    reported(&router, &group).await
                );
                tokio::time::sleep(POLL).await;
            };
            assert_eq!(
                (last.0, last.1.as_str()),
                (200, row.body),
                "case {case:?}: the published address answers with the document the program \
                 wrote in {}",
                row.directory
            );
            continue;
        }
        // The negative row: the container's program ended at the change it could not make, so
        // the task reports its container's failing exit — a CONDITION, polled for — and the
        // address it left behind never answers the document.
        let deadline = Instant::now() + DEADLINE;
        let exited = loop {
            let listed = ecs(
                &router,
                "ListTasks",
                json!({ "cluster": CLUSTER, "serviceName": SERVICE }),
            )
            .await;
            let arns: Vec<String> = listed["taskArns"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|arn| arn.as_str().map(str::to_string))
                .collect();
            let exits: Vec<i64> = match arns.is_empty() {
                true => Vec::new(),
                false => {
                    let described = ecs(
                        &router,
                        "DescribeTasks",
                        json!({ "cluster": CLUSTER, "tasks": arns }),
                    )
                    .await;
                    described["tasks"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .flat_map(|task| task["containers"].as_array().into_iter().flatten())
                        .filter_map(|container| container["exitCode"].as_i64())
                        .collect()
                }
            };
            if exits.iter().any(|exit| *exit != 0) {
                break exits;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: expected the container's program to end at the change it could \
                 not make, got {}",
                reported(&router, &group).await
            );
            tokio::time::sleep(POLL).await;
        };
        let (status, body) = client_get(&router, &dns_name, "/").await;
        assert_ne!(
            (status, body.as_str()),
            (200, row.body),
            "case {case:?}: expected the published address to serve no document for a program \
             that started no server, its container having exited {exited:?}"
        );
    }
}
