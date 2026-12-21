// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the whole subnet-mapping scenario a client walks a firewall through:
//! the refusal that keeps its last mapping, the mapping changes that are allowed, and the
//! teardown that follows them.
//!
//! RULE under test: **every subnet-mapping call and the firewall's deletion answer from this
//! service's own records, at once** — a `DisassociateSubnets` that would leave the firewall
//! with no subnet mapping is refused with HTTP 400 `InvalidRequestException` and changes
//! nothing, every other mapping change takes effect immediately, and each firewall endpoint an
//! accepted change or the delete removes is deleted in Amazon EC2, so the subnets and the VPC
//! the firewall used stop being held and can be deleted. No call in that walk waits on
//! anything: the next one can be made as soon as the previous one answered.
//!
//! Amazon EC2 is mounted beside Network Firewall on one engine because the VPC, the subnets
//! and the firewall endpoints are ITS resources: the ids asserted on are the ids EC2 minted,
//! and whether the dependency a firewall endpoint puts on a subnet is released is EC2's own
//! `DeleteSubnet`/`DeleteVpc` answer.
//!
//! The firewall is named by `FirewallArn` throughout, the way a client that created it names
//! it, so the walk exercises the ARN side of "you must specify the ARN or the name".
//!
//! The tests are tables: each row is one input in the class the rule covers, and every
//! assertion names its row and the actual value.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use crate::harness::{availability_zones, error_code, error_message, string_at, Harness};

/// The fixed text of the refusal that keeps a firewall's last subnet mapping, with the
/// request's own `SubnetIds` filling the parameter brackets.
fn last_mapping_message(named: &[String]) -> String {
    format!(
        "availability zone subnet(s) cannot be removed as firewall must have at least one \
         subnet mapping, parameter: [{named}]",
        named = named.join(", "),
    )
}

/// One VPC with one subnet per entry of `subnet_cidrs`, each in an Availability Zone of its
/// own, created through Amazon EC2's own API; every id is the one EC2 minted.
async fn create_network(
    ec2: &::aws_sdk_ec2::Client,
    case: &str,
    vpc_cidr: &str,
    subnet_cidrs: &[&str],
) -> (String, Vec<String>) {
    let created = ec2
        .create_vpc()
        .cidr_block(vpc_cidr)
        .send()
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: EC2 must create {vpc_cidr}: {error:?}"));
    let vpc_id = created
        .vpc()
        .and_then(::aws_sdk_ec2::types::Vpc::vpc_id)
        .unwrap_or_else(|| panic!("case {case:?}: CreateVpc must report the VPC it minted"))
        .to_string();

    let zones = availability_zones(ec2, case).await;
    assert!(
        subnet_cidrs.len() <= zones.len(),
        "case {case:?}: expected at most one subnet per Availability Zone, {count} subnets \
         against the zones {zones:?}",
        count = subnet_cidrs.len()
    );
    let mut subnet_ids = Vec::with_capacity(subnet_cidrs.len());
    for (cidr, zone) in subnet_cidrs.iter().zip(&zones) {
        let created = ec2
            .create_subnet()
            .vpc_id(&vpc_id)
            .cidr_block(*cidr)
            .availability_zone(zone)
            .send()
            .await
            .unwrap_or_else(|error| {
                panic!("case {case:?}: EC2 must create the subnet {cidr}: {error:?}")
            });
        subnet_ids.push(
            created
                .subnet()
                .and_then(::aws_sdk_ec2::types::Subnet::subnet_id)
                .unwrap_or_else(|| {
                    panic!("case {case:?}: CreateSubnet must report the subnet it minted")
                })
                .to_string(),
        );
    }
    (vpc_id, subnet_ids)
}

/// The VPC endpoint ids Amazon EC2 holds in `vpc_id`.
async fn endpoint_ids_in_vpc(
    ec2: &::aws_sdk_ec2::Client,
    case: &str,
    vpc_id: &str,
) -> BTreeSet<String> {
    let by_vpc = ::aws_sdk_ec2::types::Filter::builder()
        .name("vpc-id")
        .values(vpc_id.to_string())
        .build();
    let described = ec2
        .describe_vpc_endpoints()
        .filters(by_vpc)
        .send()
        .await
        .unwrap_or_else(|error| {
            panic!("case {case:?}: EC2 must report the endpoints of {vpc_id}: {error:?}")
        });
    described
        .vpc_endpoints()
        .iter()
        .filter_map(|endpoint| endpoint.vpc_endpoint_id().map(str::to_string))
        .collect()
}

/// The subnet ids a `DescribeFirewall` response reports as the firewall's mappings.
fn mapped_subnets(described: &Value) -> Vec<String> {
    described["Firewall"]["SubnetMappings"]
        .as_array()
        .unwrap_or_else(|| panic!("expected Firewall.SubnetMappings in {described:?}"))
        .iter()
        .map(|mapping| string_at(mapping, &["SubnetId"]).to_string())
        .collect()
}

