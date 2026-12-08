// SPDX-License-Identifier: CC0-1.0

//! The remediation a client performs on a host Systems Manager does not manage: the grant the
//! agent registers with reaches the host's instance-profile role, the host is restarted, and
//! the node appears — read back through both `DescribeInstanceInformation` and the
//! `AWS:InstanceInformation` inventory `GetInventory` serves.
//!
//! RULE under test: whether Systems Manager reports an Amazon EC2 instance as a managed node is
//! re-decided on every read from two facts held elsewhere — Amazon EC2 holds the instance's
//! machine up (`running`, or `pending` on its way there) and IAM's record of the role its
//! instance profile carries allows the call the agent registers with — so a host whose role is
//! allowed that call is reported `Online` and carried in inventory whatever the machine has been
//! through in between (nothing, a reboot, or a stop and a start, in either order relative to the
//! grant), a host whose machine is down is reported by neither however much its role allows, and
//! a host whose role is allowed nothing is reported by neither however often it is restarted.
//!
//! The rows differ along what the rule generalises over: WHAT the host goes through between the
//! read that reports nothing and the read that reports it (no restart at all, a reboot, a stop
//! and start with the grant arriving while it was stopped, a stop and start with the grant
//! arriving before it), whether the grant arrives at all, and the published Amazon Linux family
//! the host was launched from. The stop-and-start rows are the path a client takes when it means
//! the agent to pick fresh credentials up, and they are the rows that exercise the decision
//! across a machine that goes down and comes back.
//!
//! Every call goes through the wire a client uses — `awsJson1_1` for Systems Manager, an
//! `ec2Query` form POST for Amazon EC2 and an `awsQuery` form POST for IAM — so each component's
//! state is written and read through the service that owns it.
//!
//! Nothing here waits a fixed time: every span another component's clock owes is a stored due
//! instant, so each step LOOKS AGAIN until the condition holds or the deadline passes. The hosts
//! that must not be reported are launched BEFORE the control host, so by the time the control's
//! registration has been observed every earlier host's own span has passed too — which is what
//! makes "it is not reported" an answer rather than a race.

use smithy_server_runtime::MultiServiceRouter;
use std::time::Instant;

use crate::ec2_managed_node_registration::{
    create_profile, element, emulator, iam_ok, image_id, inventory, Grant, Profile,
    AL2023_PARAMETER, DEADLINE, EC2_PRINCIPAL, POLL_PAUSE, SSM_CORE_POLICY,
};
use crate::parameter_store::REGION;
use crate::ssm_core_policy_repair::{
    assert_online, ec2_ok, launch, public_subnet, reported_when_registered,
    reported_when_withdrawn, rows_for, AL2_PARAMETER,
};

/// The instance profile of the control host, whose role carries the grant from the start and
/// which nothing in the flow restarts.
const CONTROL_PROFILE: &str = "restart-control";

/// The Amazon EC2 instance state of a machine that has gone down (`InstanceState$Name`), which
/// is the state a stop settles at.
const INSTANCE_STATE_STOPPED: &str = "stopped";

/// What one host goes through between the read that reports no node for it and the read that
/// must report one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Restart {
    /// Nothing about the machine changes: only what its role allows.
    None,
    /// The host is rebooted once the grant has reached its role.
    Reboot,
    /// The host is stopped, the grant reaches its role while the machine is down, and the host
    /// is started again — the remediation a client performs when it means the agent to pick
    /// fresh credentials up.
    StoppedThenGranted,
    /// The grant reaches the role while the machine is up, and the host is then stopped and
    /// started.
    GrantedThenRestarted,
}

/// One row: a host whose role is allowed nothing at launch, what then happens to it, and
/// whether a node must be reported for it at the end.
#[derive(Debug, Clone, Copy)]
struct Row {
    case: &'static str,
    /// The name of the role and of the instance profile built for this host.
    profile: &'static str,
    /// The public parameter the image it is launched from is resolved through.
    parameter: &'static str,
    restart: Restart,
    /// Whether the grant the agent registers with reaches its role at all.
    granted: bool,
}

/// The rows, every one launched before the control host: see the module docs.
const ROWS: &[Row] = &[
    Row {
        case: "an AL2 host granted the call with nothing else changing",
        profile: "restart-none-al2",
        parameter: AL2_PARAMETER,
        restart: Restart::None,
        granted: true,
    },
    Row {
        case: "an AL2023 host granted the call and rebooted",
        profile: "restart-reboot-al2023",
        parameter: AL2023_PARAMETER,
        restart: Restart::Reboot,
        granted: true,
    },
    Row {
        case: "an AL2 host stopped, granted the call while down, then started",
        profile: "restart-stopped-granted-al2",
        parameter: AL2_PARAMETER,
        restart: Restart::StoppedThenGranted,
        granted: true,
    },
    Row {
        case: "an AL2023 host granted the call, then stopped and started",
        profile: "restart-granted-stopped-al2023",
        parameter: AL2023_PARAMETER,
        restart: Restart::GrantedThenRestarted,
        granted: true,
    },
    Row {
        case: "an AL2 host stopped and started whose role is never granted the call",
        profile: "restart-never-al2",
        parameter: AL2_PARAMETER,
        restart: Restart::StoppedThenGranted,
        granted: false,
    },
];

