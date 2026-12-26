// SPDX-License-Identifier: CC0-1.0

//! What the security group a stack places its Amazon ECS tasks in decides about the Application
//! Load Balancer in front of them: a deployed estate of a cluster, task definitions, services, a
//! load balancer, its listener, its path rules and its target groups reaches a terminal verdict at
//! every step, and the verdict DIFFERS with the inbound rules of the group the tasks sit in.
//!
//! RULE: **a connection an Application Load Balancer opens to a registered target — the periodic
//! health check and the `forward` of a client's request alike — arrives only while an inbound rule
//! of a security group governing that target admits this load balancer on the port the
//! registration receives traffic on; a target no such rule admits has its checks dropped, so it
//! reaches `TargetHealth$State` `unhealthy` and never `healthy`, and the request the load balancer
//! still sends it (a group whose every target is unhealthy is failed open to) goes unanswered, so
//! the client is answered the load balancer's own `504`. A target such a rule DOES admit is
//! reported `healthy` and answers with its own container's document.**
//!
//! The grounds. A security group "controls the traffic that is allowed to reach and leave the
//! resources that it is associated with", and its inbound rules "control the incoming traffic
//! that's allowed to reach the instance" (Amazon VPC User Guide, "Security groups"): what no rule
//! admits is DROPPED rather than refused, so nothing answers and nothing rejects it. A task that
//! uses the `awsvpc` network mode is placed in the groups its own
//! `AwsVpcConfiguration$securityGroups` names, which is what an `AWS::ECS::Service` declares, so
//! those are the groups governing the registration the service's binding
//! (`LoadBalancer$targetGroupArn`) puts in the target group. `TargetHealthStateEnum` is
//! `initial | healthy | unhealthy | unused | draining | unavailable` and
//! `DescribeTargetHealth` answers one `TargetHealthDescription` per registration, so the verdict
//! of those dropped checks is observable as that member's `State`. "The load balancer failed to
//! establish a connection to the target before the connection timeout expired" is the condition a
//! load balancer's own `HTTP 504: Gateway Timeout` names — distinct from the `502` it answers for
//! a connection a target REFUSES and from the `503` of a group with no registered target at all.
//!
//! Four services have to agree for that to hold, and this crate's test target mounts all of them
//! beside CloudFormation on one engine: CloudFormation makes every create the template declares,
//! Amazon EC2 holds the VPC, the subnets and the security groups whose rules decide what arrives,
//! Amazon ECS runs each service's container at the task's own address, and Elastic Load Balancing
//! v2 publishes the address, holds the registrations, probes them and answers the client.
//!
//! What the siblings leave open. `tests/all/ecs_elbv2_stack_identifiers.rs` deploys this estate and
//! reads the IDENTIFIERS it published; the Elastic Load Balancing crate's own
//! `tests/all/alb_blocked_target_connection_times_out.rs` spans the two ways a connection fails for
//! targets registered by hand, behind EC2 instances. The same differential over an estate a STACK
//! deployed, where the groups governing the targets are the ones an `AWS::ECS::Service` DECLARED,
//! is the state no suite held — and it is the shape a client asserting that a network boundary is
//! enforced between a load balancer and its container workloads deploys.
//!
//! The rows differ along what the rule generalises over: which inbound rule the group governing the
//! tasks carries — one admitting the load balancer's own group on the port the registration
//! receives traffic on, no inbound rule at all, and one admitting that same group on ANOTHER port —
//! and therefore the health verdict the group's registration reaches and the status the client is
//! answered.
//!
//! Every clock-owed move — the stack's walk, each task's start, the registration it owes and the
//! verdict the checks reach — is POLLED for until it holds, never slept for, and each deadline is
//! generous: a row asserts that the move HAPPENS, not how fast this host runs.

use std::time::{Duration, Instant};

use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{member, router, xml_blocks, xml_text, REGION};
use crate::stack_lifecycle::{acknowledging_iam, create_stack, elbv2, settled_stack};
use crate::stack_outputs::{output_for, wire_outputs};

/// The stack this suite deploys, and the status its create must settle in.
const STACK: &str = "sgdiff";
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";

/// The network the estate is declared in: the block the VPC takes and the two subnets, in two
/// Availability Zones of the Region these suites deploy in, that an Application Load Balancer is
/// placed across.
const VPC_CIDR: &str = "10.74.0.0/16";
const SUBNET_A_CIDR: &str = "10.74.1.0/24";
const SUBNET_B_CIDR: &str = "10.74.2.0/24";

