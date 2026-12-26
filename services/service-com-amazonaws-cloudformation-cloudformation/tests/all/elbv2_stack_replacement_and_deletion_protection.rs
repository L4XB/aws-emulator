// SPDX-License-Identifier: CC0-1.0

//! The whole deploy-and-tear-down lifecycle of a stack that owns an Application Load Balancer:
//! an in-place listener-rule update, a target-group REPLACEMENT forced by a name change, and a
//! delete refused by `deletion_protection.enabled` — each read where a client reads it, at the
//! address the load balancer published and through the owning service's own API.
//!
//! RULE under test: **every stack operation on an Elastic Load Balancing estate settles on a
//! TERMINAL status, and what it settled on is what the owning service then holds**: an update
//! that changes only mutable properties keeps the resource (same ARN) and re-serves it, an update
//! that changes a create-only property replaces it (new ARN, every reference re-pointed, the
//! superseded resource gone from the owning service), and a delete the owning service refuses
//! leaves the stack `DELETE_FAILED` with that resource `DELETE_FAILED` and the resource itself
//! untouched — after which the stack admits no update until the refusal is cleared.
//!
//! Why it matters: a client gates its deployment on a stack reaching a terminal status and then
//! on the live answer. A stack parked in a `*_IN_PROGRESS` status never returns that gate, and a
//! replacement whose superseded group is still reported — or a protected load balancer the stack
//! deletes anyway — makes the deployed estate differ from the one the stack reports.
//!
//! The legs span what the rule generalises over — the KIND of operation a deployment makes: a
//! create, an update that changes only mutable properties (a rule's priority and its action), an
//! update that changes a create-only property (the target group's `Name`, which replaces it and
//! re-points the listener that forwarded to it), an update that adds a property the resource did
//! not declare at all (`LoadBalancerAttributes`), a delete the owning service refuses, and the
//! delete retried once the refusal is cleared. Each one is read back BOTH through the owning
//! service's own API and at the address the load balancer published, over a connection really
//! dialled there — including a run of requests on ONE kept-alive connection, which is how a client
//! with a session reads a load balancer.

use std::time::{Duration, Instant};

use service_com_amazonaws_cloudformation_cloudformation::state::{resource_status, status};
use smithy_server_runtime::MultiServiceRouter;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::elbv2_resource_provisioning::{output, outputs_of, NETWORK};
use crate::stack_lifecycle::{
    call, create_stack, describe_stack, elbv2, member, resource_event_reason, router, xml_text,
};

/// How long a case looks for a condition before it reports that nothing will ever settle it.
///
/// Generous on purpose: every wait below polls for the CONDITION (a terminal stack status, a body
/// the published address answers), and this is only the backstop that turns a hang into a
/// readable failure.
const DEADLINE: Duration = Duration::from_secs(90);

/// How long a poll loop waits between two looks.
const SPACING: Duration = Duration::from_millis(50);

/// How long a dial and a read on it may take before the address counts as not answering.
const EXCHANGE_TIMEOUT: Duration = Duration::from_secs(10);

/// How many answers in a row the published address must give before a case takes a body as the
/// load balancer's own configuration.
const CONSECUTIVE: usize = 5;

/// The stack every leg below drives.
const STACK: &str = "elbv2-replace-protect";

/// The path both rules match, so their priorities decide which of them answers.
const MATCHED_PATH: &str = "/a";

/// A path no rule matches, which the listener's DEFAULT action answers — a `forward` to a target
/// group that holds no registered target.
const UNMATCHED_PATH: &str = "/unmatched";

/// The body the winning rule renders as created, and the body the in-place update asks for.
const CREATED_BODY: &str = "v1";
/// See [`CREATED_BODY`].
const UPDATED_BODY: &str = "v1b";
/// The body the other rule renders, which must never be served while the first rule wins.
const OTHER_BODY: &str = "v2";

/// The status a load balancer answers with when the group its action forwards to holds no target
/// it can send the request to.
const NO_HEALTHY_TARGET: u16 = 503;

/// The body that answer carries: the load balancer's OWN error page, which states the status and
/// the phrase the load balancer words it with — the body that attributes the answer to the load
/// balancer rather than to a target
/// (the elbv2 crate's `src/service/generated_error_page.rs`).
const NO_HEALTHY_TARGET_BODY: &str =
    "<html>\n<head><title>503 Service Temporarily Unavailable</title></head>\n\
     <body>\n<center><h1>503 Service Temporarily Unavailable</h1></center>\n</body>\n</html>\n";

