// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for the two bounds of `ApplySecurityGroupsToClientVpnTargetNetwork` that
//! are facts of the request rather than of one recorded call: HOW MANY groups one call may
//! apply, and WHICH records the applied groups are written onto. Driven over the wire the
//! service actually speaks: `ec2Query`, through the crate's shared [`super::ec2_query`]
//! harness.
//!
//! The rules under test are:
//!
//! 1. UP TO FIVE DISTINCT GROUPS GOVERN ONE ASSOCIATION: "up to 5 security groups can be
//!    applied to an associated target network"
//!    (`ApplySecurityGroupsToClientVpnTargetNetworkRequest$SecurityGroupIds`, read with
//!    `smithy_query(query="doc",shape="ApplySecurityGroupsToClientVpnTargetNetworkRequest",
//!    member="SecurityGroupIds")`), and the ceiling counts GROUPS, not ids — one group named
//!    twice is one group applied — so a request naming more distinct groups than that is
//!    refused and applies nothing.
//! 2. THE GROUPS ARE WRITTEN WHERE THE REQUEST POINTS AND NOWHERE ELSE: onto the endpoint the
//!    request names and onto the associations of that endpoint in the VPC it names, so another
//!    VPC's association of the same endpoint, and another endpoint's association in that same
//!    VPC, keep the groups they hold.
//!
//! The rows differ along what each rule generalises over — how many distinct groups a call
//! names and how often it repeats each (rule 1), and which endpoint and VPC a record belongs
//! to (rule 2) — so no row is the specification.
//!
//! What a call still resolves, and what it answers for a dry run, is covered by
//! [`super::client_vpn_target_network_security_groups`]; applying groups before any association
//! exists by [`super::client_vpn_security_groups_before_any_association`].

use std::collections::{BTreeMap, BTreeSet};

use ec2::ops::types::ClientVpnEndpoint;
use ec2::state::{
    ClientVpnTargetNetworkSpec as TargetNetworkSpec, ComAmazonawsEc2Amazonec2State as Ec2State,
};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, error_code};
use super::wire::{child_text, document, set_items};

/// The Region every call here is signed for.
const REGION: &str = "us-west-2";

/// The ec2Query action under test.
const ACTION: &str = "ApplySecurityGroupsToClientVpnTargetNetwork";

/// The most DISTINCT security groups one call may apply: "up to 5 security groups can be
/// applied to an associated target network"
/// (`ApplySecurityGroupsToClientVpnTargetNetworkRequest$SecurityGroupIds`) — a documented
/// ceiling, so this suite tests it, one under it and one past it.
const CEILING: usize = 5;

/// One `(key, value)` request parameter.
fn p(key: &str, value: impl AsRef<str>) -> (String, String) {
    (key.to_string(), value.as_ref().to_string())
}

