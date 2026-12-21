// SPDX-License-Identifier: CC0-1.0

//! `DeletePlacementGroup` while the group still has a MEMBER.
//!
//! The rule: "you must terminate all instances in the placement group before you can delete the
//! placement group" (`DeletePlacementGroup`) — so a group any instance of the account is still
//! placed in is refused with HTTP 400 `InvalidPlacementGroup.InUse`, naming the group the
//! request named, and nothing is removed; once every member has reached `terminated` the same
//! delete is served and neither the group's name nor its id resolves any more.
//!
//! An instance holds its place for as long as it exists: the state it is in does not matter
//! until it is `terminated`, which is the one state in which the group has released it. The rows
//! below are that class — a member still being launched, a member running and a member stopped —
//! one per placement strategy that takes a member, so the single running member a recording
//! happens to carry is one row among several.

use std::time::{Duration, Instant};

use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, error_code, error_message};
use super::wire::{Param, param};

/// The Region every call of this suite is signed for.
const REGION: &str = "us-west-2";

/// The AMI every launch here names: which image a launch resolves is not the subject.
const AMI: &str = "ami-0123456789abcdef0";

/// How long a poll of this suite keeps looking for the state the clock owes: far past the
/// service's own transition span, so a loaded or slow host never decides an outcome. Nothing is
/// waited out — the CONDITION is looked for again until it holds.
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