/// The port the container's server listens on, which is the `ContainerPort` each revision
/// declares, the port each binding names, each target group's own, and the listener's.
const PORT: u16 = 80;

/// A port no target group of this suite receives traffic on, for the row whose group admits the
/// load balancer somewhere other than where the connection goes.
const OTHER_PORT: u16 = 8080;

/// The `HealthCheckIntervalSeconds` every declared target group states: the shortest the member
/// admits ("the range is 5-300"), so a suite waiting for a verdict waits the least the
/// configuration allows.
const HEALTH_CHECK_INTERVAL_SECONDS: u16 = 5;

/// The consecutive checks each declared group takes to reach either verdict
/// (`HealthyThresholdCount`, `UnhealthyThresholdCount`), stated so both verdicts are as close as
/// the configuration allows.
const THRESHOLD_COUNT: u16 = 2;

/// The marker each container's own program writes into the documents it serves, so a body anything
/// else produced fails the row.
const MARKER: &str = "SG-DIFFERENTIAL-SERVED";

/// The `TargetHealthStateEnum` values the rows assert, from that enumeration's own value list.
const HEALTHY: &str = "healthy";
const UNHEALTHY: &str = "unhealthy";

/// The statuses the rows assert: the target's own for a connection that arrived, and the load
/// balancer's own for one the firewall discarded.
const SERVED_STATUS: u16 = 200;
const DISCARDED_STATUS: u16 = 504;

/// The two statuses the discarded connection must NOT be answered with, named so a row's message
/// says what the status it got would have meant: the `502` of a connection a target REFUSED, and
/// the `503` of a group holding no registered target at all.
const REFUSED_STATUS: u16 = 502;
const NO_TARGET_STATUS: u16 = 503;

/// How long a step waits for a clock-owed move and how often it looks again. Generous on purpose:
/// the deadline is only the backstop that turns something nothing will ever satisfy into a readable
/// failure instead of a hang.
const SETTLE_DEADLINE: Duration = Duration::from_secs(90);
const POLL: Duration = Duration::from_millis(100);

/// The one inbound rule the group governing a row's tasks carries: `None` for a group with no
/// inbound rule at all, else the port it admits the load balancer's OWN security group on.
type AdmittedPort = Option<u16>;

/// One row: the inbound rule of the group its tasks are placed in, the health verdict its
/// registration therefore reaches, and the status the client asking for that row's path is
/// answered.
struct Row {
    case: &'static str,
    /// The row's own name: the path prefix its listener rule matches, the directory its container
    /// writes its document in, and the stem of every resource it declares.
    name: &'static str,
    /// The priority of the row's own listener rule, which must be unique on the listener.
    priority: u16,
    admitted_port: AdmittedPort,
    state: &'static str,
    status: u16,
}

const ROWS: &[Row] = &[
    Row {
        case: "a group admitting the load balancer's own group on the port the registration \
               receives traffic on",
        name: "open",
        priority: 10,
        admitted_port: Some(PORT),
        state: HEALTHY,
        status: SERVED_STATUS,
    },
    Row {
        case: "the recorded configuration: a group with no inbound rule from the load balancer's \
               group at all",
        name: "norule",
        priority: 20,
        admitted_port: None,
        state: UNHEALTHY,
        status: DISCARDED_STATUS,
    },
    Row {
        case: "a group admitting that same group on another port, which the connection does not \
               go to",
        name: "otherport",
        priority: 30,
        admitted_port: Some(OTHER_PORT),
        state: UNHEALTHY,
        status: DISCARDED_STATUS,
    },
];

/// The resource name one row's logical ids and physical names are built from.
fn stem(row: &Row) -> String {
    format!("{STACK}-{}", row.name)
}

/// The logical id suffix one row's resources carry, which has to be alphanumeric.
fn suffix(row: &Row) -> String {
    let mut chars = row.name.chars();
    match chars.next() {
        Some(first) => format!("{}{}", first.to_ascii_uppercase(), chars.as_str()),
        None => String::new(),
    }
}

/// The program one row's container runs: it writes its own document at the root of the directory
/// its server serves — which is what the group's health check asks for — and a second copy under
/// the path the row's listener rule routes to it, then runs the image's own small HTTP server in
/// the foreground, which is what keeps the task running and what answers a connection that arrives.
fn container_command(row: &Row) -> String {
    let name = row.name;
    format!(
        "mkdir -p /www/{name} && echo {MARKER} > /www/index.html && echo {MARKER} > \
         /www/{name}/index.html && httpd -f -p {PORT} -h /www"
    )
}

