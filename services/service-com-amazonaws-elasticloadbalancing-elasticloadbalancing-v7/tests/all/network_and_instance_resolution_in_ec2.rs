// SPDX-License-Identifier: CC0-1.0

//! The EC2 resources a Classic Elastic Load Balancing request names are resolved against
//! Amazon EC2, which owns them — end to end, against a live EC2 store on one engine.
//!
//! RULE: **a subnet, a security group and an instance are EC2's resources, so every id a
//! Classic load balancer request names is resolved against EC2 in the Region the request was
//! signed for. An id EC2 holds no such resource for names nothing: the request is refused with
//! the error the operation models for it — `SubnetNotFound` for a subnet,
//! `InvalidSecurityGroup` for a security group, `InvalidInstance` for an instance, each HTTP
//! 400 in this service's own awsQuery `ErrorResponse` — and NOTHING of the request takes
//! effect, so the load balancer's stored placement and registered set are left exactly as they
//! were. An id EC2 DOES hold a resource for is this service's own business again: the
//! placement is stored and what EC2 says about it (the subnet's zone, its VPC) is what the
//! describe reports.**
//!
//! This suite drives both halves of that rule over a TABLE, with Amazon EC2 mounted beside this
//! service on ONE shared engine ([`super::wire::emulator_with_ec2`], as the production router
//! mounts them): every id in an assertion is one EC2 handed out rather than one written here,
//! and every refusal is grounded in what EC2 itself answered. The rows span what the rule
//! generalises over — which resource is named (subnet, security group, instance), the FORM of
//! an id EC2 holds nothing for (EC2's 17-hexadecimal-digit form, its older 8-digit form, a
//! value that is no id at all), the operation that names it, and whether the unknown id travels
//! alone or beside one EC2 does hold.
//!
//! The wording of the relayed EC2 fault, over every fault an EC2 read can come back with, is
//! `relayed_network_fault_messages.rs` beside this suite; this one drives the refusals the
//! operations answer with against a real EC2 store, and what a resolved placement reports.

use super::wire::{
    call, ec2_call, emulator_with_ec2, find, kid_text, launch_instance, member_texts, members,
    param, parse, Wire,
};
use smithy_server_runtime::MultiServiceRouter;

/// The region every request below is signed for.
const REGION: &str = "us-west-2";

/// The load balancer the placement rows are driven over.
const LOAD_BALANCER: &str = "resolved-network-elb";

/// The modelled refusals, as this service's awsQuery envelope names them: `SubnetNotFound` is
/// `SubnetNotFoundException`'s own `awsQueryError` code, `InvalidSecurityGroup` is
/// `InvalidSecurityGroupException`'s and `InvalidInstance` is `InvalidEndPointException`'s.
const SUBNET_NOT_FOUND: &str = "SubnetNotFound";
const INVALID_SECURITY_GROUP: &str = "InvalidSecurityGroup";
const INVALID_INSTANCE: &str = "InvalidInstance";

/// The status all three are answered with.
const REFUSAL_STATUS: u16 = 400;

/// The ids EC2 holds nothing for, in the forms a caller may write one: EC2's current
/// 17-hexadecimal-digit form, its older 8-digit form, and a value that is no id at all.
fn unknown_forms(prefix: &str) -> Vec<(String, String)> {
    vec![
        (
            "the 17-digit id form".to_string(),
            format!("{prefix}-0a1b2c3d4e5f67890"),
        ),
        ("the 8-digit id form".to_string(), format!("{prefix}-1a2b3c4d")),
        ("a value that is no id at all".to_string(), "not-an-id".to_string()),
    ]
}

/// One id out of an EC2 answer: the first element named `tag`.
async fn ec2_id(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    params: &[(String, String)],
    tag: &str,
) -> String {
    let answer = ec2_call(router, REGION, action, params).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: {action} must answer 200, got {}",
        answer.body
    );
    find(&parse(&answer.body), tag)
        .and_then(super::wire::Element::text)
        .unwrap_or_else(|| panic!("case {case:?}: no {tag} in {}", answer.body))
        .to_string()
}

/// The network every row is placed in: one VPC, two subnets in two zones, two security groups.
struct Network {
    vpc: String,
    subnets: Vec<String>,
    zones: Vec<String>,
    groups: Vec<String>,
}

/// Seed that network through EC2's OWN API, so every id below is one EC2 minted.
async fn ec2_network(router: &MultiServiceRouter) -> Network {
    let vpc = ec2_id(
        router,
        "the estate",
        "CreateVpc",
        &[param("CidrBlock", "10.0.0.0/16")],
        "vpcId",
    )
    .await;
    let zones = vec!["us-west-2a".to_string(), "us-west-2b".to_string()];
    let mut subnets: Vec<String> = Vec::new();
    for (index, zone) in zones.iter().enumerate() {
        subnets.push(
            ec2_id(
                router,
                "the estate",
                "CreateSubnet",
                &[
                    param("VpcId", &vpc),
                    param("CidrBlock", &format!("10.0.{}.0/24", index + 1)),
                    param("AvailabilityZone", zone),
                ],
                "subnetId",
            )
            .await,
        );
    }
    let mut groups: Vec<String> = Vec::new();
    for index in 0..2 {
        groups.push(
            ec2_id(
                router,
                "the estate",
                "CreateSecurityGroup",
                &[
                    param("VpcId", &vpc),
                    param("GroupName", &format!("resolved-group-{index}")),
                    param("GroupDescription", "a group of this suite"),
                ],
                "groupId",
            )
            .await,
        );
    }
    Network {
        vpc,
        subnets,
        zones,
        groups,
    }
}