/// The longest name Elastic Load Balancing accepts for a load balancer and for a target group:
/// "this name must be unique per region per account, can have a maximum of 32 characters"
/// (`CreateLoadBalancerInput$Name` and `CreateTargetGroupInput$Name`).
const ELB_NAME_MAX_CHARACTERS: usize = 32;

/// One deployment of the stack: the properties the legs vary.
struct Deployment {
    /// The winning rule's priority.
    first_priority: i64,
    /// The winning rule's fixed-response body.
    first_body: &'static str,
    /// The target group's name, whose change forces the group to be replaced.
    target_group_name: &'static str,
    /// Whether the load balancer declares `deletion_protection.enabled`, and at which value —
    /// `None` for a template that declares no `LoadBalancerAttributes` at all, which is what a
    /// deployment that has never asked for protection looks like.
    protected: Option<bool>,
}

/// The template for one deployment.
fn template_of(deployment: &Deployment) -> String {
    let Deployment {
        first_priority,
        first_body,
        target_group_name,
        protected,
    } = deployment;
    let attributes = match protected {
        Some(enabled) => format!(
            concat!(
                "      LoadBalancerAttributes:\n",
                "        - Key: deletion_protection.enabled\n",
                "          Value: \"{enabled}\"\n",
            ),
            enabled = enabled,
        ),
        None => String::new(),
    };
    let mut template = String::from("Resources:\n");
    template.push_str(NETWORK);
    template.push_str(&format!(
        concat!(
            "  RouteTable:\n",
            "    Type: AWS::EC2::RouteTable\n",
            "    Properties:\n",
            "      VpcId: !Ref Vpc\n",
            "  DefaultRoute:\n",
            "    Type: AWS::EC2::Route\n",
            "    DependsOn: IgwAttachment\n",
            "    Properties:\n",
            "      RouteTableId: !Ref RouteTable\n",
            "      DestinationCidrBlock: 0.0.0.0/0\n",
            "      GatewayId: !Ref Igw\n",
            "  Sg:\n",
            "    Type: AWS::EC2::SecurityGroup\n",
            "    Properties:\n",
            "      GroupDescription: the group the load balancer is placed in\n",
            "      VpcId: !Ref Vpc\n",
            "      SecurityGroupIngress:\n",
            "        - IpProtocol: tcp\n",
            "          FromPort: 80\n",
            "          ToPort: 80\n",
            "          CidrIp: 0.0.0.0/0\n",
            "  Alb:\n",
            "    Type: AWS::ElasticLoadBalancingV2::LoadBalancer\n",
            "    Properties:\n",
            "      Name: replace-protect-alb\n",
            "      Type: application\n",
            "      Scheme: internet-facing\n",
            "      Subnets:\n",
            "        - !Ref SubnetA\n",
            "        - !Ref SubnetB\n",
            "      SecurityGroups:\n",
            "        - !Ref Sg\n",
            "{attributes}",
            "  Targets:\n",
            "    Type: AWS::ElasticLoadBalancingV2::TargetGroup\n",
            "    Properties:\n",
            "      Name: {target_group_name}\n",
            "      Port: 80\n",
            "      Protocol: HTTP\n",
            "      TargetType: ip\n",
            "      VpcId: !Ref Vpc\n",
            "  Listener:\n",
            "    Type: AWS::ElasticLoadBalancingV2::Listener\n",
            "    Properties:\n",
            "      LoadBalancerArn: !Ref Alb\n",
            "      Port: 80\n",
            "      Protocol: HTTP\n",
            "      DefaultActions:\n",
            "        - Type: forward\n",
            "          TargetGroupArn: !Ref Targets\n",
        ),
        attributes = attributes,
        target_group_name = target_group_name,
    ));
    template.push_str(&rule_of("RuleA", *first_priority, first_body));
    template.push_str(&rule_of("RuleB", 50, OTHER_BODY));
    template.push_str(concat!(
        "Outputs:\n",
        "  AlbDns:\n",
        "    Value: !GetAtt Alb.DNSName\n",
        "  AlbArn:\n",
        "    Value: !Ref Alb\n",
        "  ListenerArn:\n",
        "    Value: !Ref Listener\n",
        "  RuleAArn:\n",
        "    Value: !Ref RuleA\n",
        "  TargetGroupArn:\n",
        "    Value: !Ref Targets\n",
    ));
    template
}