/// The `SecurityGroupIngress` the group governing one row's tasks is declared with: the rule
/// admitting the load balancer's own group on the port the row names, and NO such property at all
/// for the row whose group carries no inbound rule.
fn task_group_ingress(row: &Row) -> String {
    match row.admitted_port {
        None => String::new(),
        Some(port) => format!(
            "      SecurityGroupIngress:
        - IpProtocol: tcp
          FromPort: {port}
          ToPort: {port}
          SourceSecurityGroupId: !GetAtt AlbSecurityGroup.GroupId
"
        ),
    }
}

/// The five resources ONE row declares: the group its tasks are placed in, its target group, the
/// listener rule that forwards its own path prefix to that group, the revision whose container
/// serves it, and the service that binds the two.
fn row_resources(row: &Row) -> String {
    let suffix = suffix(row);
    let stem = stem(row);
    let name = row.name;
    let priority = row.priority;
    let ingress = task_group_ingress(row);
    let command = container_command(row);
    format!(
        "  TaskSecurityGroup{suffix}:
    Type: AWS::EC2::SecurityGroup
    Properties:
      GroupDescription: the group the {name} tasks are placed in
      VpcId: !Ref Vpc
{ingress}  TargetGroup{suffix}:
    Type: AWS::ElasticLoadBalancingV2::TargetGroup
    Properties:
      Name: {stem}
      Port: {PORT}
      Protocol: HTTP
      TargetType: ip
      VpcId: !Ref Vpc
      HealthCheckProtocol: HTTP
      HealthCheckPath: /
      HealthCheckIntervalSeconds: {HEALTH_CHECK_INTERVAL_SECONDS}
      HealthyThresholdCount: {THRESHOLD_COUNT}
      UnhealthyThresholdCount: {THRESHOLD_COUNT}
  ListenerRule{suffix}:
    Type: AWS::ElasticLoadBalancingV2::ListenerRule
    Properties:
      ListenerArn: !Ref Listener
      Priority: {priority}
      Conditions:
        - Field: path-pattern
          Values:
            - /{name}*
      Actions:
        - Type: forward
          TargetGroupArn: !Ref TargetGroup{suffix}
  Task{suffix}:
    Type: AWS::ECS::TaskDefinition
    Properties:
      Family: {stem}
      Cpu: \"256\"
      Memory: \"512\"
      NetworkMode: awsvpc
      RequiresCompatibilities:
        - FARGATE
      ExecutionRoleArn: !GetAtt ExecutionRole.Arn
      ContainerDefinitions:
        - Name: app
          Essential: true
          Image: public.ecr.aws/docker/library/nginx:alpine
          PortMappings:
            - ContainerPort: {PORT}
              Protocol: tcp
          Command:
            - /bin/sh
            - -c
            - {command}
  Service{suffix}:
    Type: AWS::ECS::Service
    DependsOn: ListenerRule{suffix}
    Properties:
      ServiceName: {stem}
      Cluster: !Ref Cluster
      TaskDefinition: !Ref Task{suffix}
      DesiredCount: 1
      LaunchType: FARGATE
      NetworkConfiguration:
        AwsvpcConfiguration:
          AssignPublicIp: ENABLED
          SecurityGroups:
            - !GetAtt TaskSecurityGroup{suffix}.GroupId
          Subnets:
            - !Ref SubnetA
            - !Ref SubnetB
      LoadBalancers:
        - ContainerName: app
          ContainerPort: {PORT}
          TargetGroupArn: !Ref TargetGroup{suffix}
"
    )
}

/// The output key the stack publishes one row's target group ARN under.
fn group_output_key(row: &Row) -> String {
    format!("TargetGroup{}", suffix(row))
}

/// The output key the stack publishes the load balancer's own address under.
const ADDRESS_OUTPUT_KEY: &str = "LoadBalancerDnsName";