/// Create `name` placed in `subnet` with `group`.
fn create_params(name: &str, subnet: &str, group: Option<&str>) -> Vec<(String, String)> {
    let mut params = vec![
        param("LoadBalancerName", name),
        param("Listeners.member.1.Protocol", "HTTP"),
        param("Listeners.member.1.LoadBalancerPort", "80"),
        param("Listeners.member.1.InstancePort", "80"),
        param("Subnets.member.1", subnet),
    ];
    if let Some(group) = group {
        params.push(param("SecurityGroups.member.1", group));
    }
    params
}

/// What `DescribeLoadBalancers` reports for `name`: its subnets, zones, VPC and groups.
async fn reported(
    router: &MultiServiceRouter,
    name: &str,
) -> (Vec<String>, Vec<String>, Option<String>, Vec<String>) {
    let described = call(
        router,
        REGION,
        "DescribeLoadBalancers",
        &[param("LoadBalancerNames.member.1", name)],
    )
    .await;
    assert_eq!(
        described.status, 200,
        "the load balancer {name} must be describable, got {}",
        described.body
    );
    let document = parse(&described.body);
    let description = find(described.result(&document), "LoadBalancerDescriptions")
        .and_then(|list| list.children().next())
        .unwrap_or_else(|| panic!("no description in {}", described.body));
    (
        member_texts(description, "Subnets"),
        member_texts(description, "AvailabilityZones"),
        kid_text(description, "VPCId"),
        member_texts(description, "SecurityGroups"),
    )
}

/// One refusal row: the operation, the fields it carries and the code it must be refused with.
struct Refusal {
    case: String,
    action: &'static str,
    params: Vec<(String, String)>,
    code: &'static str,
}

#[tokio::test]
async fn every_network_resource_a_request_names_is_resolved_against_ec2() {
    let (router, _engine) = emulator_with_ec2();
    let network = ec2_network(&router).await;

    // A placement EC2 does hold: stored, and reported with what EC2 says about it.
    let created = call(
        &router,
        REGION,
        "CreateLoadBalancer",
        &create_params(
            LOAD_BALANCER,
            &network.subnets[0],
            Some(&network.groups[0]),
        ),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "a create naming EC2's own subnet must be accepted, got {} with {}",
        created.status, created.body
    );
    let placement = reported(&router, LOAD_BALANCER).await;
    assert_eq!(
        placement,
        (
            vec![network.subnets[0].clone()],
            vec![network.zones[0].clone()],
            Some(network.vpc.clone()),
            vec![network.groups[0].clone()],
        ),
        "a load balancer must report what EC2 says about its own network"
    );

    let mut rows: Vec<Refusal> = Vec::new();
    for (form, id) in unknown_forms("subnet") {
        rows.push(Refusal {
            case: format!("a create placed in a subnet EC2 does not hold, in {form}"),
            action: "CreateLoadBalancer",
            params: create_params("unknown-subnet-elb", &id, None),
            code: SUBNET_NOT_FOUND,
        });
        rows.push(Refusal {
            case: format!("an attach naming a subnet EC2 does not hold, in {form}"),
            action: "AttachLoadBalancerToSubnets",
            params: vec![
                param("LoadBalancerName", LOAD_BALANCER),
                param("Subnets.member.1", &id),
            ],
            code: SUBNET_NOT_FOUND,
        });
        rows.push(Refusal {
            case: format!("an attach naming one subnet EC2 holds beside one it does not, in {form}"),
            action: "AttachLoadBalancerToSubnets",
            params: vec![
                param("LoadBalancerName", LOAD_BALANCER),
                param("Subnets.member.1", &network.subnets[1]),
                param("Subnets.member.2", &id),
            ],
            code: SUBNET_NOT_FOUND,
        });
    }
    for (form, id) in unknown_forms("sg") {
        rows.push(Refusal {
            case: format!("a create naming a security group EC2 does not hold, in {form}"),
            action: "CreateLoadBalancer",
            params: create_params("unknown-group-elb", &network.subnets[0], Some(&id)),
            code: INVALID_SECURITY_GROUP,
        });
        rows.push(Refusal {
            case: format!("an apply naming a security group EC2 does not hold, in {form}"),
            action: "ApplySecurityGroupsToLoadBalancer",
            params: vec![
                param("LoadBalancerName", LOAD_BALANCER),
                param("SecurityGroups.member.1", &id),
            ],
            code: INVALID_SECURITY_GROUP,
        });
        rows.push(Refusal {
            case: format!("an apply naming one group EC2 holds beside one it does not, in {form}"),
            action: "ApplySecurityGroupsToLoadBalancer",
            params: vec![
                param("LoadBalancerName", LOAD_BALANCER),
                param("SecurityGroups.member.1", &network.groups[1]),
                param("SecurityGroups.member.2", &id),
            ],
            code: INVALID_SECURITY_GROUP,
        });
    }
    for row in &rows {
        let refused: Wire = call(&router, REGION, row.action, &row.params).await;
        assert_eq!(
            (refused.status, refused.error_code().as_str()),
            (REFUSAL_STATUS, row.code),
            "case {:?}: expected {} {}, got {} with {}",
            row.case,
            REFUSAL_STATUS,
            row.code,
            refused.status,
            refused.body
        );
        // And nothing the refused request named took effect: the placement is what it was.
        let after = reported(&router, LOAD_BALANCER).await;
        assert_eq!(
            after, placement,
            "case {:?}: the refused request must change nothing",
            row.case
        );
    }
}