/// One rule declaration: the shared path, a fixed response of its own.
fn rule_of(logical_id: &str, priority: i64, body: &str) -> String {
    format!(
        concat!(
            "  {logical_id}:\n",
            "    Type: AWS::ElasticLoadBalancingV2::ListenerRule\n",
            "    Properties:\n",
            "      ListenerArn: !Ref Listener\n",
            "      Priority: {priority}\n",
            "      Conditions:\n",
            "        - Field: path-pattern\n",
            "          Values:\n",
            "            - {path}\n",
            "      Actions:\n",
            "        - Type: fixed-response\n",
            "          FixedResponseConfig:\n",
            "            StatusCode: '200'\n",
            "            ContentType: text/plain\n",
            "            MessageBody: {body}\n",
        ),
        logical_id = logical_id,
        priority = priority,
        path = MATCHED_PATH,
        body = body,
    )
}

/// Read a stack until it reports a status that is no longer in progress, and answer that read's
/// body. The empty string where the stack is no longer reported at all.
async fn settled(router: &MultiServiceRouter, case: &str, stack: &str) -> String {
    let started = Instant::now();
    loop {
        let (status_code, body) = describe_stack(router, stack).await;
        if status_code != 200 {
            return String::new();
        }
        let reported = xml_text(&body, "StackStatus").unwrap_or_default();
        if !reported.ends_with("_IN_PROGRESS") {
            return body;
        }
        assert!(
            started.elapsed() < DEADLINE,
            "case {case:?}: the stack never left {reported:?} — a client that gates on a terminal \
             status waits forever"
        );
        tokio::time::sleep(SPACING).await;
    }
}

/// Dial the address the load balancer published and exchange one request for `path` on it.
async fn dialled(published: &str, path: &str) -> Option<(u16, String)> {
    let port = published
        .rsplit(':')
        .next()
        .and_then(|port| port.parse::<u16>().ok())?;
    let connected = tokio::time::timeout(
        EXCHANGE_TIMEOUT,
        tokio::net::TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port)),
    )
    .await;
    let Ok(Ok(mut stream)) = connected else {
        return None;
    };
    let request = format!("GET {path} HTTP/1.1\r\nHost: {published}\r\nConnection: close\r\n\r\n");
    stream.write_all(request.as_bytes()).await.ok()?;
    let mut answer = Vec::new();
    tokio::time::timeout(EXCHANGE_TIMEOUT, stream.read_to_end(&mut answer))
        .await
        .ok()?
        .ok()?;
    let raw = String::from_utf8_lossy(&answer).into_owned();
    let status = raw
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse::<u16>().ok())?;
    let body = raw.split_once("\r\n\r\n").map(|(_head, body)| body)?;
    Some((status, body.to_string()))
}

/// Exchange `count` requests for `path` on ONE connection, the way a client with a session
/// keeps one open: HTTP/1.1 with no `Connection: close`, each answer read by the framing its
/// head states. Answers the (status, body) of each exchange that completed.
///
/// `pub(crate)` because a run of reads over ONE connection is how a stock client's session
/// reads a published address, and the sibling suite
/// [`crate::elbv2_refused_rule_move_reports_the_estate_in_force`] reads the same address that
/// way: a second spelling of it could drift from this one on the framing it holds an answer to.
pub(crate) async fn kept_alive(published: &str, path: &str, count: usize) -> Vec<(u16, String)> {
    let Some(port) = published
        .rsplit(':')
        .next()
        .and_then(|port| port.parse::<u16>().ok())
    else {
        return Vec::new();
    };
    let Ok(Ok(mut stream)) = tokio::time::timeout(
        EXCHANGE_TIMEOUT,
        tokio::net::TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port)),
    )
    .await
    else {
        return Vec::new();
    };
    let mut held: Vec<u8> = Vec::new();
    let mut answered: Vec<(u16, String)> = Vec::new();
    for _ in 0..count {
        let request = format!("GET {path} HTTP/1.1\r\nHost: {published}\r\n\r\n");
        if stream.write_all(request.as_bytes()).await.is_err() {
            return answered;
        }
        // Read until the head and the body its `Content-Length` states are both in hand.
        loop {
            if let Some((status, body, consumed)) = framed(&held) {
                answered.push((status, body));
                held.drain(..consumed);
                break;
            }
            let mut chunk = [0u8; 4096];
            let read = tokio::time::timeout(EXCHANGE_TIMEOUT, stream.read(&mut chunk)).await;
            match read {
                Ok(Ok(0)) | Err(_) | Ok(Err(_)) => return answered,
                Ok(Ok(got)) => held.extend_from_slice(&chunk[..got]),
            }
        }
    }
    answered
}

