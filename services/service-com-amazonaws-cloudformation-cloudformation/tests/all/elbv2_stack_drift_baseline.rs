// SPDX-License-Identifier: CC0-1.0

//! The drift BASELINE of a freshly deployed Elastic Load Balancing v2 stack: what a detection
//! says about resources nothing has touched outside CloudFormation.
//!
//! **The rule under test.** A drift detection compares each covered resource with the properties
//! the template declared, so a resource the owning service still reports as declared is
//! `IN_SYNC` — and a stack every one of whose resources is such is `IN_SYNC` with
//! `DriftedStackResourceCount` 0, whatever shape its declarations take and whatever else
//! happened in the account meanwhile (another stack of the same shape rolling back included).
//! Only a change made to a resource OUTSIDE the stack makes that one resource `MODIFIED`,
//! carrying one `PropertyDifference` for the leaf the two sides disagree about, and putting the
//! value back makes the next detection report the stack `IN_SYNC` again.
//!
//! Why it matters: a stack reported `DRIFTED` the moment it finished deploying tells a client its
//! estate does not match its template when it does. A pipeline, a compliance report or a
//! remediation run that gates on `IN_SYNC` is then blocked permanently, and a real out-of-band
//! change cannot be told apart from that permanent noise — the signal carries no information.
//!
//! The rows differ along what the rule generalises over rather than repeating one recorded case:
//! the SHAPE of the declarations the baseline is read over — a listener and rules that answer
//! fixed responses beside a load balancer declaring an attribute collection, a security group and
//! a name of its own, against one whose name the service generates and whose listener forwards to
//! a declared target group, against an internally placed load balancer with a single rule at the
//! top of the priority range — and, for each, WHICH resource and which KIND of property the one
//! out-of-band change is made to: a load balancer attribute (a second call of the owning
//! service), a subnet's own boolean member, and a rule's priority (which is `SetRulePriorities`,
//! a member of no modify call).

use crate::ec2_network_stack_drift::{
    drift_report, modify_subnet_attribute, physical_id, record_of, settled_detection, Difference,
};
use crate::elbv2_resource_provisioning::poll_to_terminal;
use crate::stack_lifecycle::{create_stack, elbv2, member, router, xml_text};
use service_com_amazonaws_cloudformation_cloudformation::state::{
    drift::difference_type, drift_detection_status, resource_drift_status, status,
    DRIFT_STATUS_DRIFTED, DRIFT_STATUS_IN_SYNC,
};
use smithy_server_runtime::MultiServiceRouter;

/// The load balancer attribute one row declares and changes outside the stack:
/// "idle_timeout.timeout_seconds - The idle timeout value, in seconds", an Application Load
/// Balancer attribute of `ModifyLoadBalancerAttributes`.
pub(crate) const IDLE_TIMEOUT: &str = "idle_timeout.timeout_seconds";

/// The value the templates here declare that attribute at.
pub(crate) const DECLARED_IDLE_TIMEOUT: &str = "120";

/// The subnet member one row declares and changes outside the stack: a property of
/// `AWS::EC2::Subnet` that is also a member of `ModifySubnetAttribute`, reported back by
/// `DescribeSubnets` under the same name.
const MAP_PUBLIC_IP: &str = "MapPublicIpOnLaunch";

/// The highest priority a rule may evaluate at (`RulePriority` range 1..50000,
/// `smithy_query(query="operation",operation="CreateRule")`), which one row declares its only
/// rule at.
const TOP_PRIORITY: &str = "50000";

/// The shape of the declarations one row's baseline is read over.
///
/// `pub(crate)`: the sibling suite that reads the same baseline after CloudFormation ITSELF
/// changed the stack ([`crate::elbv2_fixed_response_stack_drift_baseline`]) deploys one of these
/// shapes, so the two suites cannot talk about different estates.
pub(crate) enum Shape {
    /// A named, internet-facing load balancer declaring an attribute collection and a security
    /// group, a listener whose default action is a fixed response, and two rules whose actions
    /// are fixed responses, at distinct priorities.
    FixedResponseRules,
    /// A load balancer whose name the owning service generates, carrying tags, beside a declared
    /// target group its listener forwards to, in subnets declaring a boolean member of their own.
    GeneratedNameForward,
    /// An internally placed load balancer with one rule, at the top of the priority range.
    InternalSingleRule,
}

