// SPDX-License-Identifier: CC0-1.0

//! DELETING a FleetIQ game server group — with the crates whose agreement the rule needs mounted
//! on ONE engine, the way the suite beside this one mounts them
//! (`game_server_group_auto_scaling_group.rs`, whose router and callers this suite drives):
//! Amazon GameLift Servers owns the game server group, Amazon EC2 Auto Scaling owns the group it
//! is linked to, and Amazon EC2 owns the launch template that group launches from.
//!
//! THE RULE UNDER TEST: `DeleteGameServerGroup` "[t]erminates a game server group and
//! permanently deletes the game server group record", and "[d]epending on the type of delete
//! operation selected, this operation might affect these resources: The game server group[,]
//! The corresponding Auto Scaling group[,] All game servers that are currently running in the
//! group". So a delete of a group that may be deleted — "[g]ame server groups can only be
//! deleted if they are in ACTIVE or ERROR status" — answers that group "with status updated to
//! `DELETE_SCHEDULED`", carries it through the statuses `GameServerGroup$Status` documents for a
//! delete, ends with the group's own record gone from the service, and takes the Auto Scaling
//! group with it unless the request asked for it to be retained ("`RETAIN` – Does a safe delete
//! of the game server group but retains the Amazon EC2 Auto Scaling group as is"). A request
//! naming no stored group, or naming one in a status it cannot be deleted from, is refused and
//! changes nothing.
//!
//! The rows differ along what the rule generalises over: WHICH delete option the request states
//! (none at all, each of the three the model admits), whether the group HAS an Auto Scaling
//! group to release (a group that reached `ACTIVE` against one that settled in `ERROR` with
//! none), and which form of `GameServerGroupNameOrArn` the request names the group by.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::aws_query_wire::opt_element;
use crate::game_server_group_auto_scaling_group::{autoscaling, ec2, gamelift, gamelift_ok, router};
use crate::game_server_groups::create_request;
use crate::hosting_loop::{error_code, error_message, gamelift_arn, GameLift};

/// What the launch template every group here launches from launches.
const IMAGE_ID: &str = "ami-00000000000000001";
const TEMPLATE_INSTANCE_TYPE: &str = "t3.micro";

/// How long a wait for a condition may run before the test gives up, and how long to leave
/// between two looks. Generous on purpose: what is asserted is the CONDITION, never the wall
/// clock.
const DEADLINE: Duration = Duration::from_secs(60);
const LOOK_INTERVAL: Duration = Duration::from_millis(25);

/// The statuses a group being deleted may be read in before its record is gone, from
/// `GameServerGroup$Status`: "`DELETE_SCHEDULED` - A request to delete the game server group has
/// been received" and "`DELETING` - Amazon GameLift Servers FleetIQ has received a valid
/// `DeleteGameServerGroup()` request and is processing it".
const DELETION_STATUSES: [&str; 2] = ["DELETE_SCHEDULED", "DELETING"];

/// One row of the delete table: what the request states, and what must become of the Auto
/// Scaling group the deleted game server group was linked to.
struct Row {
    case: &'static str,
    name: &'static str,
    /// `DeleteOption` the request states, or `None` for a request that states none.
    delete_option: Option<&'static str>,
    /// Whether the request names the group by its ARN rather than by its name.
    by_arn: bool,
    /// Whether the Auto Scaling group must still be held by the service that owns it once the
    /// game server group is gone.
    retains_auto_scaling_group: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "a delete that states no option at all, naming the group by name",
        name: "fleetiq-delete-default",
        // "SAFE_DELETE – (default) Terminates the game server group and Amazon EC2 Auto Scaling
        // group only when it has no game servers that are in UTILIZED status."
        delete_option: None,
        by_arn: false,
        retains_auto_scaling_group: false,
    },
    Row {
        case: "a safe delete naming the group by its ARN",
        name: "fleetiq.delete-safe",
        delete_option: Some("SAFE_DELETE"),
        by_arn: true,
        retains_auto_scaling_group: false,
    },
    Row {
        case: "a forced delete",
        name: "fleetiq-delete-force",
        // "FORCE_DELETE – Terminates the game server group, including all active game servers
        // regardless of their utilization status, and the Amazon EC2 Auto Scaling group."
        delete_option: Some("FORCE_DELETE"),
        by_arn: false,
        retains_auto_scaling_group: false,
    },
    Row {
        case: "a delete retaining the Auto Scaling group",
        name: "fleetiq-delete-retain",
        // "RETAIN – Does a safe delete of the game server group but retains the Amazon EC2 Auto
        // Scaling group as is."
        delete_option: Some("RETAIN"),
        by_arn: true,
        retains_auto_scaling_group: true,
    },
];