/// One complete answer at the head of `held`: its status, its body and how many bytes it took,
/// or `None` while the head or the body its `Content-Length` states is still incomplete.
fn framed(held: &[u8]) -> Option<(u16, String, usize)> {
    let text = String::from_utf8_lossy(held);
    let (head, rest) = text.split_once("\r\n\r\n")?;
    let status = head
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse::<u16>().ok())?;
    let length: usize = head
        .lines()
        .filter_map(|line| line.split_once(':'))
        .find(|(name, _)| name.trim().eq_ignore_ascii_case("content-length"))
        .and_then(|(_, value)| value.trim().parse().ok())?;
    if rest.len() < length {
        return None;
    }
    Some((
        status,
        rest[..length].to_string(),
        head.len() + 4 + length,
    ))
}

/// What a run of reads at the published address saw.
#[derive(Debug, PartialEq, Eq)]
struct Observed {
    consecutive: usize,
    last: Option<(u16, String)>,
}

impl Observed {
    /// The run a settled load balancer owes.
    fn run_of(status: u16, body: &str) -> Self {
        Observed {
            consecutive: CONSECUTIVE,
            last: Some((status, body.to_string())),
        }
    }
}

/// Poll the published address until it answers `status` with `expected` [`CONSECUTIVE`] times in
/// a row, and answer what was seen.
async fn serves(published: &str, path: &str, status: u16, expected: &str) -> Observed {
    let started = Instant::now();
    let mut consecutive = 0usize;
    loop {
        let last = dialled(published, path).await;
        if last
            .as_ref()
            .is_some_and(|(code, body)| *code == status && body == expected)
        {
            consecutive += 1;
            if consecutive >= CONSECUTIVE {
                return Observed { consecutive, last };
            }
        } else {
            consecutive = 0;
        }
        if started.elapsed() >= DEADLINE {
            return Observed { consecutive, last };
        }
        tokio::time::sleep(SPACING).await;
    }
}

/// The stack a client writes the SAME estate with when it lets CloudFormation choose the
/// Availability Zones and the resource names — the canonical public-subnet form: the zones come
/// from `Fn::GetAZs` through `Fn::Select`, each subnet is associated with the route table that
/// carries the default route, the security group's rule is a resource of its own, and nothing but
/// the rules' own bodies is named by the template.
///
/// Its NAME is as long as the stack names a deployment really carries — a scenario's own
/// identifier — because the name CloudFormation generates for a resource the template names
/// nowhere opens with the stack's name: a bound the generated name has to be fitted to is only
/// broken by a stack whose name leaves no room, and this one does not.
const CANONICAL_STACK: &str = "deploy-elbv2-rule-update-tg-replace-deletion-protection";

