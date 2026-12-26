// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the LIVENESS of a firewall's subnet-mapping changes: every request
//! that reaches this service is answered, whatever else is in flight against the same
//! firewall at the same time.
//!
//! RULE under test: **every subnet-mapping call answers its own caller from this service's own
//! records, decided against the mapping set as it stands when that call is served** — several
//! `AssociateSubnets` / `DisassociateSubnets` against one firewall each get their own answer
//! rather than one of them being left without a verdict, exactly the call that would empty the
//! mapping set is refused with HTTP 400 `InvalidRequestException` and the message AWS words for
//! it, every call that leaves a mapping behind is served, and the firewall endpoint each removed
//! attachment carried is deleted in Amazon EC2, so nothing is left holding the subnet or the VPC.
//!
//! Amazon EC2 is mounted beside Network Firewall on one engine because the VPC, the subnets and
//! the firewall endpoints are ITS resources: the ids asserted on are the ids EC2 minted, and
//! whether the dependency a firewall endpoint puts on a subnet has been released is EC2's own
//! `DeleteSubnet` / `DeleteVpc` answer.
//!
//! The rows span what the rule generalises over: HOW MANY mapping changes are made at once
//! (two, three), HOW MANY mappings the firewall carries while they are made, and the subnet ids
//! and address ranges themselves, each row owning its own VPC.
//!
//! Nothing here waits for a clock: every call is awaited on a deadline far beyond what an
//! in-process call takes, which bounds a hang rather than timing one — what the assertions pin
//! is that an answer CAME, never how fast the host produced it.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};

use crate::harness::{error_code, error_message, string_at, vpc_with_subnets, Harness};

/// How long one call of this walk is given before it counts as never answered.
///
/// Orders of magnitude above what an in-process request takes, so it is a backstop for a call
/// that is not coming back and not a budget a healthy call can run out of.
const ANSWER_DEADLINE: Duration = Duration::from_secs(60);

/// The fixed text of the refusal that keeps a firewall's last subnet mapping, with the
/// request's own `SubnetIds` filling the parameter brackets.
fn last_mapping_message(named: &[String]) -> String {
    format!(
        "availability zone subnet(s) cannot be removed as firewall must have at least one \
         subnet mapping, parameter: [{named}]",
        named = named.join(", "),
    )
}

/// One answered call: the subnet the call named, its HTTP status and its body.
type Answer = (String, u16, Value);

/// Make every call of `requests` against the same firewall at once, and answer what each one
/// answered — in the order the requests were made, whichever order they were served in.
///
/// Each call is driven as its own task, so they are in flight together the way two clients
/// changing one firewall are; each is awaited on [`ANSWER_DEADLINE`], so a call that is never
/// answered fails its row instead of hanging the suite.
async fn answers_of(
    harness: &Arc<Harness>,
    case: &str,
    target: &'static str,
    requests: Vec<(String, Value)>,
) -> Vec<Answer> {
    let mut tasks = Vec::with_capacity(requests.len());
    for (subnet_id, body) in requests {
        let harness = Arc::clone(harness);
        tasks.push(tokio::spawn(async move {
            let (status, answered) = harness.call(target, &body).await;
            (subnet_id, status, answered)
        }));
    }
    let mut answers = Vec::with_capacity(tasks.len());
    for task in tasks {
        let answered = ::tokio::time::timeout(ANSWER_DEADLINE, task)
            .await
            .unwrap_or_else(|_| {
                panic!("case {case:?}: every {target} must be answered, one never was")
            })
            .unwrap_or_else(|error| panic!("case {case:?}: {target} did not answer: {error:?}"));
        answers.push(answered);
    }
    answers
}

/// The subnet ids a `SubnetMappings` list reports, in the order it reports them.
fn mappings_of(body: &Value, path: &[&str]) -> Vec<String> {
    let mut cursor = body;
    for step in path {
        cursor = cursor
            .get(step)
            .unwrap_or_else(|| panic!("expected {path:?} in {body:?}"));
    }
    cursor
        .as_array()
        .unwrap_or_else(|| panic!("expected {path:?} to be a list in {body:?}"))
        .iter()
        .map(|mapping| string_at(mapping, &["SubnetId"]).to_string())
        .collect()
}

/// `DescribeFirewall` by ARN, which must be served.
async fn describe(harness: &Harness, firewall_arn: &str) -> Value {
    harness
        .ok("DescribeFirewall", &json!({ "FirewallArn": firewall_arn }))
        .await
}

