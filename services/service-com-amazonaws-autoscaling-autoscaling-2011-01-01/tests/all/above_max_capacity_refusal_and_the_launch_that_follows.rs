// SPDX-License-Identifier: CC0-1.0

//! The whole round trip a client makes around a group's `MaxSize`: the capacity the bound does
//! NOT admit, and the capacity it does.
//!
//! THE RULE: a group converges on the capacity it is configured for and reports its own
//! `MaxSize`; `SetDesiredCapacity` above that stored maximum is REFUSED — HTTP 400, error code
//! `ValidationError`, the sentence naming the capacity the request asked for and the group's
//! stored maximum — and that refusal is INERT, so the group goes on reporting the capacity and
//! the very members it already held, every one of them in service, with no activity appended to
//! its log, for as long as a client watches; while a capacity the maximum DOES admit is served
//! and ADDS the shortfall — the members already there are retained rather than replaced, and
//! every member the group then reports in service is an instance Amazon EC2 reports `running`.
//!
//! The rows span what that generalises over: how many subnets the group is placed over, which
//! version selector its launch template reference carries (`$Latest`, `$Default`, a literal
//! number, no selector at all), the bounds the group is configured with, how many instances it
//! holds while the refusal is answered, how FAR past the maximum the refused request reaches,
//! and whether the capacity that is then admitted is the maximum itself or the capacity the
//! group already holds. Each row's refusal sentence is built from that row's own numbers, so a
//! message carrying some other request's values fails the row instead of passing it.
//!
//! What the sibling suites own: `refused_capacity_change_holds_the_group` watches the group a
//! refusal leaves behind for a group placed over ONE subnet and pinned to its template's
//! default version, and `members_in_service_run_in_amazon_ec2` owns the Amazon EC2 state of the
//! members one launch brings into service. What is added here is the two halves TOGETHER, in
//! the shape a client that guards its capacity changes against the bound drives them: the
//! refusal, the window it changed nothing over, and the legal change that then adds an instance
//! beside the one the group already had.
//!
//! Every wait below looks for its CONDITION under a generous deadline, and every "it stays" is
//! a count of LOOKS, so machine load decides how long a row takes and never whether it passes.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use smithy_server_runtime::MultiServiceRouter;

use crate::support::{
    borrowed, capacity_above_max_message, create_launch_template, emulator, p, query, seed_subnets,
    tag_value, tag_values,
};

/// The `LifecycleState` a member that is in service is reported in, and the `InstanceStateName`
/// Amazon EC2 reports for an instance that runs — written out here rather than taken from the
/// crate, so a wrong constant in the implementation cannot make this suite pass.
const IN_SERVICE: &str = "InService";
const EC2_RUNNING: &str = "running";

/// The wire error code the query protocol carries for a refused client request.
const VALIDATION_ERROR: &str = "ValidationError";

/// How long a row waits for a condition the group already owes, and how often it looks: far
/// above every span this service owes a launch, because the deadline is only here so a
/// condition that never arrives is a failure rather than a hang.
const DEADLINE: Duration = Duration::from_secs(120);
const POLL: Duration = Duration::from_millis(25);

/// How many times a row LOOKS AGAIN at the group the refusal left behind before it accepts that
/// the group is standing still, and how long one look waits before the next.
///
/// A count of looks rather than a measurement of time: each look reads the group again and
/// asserts what it reports, so a group that moves while nothing asked it to fails the row at the
/// look that saw it. The looks together span more than the longest instant this service owes a
/// group of its own accord (the instant a group that is owed capacity attempts its launch
/// again), so a move the clock makes falls inside the window.
const STEADY_LOOKS: usize = 200;
const LOOK_INTERVAL: Duration = Duration::from_millis(50);

/// How a row's launch template reference names the version it launches from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Version {
    /// `$Latest`, the selector that floats on the template's newest version.
    Latest,
    /// `$Default`, the one that floats on its default version.
    Default,
    /// The template's own version number, read back from Amazon EC2's create.
    Numbered,
    /// No `Version` member at all.
    Absent,
}