/// The template of [`CANONICAL_STACK`].
fn canonical_template() -> String {
    format!(
        concat!(
            "Resources:\n",
            "  Vpc:\n",
            "    Type: AWS::EC2::VPC\n",
            "    Properties:\n",
            "      CidrBlock: 10.21.0.0/16\n",
            "  Igw:\n",
            "    Type: AWS::EC2::InternetGateway\n",
            "  IgwAttachment:\n",
            "    Type: AWS::EC2::VPCGatewayAttachment\n",
            "    Properties:\n",
            "      VpcId: !Ref Vpc\n",
            "      InternetGatewayId: !Ref Igw\n",
            "  SubnetA:\n",
            "    Type: AWS::EC2::Subnet\n",
            "    Properties:\n",
            "      VpcId: !Ref Vpc\n",
            "      CidrBlock: 10.21.1.0/24\n",
            "      AvailabilityZone: !Select [0, !GetAZs '']\n",
            "      MapPublicIpOnLaunch: true\n",
            "  SubnetB:\n",
            "    Type: AWS::EC2::Subnet\n",
            "    Properties:\n",
            "      VpcId: !Ref Vpc\n",
            "      CidrBlock: 10.21.2.0/24\n",
            "      AvailabilityZone: !Select [1, !GetAZs '']\n",
            "      MapPublicIpOnLaunch: true\n",
            "  RouteTable:\n",
            "    Type: AWS::EC2::RouteTable\n",
            "    Properties:\n",
            "      VpcId: !Ref Vpc\n",
            "  DefaultRoute:\n",
            "    Type: AWS::EC2::Route\n",
            "    DependsOn: IgwAttachment\n",
            "    Properties:\n",
            "      RouteTableId: !Ref RouteTable\n",
            "      DestinationCidrBlock: 0.0.0.0/0\n",
            "      GatewayId: !Ref Igw\n",
            "  SubnetARouteTable:\n",
            "    Type: AWS::EC2::SubnetRouteTableAssociation\n",
            "    Properties:\n",
            "      SubnetId: !Ref SubnetA\n",
            "      RouteTableId: !Ref RouteTable\n",
            "  SubnetBRouteTable:\n",
            "    Type: AWS::EC2::SubnetRouteTableAssociation\n",
            "    Properties:\n",
            "      SubnetId: !Ref SubnetB\n",
            "      RouteTableId: !Ref RouteTable\n",
            "  Sg:\n",
            "    Type: AWS::EC2::SecurityGroup\n",
            "    Properties:\n",
            "      GroupDescription: the group the load balancer is placed in\n",
            "      VpcId: !Ref Vpc\n",
            "  SgIngress:\n",
            "    Type: AWS::EC2::SecurityGroupIngress\n",
            "    Properties:\n",
            "      GroupId: !Ref Sg\n",
            "      IpProtocol: tcp\n",
            "      FromPort: 80\n",
            "      ToPort: 80\n",
            "      CidrIp: 0.0.0.0/0\n",
            "  Alb:\n",
            "    Type: AWS::ElasticLoadBalancingV2::LoadBalancer\n",
            "    DependsOn: IgwAttachment\n",
            "    Properties:\n",
            "      Type: application\n",
            "      Scheme: internet-facing\n",
            "      Subnets:\n",
            "        - !Ref SubnetA\n",
            "        - !Ref SubnetB\n",
            "      SecurityGroups:\n",
            "        - !Ref Sg\n",
            "  Targets:\n",
            "    Type: AWS::ElasticLoadBalancingV2::TargetGroup\n",
            "    Properties:\n",
            "      Port: 80\n",
            "      Protocol: HTTP\n",
            "      VpcId: !Ref Vpc\n",
            "      HealthCheckPath: /health\n",
            "  Listener:\n",
            "    Type: AWS::ElasticLoadBalancingV2::Listener\n",
            "    Properties:\n",
            "      LoadBalancerArn: !Ref Alb\n",
            "      Port: 80\n",
            "      Protocol: HTTP\n",
            "      DefaultActions:\n",
            "        - Type: forward\n",
            "          TargetGroupArn: !Ref Targets\n",
            "{first}",
            "{second}",
            "Outputs:\n",
            "  AlbDns:\n",
            "    Value: !GetAtt Alb.DNSName\n",
            "  AlbName:\n",
            "    Value: !GetAtt Alb.LoadBalancerName\n",
            "  TargetGroupName:\n",
            "    Value: !GetAtt Targets.TargetGroupName\n",
            "  ListenerArn:\n",
            "    Value: !Ref Listener\n",
        ),
        first = rule_of("RuleA", 10, CREATED_BODY),
        second = rule_of("RuleB", 50, OTHER_BODY),
    )
}

/// RULE (the create half of the module's rule, over the canonical form a client writes the same
/// estate in): a stack whose zones come from `Fn::GetAZs`, whose subnets are associated with the
/// route table carrying the default route, whose security-group rule is a resource of its own and
/// which names no load balancer, target group or listener reaches `CREATE_COMPLETE`, and the
/// address it publishes answers out of the rules it declared.
///
/// The name CloudFormation generates for a resource the template names nowhere opens with the
/// STACK's name, and it has to be a name the owning service accepts: Elastic Load Balancing holds
/// a load balancer's and a target group's name to 32 characters, so a stack named after the
/// deployment it is (longer than that on its own) must still produce names that service creates
/// rather than refuses.
#[tokio::test]
async fn the_canonical_public_subnet_estate_settles_and_serves() {
    let router = router();
    let case = "the canonical public-subnet estate";
    let (status_code, body) =
        create_stack(&router, CANONICAL_STACK, &canonical_template(), &[]).await;
    assert_eq!(
        status_code, 200,
        "case {case:?}: CreateStack must answer 200, got {status_code} {body}"
    );
    let described = settled(&router, case, CANONICAL_STACK).await;
    assert_eq!(
        xml_text(&described, "StackStatus").as_deref(),
        Some(status::CREATE_COMPLETE),
        "case {case:?}: the stack must reach CREATE_COMPLETE, got {described}"
    );
    let values = outputs_of(case, &described);
    let published = output(case, &values, "AlbDns");
    let listener_arn = output(case, &values, "ListenerArn");
    // The names the stack generated are names the owning service holds the resources under, so
    // each one is within the bound that service publishes for it.
    for (key, generated) in [
        ("LoadBalancerName", output(case, &values, "AlbName")),
        ("TargetGroupName", output(case, &values, "TargetGroupName")),
    ] {
        assert!(
            !generated.is_empty() && generated.chars().count() <= ELB_NAME_MAX_CHARACTERS,
            "case {case:?}: expected the generated {key} to be within \
             {ELB_NAME_MAX_CHARACTERS} characters, got {generated:?} \
             ({} characters)",
            generated.chars().count()
        );
        assert!(
            !generated.starts_with('-') && !generated.ends_with('-'),
            "case {case:?}: expected the generated {key} to begin and end with an alphanumeric, \
             got {generated:?}"
        );
    }
    let rules = rules_of(&router, case, &listener_arn).await;
    assert!(
        rules
            .iter()
            .any(|(_arn, priority, body)| priority == "10" && body == CREATED_BODY)
            && rules
                .iter()
                .any(|(_arn, priority, body)| priority == "50" && body == OTHER_BODY),
        "case {case:?}: expected both declared rules on the listener, got {rules:?}"
    );
    assert_eq!(
        serves(&published, MATCHED_PATH, 200, CREATED_BODY).await,
        Observed::run_of(200, CREATED_BODY),
        "case {case:?}: expected {published:?} to answer {CREATED_BODY:?} at {MATCHED_PATH:?}"
    );
    assert_eq!(
        serves(
            &published,
            UNMATCHED_PATH,
            NO_HEALTHY_TARGET,
            NO_HEALTHY_TARGET_BODY
        )
        .await,
        Observed::run_of(NO_HEALTHY_TARGET, NO_HEALTHY_TARGET_BODY),
        "case {case:?}: expected {published:?} to answer {NO_HEALTHY_TARGET} at {UNMATCHED_PATH:?}"
    );
}