/// The whole template: the network the estate sits in, the group the load balancer is associated
/// with, the execution role and the cluster, the internet-facing load balancer with a listener
/// whose default action answers a request no rule matched, and every row's own five resources.
fn template() -> String {
    let rows: String = ROWS.iter().map(row_resources).collect();
    let outputs: String = ROWS
        .iter()
        .map(|row| {
            format!(
                "  {}:\n    Value: !Ref TargetGroup{}\n",
                group_output_key(row),
                suffix(row)
            )
        })
        .collect();
    format!(
        "Resources:
  Vpc:
    Type: AWS::EC2::VPC
    Properties:
      CidrBlock: {VPC_CIDR}
  Gateway:
    Type: AWS::EC2::InternetGateway
  GatewayAttachment:
    Type: AWS::EC2::VPCGatewayAttachment
    Properties:
      VpcId: !Ref Vpc
      InternetGatewayId: !Ref Gateway
  SubnetA:
    Type: AWS::EC2::Subnet
    Properties:
      VpcId: !Ref Vpc
      CidrBlock: {SUBNET_A_CIDR}
      AvailabilityZone: {REGION}a
  SubnetB:
    Type: AWS::EC2::Subnet
    Properties:
      VpcId: !Ref Vpc
      CidrBlock: {SUBNET_B_CIDR}
      AvailabilityZone: {REGION}b
  Routes:
    Type: AWS::EC2::RouteTable
    Properties:
      VpcId: !Ref Vpc
  DefaultRoute:
    Type: AWS::EC2::Route
    DependsOn: GatewayAttachment
    Properties:
      RouteTableId: !Ref Routes
      DestinationCidrBlock: 0.0.0.0/0
      GatewayId: !Ref Gateway
  SubnetARoutes:
    Type: AWS::EC2::SubnetRouteTableAssociation
    Properties:
      SubnetId: !Ref SubnetA
      RouteTableId: !Ref Routes
  SubnetBRoutes:
    Type: AWS::EC2::SubnetRouteTableAssociation
    Properties:
      SubnetId: !Ref SubnetB
      RouteTableId: !Ref Routes
  AlbSecurityGroup:
    Type: AWS::EC2::SecurityGroup
    Properties:
      GroupDescription: the group the load balancer is associated with
      VpcId: !Ref Vpc
      SecurityGroupIngress:
        - IpProtocol: tcp
          FromPort: {PORT}
          ToPort: {PORT}
          CidrIp: 0.0.0.0/0
  ExecutionRole:
    Type: AWS::IAM::Role
    Properties:
      AssumeRolePolicyDocument:
        Version: \"2012-10-17\"
        Statement:
          - Effect: Allow
            Action: sts:AssumeRole
            Principal:
              Service: ecs-tasks.amazonaws.com
  Cluster:
    Type: AWS::ECS::Cluster
    Properties:
      ClusterName: {STACK}-cluster
  Alb:
    Type: AWS::ElasticLoadBalancingV2::LoadBalancer
    Properties:
      Name: {STACK}-alb
      Scheme: internet-facing
      SecurityGroups:
        - !GetAtt AlbSecurityGroup.GroupId
      Subnets:
        - !Ref SubnetA
        - !Ref SubnetB
  Listener:
    Type: AWS::ElasticLoadBalancingV2::Listener
    Properties:
      LoadBalancerArn: !Ref Alb
      Port: {PORT}
      Protocol: HTTP
      DefaultActions:
        - Type: fixed-response
          FixedResponseConfig:
            StatusCode: \"404\"
            ContentType: text/plain
            MessageBody: no-match
{rows}Outputs:
  {ADDRESS_OUTPUT_KEY}:
    Value: !GetAtt Alb.DNSName
{outputs}"
    )
}

/// The `TargetHealth$State` of every registration one target group reports, read inside that
/// registration's own health block so the administrative override reported beside it — which
/// carries a `State` of its own — is never mistaken for it.
async fn reported_states(router: &MultiServiceRouter, case: &str, group: &str) -> Vec<String> {
    let (code, body) = elbv2(
        router,
        "DescribeTargetHealth",
        &[member("TargetGroupArn", group)],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected 200 from DescribeTargetHealth on {group}, got {code} with {body}"
    );
    xml_blocks(&body, "TargetHealth")
        .iter()
        .filter_map(|block| xml_text(block, "State"))
        .collect()
}

/// The states one group reports once every registration it holds has reached the verdict the row
/// expects — looked at again until that holds, or the deadline passes, since the task's start, the
/// registration it owes and the verdict the checks reach are all clock-owed.
async fn settled_states(router: &MultiServiceRouter, row: &Row, group: &str) -> Vec<String> {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let states = reported_states(router, row.case, group).await;
        let settled = !states.is_empty() && states.iter().all(|state| state == row.state);
        if settled || Instant::now() >= deadline {
            return states;
        }
        tokio::time::sleep(POLL).await;
    }
}