/// What one row changes outside the stack, on the resource the row names.
enum Change {
    /// One entry of the load balancer's attribute collection, set through
    /// `ModifyLoadBalancerAttributes`.
    LoadBalancerAttribute {
        key: &'static str,
        declared: &'static str,
        changed: &'static str,
    },
    /// One boolean member of a subnet, set through `ModifySubnetAttribute`.
    SubnetAttribute {
        attribute: &'static str,
        declared: bool,
        changed: bool,
    },
    /// A rule moved to another priority, through `SetRulePriorities`.
    RulePriority {
        declared: &'static str,
        changed: &'static str,
    },
}

impl Change {
    /// The one difference the change must be reported as: the fully-qualified path of the leaf
    /// the two sides disagree about, the template's value, the service's value, and the kind of
    /// difference.
    fn difference(&self) -> Difference {
        let not_equal = difference_type::NOT_EQUAL.to_string();
        match self {
            // The entry the declaration states the attribute in is the first of the collection it
            // declares, so the leaf that differs is that entry's own value.
            Change::LoadBalancerAttribute {
                declared, changed, ..
            } => (
                "/LoadBalancerAttributes/0/Value".to_string(),
                (*declared).to_string(),
                (*changed).to_string(),
                not_equal,
            ),
            Change::SubnetAttribute {
                attribute,
                declared,
                changed,
            } => (
                format!("/{attribute}"),
                declared.to_string(),
                changed.to_string(),
                not_equal,
            ),
            Change::RulePriority { declared, changed } => (
                "/Priority".to_string(),
                (*declared).to_string(),
                (*changed).to_string(),
                not_equal,
            ),
        }
    }
}

/// One row: the stack it deploys, the shape of its declarations, the logical ids it declares, and
/// the one change made to it outside the stack.
struct Row {
    case: &'static str,
    stack: &'static str,
    /// The first two octets every address block of this row's network is written from, so each
    /// row's network is its own.
    network: &'static str,
    shape: Shape,
    /// The priorities the row's rules are declared at, one per rule its shape carries.
    priorities: &'static [&'static str],
    /// Every logical id the row's template declares, which is what a report may name and nothing
    /// else.
    declared: &'static [&'static str],
    /// The resource the out-of-band change is made to.
    changed_logical_id: &'static str,
    change: Change,
    /// Whether another stack of the same shape, whose two rules collide on one priority, is
    /// deployed and rolled back between the two baseline reads.
    rolled_back_neighbour: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "a named internet-facing load balancer, an attribute collection, and two \
               fixed-response rules",
        stack: "elbv2-base-fixed",
        network: "10.21",
        shape: Shape::FixedResponseRules,
        priorities: &["10", "20"],
        declared: &[
            "Vpc",
            "Igw",
            "IgwAttachment",
            "SubnetA",
            "SubnetB",
            "Sg",
            "Alb",
            "Listener",
            "FirstRule",
            "SecondRule",
        ],
        changed_logical_id: "Alb",
        change: Change::LoadBalancerAttribute {
            key: IDLE_TIMEOUT,
            declared: DECLARED_IDLE_TIMEOUT,
            changed: "90",
        },
        rolled_back_neighbour: true,
    },
    Row {
        case: "a service-named load balancer forwarding to a declared target group",
        stack: "elbv2-base-forward",
        network: "10.23",
        shape: Shape::GeneratedNameForward,
        priorities: &["10"],
        declared: &[
            "Vpc",
            "Igw",
            "IgwAttachment",
            "SubnetA",
            "SubnetB",
            "Routes",
            "Alb",
            "Targets",
            "Listener",
            "FirstRule",
        ],
        changed_logical_id: "SubnetA",
        change: Change::SubnetAttribute {
            attribute: MAP_PUBLIC_IP,
            declared: true,
            changed: false,
        },
        rolled_back_neighbour: false,
    },
    Row {
        case: "an internally placed load balancer with one rule at the top of the priority range",
        stack: "elbv2-base-internal",
        network: "10.24",
        shape: Shape::InternalSingleRule,
        priorities: &[TOP_PRIORITY],
        declared: &[
            "Vpc",
            "Igw",
            "IgwAttachment",
            "SubnetA",
            "SubnetB",
            "Alb",
            "Listener",
            "FirstRule",
        ],
        changed_logical_id: "FirstRule",
        change: Change::RulePriority {
            declared: TOP_PRIORITY,
            changed: "1",
        },
        rolled_back_neighbour: false,
    },
];

/// The stack the one colliding neighbour is deployed as, and the network it is written from.
const NEIGHBOUR_STACK: &str = "elbv2-base-collides";
const NEIGHBOUR_NETWORK: &str = "10.22";