/// The launch template `name`'s group launches from, created in the service that OWNS launch
/// templates, and the game server group itself — read back once its activation has settled.
async fn active_group(router: &MultiServiceRouter, case: &str, name: &str) -> Value {
    ec2(
        router,
        case,
        "CreateLaunchTemplate",
        &[
            ("LaunchTemplateName", &format!("{name}-template")),
            ("LaunchTemplateData.ImageId", IMAGE_ID),
            ("LaunchTemplateData.InstanceType", TEMPLATE_INSTANCE_TYPE),
        ],
    )
    .await;
    gamelift_ok(router, case, "CreateGameServerGroup", &create_request(name)).await;

    let deadline = Instant::now() + DEADLINE;
    loop {
        let group = described(router, case, name).await;
        if group["Status"].as_str() != Some("NEW") {
            assert_eq!(
                group["Status"].as_str(),
                Some("ACTIVE"),
                "case {case:?}: expected the group to reach ACTIVE, got {group}"
            );
            return group;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the group's activation never settled out of NEW, got {group}"
        );
        tokio::time::sleep(LOOK_INTERVAL).await;
    }
}

/// The group a describe of `selector` reports, which must be served.
async fn described(router: &MultiServiceRouter, case: &str, selector: &str) -> Value {
    let read = gamelift_ok(
        router,
        case,
        "DescribeGameServerGroup",
        &json!({"GameServerGroupName": selector}),
    )
    .await;
    read["GameServerGroup"].clone()
}

/// Whether the service that OWNS Auto Scaling groups still holds one named `name`.
async fn auto_scaling_group_held(router: &MultiServiceRouter, case: &str, name: &str) -> bool {
    let described = autoscaling(
        router,
        case,
        "DescribeAutoScalingGroups",
        &[("AutoScalingGroupNames.member.1", name)],
    )
    .await;
    opt_element(&described, "AutoScalingGroupName").as_deref() == Some(name)
}

/// A delete takes the game server group record, and the Auto Scaling group with it unless the
/// request asked for that group to be retained.
#[tokio::test]
async fn a_deleted_game_server_group_and_its_auto_scaling_group_are_really_gone() {
    for row in ROWS {
        let case = row.case;
        let router = router();
        let active = active_group(&router, case, row.name).await;
        let arn = gamelift_arn(&format!("gameservergroup/{}", row.name));
        let linked = active["AutoScalingGroupArn"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {case:?}: an ACTIVE group must report its Auto Scaling group ARN, got {active}")
            })
            .to_string();
        assert!(
            auto_scaling_group_held(&router, case, row.name).await,
            "case {case:?}: the Auto Scaling group must be held before the delete"
        );

        let selector = match row.by_arn {
            true => arn.clone(),
            false => row.name.to_string(),
        };
        let mut request = json!({"GameServerGroupName": &selector});
        if let Some(option) = row.delete_option {
            request["DeleteOption"] = json!(option);
        }
        let answered = gamelift_ok(&router, case, "DeleteGameServerGroup", &request).await;
        let deleted = answered["GameServerGroup"].clone();
        // "An object that describes the deleted game server group resource, with status updated
        // to DELETE_SCHEDULED."
        assert_eq!(
            deleted["Status"].as_str(),
            Some("DELETE_SCHEDULED"),
            "case {case:?}: expected the deleted group in DELETE_SCHEDULED, got {deleted}"
        );
        assert_eq!(
            deleted["GameServerGroupName"].as_str(),
            Some(row.name),
            "case {case:?}: expected the delete to answer the group it was asked for, got \
             {deleted}"
        );
        assert_eq!(
            deleted["GameServerGroupArn"].as_str(),
            Some(arn.as_str()),
            "case {case:?}: expected the group's own ARN, got {deleted}"
        );
        assert_eq!(
            deleted["AutoScalingGroupArn"].as_str(),
            Some(linked.as_str()),
            "case {case:?}: expected the group to keep reporting the Auto Scaling group it was \
             linked to, got {deleted}"
        );

        // "[P]ermanently deletes the game server group record": the record goes, and until it
        // does every read of it reports one of the statuses a delete passes through.
        let deadline = Instant::now() + DEADLINE;
        loop {
            let (status, body) = gamelift(
                &router,
                "DescribeGameServerGroup",
                &json!({"GameServerGroupName": &selector}),
            )
            .await;
            if status != 200 {
                assert_eq!(
                    error_code(&body),
                    "NotFoundException",
                    "case {case:?}: expected the deleted group to be reported as not found, got \
                     {status} with body {body}"
                );
                break;
            }
            let reported = body["GameServerGroup"]["Status"]
                .as_str()
                .unwrap_or_default()
                .to_string();
            assert!(
                DELETION_STATUSES.contains(&reported.as_str()),
                "case {case:?}: a group being deleted must report a delete status, got \
                 {reported:?}"
            );
            assert!(
                Instant::now() < deadline,
                "case {case:?}: the group's record was never deleted, last read {body}"
            );
            tokio::time::sleep(LOOK_INTERVAL).await;
        }

        // What the service that OWNS the Auto Scaling group holds once the game server group is
        // gone: nothing, unless the delete asked for that group to be retained.
        match row.retains_auto_scaling_group {
            true => assert!(
                auto_scaling_group_held(&router, case, row.name).await,
                "case {case:?}: a retaining delete must leave the Auto Scaling group as it was"
            ),
            false => {
                let deadline = Instant::now() + DEADLINE;
                while auto_scaling_group_held(&router, case, row.name).await {
                    assert!(
                        Instant::now() < deadline,
                        "case {case:?}: the Auto Scaling group the delete takes was never \
                         released"
                    );
                    tokio::time::sleep(LOOK_INTERVAL).await;
                }
            }
        }
    }
}