/// One row of the table.
struct Row {
    case: &'static str,
    /// How many subnets the group is placed over.
    subnets: usize,
    /// How the group names the launch-template version.
    version: Version,
    /// The bounds the group is configured with.
    min_size: i32,
    max_size: i32,
    /// The capacity it is created with, and holds while the refusal is answered.
    held: i32,
    /// The capacity the refused request asks for, above `max_size`.
    asked: i32,
    /// The capacity asked for after the refusal, which the bounds DO admit.
    admitted: i32,
}

/// ROW 1: the shape a client that bootstraps one instance of a two-instance group drives — two
/// subnets, floating on `$Latest`, far past the maximum, then the maximum itself.
#[tokio::test]
async fn a_capacity_far_above_a_maximum_of_two_is_refused_and_then_the_maximum_is_served() {
    round_trip_around_the_maximum(
        1,
        Row {
            case: "two subnets on $Latest: one of two held, five asked for, then two",
            subnets: 2,
            version: Version::Latest,
            min_size: 0,
            max_size: 2,
            held: 1,
            asked: 5,
            admitted: 2,
        },
    )
    .await;
}

/// ROW 2: one subnet, the template's default version, one past a higher maximum, and a legal
/// change that fills the group to that maximum from one instance below it.
#[tokio::test]
async fn a_capacity_one_above_a_maximum_of_three_is_refused_and_then_the_maximum_is_served() {
    round_trip_around_the_maximum(
        2,
        Row {
            case: "one subnet on $Default: two of three held, four asked for, then three",
            subnets: 1,
            version: Version::Default,
            min_size: 1,
            max_size: 3,
            held: 2,
            asked: 4,
            admitted: 3,
        },
    )
    .await;
}

/// ROW 3: a group already AT its maximum — the refusal is about the bound rather than about the
/// shortfall — whose legal change asks for the capacity it already holds, so it adds nothing and
/// still replaces nothing.
#[tokio::test]
async fn a_capacity_above_the_maximum_of_a_full_group_is_refused_and_changes_nothing() {
    round_trip_around_the_maximum(
        3,
        Row {
            case: "three subnets at a numbered version: two of two held, three asked for, then \
                   two again",
            subnets: 3,
            version: Version::Numbered,
            min_size: 0,
            max_size: 2,
            held: 2,
            asked: 3,
            admitted: 2,
        },
    )
    .await;
}

/// ROW 4: a group created with no capacity at all and no version selector, refused far past a
/// maximum of one, then filled to that maximum — the launch is the first member it ever holds.
#[tokio::test]
async fn a_capacity_above_a_maximum_of_one_is_refused_and_then_the_single_unit_is_served() {
    round_trip_around_the_maximum(
        4,
        Row {
            case: "two subnets with no version selector: nothing held, nine asked for, then one",
            subnets: 2,
            version: Version::Absent,
            min_size: 0,
            max_size: 1,
            held: 0,
            asked: 9,
            admitted: 1,
        },
    )
    .await;
}