/// The firewall endpoint each attachment of a `DescribeFirewall` response reports, keyed by
/// the subnet it sits in.
fn attached_endpoints(described: &Value) -> Vec<(String, String)> {
    described["FirewallStatus"]["SyncStates"]
        .as_object()
        .unwrap_or_else(|| panic!("expected FirewallStatus.SyncStates in {described:?}"))
        .values()
        .map(|sync_state| {
            (
                string_at(sync_state, &["Attachment", "SubnetId"]).to_string(),
                string_at(sync_state, &["Attachment", "EndpointId"]).to_string(),
            )
        })
        .collect()
}

/// `DescribeFirewall` by ARN, which must be served.
async fn describe(harness: &Harness, firewall_arn: &str) -> Value {
    harness
        .ok("DescribeFirewall", &json!({ "FirewallArn": firewall_arn }))
        .await
}

/// Assert that `DisassociateSubnets` naming `named` is refused for emptying the mapping set,
/// and that it changed nothing.
///
/// The request carries the `UpdateToken` the firewall currently reports, the way a client that
/// read the firewall before changing it does: the optimistic lock is satisfied, so what the
/// call answers is the mapping rule and not the token.
async fn assert_last_mapping_refusal(
    harness: &Harness,
    case: &str,
    firewall_arn: &str,
    named: &[String],
) {
    let read = describe(harness, firewall_arn).await;
    let before = mapped_subnets(&read);
    let token = string_at(&read, &["UpdateToken"]).to_string();
    let (status, body) = harness
        .call(
            "DisassociateSubnets",
            &json!({
                "FirewallArn": firewall_arn,
                "SubnetIds": named,
                "UpdateToken": token,
            }),
        )
        .await;
    assert_eq!(
        status, 400,
        "case {case:?}: removing {named:?} would empty the mapping set, expected HTTP 400, got \
         {status} with body {body:?}"
    );
    assert_eq!(
        error_code(&body),
        "InvalidRequestException",
        "case {case:?}: removing {named:?}: expected InvalidRequestException, got {body:?}"
    );
    assert_eq!(
        error_message(&body),
        last_mapping_message(named),
        "case {case:?}: removing {named:?}: unexpected message"
    );
    let after = mapped_subnets(&describe(harness, firewall_arn).await);
    assert_eq!(
        after, before,
        "case {case:?}: the refusal must leave the mappings {before:?} as they were, got {after:?}"
    );
}