/// The network a row's load balancer is placed in: a VPC, an internet gateway with its
/// attachment, and two subnets in two Availability Zones, which is what an Application Load
/// Balancer is placed across. `subnet_members` are the extra properties each subnet declares.
fn network(row_network: &str, subnet_members: &str) -> String {
    format!(
        "  Vpc:
    Type: AWS::EC2::VPC
    Properties:
      CidrBlock: {row_network}.0.0/16
  Igw:
    Type: AWS::EC2::InternetGateway
  IgwAttachment:
    Type: AWS::EC2::VPCGatewayAttachment
    Properties:
      VpcId: !Ref Vpc
      InternetGatewayId: !Ref Igw
  SubnetA:
    Type: AWS::EC2::Subnet
    Properties:
      VpcId: !Ref Vpc
      CidrBlock: {row_network}.1.0/24
      AvailabilityZone: us-east-1a
{subnet_members}  SubnetB:
    Type: AWS::EC2::Subnet
    Properties:
      VpcId: !Ref Vpc
      CidrBlock: {row_network}.2.0/24
      AvailabilityZone: us-east-1b
{subnet_members}"
    )
}

/// One listener rule declaration whose action is a fixed response.
fn fixed_response_rule(logical_id: &str, priority: &str, path: &str, body: &str) -> String {
    format!(
        "  {logical_id}:
    Type: AWS::ElasticLoadBalancingV2::ListenerRule
    Properties:
      ListenerArn: !Ref Listener
      Priority: {priority}
      Conditions:
        - Field: path-pattern
          Values:
            - {path}
      Actions:
        - Type: fixed-response
          FixedResponseConfig:
            StatusCode: \"200\"
            ContentType: text/plain
            MessageBody: {body}
"
    )
}

/// The template one deployment is made from: the shape of its declarations, the stack it names
/// its resources after, the network it is written from, the priorities its rules take and the
/// idle timeout its load balancer declares.
///
/// `pub(crate)` for the reason [`Shape`] is.
pub(crate) fn template(
    shape: &Shape,
    stack: &str,
    row_network: &str,
    priorities: &[&str],
    idle_timeout: &str,
) -> String {
    let mut template = String::from("Resources:\n");
    match shape {
        Shape::FixedResponseRules => {
            template.push_str(&network(row_network, ""));
            template.push_str(&format!(
                "  Sg:
    Type: AWS::EC2::SecurityGroup
    Properties:
      GroupDescription: the group the load balancer is placed in
      VpcId: !Ref Vpc
      SecurityGroupIngress:
        - IpProtocol: tcp
          FromPort: 80
          ToPort: 80
          CidrIp: 0.0.0.0/0
  Alb:
    Type: AWS::ElasticLoadBalancingV2::LoadBalancer
    Properties:
      Name: {stack}-alb
      Type: application
      Scheme: internet-facing
      Subnets:
        - !Ref SubnetA
        - !Ref SubnetB
      SecurityGroups:
        - !Ref Sg
      LoadBalancerAttributes:
        - Key: {IDLE_TIMEOUT}
          Value: '{idle_timeout}'
  Listener:
    Type: AWS::ElasticLoadBalancingV2::Listener
    Properties:
      LoadBalancerArn: !Ref Alb
      Port: 80
      Protocol: HTTP
      DefaultActions:
        - Type: fixed-response
          FixedResponseConfig:
            StatusCode: \"404\"
            ContentType: text/plain
            MessageBody: no-match
"
            ));
            template.push_str(&fixed_response_rule(
                "FirstRule",
                priorities[0],
                "/first",
                "first",
            ));
            template.push_str(&fixed_response_rule(
                "SecondRule",
                priorities[1],
                "/second",
                "other",
            ));
        }
        Shape::GeneratedNameForward => {
            template.push_str(&network(
                row_network,
                &format!("      {MAP_PUBLIC_IP}: true\n"),
            ));
            template.push_str(&format!(
                "  Routes:
    Type: AWS::EC2::RouteTable
    Properties:
      VpcId: !Ref Vpc
  Alb:
    Type: AWS::ElasticLoadBalancingV2::LoadBalancer
    Properties:
      Type: application
      Scheme: internet-facing
      Subnets:
        - !Ref SubnetA
        - !Ref SubnetB
      Tags:
        - Key: app
          Value: shop
  Targets:
    Type: AWS::ElasticLoadBalancingV2::TargetGroup
    Properties:
      Name: {stack}-tg
      Port: 80
      Protocol: HTTP
      TargetType: ip
      VpcId: !Ref Vpc
      HealthCheckPath: /health
  Listener:
    Type: AWS::ElasticLoadBalancingV2::Listener
    Properties:
      LoadBalancerArn: !Ref Alb
      Port: 80
      Protocol: HTTP
      DefaultActions:
        - Type: forward
          TargetGroupArn: !Ref Targets
  FirstRule:
    Type: AWS::ElasticLoadBalancingV2::ListenerRule
    Properties:
      ListenerArn: !Ref Listener
      Priority: {priority}
      Conditions:
        - Field: path-pattern
          Values:
            - /first
      Actions:
        - Type: forward
          TargetGroupArn: !Ref Targets
",
                priority = priorities[0],
            ));
        }
        Shape::InternalSingleRule => {
            template.push_str(&network(row_network, ""));
            template.push_str(
                "  Alb:
    Type: AWS::ElasticLoadBalancingV2::LoadBalancer
    Properties:
      Type: application
      Scheme: internal
      Subnets:
        - !Ref SubnetA
        - !Ref SubnetB
  Listener:
    Type: AWS::ElasticLoadBalancingV2::Listener
    Properties:
      LoadBalancerArn: !Ref Alb
      Port: 80
      Protocol: HTTP
      DefaultActions:
        - Type: fixed-response
          FixedResponseConfig:
            StatusCode: \"404\"
            ContentType: text/plain
            MessageBody: no-match
",
            );
            template.push_str(&fixed_response_rule(
                "FirstRule",
                priorities[0],
                "/first",
                "first",
            ));
        }
    }
    template
}