/// Every rule the listener holds, as (`RuleArn`, `Priority`, `MessageBody`) triples.
async fn rules_of(    router: &MultiServiceRouter,
    case: &str,
    listener_arn: &str,
) -> Vec<(String, String, String)> {
    let (status_code, described) =
        elbv2(router, "DescribeRules", &[member("ListenerArn", listener_arn)]).await;
    assert_eq!(
        status_code, 200,
        "case {case:?}: DescribeRules on {listener_arn:?} must answer 200, got {status_code} \
         {described}"
    );
    crate::stack_lifecycle::list_members(&described, "Rules")
        .iter()
        .map(|rule| {
            (
                xml_text(rule, "RuleArn").unwrap_or_default(),
                xml_text(rule, "Priority").unwrap_or_default(),
                xml_text(rule, "MessageBody").unwrap_or_default(),
            )
        })
        .collect()
}

/// Update the stack to `deployment` and answer the status it settled at.
async fn update_to(router: &MultiServiceRouter, case: &str, deployment: &Deployment) -> String {
    let (status_code, body) = call(
        router,
        "UpdateStack",
        &[
            member("StackName", STACK),
            member("TemplateBody", &template_of(deployment)),
        ],
    )
    .await;
    assert_eq!(
        status_code, 200,
        "case {case:?}: UpdateStack must answer 200, got {status_code} {body}"
    );
    let described = settled(router, case, STACK).await;
    xml_text(&described, "StackStatus").unwrap_or_default()
}