/// The firewall endpoint each attachment of a `DescribeFirewall` response reports.
fn attached_endpoints(described: &Value) -> BTreeSet<String> {
    described["FirewallStatus"]["SyncStates"]
        .as_object()
        .unwrap_or_else(|| panic!("expected FirewallStatus.SyncStates in {described:?}"))
        .values()
        .map(|sync_state| string_at(sync_state, &["Attachment", "EndpointId"]).to_string())
        .collect()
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

/// Create the policy and a firewall mapping `subnet_ids`, and answer the firewall's ARN.
async fn firewall_mapping(
    harness: &Harness,
    case: &str,
    vpc_id: &str,
    subnet_ids: &[String],
) -> String {
    let policy_arn = harness.shared_policy("concurrent-mapping-policy").await;
    let mappings: Vec<Value> = subnet_ids
        .iter()
        .map(|subnet_id| json!({ "SubnetId": subnet_id }))
        .collect();
    let created = harness
        .ok(
            "CreateFirewall",
            &json!({
                "FirewallName": "concurrent-mapping-fw",
                "FirewallPolicyArn": policy_arn,
                "VpcId": vpc_id,
                "SubnetMappings": mappings,
                "DeleteProtection": false,
                "SubnetChangeProtection": false,
                "FirewallPolicyChangeProtection": false,
            }),
        )
        .await;
    let reported = mappings_of(&created, &["Firewall", "SubnetMappings"]);
    assert_eq!(
        reported,
        subnet_ids.to_vec(),
        "case {case:?}: the firewall must be created mapping {subnet_ids:?}, it reports \
         {reported:?}"
    );
    string_at(&created, &["Firewall", "FirewallArn"]).to_string()
}

/// One row of the tables below: a VPC and the subnets a firewall's mappings are made in.
struct Case {
    label: &'static str,
    vpc_cidr: &'static str,
    subnet_cidrs: &'static [&'static str],
}

/// The rows, spanning how many mapping changes are in flight at once: two and three — each in
/// its own VPC, with its own address ranges, and one subnet per Availability Zone the way a
/// firewall's mappings have to be placed.
const CASES: &[Case] = &[
    Case {
        label: "two at once",
        vpc_cidr: "10.94.0.0/16",
        subnet_cidrs: &["10.94.1.0/24", "10.94.2.0/24"],
    },
    Case {
        label: "three at once",
        vpc_cidr: "10.95.0.0/16",
        subnet_cidrs: &["10.95.1.0/24", "10.95.2.0/24", "10.95.3.0/24"],
    },
];