/// What one resource of a report must say, for the row that changed it.
struct ExpectedDrift<'report> {
    logical_id: &'report str,
    differences: &'report [Difference],
}

/// Hold one settled detection over `row`'s stack to the verdict and the per-resource report the
/// rule requires: every resource the report names is one the template declares, every one but the
/// changed resource is `IN_SYNC`, and the stack-level verdict and count follow from that.
async fn assert_detection(
    case: &str,
    router: &MultiServiceRouter,
    row: &Row,
    drifted: Option<ExpectedDrift<'_>>,
) {
    let (detection, stack_drift, count) = settled_detection(case, router, row.stack).await;
    assert_eq!(
        detection,
        drift_detection_status::DETECTION_COMPLETE,
        "case {case:?}: expected the detection to complete, got {detection:?}"
    );
    let report = drift_report(case, router, row.stack).await;
    let rendered: Vec<String> = report
        .iter()
        .map(|(id, record)| format!("{id}={} {:?}", record.status, record.differences))
        .collect();
    let (wanted_status, wanted_count) = match drifted {
        Some(_) => (DRIFT_STATUS_DRIFTED, "1"),
        None => (DRIFT_STATUS_IN_SYNC, "0"),
    };
    assert_eq!(
        stack_drift, wanted_status,
        "case {case:?}: expected the stack to report {wanted_status}, got {stack_drift:?}; its \
         report: {rendered:?}"
    );
    assert_eq!(
        count, wanted_count,
        "case {case:?}: expected {wanted_count} drifted resource(s), got {count:?}; its report: \
         {rendered:?}"
    );

    let named: Vec<&str> = report.iter().map(|(id, _)| id.as_str()).collect();
    for logical_id in &named {
        assert!(
            row.declared.contains(logical_id),
            "case {case:?}: expected only declared resources in the report, got {logical_id:?}"
        );
    }
    // The resources of the owning service this suite is about are COMPARED rather than left out
    // of the check, so an IN_SYNC verdict is one the comparison really reached.
    for logical_id in ["Alb", "Listener", "FirstRule"] {
        assert!(
            named.contains(&logical_id),
            "case {case:?}: expected {logical_id} to be checked, got {named:?}"
        );
    }

    let changed = drifted.as_ref().map(|wanted| wanted.logical_id);
    for (logical_id, record) in &report {
        if Some(logical_id.as_str()) == changed {
            continue;
        }
        assert_eq!(
            record.status,
            resource_drift_status::IN_SYNC,
            "case {case:?}: expected {logical_id} to match its declaration, got {status:?} with \
             {differences:?}; the whole report: {rendered:?}",
            status = record.status,
            differences = record.differences,
        );
    }

    if let Some(ExpectedDrift {
        logical_id,
        differences,
    }) = drifted
    {
        let record = record_of(case, &report, logical_id);
        assert_eq!(
            record.status,
            resource_drift_status::MODIFIED,
            "case {case:?}: expected {logical_id} to be MODIFIED, got {status:?} with {found:?}",
            status = record.status,
            found = record.differences,
        );
        assert_eq!(
            record.differences, differences,
            "case {case:?}: expected exactly {differences:?} for {logical_id}, got {found:?}",
            found = record.differences,
        );
    }
}