/// The `InstanceState$Name` Amazon EC2 reports for `instance_id`, read through its own
/// `DescribeInstances`.
async fn instance_state(router: &MultiServiceRouter, case: &str, instance_id: &str) -> String {
    let body = ec2_ok(
        router,
        case,
        "DescribeInstances",
        &[("InstanceId.1", instance_id)],
    )
    .await;
    let open = "<instanceState>";
    let start = body
        .find(open)
        .unwrap_or_else(|| panic!("case {case:?}: DescribeInstances reports a state: {body}"))
        + open.len();
    element(&body[start..], "name")
        .unwrap_or_else(|| panic!("case {case:?}: DescribeInstances reports a state name: {body}"))
}

/// Look again until Amazon EC2 holds `instance_id` in the `stopped` state.
async fn stopped(router: &MultiServiceRouter, case: &str, instance_id: &str) {
    let until = Instant::now() + DEADLINE;
    loop {
        let state = instance_state(router, case, instance_id).await;
        if state == INSTANCE_STATE_STOPPED {
            return;
        }
        assert!(
            Instant::now() < until,
            "case {case:?}: expected {instance_id} to reach {INSTANCE_STATE_STOPPED}, and it \
             reports {state:?}"
        );
        tokio::time::sleep(POLL_PAUSE).await;
    }
}

/// Look again until this service reports NO managed node for `instance_id`, through either
/// reader — the node list this family's shared poll reads and the inventory projection of it.
async fn unreported(router: &MultiServiceRouter, case: &str, instance_id: &str) {
    reported_when_withdrawn(router, case, instance_id).await;
    assert_inventory_absent(router, case, instance_id).await;
}

/// Assert this service reports no managed node for `instance_id` through either reader, as an
/// answer rather than as a condition still settling.
async fn assert_unreported(router: &MultiServiceRouter, case: &str, instance_id: &str) {
    let reported = rows_for(router, instance_id).await;
    assert!(
        reported.is_empty(),
        "case {case:?}: expected no managed node to be reported for {instance_id}, got \
         {reported:?}"
    );
    assert_inventory_absent(router, case, instance_id).await;
}

/// Assert the inventory this service serves carries no `AWS:InstanceInformation` row for
/// `instance_id`.
async fn assert_inventory_absent(router: &MultiServiceRouter, case: &str, instance_id: &str) {
    let carried = inventory(router, REGION, instance_id).await;
    assert!(
        carried.is_none(),
        "case {case:?}: expected inventory to omit {instance_id}, got {carried:?}"
    );
}

/// Assert the inventory this service serves carries `instance_id`'s own
/// `AWS:InstanceInformation` row, which is the inventory a scan reads a managed host from.
async fn assert_inventory_carries(router: &MultiServiceRouter, case: &str, instance_id: &str) {
    let carried = inventory(router, REGION, instance_id).await;
    let row = carried.unwrap_or_else(|| {
        panic!("case {case:?}: expected inventory to carry {instance_id}, and it carried none")
    });
    assert_eq!(
        row["InstanceId"].as_str(),
        Some(instance_id),
        "case {case:?}: expected the inventory row to be {instance_id}'s, got {row}"
    );
}

/// Give `profile`'s role the grant the agent registers with, the way a client repairs a host:
/// the AWS-managed policy that exists to carry it.
async fn grant(router: &MultiServiceRouter, case: &str, profile: &str) {
    iam_ok(
        router,
        case,
        "AttachRolePolicy",
        &[("RoleName", profile), ("PolicyArn", SSM_CORE_POLICY)],
    )
    .await;
}

