// SPDX-License-Identifier: CC0-1.0

//! WHICH members the placement document a termination request is ANSWERED with carries.
//!
//! RULE under test: `Activity$Details` is "the details about the activity"
//! (`smithy_query(query="doc",shape="Activity",member="Details")`) and the model fixes no
//! members for it, so which of them one ANSWER states is that answer's own.
//! `TerminateInstanceInAutoScalingGroup` answers two different statements of a step:
//!
//! * a call that TOOK the instance out of service answers with the activity it recorded, whose
//!   placement document is the one the activity log holds — the id of the instance's
//!   Availability Zone, the subnet it was placed in and the name of that zone;
//! * a call that took NOTHING out of service, because the termination it asked for was already
//!   under way, answers with a report OF that step: no reason of its own, and the instance's
//!   placement stated as the subnet and the NAME of its zone alone.
//!
//! Both are read from the ONE record the step was written under, so the two can never name
//! different places and the restated answer carries the activity's own id; what differs between
//! them is the members each document carries.
//!
//! The rows span what the rule generalises over: how the group states its placement (by subnet,
//! so the document has a subnet to name, and by Availability Zone alone, so it has none), and
//! which form of the request names the instance (`InstanceId`, answered as `Activity`, and
//! `InstanceIds`, answered as `Activities`). Every row drives BOTH answers for one instance.
//!
//! Auto Scaling and Amazon EC2 are mounted on ONE engine, so the placement each assertion
//! compares against is the one the service that owns the instance reports. Each group carries a
//! terminating lifecycle hook, which is what holds a termination under way for the second call
//! to find.

use std::time::{Duration, Instant};

use serde_json::Value;
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_ec2_amazonec2::state as ec2;

use crate::support::{
    borrowed, create_launch_template, ec2_query, emulator, list_members, p, query, seed_subnets,
    tag_value, tag_values, xml_unescape, REGION,
};

/// The keys an `Activity$Details` document names a placement's members by, written out here
/// rather than taken from the implementation.
const AVAILABILITY_ZONE_ID: &str = "Availability Zone ID";
const SUBNET_ID: &str = "Subnet ID";
const AVAILABILITY_ZONE: &str = "Availability Zone";

/// How long this suite waits for a condition the clock owes before calling it a failure.
///
/// A BACKSTOP, not a wait: every loop below looks AGAIN until the condition holds, so this only
/// turns a state that never arrives into a failure instead of a hang.
const DEADLINE: Duration = Duration::from_secs(60);

/// How long one look waits before looking again.
const LOOK_AGAIN: Duration = Duration::from_millis(25);

/// Where Amazon EC2 says one instance is: the zone it is in and the subnet it was placed in,
/// read through that service's own `DescribeInstances`.
async fn ec2_placement(router: &MultiServiceRouter, instance_id: &str) -> (String, String) {
    let (status, body) =
        ec2_query(router, "DescribeInstances", &[p("InstanceId.1", instance_id)]).await;
    assert_eq!(
        status, 200,
        "DescribeInstances for {instance_id} expected 200, got {status}: {body}"
    );
    (
        tag_value(&tag_value(&body, "placement"), "availabilityZone"),
        tag_value(&body, "subnetId"),
    )
}

/// The id Amazon EC2's own catalog gives the zone named `zone_name`.
fn zone_id_of(zone_name: &str) -> String {
    ec2::availability_zones_in_region(REGION)
        .into_iter()
        .find(|zone| zone.zone_name == zone_name)
        .map(|zone| zone.zone_id)
        .unwrap_or_else(|| panic!("the Region {REGION} must hold a zone named {zone_name}"))
}

/// The keys of one placement document, IN THE ORDER the document writes them.
///
/// Read off the document's own text rather than through a JSON object, whose members a reader
/// hands back in whatever order it keeps them in: the order is part of what this suite asserts.
fn keys_in_order(case: &str, details: &str) -> Vec<String> {
    let inner = details
        .strip_prefix('{')
        .and_then(|rest| rest.strip_suffix('}'))
        .unwrap_or_else(|| panic!("case {case:?}: expected a JSON object, got {details:?}"));
    inner
        .split(',')
        .map(|member| {
            let (key, _) = member.split_once(':').unwrap_or_else(|| {
                panic!("case {case:?}: expected `\"key\":\"value\"` members, got {details:?}")
            });
            key.trim().trim_matches('"').to_string()
        })
        .collect()
}