/// RULE: see the module docs.
#[tokio::test]
async fn a_stacks_load_balancing_estate_settles_on_every_operation() {
    let router = router();
    let case = "the deployed estate";
    let created = Deployment {
        first_priority: 10,
        first_body: CREATED_BODY,
        target_group_name: "replace-protect-tg",
        protected: None,
    };
    let (status_code, body) = create_stack(&router, STACK, &template_of(&created), &[]).await;
    assert_eq!(
        status_code, 200,
        "case {case:?}: CreateStack must answer 200, got {status_code} {body}"
    );
    let described = settled(&router, case, STACK).await;
    assert_eq!(
        xml_text(&described, "StackStatus").as_deref(),
        Some(status::CREATE_COMPLETE),
        "case {case:?}: the stack must reach CREATE_COMPLETE, got {described}"
    );
    let values = outputs_of(case, &described);
    let published = output(case, &values, "AlbDns");
    let listener_arn = output(case, &values, "ListenerArn");
    let rule_arn = output(case, &values, "RuleAArn");
    let first_group = output(case, &values, "TargetGroupArn");
    let load_balancer_arn = output(case, &values, "AlbArn");

    // The deployed configuration, read at the published address: the lower priority number wins
    // the shared path, and the default `forward` to an empty group answers 503.
    assert_eq!(
        serves(&published, MATCHED_PATH, 200, CREATED_BODY).await,
        Observed::run_of(200, CREATED_BODY),
        "case {case:?}: expected {published:?} to answer {CREATED_BODY:?} at {MATCHED_PATH:?}"
    );
    assert_eq!(
        serves(
            &published,
            UNMATCHED_PATH,
            NO_HEALTHY_TARGET,
            NO_HEALTHY_TARGET_BODY
        )
        .await,
        Observed::run_of(NO_HEALTHY_TARGET, NO_HEALTHY_TARGET_BODY),
        "case {case:?}: expected {published:?} to answer {NO_HEALTHY_TARGET} at \
         {UNMATCHED_PATH:?}, the default action's empty target group"
    );
    // The same reads a client with a SESSION takes: five requests on ONE connection, each
    // answered by the framing its head states.
    assert_eq!(
        kept_alive(&published, MATCHED_PATH, CONSECUTIVE).await,
        vec![(200, CREATED_BODY.to_string()); CONSECUTIVE],
        "case {case:?}: expected every request of one kept-alive connection to be answered"
    );

    // LEG 2 — the in-place rule update: the same rule, a new priority and a new body.
    let case = "the in-place rule update";
    let updated = Deployment {
        first_priority: 5,
        first_body: UPDATED_BODY,
        target_group_name: "replace-protect-tg",
        protected: None,
    };
    let reported = update_to(&router, case, &updated).await;
    assert_eq!(
        reported, status::UPDATE_COMPLETE,
        "case {case:?}: expected the update to be applied, got {reported:?}"
    );
    let rules = rules_of(&router, case, &listener_arn).await;
    assert!(
        rules
            .iter()
            .any(|(arn, priority, body)| arn == &rule_arn && priority == "5" && body == UPDATED_BODY),
        "case {case:?}: expected the SAME rule at priority 5 rendering {UPDATED_BODY:?}, got \
         {rules:?}"
    );
    assert_eq!(
        serves(&published, MATCHED_PATH, 200, UPDATED_BODY).await,
        Observed::run_of(200, UPDATED_BODY),
        "case {case:?}: expected {published:?} to serve the updated body"
    );

    // LEG 3 — the target group's name changes, which replaces the group.
    let case = "the replaced target group";
    let replaced = Deployment {
        first_priority: 5,
        first_body: UPDATED_BODY,
        target_group_name: "replace-protect-tg-2",
        protected: None,
    };
    let reported = update_to(&router, case, &replaced).await;
    assert_eq!(
        reported, status::UPDATE_COMPLETE,
        "case {case:?}: expected the replacement to be applied, got {reported:?}"
    );
    let described = describe_stack(&router, STACK).await.1;
    let values = outputs_of(case, &described);
    let second_group = output(case, &values, "TargetGroupArn");
    assert_ne!(
        second_group, first_group,
        "case {case:?}: a name change replaces the group, so the stack must publish a new ARN"
    );
    assert_eq!(
        output(case, &values, "ListenerArn"),
        listener_arn,
        "case {case:?}: the listener is updated in place, not replaced"
    );
    let (status_code, body) = elbv2(
        &router,
        "DescribeListeners",
        &[member("ListenerArns.member.1", &listener_arn)],
    )
    .await;
    assert_eq!(
        (status_code, xml_text(&body, "TargetGroupArn")),
        (200, Some(second_group.clone())),
        "case {case:?}: the listener's default action must forward to the replacement group, got \
         {status_code} {body}"
    );
    let (status_code, body) = elbv2(
        &router,
        "DescribeTargetGroups",
        &[member("TargetGroupArns.member.1", &first_group)],
    )
    .await;
    assert_eq!(
        (status_code, xml_text(&body, "Code").unwrap_or_default()),
        (400, "TargetGroupNotFound".to_string()),
        "case {case:?}: the superseded group must be gone, got {status_code} {body}"
    );
    assert_eq!(
        xml_text(&body, "Message").unwrap_or_default(),
        "One or more target groups not found",
        "case {case:?}: the refusal wording, got {body}"
    );
    // The live answer survives the replacement: the rules still answer their path, and the
    // default action's new, empty group still answers 503.
    assert_eq!(
        serves(&published, MATCHED_PATH, 200, UPDATED_BODY).await,
        Observed::run_of(200, UPDATED_BODY),
        "case {case:?}: expected {published:?} to go on serving the updated body"
    );
    assert_eq!(
        serves(
            &published,
            UNMATCHED_PATH,
            NO_HEALTHY_TARGET,
            NO_HEALTHY_TARGET_BODY
        )
        .await,
        Observed::run_of(NO_HEALTHY_TARGET, NO_HEALTHY_TARGET_BODY),
        "case {case:?}: expected the replacement group to answer {NO_HEALTHY_TARGET} at \
         {UNMATCHED_PATH:?}"
    );

    // LEG 4 — deletion protection: the delete is refused, and the stack says so.
    let case = "the protected delete";
    let protected = Deployment {
        first_priority: 5,
        first_body: UPDATED_BODY,
        target_group_name: "replace-protect-tg-2",
        protected: Some(true),
    };
    let reported = update_to(&router, case, &protected).await;
    assert_eq!(
        reported, status::UPDATE_COMPLETE,
        "case {case:?}: expected the attribute write to be applied, got {reported:?}"
    );
    let (status_code, body) = call(&router, "DeleteStack", &[member("StackName", STACK)]).await;
    assert_eq!(
        status_code, 200,
        "case {case:?}: DeleteStack must answer 200, got {status_code} {body}"
    );
    let described = settled(&router, case, STACK).await;
    assert_eq!(
        xml_text(&described, "StackStatus").as_deref(),
        Some(status::DELETE_FAILED),
        "case {case:?}: a refused resource deletion leaves the stack DELETE_FAILED, got \
         {described}"
    );
    let reason = resource_event_reason(&router, STACK, "Alb", resource_status::DELETE_FAILED).await;
    assert!(
        !reason.is_empty(),
        "case {case:?}: the Alb resource must report why its deletion failed"
    );
    let (status_code, body) = elbv2(
        &router,
        "DescribeLoadBalancers",
        &[member("LoadBalancerArns.member.1", &load_balancer_arn)],
    )
    .await;
    assert_eq!(
        (status_code, xml_text(&body, "Code").unwrap_or_default()),
        (200, "active".to_string()),
        "case {case:?}: the protected load balancer is still there and still active, got \
         {status_code} {body}"
    );

    // …and the stack admits no update while it is in that state.
    let stack_id = xml_text(&described, "StackId").unwrap_or_default();
    let (status_code, body) = call(
        &router,
        "UpdateStack",
        &[
            member("StackName", STACK),
            member("TemplateBody", &template_of(&protected)),
        ],
    )
    .await;
    assert_eq!(
        (status_code, xml_text(&body, "Code").unwrap_or_default()),
        (400, "ValidationError".to_string()),
        "case {case:?}: expected the update to be refused, got {status_code} {body}"
    );
    assert_eq!(
        xml_text(&body, "Message").unwrap_or_default(),
        format!("Stack:{stack_id} is in DELETE_FAILED state and can not be updated."),
        "case {case:?}: the refusal wording, got {body}"
    );

    // LEG 5 — the protection cleared through the owning service, and the retried delete.
    let case = "the retried delete";
    let (status_code, body) = elbv2(
        &router,
        "ModifyLoadBalancerAttributes",
        &[
            member("LoadBalancerArn", &load_balancer_arn),
            member("Attributes.member.1.Key", "deletion_protection.enabled"),
            member("Attributes.member.1.Value", "false"),
        ],
    )
    .await;
    assert_eq!(
        status_code, 200,
        "case {case:?}: ModifyLoadBalancerAttributes must answer 200, got {status_code} {body}"
    );
    let (status_code, body) = call(&router, "DeleteStack", &[member("StackName", STACK)]).await;
    assert_eq!(
        status_code, 200,
        "case {case:?}: DeleteStack must answer 200, got {status_code} {body}"
    );
    // The waiter a client drives a deleted stack with polls it by its STACK ID: "deleted
    // stacks are only reported by their stack id", so that is what must report the status the
    // deletion settled on.
    let described = settled(&router, case, &stack_id).await;
    assert_eq!(
        xml_text(&described, "StackStatus").as_deref(),
        Some(status::DELETE_COMPLETE),
        "case {case:?}: expected the retried delete to report DELETE_COMPLETE for {stack_id:?}, \
         got {described:?}"
    );
    let (status_code, body) = elbv2(
        &router,
        "DescribeLoadBalancers",
        &[member("LoadBalancerArns.member.1", &load_balancer_arn)],
    )
    .await;
    assert_eq!(
        (status_code, xml_text(&body, "Code").unwrap_or_default()),
        (400, "LoadBalancerNotFound".to_string()),
        "case {case:?}: the load balancer must be gone, got {status_code} {body}"
    );
    assert_eq!(
        xml_text(&body, "Message").unwrap_or_default(),
        "One or more load balancers not found",
        "case {case:?}: the refusal wording, got {body}"
    );
    let (status_code, body) = elbv2(
        &router,
        "DescribeTargetGroups",
        &[member("TargetGroupArns.member.1", &second_group)],
    )
    .await;
    assert_eq!(
        (status_code, xml_text(&body, "Code").unwrap_or_default()),
        (400, "TargetGroupNotFound".to_string()),
        "case {case:?}: the target group must be gone, got {status_code} {body}"
    );
}