/// Carry out one row's remediation: what reaches its role, and what the machine goes through.
async fn remediate(router: &MultiServiceRouter, row: &Row, instance_id: &str) {
    match row.restart {
        Restart::None => {
            if row.granted {
                grant(router, row.case, row.profile).await;
            }
        }
        Restart::Reboot => {
            if row.granted {
                grant(router, row.case, row.profile).await;
            }
            ec2_ok(
                router,
                row.case,
                "RebootInstances",
                &[("InstanceId.1", instance_id)],
            )
            .await;
        }
        Restart::StoppedThenGranted => {
            ec2_ok(
                router,
                row.case,
                "StopInstances",
                &[("InstanceId.1", instance_id)],
            )
            .await;
            stopped(router, row.case, instance_id).await;
            if row.granted {
                grant(router, row.case, row.profile).await;
                // A machine that is down reports no node however much its role allows: the
                // agent that registers one is in a guest that is not running.
                assert_unreported(router, row.case, instance_id).await;
            }
            ec2_ok(
                router,
                row.case,
                "StartInstances",
                &[("InstanceId.1", instance_id)],
            )
            .await;
        }
        Restart::GrantedThenRestarted => {
            grant(router, row.case, row.profile).await;
            // The grant alone is enough while the machine is up, which is what the stop then
            // takes away again.
            let reported = reported_when_registered(router, row.case, instance_id).await;
            assert_online(row.case, instance_id, &reported);
            ec2_ok(
                router,
                row.case,
                "StopInstances",
                &[("InstanceId.1", instance_id)],
            )
            .await;
            unreported(router, row.case, instance_id).await;
            stopped(router, row.case, instance_id).await;
            ec2_ok(
                router,
                row.case,
                "StartInstances",
                &[("InstanceId.1", instance_id)],
            )
            .await;
        }
    }
}

/// RULE: the managed-node list and the inventory projection of it hold exactly the hosts whose
/// machine is up and whose instance-profile role is allowed the registration call at the moment
/// of the read — so the grant repairs a host whatever its machine goes through, a host whose
/// machine is down is held by neither, and a host whose role is allowed nothing is held by
/// neither however often it is restarted.
#[tokio::test]
async fn a_restarted_hosts_node_follows_what_its_profile_role_allows() {
    let router = emulator();
    let subnet = public_subnet(&router).await;

    // One role and instance profile per row, none of them allowed the registration call, and
    // the control host's, which carries the AWS-managed policy a client attaches for this.
    for row in ROWS {
        create_profile(
            &router,
            &Profile {
                name: row.profile,
                trusts: EC2_PRINCIPAL,
                grant: Grant::None,
            },
        )
        .await;
    }
    create_profile(
        &router,
        &Profile {
            name: CONTROL_PROFILE,
            trusts: EC2_PRINCIPAL,
            grant: Grant::AwsManaged,
        },
    )
    .await;

    // The hosts that must not be reported first, the control host last.
    let mut launched: Vec<(Row, String)> = Vec::new();
    for row in ROWS {
        let image = image_id(&router, row.parameter).await;
        let instance_id = launch(&router, row.case, &subnet, &image, row.profile).await;
        launched.push((*row, instance_id));
    }
    let control_image = image_id(&router, AL2_PARAMETER).await;
    let control = launch(
        &router,
        CONTROL_PROFILE,
        &subnet,
        &control_image,
        CONTROL_PROFILE,
    )
    .await;

    // The control host registers and is reported Online, and its inventory row is there with
    // it. Its registration instant is kept: every later read has to report the same one.
    let reported = reported_when_registered(&router, CONTROL_PROFILE, &control).await;
    assert_online(CONTROL_PROFILE, &control, &reported);
    assert_inventory_carries(&router, CONTROL_PROFILE, &control).await;
    let registered_at = reported["RegistrationDate"].clone();
    assert!(
        !registered_at.is_null(),
        "case {CONTROL_PROFILE:?}: expected the control host to report when it registered, got \
         {reported}"
    );

    // Every earlier host's own registration span has passed by now, so the absence of a host
    // whose role is allowed nothing is an answer rather than a race.
    for (row, instance_id) in &launched {
        assert_unreported(&router, row.case, instance_id).await;
    }

    for (row, instance_id) in &launched {
        remediate(&router, row, instance_id).await;
    }

    // Every host whose role was granted the call is reported, Online, and carried in inventory
    // — whatever its machine went through.
    for (row, instance_id) in &launched {
        if !row.granted {
            continue;
        }
        let reported = reported_when_registered(&router, row.case, instance_id).await;
        assert_online(row.case, instance_id, &reported);
        assert_inventory_carries(&router, row.case, instance_id).await;
    }

    // And the host whose role was granted nothing is still held by neither reader: by now every
    // repaired host has been observed Online, so this host's own span has passed too.
    for (row, instance_id) in &launched {
        if row.granted {
            continue;
        }
        assert_unreported(&router, row.case, instance_id).await;
    }

    // The control host is still the node it registered as, with the registration instant of its
    // first read: reading about another host neither registers nor withdraws it.
    let reported = rows_for(&router, &control).await;
    assert_eq!(
        reported.len(),
        1,
        "expected the control host {control} to stay reported as exactly one managed node, got \
         {reported:?}"
    );
    assert_online("the whole flow", &control, &reported[0]);
    assert_eq!(
        &reported[0]["RegistrationDate"], &registered_at,
        "expected the control host {control} to keep the registration instant {registered_at}, \
         got {}",
        reported[0]
    );
    assert_inventory_carries(&router, "the whole flow", &control).await;
}