/// Drive one row end to end.
async fn round_trip_around_the_maximum(index: usize, row: Row) {
    let case = row.case;
    let (router, engine) = emulator();
    let subnets = seed_subnets(&engine, row.subnets);
    let placement = subnets
        .iter()
        .map(|subnet| subnet.id.as_str())
        .collect::<Vec<&str>>()
        .join(",");
    let template = format!("lt-above-max-{index}");
    let (_, latest_version) = create_launch_template(&router, &template).await;

    let group = format!("asg-above-max-{index}");
    let mut params = vec![
        p("AutoScalingGroupName", &group),
        p("LaunchTemplate.LaunchTemplateName", &template),
        p("MinSize", row.min_size.to_string()),
        p("MaxSize", row.max_size.to_string()),
        p("DesiredCapacity", row.held.to_string()),
        p("VPCZoneIdentifier", placement),
        // The grace period the recorded client configures: the group checks the health of a
        // member as soon as it is in service, so nothing here is covered by a window.
        p("HealthCheckGracePeriod", "0"),
    ];
    match row.version {
        Version::Latest => params.push(p("LaunchTemplate.Version", "$Latest")),
        Version::Default => params.push(p("LaunchTemplate.Version", "$Default")),
        Version::Numbered => params.push(p("LaunchTemplate.Version", latest_version.clone())),
        Version::Absent => {}
    }
    let (status, body) = query(&router, "CreateAutoScalingGroup", &borrowed(&params)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the group must be created, got {status} with {body}"
    );

    // ---- the capacity the group was configured for, and the maximum it reports ----
    let before = settled_members(&router, case, &group, row.held).await;
    let reported_max = described_member(&router, case, &group, "MaxSize").await;
    assert_eq!(
        reported_max,
        row.max_size.to_string(),
        "case {case:?}: the group must report the maximum it was configured with, got \
         {reported_max:?}"
    );
    let activities_before = activity_count(&router, case, &group).await;

    // ---- the capacity that maximum does not admit ----
    let (status, body) = set_desired_capacity(&router, &group, row.asked).await;
    assert_eq!(
        status, 400,
        "case {case:?}: the capacity {} is above the group's maximum {} and must be refused, \
         got {status} with {body}",
        row.asked, row.max_size
    );
    let code = tag_value(&body, "Code");
    assert_eq!(
        code, VALIDATION_ERROR,
        "case {case:?}: the refusal must carry {VALIDATION_ERROR:?}, got {code:?} with {body}"
    );
    let wanted = capacity_above_max_message(row.asked, row.max_size);
    let message = tag_value(&body, "Message");
    assert_eq!(
        message, wanted,
        "case {case:?}: the refusal must name the capacity asked for and the group's stored \
         maximum, expected {wanted:?}, got {message:?}"
    );

    // ---- which moved nothing, however often the group is read ----
    let expected: BTreeSet<String> = before.iter().cloned().collect();
    for look in 0..STEADY_LOOKS {
        // Where the instances LIVE, first: a launch the refusal must not have started would be
        // an Amazon EC2 instance of the account carrying this group's name, so the service that
        // owns them is what says none was launched.
        let running = group_instances_in_ec2(&router, case, &group).await;
        assert_eq!(
            running, expected,
            "case {case:?}, look {look}: a refused capacity change launches no instance, so \
             Amazon EC2 must hold exactly the members the group already had ({expected:?}), got \
             {running:?}"
        );
        let (ids, states, capacity) = group_state(&router, case, &group).await;
        assert_eq!(
            ids.iter().cloned().collect::<BTreeSet<String>>(),
            expected,
            "case {case:?}, look {look}: a refused capacity change leaves the members the group \
             held ({expected:?}), got {ids:?}"
        );
        assert!(
            states.iter().all(|state| state == IN_SERVICE),
            "case {case:?}, look {look}: every member must stay {IN_SERVICE}, got {states:?}"
        );
        assert_eq!(
            capacity,
            row.held.to_string(),
            "case {case:?}, look {look}: the group must keep the capacity it held ({}), got \
             {capacity:?}",
            row.held
        );
        let activities = activity_count(&router, case, &group).await;
        assert_eq!(
            activities, activities_before,
            "case {case:?}, look {look}: a refused capacity change starts no scaling activity, \
             got {activities} where the group had {activities_before}"
        );
        tokio::time::sleep(LOOK_INTERVAL).await;
    }

    // ---- and the capacity it does admit, which ADDS the shortfall ----
    let (status, body) = set_desired_capacity(&router, &group, row.admitted).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the capacity {} is inside the group's bounds and must be served, got \
         {status} with {body}",
        row.admitted
    );
    let after = settled_members(&router, case, &group, row.admitted).await;
    let settled: BTreeSet<String> = after.iter().cloned().collect();
    assert!(
        expected.is_subset(&settled),
        "case {case:?}: the members the group already held must still be there — an addition, \
         not a replacement — got {settled:?} against {expected:?}"
    );

    // Every member the group now reports in service is an instance Amazon EC2 runs.
    for instance_id in &after {
        let state = ec2_instance_state(&router, case, instance_id).await;
        assert_eq!(
            state, EC2_RUNNING,
            "case {case:?}: the member {instance_id} the group reports {IN_SERVICE} must be an \
             instance Amazon EC2 reports {EC2_RUNNING}, got {state:?} for {after:?}"
        );
    }
}