/// Create one VPC and answer its id.
async fn create_vpc(case: &str, router: &MultiServiceRouter, cidr: &str) -> String {
    let (status, body) = call(router, REGION, "CreateVpc", &[p("CidrBlock", cidr)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateVpc must succeed, got {status} with body {body}"
    );
    element(&body, "vpcId")
        .unwrap_or_else(|| panic!("case {case:?}: CreateVpc reported no vpc: {body}"))
}

/// Create one subnet of `vpc_id` and answer its id.
async fn create_subnet(case: &str, router: &MultiServiceRouter, vpc_id: &str, cidr: &str) -> String {
    let (status, body) = call(
        router,
        REGION,
        "CreateSubnet",
        &[p("VpcId", vpc_id), p("CidrBlock", cidr)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateSubnet must succeed, got {status} with body {body}"
    );
    element(&body, "subnetId")
        .unwrap_or_else(|| panic!("case {case:?}: CreateSubnet reported no subnet: {body}"))
}

/// Create one security group in `vpc_id` and answer its id.
async fn create_group(
    case: &str,
    router: &MultiServiceRouter,
    vpc_id: &str,
    group_name: &str,
) -> String {
    let (status, body) = call(
        router,
        REGION,
        "CreateSecurityGroup",
        &[
            p("GroupName", group_name),
            p("GroupDescription", "a group a Client VPN association may carry"),
            p("VpcId", vpc_id),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateSecurityGroup must succeed, got {status} with body {body}"
    );
    element(&body, "groupId")
        .unwrap_or_else(|| panic!("case {case:?}: CreateSecurityGroup reported no group: {body}"))
}

/// Write one Client VPN endpoint holding `groups`, the way `CreateClientVpnEndpoint` would,
/// and answer its id.
///
/// SEEDED rather than created over the wire because this suite is about which records an apply
/// writes, not about what a create reads: the store's own writer is what the create itself goes
/// through.
fn seed_endpoint(engine: &engine::InMemoryEngine, description: &str, groups: &[String]) -> String {
    engine
        .state::<Ec2State>()
        .lock()
        .insert_client_vpn_endpoint(ClientVpnEndpoint {
            description: Some(description.to_string()),
            client_cidr_block: Some("10.100.0.0/22".to_string()),
            security_group_ids: Some(groups.to_vec()),
            ..Default::default()
        })
        .expect("the store must take the Client VPN endpoint")
}

/// Associate `subnet_id` of `vpc_id` with `endpoint_id` holding `groups`, the way
/// `AssociateClientVpnTargetNetwork` would, and answer the association's id.
fn seed_association(
    engine: &engine::InMemoryEngine,
    endpoint_id: &str,
    vpc_id: &str,
    subnet_id: &str,
    groups: &[String],
) -> String {
    engine
        .state::<Ec2State>()
        .lock()
        .insert_client_vpn_target_network(TargetNetworkSpec {
            client_vpn_endpoint_id: endpoint_id.to_string(),
            target_network_id: Some(subnet_id.to_string()),
            vpc_id: Some(vpc_id.to_string()),
            security_groups: groups.to_vec(),
            ..Default::default()
        })
        .expect("the store must take the association")
        .association_id
        .expect("a stored association carries the id it was minted with")
}

/// Apply `group_ids` — in request order, repeats included — to `endpoint_id` in `vpc_id`, as
/// the call's status and body.
async fn apply(
    router: &MultiServiceRouter,
    endpoint_id: &str,
    vpc_id: &str,
    group_ids: &[String],
) -> (u16, String) {
    let mut params = vec![p("ClientVpnEndpointId", endpoint_id), p("VpcId", vpc_id)];
    for (nth, group) in group_ids.iter().enumerate() {
        params.push(p(&format!("SecurityGroupId.{}", nth + 1), group));
    }
    call(router, REGION, ACTION, &params).await
}

/// The security groups `DescribeClientVpnEndpoints` reports for one endpoint, as a set.
async fn endpoint_groups(
    case: &str,
    router: &MultiServiceRouter,
    endpoint_id: &str,
) -> BTreeSet<String> {
    let (status, body) = call(
        router,
        REGION,
        "DescribeClientVpnEndpoints",
        &[p("ClientVpnEndpointId.1", endpoint_id)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeClientVpnEndpoints must succeed, got {status} with body {body}"
    );
    let parsed = document(case, &body);
    parsed
        .descendants()
        .filter(|node| node.is_element() && child_text(*node, "clientVpnEndpointId").is_some())
        .flat_map(|endpoint| set_items(endpoint, "securityGroupIdSet"))
        .filter_map(|item| item.text().map(str::to_string))
        .collect()
}

/// The groups `DescribeClientVpnTargetNetworks` reports for one endpoint, keyed by the
/// association they govern — so a suite can tell one association's groups from another's.
async fn groups_by_association(
    case: &str,
    router: &MultiServiceRouter,
    endpoint_id: &str,
) -> BTreeMap<String, BTreeSet<String>> {
    let (status, body) = call(
        router,
        REGION,
        "DescribeClientVpnTargetNetworks",
        &[p("ClientVpnEndpointId", endpoint_id)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeClientVpnTargetNetworks must succeed, got {status} with body \
         {body}"
    );
    let parsed = document(case, &body);
    parsed
        .descendants()
        .filter(|node| node.is_element())
        .filter_map(|node| child_text(node, "associationId").map(|id| (id, node)))
        .map(|(association_id, node)| {
            let groups = set_items(node, "securityGroups")
                .into_iter()
                .filter_map(|item| item.text().map(str::to_string))
                .collect();
            (association_id, groups)
        })
        .collect()
}

/// Rule: up to five DISTINCT groups may be applied, the ceiling counts groups rather than ids
/// (a group named twice is one group applied), and a request naming more distinct groups than
/// that applies nothing.
#[tokio::test]
async fn the_documented_ceiling_counts_distinct_groups() {
    // `(case, how many distinct groups the call names, how often it repeats each, whether the
    // call is accepted)`.
    let rows: Vec<(&str, usize, usize, bool)> = vec![
        ("one group", 1, 1, true),
        ("one under the ceiling", CEILING - 1, 1, true),
        ("exactly the ceiling", CEILING, 1, true),
        ("one past the ceiling", CEILING + 1, 1, false),
        ("the ceiling, each group named twice", CEILING, 2, true),
        ("three groups, each named three times", 3, 3, true),
        ("two past the ceiling, each named twice", CEILING + 2, 2, false),
    ];

    for (case, distinct, repeats, accepted) in rows {
        let (router, engine) = super::ec2_query::emulator();
        let vpc_id = create_vpc(case, &router, "10.50.0.0/16").await;
        let subnet_id = create_subnet(case, &router, &vpc_id, "10.50.1.0/24").await;
        let held = create_group(case, &router, &vpc_id, "held-before-the-call").await;
        let endpoint_id =
            seed_endpoint(&engine, "the endpoint under test", std::slice::from_ref(&held));
        let association_id = seed_association(
            &engine,
            &endpoint_id,
            &vpc_id,
            &subnet_id,
            std::slice::from_ref(&held),
        );

        let mut groups: Vec<String> = Vec::new();
        for nth in 0..distinct {
            groups.push(create_group(case, &router, &vpc_id, &format!("applied-{nth}")).await);
        }
        // The ids the request carries: each group repeated `repeats` times, so the request may
        // be longer than the ceiling while naming no more groups than it allows.
        let named: Vec<String> = groups
            .iter()
            .flat_map(|group| std::iter::repeat_n(group.clone(), repeats))
            .collect();
        assert_eq!(
            named.len(),
            distinct * repeats,
            "case {case:?}: the request must carry {distinct} x {repeats} ids, got {}",
            named.len()
        );

        let (status, body) = apply(&router, &endpoint_id, &vpc_id, &named).await;
        let distinct_wanted: BTreeSet<String> = groups.iter().cloned().collect();
        let held_only: BTreeSet<String> = [held.clone()].into_iter().collect();
        if accepted {
            assert_eq!(
                status, 200,
                "case {case:?}: naming {distinct} distinct group(s) must succeed, got {status} \
                 with body {body}"
            );
            let answered: BTreeSet<String> = super::ec2_query::elements(&body, "item")
                .into_iter()
                .collect();
            assert_eq!(
                answered, distinct_wanted,
                "case {case:?}: the answer must carry the distinct groups applied, got \
                 {answered:?} in {body}"
            );
            assert_eq!(
                endpoint_groups(case, &router, &endpoint_id).await,
                distinct_wanted,
                "case {case:?}: the endpoint must report exactly the distinct groups applied"
            );
            let on_the_association = groups_by_association(case, &router, &endpoint_id).await;
            assert_eq!(
                on_the_association.get(&association_id),
                Some(&distinct_wanted),
                "case {case:?}: the association must report exactly the distinct groups \
                 applied, got {on_the_association:?}"
            );
        } else {
            assert_eq!(
                status, 400,
                "case {case:?}: naming {distinct} distinct group(s) must be refused, got \
                 {status} with body {body}"
            );
            let code = error_code(&body);
            assert_eq!(
                code, "InvalidParameterValue",
                "case {case:?}: expected InvalidParameterValue, got {code:?} in {body}"
            );
            assert_eq!(
                endpoint_groups(case, &router, &endpoint_id).await,
                held_only,
                "case {case:?}: a refused call must leave the endpoint's groups in force"
            );
            let on_the_association = groups_by_association(case, &router, &endpoint_id).await;
            assert_eq!(
                on_the_association.get(&association_id),
                Some(&held_only),
                "case {case:?}: a refused call must leave the association's groups in force, \
                 got {on_the_association:?}"
            );
        }
    }
}

/// Rule: the applied groups are written onto the endpoint the request names and onto that
/// endpoint's associations in the VPC it names, and onto nothing else — another VPC's
/// association of the same endpoint, and another endpoint's association in that same VPC, keep
/// the groups they hold.
#[tokio::test]
async fn the_groups_are_written_only_where_the_request_points() {
    let case = "the scope of one apply";
    let (router, engine) = super::ec2_query::emulator();
    let named_vpc = create_vpc(case, &router, "10.80.0.0/16").await;
    let other_vpc = create_vpc(case, &router, "10.81.0.0/16").await;
    let first_subnet = create_subnet(case, &router, &named_vpc, "10.80.1.0/24").await;
    let second_subnet = create_subnet(case, &router, &named_vpc, "10.80.2.0/24").await;
    let other_subnet = create_subnet(case, &router, &other_vpc, "10.81.1.0/24").await;
    let held_here = create_group(case, &router, &named_vpc, "held-in-the-named-vpc").await;
    let applied = create_group(case, &router, &named_vpc, "applied-by-the-call").await;
    let held_elsewhere = create_group(case, &router, &other_vpc, "held-in-another-vpc").await;

    let endpoint_id = seed_endpoint(
        &engine,
        "the endpoint the request names",
        std::slice::from_ref(&held_here),
    );
    let untouched_endpoint = seed_endpoint(
        &engine,
        "another endpoint of the same account",
        std::slice::from_ref(&held_here),
    );
    // TWO associations of the named endpoint in the named VPC: the rule is about every
    // association there, not about one.
    let first_here = seed_association(
        &engine,
        &endpoint_id,
        &named_vpc,
        &first_subnet,
        std::slice::from_ref(&held_here),
    );
    let second_here = seed_association(
        &engine,
        &endpoint_id,
        &named_vpc,
        &second_subnet,
        std::slice::from_ref(&held_here),
    );
    // The same endpoint, in a VPC the request does not name.
    let elsewhere = seed_association(
        &engine,
        &endpoint_id,
        &other_vpc,
        &other_subnet,
        std::slice::from_ref(&held_elsewhere),
    );
    // Another endpoint, in the VPC the request does name.
    let other_endpoints_here = seed_association(
        &engine,
        &untouched_endpoint,
        &named_vpc,
        &first_subnet,
        std::slice::from_ref(&held_here),
    );

    let (status, body) = apply(
        &router,
        &endpoint_id,
        &named_vpc,
        std::slice::from_ref(&applied),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the apply must succeed, got {status} with body {body}"
    );

    let applied_only: BTreeSet<String> = [applied.clone()].into_iter().collect();
    let held_here_only: BTreeSet<String> = [held_here.clone()].into_iter().collect();
    let held_elsewhere_only: BTreeSet<String> = [held_elsewhere.clone()].into_iter().collect();

    let on_the_named_endpoint = groups_by_association(case, &router, &endpoint_id).await;
    // `(what the association is, its id, the groups it must report)`.
    let wanted: Vec<(&str, &String, &BTreeSet<String>)> = vec![
        (
            "the first association in the named VPC",
            &first_here,
            &applied_only,
        ),
        (
            "the second association in the named VPC",
            &second_here,
            &applied_only,
        ),
        (
            "the same endpoint's association in another VPC",
            &elsewhere,
            &held_elsewhere_only,
        ),
    ];
    for (label, association_id, groups) in wanted {
        assert_eq!(
            on_the_named_endpoint.get(association_id),
            Some(groups),
            "case {case:?}: {label} must report {groups:?}, got {on_the_named_endpoint:?}"
        );
    }
    assert_eq!(
        endpoint_groups(case, &router, &endpoint_id).await,
        applied_only,
        "case {case:?}: the endpoint the request names must report the applied group"
    );

    let on_the_other_endpoint = groups_by_association(case, &router, &untouched_endpoint).await;
    assert_eq!(
        on_the_other_endpoint.get(&other_endpoints_here),
        Some(&held_here_only),
        "case {case:?}: another endpoint's association in the same VPC must keep its groups, \
         got {on_the_other_endpoint:?}"
    );
    assert_eq!(
        endpoint_groups(case, &router, &untouched_endpoint).await,
        held_here_only,
        "case {case:?}: another endpoint must keep the groups it holds"
    );
}