/// Drive one Elastic Load Balancing write and hold it to an accepted answer: a change an operator
/// makes outside the stack is a call that really went through, or the row proves nothing.
async fn write(case: &str, router: &MultiServiceRouter, action: &str, form: &[(String, String)]) {
    let (status_code, body) = elbv2(router, action, form).await;
    assert_eq!(
        status_code, 200,
        "case {case:?}: {action} must answer 200, got {status_code} {body}"
    );
}

/// Make the row's change, or put it back: `restoring` says which of the two values the resource is
/// left holding.
async fn apply(
    case: &str,
    router: &MultiServiceRouter,
    change: &Change,
    resource_id: &str,
    restoring: bool,
) {
    match change {
        Change::LoadBalancerAttribute {
            key,
            declared,
            changed,
        } => {
            let value = if restoring { declared } else { changed };
            write(
                case,
                router,
                "ModifyLoadBalancerAttributes",
                &[
                    member("LoadBalancerArn", resource_id),
                    member("Attributes.member.1.Key", key),
                    member("Attributes.member.1.Value", value),
                ],
            )
            .await;
        }
        Change::SubnetAttribute {
            attribute,
            declared,
            changed,
        } => {
            let value = if restoring { *declared } else { *changed };
            modify_subnet_attribute(case, router, resource_id, attribute, value).await;
        }
        Change::RulePriority { declared, changed } => {
            let value = if restoring { declared } else { changed };
            write(
                case,
                router,
                "SetRulePriorities",
                &[
                    member("RulePriorities.member.1.RuleArn", resource_id),
                    member("RulePriorities.member.1.Priority", value),
                ],
            )
            .await;
        }
    }
}

/// Deploy one stack from `body` and hold it to the status it must settle in.
async fn deploy(case: &str, router: &MultiServiceRouter, stack: &str, body: &str, expected: &str) {
    let (status_code, answered) = create_stack(router, stack, body, &[]).await;
    assert_eq!(
        status_code, 200,
        "case {case:?}: CreateStack({stack}) must answer 200, got {status_code} {answered}"
    );
    let described = poll_to_terminal(router, case, stack).await;
    let settled = xml_text(&described, "StackStatus").unwrap_or_default();
    assert_eq!(
        settled, expected,
        "case {case:?}: expected {stack} to settle in {expected}, got {settled:?} from \
         {described}"
    );
}

/// A freshly deployed stack of these types detects `IN_SYNC` with nothing drifted, and the one
/// resource an out-of-band change is made to is the one the next detection reports.
#[tokio::test]
async fn a_freshly_deployed_elbv2_stack_detects_in_sync_until_something_changes_outside_it() {
    let router = router();
    for row in ROWS {
        let case = row.case;
        deploy(
            case,
            &router,
            row.stack,
            &template(
                &row.shape,
                row.stack,
                row.network,
                row.priorities,
                DECLARED_IDLE_TIMEOUT,
            ),
            status::CREATE_COMPLETE,
        )
        .await;

        assert_detection(&format!("{case} — as deployed"), &router, row, None).await;

        if row.rolled_back_neighbour {
            // Another stack whose two rules ask for ONE priority is refused by the owning service
            // and rolled back. Nothing of this stack was touched by it, so its baseline is
            // unmoved.
            deploy(
                &format!("{case} — the colliding neighbour"),
                &router,
                NEIGHBOUR_STACK,
                &template(
                    &Shape::FixedResponseRules,
                    NEIGHBOUR_STACK,
                    NEIGHBOUR_NETWORK,
                    &[row.priorities[0], row.priorities[0]],
                    DECLARED_IDLE_TIMEOUT,
                ),
                status::ROLLBACK_COMPLETE,
            )
            .await;
            assert_detection(
                &format!("{case} — after a neighbouring stack rolled back"),
                &router,
                row,
                None,
            )
            .await;
        }

        // One change made outside the stack, in the service that owns the resource.
        let changed = physical_id(case, &router, row.stack, row.changed_logical_id).await;
        apply(case, &router, &row.change, &changed, false).await;
        let differences = vec![row.change.difference()];
        assert_detection(
            &format!("{case} — changed outside the stack"),
            &router,
            row,
            Some(ExpectedDrift {
                logical_id: row.changed_logical_id,
                differences: differences.as_slice(),
            }),
        )
        .await;

        // Put the value back: the next detection reads the owning service again rather than
        // latching what the last one found.
        apply(case, &router, &row.change, &changed, true).await;
        assert_detection(&format!("{case} — put back"), &router, row, None).await;
    }
}
