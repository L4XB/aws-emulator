// SPDX-License-Identifier: CC0-1.0

//! A security group SWAPPED OFF the interface that carried it has no dependent object left.
//!
//! The rule: "if you attempt to delete a security group that is associated with an instance or
//! network interface … the operation fails with `DependencyViolation`" (`DeleteSecurityGroup`) —
//! so what holds a group is what CURRENTLY carries it, and "the security groups for the
//! instance" (`Instance$SecurityGroups`) are the groups applied to its primary network
//! interface. Replacing that set — "the new set of groups you specify replaces the current set"
//! (`ModifyNetworkInterfaceAttributeRequest$Groups`) — therefore makes the groups it replaced
//! deletable, and the group that replaced them is the one that is then held.
//!
//! The rows span what that generalises over rather than the one swap a recording carries: the
//! replacement made through `ModifyNetworkInterfaceAttribute` on the interface and through
//! `ModifyInstanceAttribute` on the instance, one group swapped out and two, and the group a
//! swap keeps beside the ones it drops.

use std::time::{Duration, Instant};

use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, error_code, primary_network_interface};
use super::wire::{Param, param};

/// The Region every call of this suite is signed for.
const REGION: &str = "us-west-2";

/// The AMI every launch here names: which image a launch resolves is not the subject.
const AMI: &str = "ami-0123456789abcdef0";

/// How long a poll of this suite keeps looking for the state the clock owes.
fn poll_deadline() -> Duration {
    ec2::state::TRANSITION_DELAY * 40
}