/// RULE: a firewall keeps at least one subnet mapping — a `DisassociateSubnets` that would
/// remove every mapping it has is refused with `InvalidRequestException` and the message AWS
/// words for it, and performs nothing — while every mapping change that leaves one behind is
/// served at once, takes the firewall endpoints it removed out of Amazon EC2, and leaves the
/// subnets and the VPC deletable once the firewall itself is gone.
///
/// The table spans what the rule generalises over: HOW MANY mappings the firewall carries when
/// the removal is attempted (one, two, three), HOW MANY subnet ids the refused request names
/// (one, and every mapping at once), WHICH mapping is removed by the accepted call, and the
/// subnet ids and address ranges themselves, each row owning its own VPC.
#[tokio::test]
async fn a_firewalls_last_subnet_mapping_cannot_be_removed_and_the_rest_of_the_walk_completes() {
    struct Case {
        label: &'static str,
        vpc_cidr: &'static str,
        /// The firewall is created on the FIRST subnet; the others are added by
        /// `AssociateSubnets`.
        subnet_cidrs: &'static [&'static str],
    }
    let cases = [
        Case {
            label: "one mapping, one subnet added",
            vpc_cidr: "10.90.0.0/16",
            subnet_cidrs: &["10.90.1.0/24", "10.90.2.0/24"],
        },
        Case {
            label: "one mapping, two subnets added",
            vpc_cidr: "10.91.0.0/16",
            subnet_cidrs: &["10.91.8.0/24", "10.91.9.0/24", "10.91.10.0/24"],
        },
    ];

    for case in cases {
        let harness = Harness::with_ec2();
        let ec2 = harness.ec2();
        let label = case.label;
        let (vpc_id, subnet_ids) =
            create_network(&ec2, label, case.vpc_cidr, case.subnet_cidrs).await;

        let policy_arn = harness.shared_policy("last-subnet-policy").await;
        let created = harness
            .ok(
                "CreateFirewall",
                &json!({
                    "FirewallName": "last-subnet-fw",
                    "FirewallPolicyArn": policy_arn,
                    "VpcId": vpc_id,
                    "SubnetMappings": [{ "SubnetId": subnet_ids[0] }],
                    "DeleteProtection": false,
                    "SubnetChangeProtection": false,
                    "FirewallPolicyChangeProtection": false,
                }),
            )
            .await;
        let firewall_arn = string_at(&created, &["Firewall", "FirewallArn"]).to_string();

        // The one mapping the firewall was created with cannot be taken away.
        assert_last_mapping_refusal(&harness, label, &firewall_arn, &subnet_ids[..1]).await;

        // The firewall endpoint of that mapping is still the one Amazon EC2 holds for it, so
        // the refusal took nothing away there either.
        let described = describe(&harness, &firewall_arn).await;
        let attached = attached_endpoints(&described);
        let held = endpoint_ids_in_vpc(&ec2, label, &vpc_id).await;
        for (subnet_id, endpoint_id) in &attached {
            assert!(
                held.contains(endpoint_id),
                "case {label:?}: Amazon EC2 must still hold {endpoint_id} for {subnet_id}, it \
                 holds {held:?}"
            );
        }

        // The positive control: with the other subnets mapped as well, the first mapping goes.
        let added: Vec<Value> = subnet_ids[1..]
            .iter()
            .map(|subnet_id| json!({ "SubnetId": subnet_id }))
            .collect();
        harness
            .ok(
                "AssociateSubnets",
                &json!({ "FirewallArn": firewall_arn, "SubnetMappings": added }),
            )
            .await;

        // Naming every mapping it now has is refused the same way, listing them all.
        let all_mapped = mapped_subnets(&describe(&harness, &firewall_arn).await);
        assert_last_mapping_refusal(&harness, label, &firewall_arn, &all_mapped).await;

        let endpoint_of_first = attached
            .iter()
            .find(|(subnet_id, _)| subnet_id == &subnet_ids[0])
            .map(|(_, endpoint_id)| endpoint_id.clone())
            .unwrap_or_else(|| panic!("case {label:?}: expected an attachment in {subnet_ids:?}"));
        let token = string_at(&describe(&harness, &firewall_arn).await, &["UpdateToken"])
            .to_string();
        let disassociated = harness
            .ok(
                "DisassociateSubnets",
                &json!({
                    "FirewallArn": firewall_arn,
                    "SubnetIds": [subnet_ids[0]],
                    "UpdateToken": token,
                }),
            )
            .await;
        let left: Vec<String> = disassociated["SubnetMappings"]
            .as_array()
            .unwrap_or_else(|| panic!("case {label:?}: expected SubnetMappings in {disassociated:?}"))
            .iter()
            .map(|mapping| string_at(mapping, &["SubnetId"]).to_string())
            .collect();
        assert_eq!(
            left,
            subnet_ids[1..].to_vec(),
            "case {label:?}: expected only the subnets that were added to remain mapped"
        );
        assert_eq!(
            mapped_subnets(&describe(&harness, &firewall_arn).await),
            left,
            "case {label:?}: DescribeFirewall must report what the disassociation left"
        );
        let held = endpoint_ids_in_vpc(&ec2, label, &vpc_id).await;
        assert!(
            !held.contains(&endpoint_of_first),
            "case {label:?}: the endpoint {endpoint_of_first} of the removed mapping must be \
             gone from Amazon EC2, it holds {held:?}"
        );

        // Down to one mapping again, the last one is protected again.
        let remaining = mapped_subnets(&describe(&harness, &firewall_arn).await);
        if remaining.len() == 1 {
            assert_last_mapping_refusal(&harness, label, &firewall_arn, &remaining).await;
        }

        // And the teardown converges: the firewall goes, stops resolving, its policy is free,
        // and the subnets and the VPC are no longer held by any firewall endpoint.
        harness
            .ok("DeleteFirewall", &json!({ "FirewallArn": firewall_arn }))
            .await;
        let (status, body) = harness
            .call("DescribeFirewall", &json!({ "FirewallArn": firewall_arn }))
            .await;
        assert_eq!(
            status, 400,
            "case {label:?}: a deleted firewall must stop resolving, got {status} with {body:?}"
        );
        assert_eq!(
            error_code(&body),
            "ResourceNotFoundException",
            "case {label:?}: expected ResourceNotFoundException for the deleted firewall, got \
             {body:?}"
        );
        harness
            .ok(
                "DeleteFirewallPolicy",
                &json!({ "FirewallPolicyArn": policy_arn }),
            )
            .await;
        let held = endpoint_ids_in_vpc(&ec2, label, &vpc_id).await;
        assert!(
            held.is_empty(),
            "case {label:?}: the deleted firewall must take every endpoint of {vpc_id} with it, \
             Amazon EC2 holds {held:?}"
        );
        for subnet_id in &subnet_ids {
            ec2.delete_subnet()
                .subnet_id(subnet_id)
                .send()
                .await
                .unwrap_or_else(|error| {
                    panic!(
                        "case {label:?}: nothing must hold {subnet_id} once the firewall is \
                         gone: {error:?}"
                    )
                });
        }
        ec2.delete_vpc()
            .vpc_id(&vpc_id)
            .send()
            .await
            .unwrap_or_else(|error| {
                panic!("case {label:?}: nothing must hold {vpc_id} any more: {error:?}")
            });
    }
}