/// Ask the group for `capacity` without honouring its cooldown, and answer what came back.
async fn set_desired_capacity(
    router: &MultiServiceRouter,
    group: &str,
    capacity: i32,
) -> (u16, String) {
    query(
        router,
        "SetDesiredCapacity",
        &[
            ("AutoScalingGroupName", group),
            ("DesiredCapacity", capacity.to_string().as_str()),
            ("HonorCooldown", "false"),
        ],
    )
    .await
}

/// The ids the group reports (sorted), the `LifecycleState` of each member, and the
/// `DesiredCapacity` it reports.
async fn group_state(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
) -> (Vec<String>, Vec<String>, String) {
    let (status, body) = query(
        router,
        "DescribeAutoScalingGroups",
        &[("AutoScalingGroupNames.member.1", group)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the group {group:?} must be readable, got {status} with {body}"
    );
    let mut ids = tag_values(&body, "InstanceId");
    ids.sort();
    (
        ids,
        tag_values(&body, "LifecycleState"),
        tag_value(&body, "DesiredCapacity"),
    )
}

/// One member of the group's own record, read back over the wire.
async fn described_member(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
    member: &str,
) -> String {
    let (status, body) = query(
        router,
        "DescribeAutoScalingGroups",
        &[("AutoScalingGroupNames.member.1", group)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the group {group:?} must be readable, got {status} with {body}"
    );
    tag_value(&body, member)
}

/// Look at the group until it holds exactly `count` member(s), every one of them in service, and
/// answer their ids sorted; fail with what it last reported once [`DEADLINE`] has passed.
async fn settled_members(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
    count: i32,
) -> Vec<String> {
    let wanted = usize::try_from(count).expect("a configured capacity is not negative");
    let deadline = Instant::now() + DEADLINE;
    loop {
        let (ids, states, capacity) = group_state(router, case, group).await;
        if ids.len() == wanted && states.iter().all(|state| state == IN_SERVICE) {
            return ids;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the group must hold {wanted} member(s), every one of them \
             {IN_SERVICE}, got {ids:?} in {states:?} at capacity {capacity:?}"
        );
        tokio::time::sleep(POLL).await;
    }
}

/// How many scaling activities the group's own log holds.
async fn activity_count(router: &MultiServiceRouter, case: &str, group: &str) -> usize {
    let (status, body) = query(
        router,
        "DescribeScalingActivities",
        &[("AutoScalingGroupName", group)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the activities of {group:?} must be readable, got {status} with {body}"
    );
    tag_values(&body, "ActivityId").len()
}

/// What Amazon EC2 reports one instance's state as, read from a `DescribeInstances` that named
/// exactly that instance.
async fn ec2_instance_state(router: &MultiServiceRouter, case: &str, instance_id: &str) -> String {
    let (status, body) = crate::support::ec2_query(
        router,
        "DescribeInstances",
        &[p("InstanceId.1", instance_id)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeInstances({instance_id:?}) must be served, got {status} with \
         {body}"
    );
    tag_value(&tag_value(&body, "instanceState"), "name")
}

/// Every Amazon EC2 instance of the account that is coming up or running for the group `group`,
/// as that service reports them — the ids tagged with the group's name.
///
/// The tag key and the two instance states are written out here rather than taken from the
/// crate, so a wrong constant in the implementation cannot make this suite pass: Amazon EC2
/// Auto Scaling tags every instance it launches with `aws:autoscaling:groupName`, and
/// `DescribeInstances` filters on `tag:<key>` and `instance-state-name`.
async fn group_instances_in_ec2(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
) -> BTreeSet<String> {
    let (status, body) = crate::support::ec2_query(
        router,
        "DescribeInstances",
        &[
            p("Filter.1.Name", "tag:aws:autoscaling:groupName"),
            p("Filter.1.Value.1", group),
            p("Filter.2.Name", "instance-state-name"),
            p("Filter.2.Value.1", "pending"),
            p("Filter.2.Value.2", "running"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the account's instances of {group:?} must be readable, got {status} \
         with {body}"
    );
    tag_values(&body, "instanceId").into_iter().collect()
}