/// How long one look waits before looking again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// One call that must answer HTTP 200, as its body.
async fn ok(router: &MultiServiceRouter, case: &str, action: &str, params: &[Param]) -> String {
    let (status, body) = call(router, REGION, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// Look again until `instance_id` reports `running`, or [`poll_deadline`] passes.
async fn poll_until_running(router: &MultiServiceRouter, case: &str, instance_id: &str) {
    let deadline = Instant::now() + poll_deadline();
    loop {
        let state = super::ec2_query::described_instance_state(router, REGION, instance_id).await;
        if state == "running" {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: {instance_id} never reached running, last read {state:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The network a row launches into: one VPC, one subnet, and the groups of that VPC.
struct Network {
    router: MultiServiceRouter,
    subnet_id: String,
    /// The groups the rows swap between, in the order they were created.
    groups: Vec<String>,
}

impl Network {
    /// `count` groups of a VPC of its own, with a subnet in the Region's first zone.
    async fn create(case: &str, count: usize) -> Self {
        let (router, _engine) = super::ec2_query::emulator();
        let zone = ec2::state::availability_zones_in_region(REGION)
            .first()
            .map(|zone| zone.zone_name.clone())
            .expect("a Region reports Availability Zones");
        let body = ok(&router, case, "CreateVpc", &[param("CidrBlock", "10.60.0.0/16")]).await;
        let vpc_id = element(&body, "vpcId")
            .unwrap_or_else(|| panic!("case {case:?}: CreateVpc reported no VPC: {body}"));
        let body = ok(
            &router,
            case,
            "CreateSubnet",
            &[
                param("VpcId", &vpc_id),
                param("CidrBlock", "10.60.1.0/24"),
                param("AvailabilityZone", &zone),
            ],
        )
        .await;
        let subnet_id = element(&body, "subnetId")
            .unwrap_or_else(|| panic!("case {case:?}: CreateSubnet reported no subnet: {body}"));
        let mut groups = Vec::new();
        for index in 0..count {
            let body = ok(
                &router,
                case,
                "CreateSecurityGroup",
                &[
                    param("VpcId", &vpc_id),
                    param("GroupName", &format!("swapped-{index}")),
                    param("GroupDescription", "a group this suite swaps"),
                ],
            )
            .await;
            groups.push(
                element(&body, "groupId")
                    .unwrap_or_else(|| panic!("case {case:?}: no groupId in {body}")),
            );
        }
        Self {
            router,
            subnet_id,
            groups,
        }
    }

    /// Launch one instance carrying `groups`, as its id once it is running.
    async fn launch(&self, case: &str, groups: &[String]) -> String {
        let mut params = vec![
            param("ImageId", AMI),
            param("MinCount", "1"),
            param("MaxCount", "1"),
            param("SubnetId", &self.subnet_id),
        ];
        for (index, group_id) in groups.iter().enumerate() {
            params.push(param(&format!("SecurityGroupId.{}", index + 1), group_id));
        }
        let body = ok(&self.router, case, "RunInstances", &params).await;
        let instance_id = element(&body, "instanceId")
            .unwrap_or_else(|| panic!("case {case:?}: the launch must mint an instance: {body}"));
        poll_until_running(&self.router, case, &instance_id).await;
        instance_id
    }

    /// What `DeleteSecurityGroup` answers for `group_id`.
    async fn delete_group(&self, group_id: &str) -> (u16, String) {
        call(
            &self.router,
            REGION,
            "DeleteSecurityGroup",
            &[param("GroupId", group_id)],
        )
        .await
    }
}

/// How the row replaces the groups the instance carries.
#[derive(Debug, Clone, Copy)]
enum Swap {
    /// `ModifyNetworkInterfaceAttribute` on the instance's primary interface.
    OnTheInterface,
    /// `ModifyInstanceAttribute` naming the instance's `groupSet`.
    OnTheInstance,
}

/// One row: the case, how many groups the account holds, how many the launch carries, and the
/// operation the swap is made through.
struct Row {
    case: &'static str,
    held: usize,
    launched_with: usize,
    swap: Swap,
}

/// A group a swap took off the interface deletes; the group that replaced it does not.
#[tokio::test]
async fn a_group_swapped_off_the_primary_interface_becomes_deletable() {
    let rows = [
        Row {
            case: "one group replaced through the interface",
            held: 2,
            launched_with: 1,
            swap: Swap::OnTheInterface,
        },
        Row {
            case: "one group replaced through the instance",
            held: 2,
            launched_with: 1,
            swap: Swap::OnTheInstance,
        },
        Row {
            case: "two groups replaced by one, through the interface",
            held: 3,
            launched_with: 2,
            swap: Swap::OnTheInterface,
        },
        Row {
            case: "two groups replaced by one, through the instance",
            held: 3,
            launched_with: 2,
            swap: Swap::OnTheInstance,
        },
    ];

    for row in rows {
        let case = row.case;
        let network = Network::create(case, row.held).await;
        let carried: Vec<String> = network.groups[..row.launched_with].to_vec();
        let replacement = network.groups[row.launched_with].clone();
        let instance_id = network.launch(case, &carried).await;

        // While the interface carries them, each of the launched groups has a dependent object.
        for group_id in &carried {
            let (status, body) = network.delete_group(group_id).await;
            assert_eq!(
                (status, error_code(&body).as_str()),
                (400, "DependencyViolation"),
                "case {case:?}: {group_id} is carried by {instance_id}, so its delete must be \
                 refused, got {status} with body {body}"
            );
        }

        // The swap: the new set REPLACES the current one, whichever operation makes it.
        match row.swap {
            Swap::OnTheInterface => {
                let interface_id =
                    primary_network_interface(&network.router, REGION, case, &instance_id).await;
                ok(
                    &network.router,
                    case,
                    "ModifyNetworkInterfaceAttribute",
                    &[
                        param("NetworkInterfaceId", &interface_id),
                        param("SecurityGroupId.1", &replacement),
                    ],
                )
                .await;
            }
            Swap::OnTheInstance => {
                ok(
                    &network.router,
                    case,
                    "ModifyInstanceAttribute",
                    &[
                        param("InstanceId", &instance_id),
                        param("GroupId.1", &replacement),
                    ],
                )
                .await;
            }
        }

        // Nothing carries the replaced groups any more, so each of them deletes …
        for group_id in &carried {
            let (status, body) = network.delete_group(group_id).await;
            assert_eq!(
                status, 200,
                "case {case:?}: {group_id} is carried by nothing after the swap, so its delete \
                 must be served, got {status} with body {body}"
            );
        }
        // … and the group that replaced them is the one that is now held.
        let (status, body) = network.delete_group(&replacement).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "DependencyViolation"),
            "case {case:?}: {replacement} is the group {instance_id} now carries, so its delete \
             must be refused, got {status} with body {body}"
        );
    }
}