/// Look again until `instance_id` reports `wanted`, or [`poll_deadline`] passes: the move is one
/// the clock owes, so what is waited on is the STATE and never a span of time.
async fn poll_until_state(
    router: &MultiServiceRouter,
    case: &str,
    instance_id: &str,
    wanted: &str,
) {
    let deadline = Instant::now() + poll_deadline();
    loop {
        let state = super::ec2_query::described_instance_state(router, REGION, instance_id).await;
        if state == wanted {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: {instance_id} never reached {wanted:?}, last read {state:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Whether `DescribePlacementGroups` still answers for the group named `group_name`.
async fn group_is_held(router: &MultiServiceRouter, group_name: &str) -> bool {
    let (status, body) = call(
        router,
        REGION,
        "DescribePlacementGroups",
        &[param("GroupName.1", group_name)],
    )
    .await;
    status == 200 && element(&body, "groupName").as_deref() == Some(group_name)
}

/// The state a row brings its member to before the delete is asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Member {
    /// Straight after the launch: the instance is still being created, and is a member already.
    Pending,
    /// The instance the launch settled into.
    Running,
    /// A member a caller stopped: stopping does not take an instance out of its group.
    Stopped,
}

/// One row: the case, the strategy the group is created with, the members the create carries
/// beside it, and the state its member is brought to.
struct Row {
    case: &'static str,
    group_name: &'static str,
    strategy: &'static str,
    extra: Vec<Param>,
    member: Member,
}

/// A group with a member is refused, and deletes once that member has terminated.
#[tokio::test]
async fn a_group_with_a_member_refuses_deletion_until_the_member_is_terminated() {
    let (router, _engine) = super::ec2_query::emulator();

    let rows = vec![
        Row {
            case: "a spread group whose member is still being launched",
            group_name: "spread-with-a-member",
            strategy: "spread",
            extra: vec![param("SpreadLevel", "rack")],
            member: Member::Pending,
        },
        Row {
            case: "a cluster group whose member runs",
            group_name: "cluster-with-a-member",
            strategy: "cluster",
            extra: Vec::new(),
            member: Member::Running,
        },
        Row {
            case: "a partition group whose member is stopped",
            group_name: "partition-with-a-member",
            strategy: "partition",
            extra: vec![param("PartitionCount", "3")],
            member: Member::Stopped,
        },
    ];

    for row in rows {
        let case = row.case;
        let mut create = vec![
            param("GroupName", row.group_name),
            param("Strategy", row.strategy),
        ];
        create.extend(row.extra.clone());
        ok(&router, case, "CreatePlacementGroup", &create).await;

        let launched = ok(
            &router,
            case,
            "RunInstances",
            &[
                param("ImageId", AMI),
                param("MinCount", "1"),
                param("MaxCount", "1"),
                param("Placement.GroupName", row.group_name),
            ],
        )
        .await;
        let instance_id = element(&launched, "instanceId")
            .unwrap_or_else(|| panic!("case {case:?}: the launch must mint an instance: {launched}"));

        match row.member {
            Member::Pending => {}
            Member::Running => poll_until_state(&router, case, &instance_id, "running").await,
            Member::Stopped => {
                poll_until_state(&router, case, &instance_id, "running").await;
                ok(
                    &router,
                    case,
                    "StopInstances",
                    &[param("InstanceId.1", &instance_id)],
                )
                .await;
                poll_until_state(&router, case, &instance_id, "stopped").await;
            }
        }

        // The refusal: the group still holds a member, so the delete does not happen.
        let (status, body) = call(
            &router,
            REGION,
            "DeletePlacementGroup",
            &[param("GroupName", row.group_name)],
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400 while {instance_id} is a member, got {status} \
             with body {body}"
        );
        assert_eq!(
            error_code(&body),
            "InvalidPlacementGroup.InUse",
            "case {case:?}: expected InvalidPlacementGroup.InUse, got {body}"
        );
        let expected = format!(
            "The placement group '{group}' is in use and may not be deleted.",
            group = row.group_name
        );
        assert_eq!(
            error_message(&body),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            error_message(&body)
        );
        assert!(
            group_is_held(&router, row.group_name).await,
            "case {case:?}: a refused delete must remove nothing"
        );

        // The member terminated, the group has released it — and the very same delete is served.
        ok(
            &router,
            case,
            "TerminateInstances",
            &[param("InstanceId.1", &instance_id)],
        )
        .await;
        poll_until_state(&router, case, &instance_id, "terminated").await;
        let (status, body) = call(
            &router,
            REGION,
            "DeletePlacementGroup",
            &[param("GroupName", row.group_name)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: once {instance_id} has terminated the delete must be served, got \
             {status} with body {body}"
        );
        assert!(
            !group_is_held(&router, row.group_name).await,
            "case {case:?}: the deleted group must resolve for no later caller"
        );
    }
}

/// A group the account holds that nothing was launched into deletes straight away, and a
/// member of ANOTHER group holds only its own group: the refusal is about the group the
/// request named, not about the account having instances at all.
#[tokio::test]
async fn a_member_holds_only_the_group_it_was_placed_in() {
    let (router, _engine) = super::ec2_query::emulator();
    let case = "one member, two groups";
    for group_name in ["held", "empty"] {
        ok(
            &router,
            case,
            "CreatePlacementGroup",
            &[param("GroupName", group_name), param("Strategy", "cluster")],
        )
        .await;
    }
    let launched = ok(
        &router,
        case,
        "RunInstances",
        &[
            param("ImageId", AMI),
            param("MinCount", "1"),
            param("MaxCount", "1"),
            param("Placement.GroupName", "held"),
        ],
    )
    .await;
    let instance_id = element(&launched, "instanceId")
        .unwrap_or_else(|| panic!("case {case:?}: the launch must mint an instance: {launched}"));
    poll_until_state(&router, case, &instance_id, "running").await;

    // The group the instance is NOT in deletes, …
    let (status, body) = call(
        &router,
        REGION,
        "DeletePlacementGroup",
        &[param("GroupName", "empty")],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the group holding no member must delete, got {status} with body {body}"
    );
    // … and the one it is in does not.
    let (status, body) = call(
        &router,
        REGION,
        "DeletePlacementGroup",
        &[param("GroupName", "held")],
    )
    .await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, "InvalidPlacementGroup.InUse"),
        "case {case:?}: the group holding the member must be refused, got {status} with body \
         {body}"
    );
}