/// RULE: every `DisassociateSubnets` in flight against one firewall is answered on its own, and
/// the at-least-one-mapping rule is applied to the set as it stands when each is served — so
/// exactly the one that would empty the set is refused with the message AWS words for it, every
/// other one is served, and each endpoint an accepted removal took away is deleted in Amazon
/// EC2, leaving the subnets and the VPC deletable once the firewall is gone.
#[tokio::test]
async fn concurrent_disassociations_are_each_answered_and_keep_one_mapping() {
    for case in CASES {
        let label = case.label;
        let harness = Arc::new(Harness::with_ec2());
        let ec2 = harness.ec2();
        let (vpc_id, subnet_ids) =
            vpc_with_subnets(&ec2, label, case.vpc_cidr, case.subnet_cidrs).await;
        let firewall_arn = firewall_mapping(&harness, label, &vpc_id, &subnet_ids).await;

        // Every mapping the firewall was created with carries an endpoint Amazon EC2 holds.
        let held = endpoint_ids_in_vpc(&ec2, label, &vpc_id).await;
        assert_eq!(
            held.len(),
            subnet_ids.len(),
            "case {label:?}: Amazon EC2 must hold one endpoint per mapping, it holds {held:?}"
        );

        // One removal per mapping, all in flight together: whichever order they are served in,
        // the last one to be served is the one that would leave the firewall with none.
        let requests: Vec<(String, Value)> = subnet_ids
            .iter()
            .map(|subnet_id| {
                (
                    subnet_id.clone(),
                    json!({ "FirewallArn": firewall_arn, "SubnetIds": [subnet_id] }),
                )
            })
            .collect();
        let answers = answers_of(&harness, label, "DisassociateSubnets", requests).await;

        let refused: Vec<&Answer> = answers.iter().filter(|(_, status, _)| *status != 200).collect();
        let served: Vec<&Answer> = answers.iter().filter(|(_, status, _)| *status == 200).collect();
        assert_eq!(
            refused.len(),
            1,
            "case {label:?}: exactly the removal that would empty the mapping set is refused, \
             these were refused: {refused:?}"
        );
        assert_eq!(
            served.len(),
            subnet_ids.len() - 1,
            "case {label:?}: every removal that leaves a mapping behind is served, these were \
             served: {served:?}"
        );

        let (refused_subnet, status, body) = refused[0];
        assert_eq!(
            *status, 400,
            "case {label:?}: removing the last mapping {refused_subnet} must answer HTTP 400, \
             got {status} with {body:?}"
        );
        assert_eq!(
            error_code(body),
            "InvalidRequestException",
            "case {label:?}: removing the last mapping {refused_subnet}: expected \
             InvalidRequestException, got {body:?}"
        );
        assert_eq!(
            error_message(body),
            last_mapping_message(::std::slice::from_ref(refused_subnet)),
            "case {label:?}: removing the last mapping {refused_subnet}: unexpected message"
        );

        // Each served removal answered the mapping set as it stood for it, so the sizes they
        // reported are every size between one and one short of the whole set: no two of them
        // were decided against the same state, and none reported an empty set.
        let mut reported_sizes: Vec<usize> = served
            .iter()
            .map(|(_, _, body)| mappings_of(body, &["SubnetMappings"]).len())
            .collect();
        reported_sizes.sort_unstable();
        let expected_sizes: Vec<usize> = (1..subnet_ids.len()).collect();
        assert_eq!(
            reported_sizes, expected_sizes,
            "case {label:?}: each served removal must report what it left behind, got \
             {reported_sizes:?}"
        );

        // The firewall is left with exactly the mapping whose removal was refused.
        let described = describe(&harness, &firewall_arn).await;
        let left = mappings_of(&described, &["Firewall", "SubnetMappings"]);
        assert_eq!(
            left,
            vec![refused_subnet.clone()],
            "case {label:?}: the firewall must keep only {refused_subnet}, it reports {left:?}"
        );
        // And Amazon EC2 holds exactly that mapping's endpoint: every endpoint a served
        // removal took away is gone from there too.
        let held = endpoint_ids_in_vpc(&ec2, label, &vpc_id).await;
        assert_eq!(
            held,
            attached_endpoints(&described),
            "case {label:?}: Amazon EC2 must hold exactly the endpoints the firewall still \
             reports, it holds {held:?}"
        );

        // The teardown converges: the firewall goes, takes its last endpoint with it, and
        // nothing holds the subnets or the VPC any more.
        harness
            .ok("DeleteFirewall", &json!({ "FirewallArn": firewall_arn }))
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

/// RULE (the other mapping change, under the same rule): every `AssociateSubnets` in flight
/// against one firewall is answered on its own and takes effect, so the firewall ends up
/// carrying every subnet that was added and Amazon EC2 holds the endpoint each of them
/// instantiated.
#[tokio::test]
async fn concurrent_associations_are_each_answered_and_all_take_effect() {
    for case in CASES {
        let label = case.label;
        let harness = Arc::new(Harness::with_ec2());
        let ec2 = harness.ec2();
        let (vpc_id, subnet_ids) =
            vpc_with_subnets(&ec2, label, case.vpc_cidr, case.subnet_cidrs).await;
        // The firewall starts on the first subnet; every other one is added at once.
        let firewall_arn = firewall_mapping(&harness, label, &vpc_id, &subnet_ids[..1]).await;

        let requests: Vec<(String, Value)> = subnet_ids[1..]
            .iter()
            .map(|subnet_id| {
                (
                    subnet_id.clone(),
                    json!({
                        "FirewallArn": firewall_arn,
                        "SubnetMappings": [{ "SubnetId": subnet_id }],
                    }),
                )
            })
            .collect();
        let answers = answers_of(&harness, label, "AssociateSubnets", requests).await;

        for (subnet_id, status, body) in &answers {
            assert_eq!(
                *status, 200,
                "case {label:?}: associating {subnet_id} must be served, got {status} with \
                 {body:?}"
            );
            let reported = mappings_of(body, &["SubnetMappings"]);
            assert!(
                reported.contains(subnet_id),
                "case {label:?}: the answer to associating {subnet_id} must report it mapped, it \
                 reports {reported:?}"
            );
        }

        // Every addition is in the firewall's mapping set, and each one has an endpoint of its
        // own in Amazon EC2.
        let described = describe(&harness, &firewall_arn).await;
        let mapped: BTreeSet<String> = mappings_of(&described, &["Firewall", "SubnetMappings"])
            .into_iter()
            .collect();
        let expected: BTreeSet<String> = subnet_ids.iter().cloned().collect();
        assert_eq!(
            mapped, expected,
            "case {label:?}: the firewall must carry every subnet that was associated, it \
             carries {mapped:?}"
        );
        let held = endpoint_ids_in_vpc(&ec2, label, &vpc_id).await;
        assert_eq!(
            held,
            attached_endpoints(&described),
            "case {label:?}: Amazon EC2 must hold exactly the endpoints the firewall reports, it \
             holds {held:?}"
        );
        assert_eq!(
            held.len(),
            subnet_ids.len(),
            "case {label:?}: one endpoint per mapping must be held, Amazon EC2 holds {held:?}"
        );
    }
}