/// One member of a placement document, by the key it is written under.
fn member(case: &str, details: &str, key: &str) -> String {
    let parsed: Value = ::serde_json::from_str(details)
        .unwrap_or_else(|error| panic!("case {case:?}: {details:?} is not JSON: {error}"));
    parsed
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// Look again until the group reports exactly `wanted` instances `InService`, answering their
/// ids.
async fn in_service(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
    wanted: usize,
) -> Vec<String> {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let (status, body) = query(
            router,
            "DescribeAutoScalingGroups",
            &[("AutoScalingGroupNames.member.1", group)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeAutoScalingGroups expected 200, got {status}: {body}"
        );
        let ids = tag_values(&body, "InstanceId");
        let states = tag_values(&body, "LifecycleState");
        let held: Vec<String> = ids
            .iter()
            .zip(states.iter())
            .filter(|(_, state)| state.as_str() == "InService")
            .map(|(id, _)| id.clone())
            .collect();
        if held.len() == wanted {
            return held;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the group must hold {wanted} instance(s) in service, got {states:?} \
             in {body}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// The placement document the activity `activity_id` carries in the LOG.
async fn logged_details(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
    activity_id: &str,
) -> String {
    let (status, body) = query(
        router,
        "DescribeScalingActivities",
        &[("AutoScalingGroupName", group)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeScalingActivities expected 200, got {status}: {body}"
    );
    let logged = list_members(&body, "Activities")
        .into_iter()
        .find(|block| tag_value(block, "ActivityId") == activity_id)
        .unwrap_or_else(|| {
            panic!("case {case:?}: the log must hold the activity {activity_id}, got {body}")
        });
    xml_unescape(&tag_value(logged, "Details"))
}

/// One row: how the group places its instance, and how the request names it.
struct Row {
    case: &'static str,
    /// Whether the group is placed by subnet; otherwise by Availability Zone alone.
    by_subnet: bool,
    /// Whether the request names the instance through the `InstanceIds` list form.
    as_list: bool,
}

/// The answer to a termination that RECORDED the step states the log's own placement document;
/// the answer to one that merely restates a step already under way states the subnet and the
/// zone's name alone.
#[tokio::test]
async fn a_restated_termination_states_the_placement_without_the_zone_id() {
    let rows = [
        Row {
            case: "a subnet-placed group, named through InstanceId",
            by_subnet: true,
            as_list: false,
        },
        Row {
            case: "a subnet-placed group, named through InstanceIds",
            by_subnet: true,
            as_list: true,
        },
        Row {
            case: "a group placed by Availability Zone alone, which has no subnet to name",
            by_subnet: false,
            as_list: false,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        // One emulator per row: the instances and activities of one row are not the next
        // row's.
        let (router, engine) = emulator();
        let subnets = seed_subnets(&engine, 1);
        let template = format!("lt-terminate-details-{index}");
        create_launch_template(&router, &template).await;
        let group = format!("asg-terminate-details-{index}");
        let mut params = vec![
            p("AutoScalingGroupName", &group),
            p("LaunchTemplate.LaunchTemplateName", &template),
            p("MinSize", "0"),
            p("MaxSize", "2"),
            p("DesiredCapacity", "1"),
        ];
        if row.by_subnet {
            params.push(p("VPCZoneIdentifier", subnets[0].id.clone()));
        } else {
            params.push(p("AvailabilityZones.member.1", subnets[0].zone.clone()));
        }
        let (status, body) = query(&router, "CreateAutoScalingGroup", &borrowed(&params)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateAutoScalingGroup expected 200, got {status}: {body}"
        );
        // The hook that HOLDS a termination under way, so the second call below finds the step
        // the first one started instead of a group that has already released its member.
        let (status, body) = query(
            &router,
            "PutLifecycleHook",
            &[
                ("AutoScalingGroupName", group.as_str()),
                ("LifecycleHookName", "hold-the-termination"),
                (
                    "LifecycleTransition",
                    "autoscaling:EC2_INSTANCE_TERMINATING",
                ),
                ("HeartbeatTimeout", "3600"),
                ("DefaultResult", "CONTINUE"),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: PutLifecycleHook expected 200, got {status}: {body}"
        );

        let held = in_service(&router, case, &group, 1).await;
        let instance_id = held[0].clone();
        // Where the service that OWNS the instance says it is: what every projection of the
        // placement must name.
        let (zone, subnet_id) = ec2_placement(&router, &instance_id).await;
        assert!(
            !zone.is_empty(),
            "case {case:?}: Amazon EC2 must report the zone it placed {instance_id} in"
        );
        assert_eq!(
            subnet_id.is_empty(),
            !row.by_subnet,
            "case {case:?}: expected a subnet placement: {}, got {subnet_id:?}",
            row.by_subnet
        );

        let terminate = |decrement: bool| {
            let mut params = vec![
                p("AutoScalingGroupName", group.clone()),
                p(
                    "ShouldDecrementDesiredCapacity",
                    if decrement { "true" } else { "false" },
                ),
            ];
            if row.as_list {
                params.push(p("InstanceIds.member.1", instance_id.clone()));
            } else {
                params.push(p("InstanceId", instance_id.clone()));
            }
            params
        };

        // The call that TAKES the instance out of service: it answers with the record it wrote,
        // whose document states the zone's id, the subnet and the zone's name.
        let (status, body) = query(
            &router,
            "TerminateInstanceInAutoScalingGroup",
            &borrowed(&terminate(true)),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the first termination expected 200, got {status}: {body}"
        );
        let recorded_details = xml_unescape(&tag_value(&body, "Details"));
        let activity_id = tag_value(&body, "ActivityId");
        assert!(
            !activity_id.is_empty(),
            "case {case:?}: the answer must name the activity it recorded, got {body}"
        );
        let mut logged_keys = vec![AVAILABILITY_ZONE_ID.to_string()];
        if row.by_subnet {
            logged_keys.push(SUBNET_ID.to_string());
        }
        logged_keys.push(AVAILABILITY_ZONE.to_string());
        assert_eq!(
            keys_in_order(case, &recorded_details),
            logged_keys,
            "case {case:?}: expected the log's own document {logged_keys:?}, got \
             {recorded_details:?}"
        );
        assert_eq!(
            (
                member(case, &recorded_details, AVAILABILITY_ZONE_ID),
                member(case, &recorded_details, SUBNET_ID),
                member(case, &recorded_details, AVAILABILITY_ZONE),
            ),
            (zone_id_of(&zone), subnet_id.clone(), zone.clone()),
            "case {case:?}: the answer must name the placement Amazon EC2 reports, got \
             {recorded_details:?}"
        );

        // The same instance again, while the hook still holds it: this call takes nothing out of
        // service, so what it answers is a report OF the step the first one started — the same
        // activity, no reason of its own, and the placement stated as the subnet and the zone's
        // name alone.
        let (status, body) = query(
            &router,
            "TerminateInstanceInAutoScalingGroup",
            &borrowed(&terminate(false)),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the second termination expected 200, got {status}: {body}"
        );
        let restated_details = xml_unescape(&tag_value(&body, "Details"));
        assert_eq!(
            tag_value(&body, "ActivityId"),
            activity_id,
            "case {case:?}: the restated answer must carry the activity the step was recorded \
             under, got {body}"
        );
        assert_eq!(
            xml_unescape(&tag_value(&body, "Cause")),
            "",
            "case {case:?}: a call that recorded nothing states no reason of its own, got {body}"
        );
        let restated_keys: Vec<String> = if row.by_subnet {
            vec![SUBNET_ID.to_string(), AVAILABILITY_ZONE.to_string()]
        } else {
            vec![AVAILABILITY_ZONE.to_string()]
        };
        assert_eq!(
            keys_in_order(case, &restated_details),
            restated_keys,
            "case {case:?}: expected exactly {restated_keys:?} in that order, got \
             {restated_details:?}"
        );
        assert_eq!(
            (
                member(case, &restated_details, SUBNET_ID),
                member(case, &restated_details, AVAILABILITY_ZONE),
            ),
            (subnet_id, zone),
            "case {case:?}: both answers must name one place, got {restated_details:?} beside \
             {recorded_details:?}"
        );

        // And the LOG still holds the step under its own document: the restated answer is a
        // projection of that record, not a second record of its own.
        let logged = logged_details(&router, case, &group, &activity_id).await;
        assert_eq!(
            logged, recorded_details,
            "case {case:?}: the log's record of the step must be the one the first answer \
             carried, got {logged:?}"
        );
    }
}