/// The instance states one `DescribeInstanceHealth` answer carries, as `(id, state)` pairs.
async fn instance_health(router: &MultiServiceRouter, name: &str) -> Vec<(String, String)> {
    let described = call(
        router,
        REGION,
        "DescribeInstanceHealth",
        &[param("LoadBalancerName", name)],
    )
    .await;
    assert_eq!(
        described.status, 200,
        "DescribeInstanceHealth for {name} must answer 200, got {}",
        described.body
    );
    let document = parse(&described.body);
    members(described.result(&document), "InstanceStates")
        .into_iter()
        .map(|state| {
            (
                kid_text(state, "InstanceId").unwrap_or_default(),
                kid_text(state, "State").unwrap_or_default(),
            )
        })
        .collect()
}

#[tokio::test]
async fn every_instance_id_a_request_names_is_resolved_against_ec2() {
    const NAME: &str = "resolved-instances-elb";
    let (router, _engine) = emulator_with_ec2();
    let created = call(
        &router,
        REGION,
        "CreateLoadBalancer",
        &[
            param("LoadBalancerName", NAME),
            param("Listeners.member.1.Protocol", "HTTP"),
            param("Listeners.member.1.LoadBalancerPort", "80"),
            param("Listeners.member.1.InstancePort", "80"),
            param("AvailabilityZones.member.1", "us-west-2a"),
        ],
    )
    .await;
    assert_eq!(
        created.status, 200,
        "the fixture load balancer must be created, got {}",
        created.body
    );
    // An instance EC2 itself launched: the id below is one EC2 handed out.
    let instance = launch_instance(&router, REGION, "the backend").await;
    let registered = call(
        &router,
        REGION,
        "RegisterInstancesWithLoadBalancer",
        &[
            param("LoadBalancerName", NAME),
            param("Instances.member.1.InstanceId", &instance),
        ],
    )
    .await;
    assert_eq!(
        registered.status, 200,
        "an instance EC2 holds must be registerable, got {} with {}",
        registered.status, registered.body
    );
    let held: Vec<String> = instance_health(&router, NAME)
        .await
        .into_iter()
        .map(|(id, _state)| id)
        .collect();
    assert_eq!(
        held,
        vec![instance.clone()],
        "the registered instance must be reported"
    );

    for (form, id) in unknown_forms("i") {
        for action in [
            "RegisterInstancesWithLoadBalancer",
            "DeregisterInstancesFromLoadBalancer",
            "DescribeInstanceHealth",
        ] {
            let case = format!("{action} naming an instance EC2 does not hold, in {form}");
            let refused = call(
                &router,
                REGION,
                action,
                &[
                    param("LoadBalancerName", NAME),
                    param("Instances.member.1.InstanceId", &id),
                ],
            )
            .await;
            assert_eq!(
                (refused.status, refused.error_code().as_str()),
                (REFUSAL_STATUS, INVALID_INSTANCE),
                "case {case:?}: expected {REFUSAL_STATUS} {INVALID_INSTANCE}, got {} with {}",
                refused.status,
                refused.body
            );
            // The registered set is what it was: a refused request registers and deregisters
            // nothing.
            let after: Vec<String> = instance_health(&router, NAME)
                .await
                .into_iter()
                .map(|(held_id, _state)| held_id)
                .collect();
            assert_eq!(
                after,
                vec![instance.clone()],
                "case {case:?}: the refused request must change nothing"
            );
        }
        // The unknown id beside one EC2 DOES hold is the same refusal, and still writes
        // nothing.
        let case = format!("a register naming one instance EC2 holds beside one it does not, in {form}");
        let refused = call(
            &router,
            REGION,
            "RegisterInstancesWithLoadBalancer",
            &[
                param("LoadBalancerName", NAME),
                param("Instances.member.1.InstanceId", &instance),
                param("Instances.member.2.InstanceId", &id),
            ],
        )
        .await;
        assert_eq!(
            (refused.status, refused.error_code().as_str()),
            (REFUSAL_STATUS, INVALID_INSTANCE),
            "case {case:?}: expected {REFUSAL_STATUS} {INVALID_INSTANCE}, got {} with {}",
            refused.status,
            refused.body
        );
    }
}