/// One request to the address the stack published, sent the way a client handed that address sends
/// it: no credential, no body, the published authority as the `Host`.
async fn get(router: &MultiServiceRouter, published: &str, path: &str) -> (u16, String) {
    let request = http::Request::builder()
        .method("GET")
        .uri(format!("http://{published}{path}"))
        .header("host", published)
        .body(bytes::Bytes::new())
        .expect("a well-formed data-plane request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}

/// RULE: the group a stack places its tasks in decides whether the load balancer's checks and its
/// forwards ARRIVE — an admitted target is `healthy` and answers with its container's document, and
/// one no rule admits is `unhealthy` and its request goes unanswered until the connection times
/// out.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_task_security_group_decides_the_health_verdict_and_the_answer() {
    let router = router();
    let (code, body) = create_stack(
        &router,
        STACK,
        &template(),
        // The template declares the execution role every revision names.
        &acknowledging_iam(&[]),
    )
    .await;
    assert_eq!(
        code, 200,
        "expected 200 from CreateStack, got {code} with {body}"
    );

    let described = settled_stack(&router, "the deployed estate", STACK).await;
    assert_eq!(
        xml_text(&described, "StackStatus").as_deref(),
        Some(CREATE_COMPLETE),
        "expected the create to settle at {CREATE_COMPLETE}; the stack reported {:?}",
        xml_texts_of(&described)
    );
    let outputs = wire_outputs(&described);
    let published = output_for(&outputs, ADDRESS_OUTPUT_KEY)
        .and_then(|output| output.value.clone())
        .unwrap_or_else(|| {
            panic!("expected the stack to publish {ADDRESS_OUTPUT_KEY}, got {outputs:?}")
        });

    for row in ROWS {
        let case = row.case;
        let key = group_output_key(row);
        let group = output_for(&outputs, &key)
            .and_then(|output| output.value.clone())
            .unwrap_or_else(|| panic!("case {case:?}: expected the output {key}, got {outputs:?}"));

        // The verdict the load balancer's own checks reach about the one registration the row's
        // service owes its group.
        let states = settled_states(&router, row, &group).await;
        assert_eq!(
            states,
            vec![row.state.to_string()],
            "case {case:?}: expected the group to hold one registration reported {:?}, got \
             {states:?}",
            row.state
        );

        // And the answer a client asking for the row's own path is given on the address the stack
        // published.
        let path = format!("/{}/", row.name);
        let (status, answered) = get(&router, &published, &path).await;
        assert_eq!(
            status, row.status,
            "case {case:?}: expected {published}{path} to answer {} ({REFUSED_STATUS} would be a \
             connection the target refused and {NO_TARGET_STATUS} a group holding no target at \
             all), got {status} with body {answered:?}",
            row.status
        );
        if row.status == SERVED_STATUS {
            assert!(
                answered.contains(MARKER),
                "case {case:?}: expected the document the container's own program wrote, got \
                 {answered:?}"
            );
        } else {
            // A status the LOAD BALANCER answered itself: the body is the load balancer's own
            // error page, which states that status and nothing of the target's.
            assert!(
                answered.contains(&format!("<h1>{} ", row.status)) && !answered.contains(MARKER),
                "case {case:?}: a status the load balancer answered itself carries its own error \
                 page naming that status and nothing of the target's, got {answered:?}"
            );
        }

        // Reading the health and sending the request moved neither: a target no rule admits never
        // becomes one the load balancer may send requests to.
        let after = reported_states(&router, case, &group).await;
        assert_eq!(
            after, states,
            "case {case:?}: expected the verdict to stand at {states:?}, got {after:?}"
        );
        if row.state == UNHEALTHY {
            assert!(
                !after.iter().any(|state| state == HEALTHY),
                "case {case:?}: a registration whose checks are dropped never reaches {HEALTHY}, \
                 got {after:?}"
            );
        }
    }
}

/// Every reason a settled stack reports about itself, for the message of a create that did not
/// complete.
fn xml_texts_of(described: &str) -> Vec<String> {
    let mut reported = crate::harness::xml_texts(described, "StackStatus");
    reported.extend(crate::harness::xml_texts(described, "StackStatusReason"));
    reported
}