/// A retained Auto Scaling group is left AS IS: it still launches from the template the game
/// server group named, with the capacity bounds that group was created with.
#[tokio::test]
async fn a_retained_auto_scaling_group_keeps_the_configuration_it_was_created_with() {
    let case = "a retaining delete";
    let name = "fleetiq-retained-as-is";
    let router = router();
    active_group(&router, case, name).await;
    let before = autoscaling(
        &router,
        case,
        "DescribeAutoScalingGroups",
        &[("AutoScalingGroupNames.member.1", name)],
    )
    .await;

    gamelift_ok(
        &router,
        case,
        "DeleteGameServerGroup",
        &json!({"GameServerGroupName": name, "DeleteOption": "RETAIN"}),
    )
    .await;
    let deadline = Instant::now() + DEADLINE;
    loop {
        let (status, _) = gamelift(
            &router,
            "DescribeGameServerGroup",
            &json!({"GameServerGroupName": name}),
        )
        .await;
        if status != 200 {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the group's record was never deleted"
        );
        tokio::time::sleep(LOOK_INTERVAL).await;
    }

    let after = autoscaling(
        &router,
        case,
        "DescribeAutoScalingGroups",
        &[("AutoScalingGroupNames.member.1", name)],
    )
    .await;
    for member in ["AutoScalingGroupARN", "MinSize", "MaxSize", "LaunchTemplateName"] {
        assert_eq!(
            opt_element(&after, member),
            opt_element(&before, member),
            "case {case:?}: expected the retained group's {member} to be what it was, got \
             {after} after {before}"
        );
    }
}

/// A group whose Auto Scaling group was never created — one that settled in `ERROR` — is
/// deletable all the same, and the delete has nothing to release.
///
/// `GameServerGroup$Status`: "`ERROR` - The asynchronous processes of activating or deleting a
/// game server group has failed", and `DeleteGameServerGroup` deletes a group "in ACTIVE or
/// ERROR status". This router mounts GameLift ALONE, so the activation had no service to create
/// the Auto Scaling group in.
#[tokio::test]
async fn a_group_that_settled_in_error_can_still_be_deleted() {
    let case = "a group whose activation failed";
    let name = "fleetiq-delete-errored";
    let gamelift = GameLift::new();
    gamelift.ok("CreateGameServerGroup", create_request(name)).await;

    let deadline = Instant::now() + DEADLINE;
    loop {
        let read = gamelift
            .ok(
                "DescribeGameServerGroup",
                json!({"GameServerGroupName": name}),
            )
            .await;
        if read["GameServerGroup"]["Status"].as_str() == Some("ERROR") {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the group never settled in ERROR, got {read}"
        );
        tokio::time::sleep(LOOK_INTERVAL).await;
    }

    let answered = gamelift
        .ok(
            "DeleteGameServerGroup",
            json!({"GameServerGroupName": name}),
        )
        .await;
    let deleted = answered["GameServerGroup"].clone();
    assert_eq!(
        deleted["Status"].as_str(),
        Some("DELETE_SCHEDULED"),
        "case {case:?}: expected the deleted group in DELETE_SCHEDULED, got {deleted}"
    );
    assert!(
        deleted["AutoScalingGroupArn"].is_null(),
        "case {case:?}: expected no Auto Scaling group ARN on a group that has none, got \
         {deleted}"
    );
    // The status reason the failed activation carried is not what the group is in now.
    assert!(
        deleted["StatusReason"].is_null(),
        "case {case:?}: expected no status reason on a group whose delete was accepted, got \
         {deleted}"
    );

    let deadline = Instant::now() + DEADLINE;
    loop {
        let (status, body) = gamelift
            .call(
                "DescribeGameServerGroup",
                &json!({"GameServerGroupName": name}),
            )
            .await;
        if status != 200 {
            assert_eq!(
                error_code(&body),
                "NotFoundException",
                "case {case:?}: expected the deleted group to be reported as not found, got \
                 {body}"
            );
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the group's record was never deleted, last read {body}"
        );
        tokio::time::sleep(LOOK_INTERVAL).await;
    }
}

/// A `GameServerGroupNameOrArn` no group is stored under is refused, whichever form it takes,
/// and nothing is deleted for it.
#[tokio::test]
async fn deleting_an_unknown_game_server_group_is_refused() {
    let gamelift = GameLift::new();
    // The rows differ along the form the selector takes and how far it is from a stored group:
    // a bare name, this service's own ARN for that name, and an ARN of another Region.
    let cases: [String; 3] = [
        "no-such-group".to_string(),
        gamelift_arn("gameservergroup/no-such-group"),
        format!(
            "arn:aws:gamelift:eu-west-1:{}:gameservergroup/no-such-group",
            engine::emulator_account_id()
        ),
    ];
    for selector in &cases {
        let (status, body) = gamelift
            .call(
                "DeleteGameServerGroup",
                &json!({"GameServerGroupName": selector}),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {selector:?}: expected HTTP 400, got {status} with body {body}"
        );
        assert_eq!(
            error_code(&body),
            "NotFoundException",
            "case {selector:?}: expected NotFoundException, got {body}"
        );
        let message = error_message(&body);
        assert_eq!(
            message,
            format!("Game server group {selector} is not found"),
            "case {selector:?}: expected the refusal to name the selector, got {message:?}"
        );
    }
}

/// A group in a status it cannot be deleted from is refused, and the group is left exactly as it
/// was: "[g]ame server groups can only be deleted if they are in ACTIVE or ERROR status."
#[tokio::test]
async fn deleting_a_group_in_an_undeletable_status_is_refused() {
    let case = "a group still being created";
    let gamelift = GameLift::new();
    let name = "fleetiq-delete-too-early";
    let created = gamelift
        .ok("CreateGameServerGroup", create_request(name))
        .await;
    // "NEW - Amazon GameLift Servers FleetIQ has validated the CreateGameServerGroup() request":
    // the create has only just been accepted, so the group is not deletable yet.
    assert_eq!(
        created["GameServerGroup"]["Status"].as_str(),
        Some("NEW"),
        "case {case:?}: expected the created group in NEW, got {created}"
    );
    let (status, body) = gamelift
        .call(
            "DeleteGameServerGroup",
            &json!({"GameServerGroupName": name}),
        )
        .await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400, got {status} with body {body}"
    );
    assert_eq!(
        error_code(&body),
        "InvalidRequestException",
        "case {case:?}: expected InvalidRequestException, got {body}"
    );
    let message = error_message(&body);
    assert_eq!(
        message,
        format!(
            "Game server group {name} is in NEW status and cannot be deleted. Game server groups \
             can only be deleted if they are in ACTIVE or ERROR status."
        ),
        "case {case:?}: expected the refusal to name the group and its status, got {message:?}"
    );

    // The group is still there, and still on its way to the status its activation settles it
    // into: the refused delete changed nothing about it.
    let deadline = Instant::now() + DEADLINE;
    loop {
        let read = gamelift
            .ok(
                "DescribeGameServerGroup",
                json!({"GameServerGroupName": name}),
            )
            .await;
        let reported = read["GameServerGroup"]["Status"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert!(
            !DELETION_STATUSES.contains(&reported.as_str()),
            "case {case:?}: a refused delete must schedule no deletion, got {read}"
        );
        if reported != "NEW" {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the group's activation never settled out of NEW, got {read}"
        );
        tokio::time::sleep(LOOK_INTERVAL).await;
    }

    // And a group whose deletion is already under way is in no deletable status either, so a
    // second delete of it is refused the same way.
    let case = "a group already being deleted";
    gamelift
        .ok(
            "DeleteGameServerGroup",
            json!({"GameServerGroupName": name}),
        )
        .await;
    let (status, body) = gamelift
        .call(
            "DeleteGameServerGroup",
            &json!({"GameServerGroupName": name}),
        )
        .await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400, got {status} with body {body}"
    );
    assert_eq!(
        error_code(&body),
        "InvalidRequestException",
        "case {case:?}: expected InvalidRequestException, got {body}"
    );
    let message = error_message(&body);
    assert!(
        message.contains(
            "can only be deleted if they are in ACTIVE or ERROR status"
        ),
        "case {case:?}: expected the refusal to state the rule, got {message:?}"
    );
}
