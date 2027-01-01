// SPDX-License-Identifier: CC0-1.0

//! The WARM POOL an instance refresh moves ON to, and the warmup it waits before it.
//!
//! RULE: `InstanceWarmup` is "a time period, in seconds, during which an instance refresh
//! waits before moving on to replacing the next instance after a new instance enters the
//! `InService` state"
//! (`smithy_query(query="doc",shape="RefreshPreferences",member="InstanceWarmup")`), so the
//! wait stands before an instance the refresh moves ON to. For a group that has a warm pool the
//! instances it moves on to include that pool's own: the two pools are replaced in order, the
//! group's members first and the pool's after
//! (`smithy_query(query="shape",shape="InstanceRefreshProgressDetails")`), so a refresh that has
//! replaced every member still has the pool to move on to and holds for the warmup before it
//! rather than completing.
//!
//! The sibling suite `refresh_instance_warmup_between_replacements` drives the same rule over a
//! group with NO warm pool — where the value comes from, and both sides of the wait for the
//! group's own members. This suite is the half that has a second pool to replace, and
//! `refresh_warmup_with_a_warm_pool` is the ROLLBACK of such a refresh, which moves on to
//! neither pool; both start from the fixture here.
//!
//! Nothing here sleeps for a span or asserts on the wall clock: each wait looks again until its
//! condition holds, and the warmup these groups run under is far longer than any deadline a case
//! allows, so a refresh still holding for it is told apart from one merely taking its time.

use smithy_server_runtime::MultiServiceRouter;

use crate::support::{borrowed, p, query, tag_value, tag_values};

/// The launch template every group here launches from, seeded by the harness.
pub(crate) const TEMPLATE: &str = "lt-refresh";

/// The version of it the groups are pinned to, which is also what makes a refresh of them one a
/// rollback can reverse: a floating version pins no configuration to go back to.
pub(crate) const VERSION: &str = "1";

/// A warmup far longer than any wait these suites are willing to sit through, in the seconds the
/// member carries it in.
pub(crate) const LONG_WARMUP: &str = "300";

/// How many instances the group serves, and the depth its warm pool keeps at least: one member to
/// replace, and a pool the refresh then has an instance to move on to in.
pub(crate) const CAPACITY: usize = 1;
pub(crate) const POOL_SIZE: usize = 1;

/// The pool state the warm pool is put with, which is also the state it maintains its instances
/// in — reported as `Warmed:<state>` on each of them.
pub(crate) const POOL_STATE: &str = "Stopped";

/// How long a poll here keeps looking before it gives up: generous against the few seconds a
/// refresh of one member owes, and far short of [`LONG_WARMUP`].
pub(crate) const POLL_DEADLINE: ::std::time::Duration = ::std::time::Duration::from_secs(90);

/// How long one poll waits before looking again.
pub(crate) const LOOK_AGAIN: ::std::time::Duration = ::std::time::Duration::from_millis(50);

/// How long a refresh that is HOLDING for the warmup has to go on holding for the hold to be a
/// hold rather than the gap between two of its own moves: many times the span one move takes
/// ([`INSTANCE_REFRESH_REPLACEMENT_SECONDS`]), and a small fraction of [`LONG_WARMUP`], so a
/// refresh that owed no warmup would be finished inside it on any host.
pub(crate) const HELD_WINDOW: ::std::time::Duration =
    ::std::time::Duration::from_secs(5 * INSTANCE_REFRESH_REPLACEMENT_SECONDS);

/// The seconds one move of a replacement takes to come due, from the service's own constant, so
/// this suite and the implementation cannot drift apart.
const INSTANCE_REFRESH_REPLACEMENT_SECONDS: u64 =
    service_com_amazonaws_autoscaling_autoscaling_2011_01_01::state::INSTANCE_REFRESH_REPLACEMENT
        .as_secs();

/// Create one group of [`CAPACITY`] members with a warm pool of [`POOL_SIZE`], look again until
/// both pools hold what they are configured for, and answer the members it serves.
pub(crate) async fn group_with_a_warm_pool(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
    subnet: &str,
) -> Vec<String> {
    let params = vec![
        p("AutoScalingGroupName", group),
        p("LaunchTemplate.LaunchTemplateName", TEMPLATE),
        p("LaunchTemplate.Version", VERSION),
        p("MinSize", "0"),
        p("MaxSize", (CAPACITY + POOL_SIZE + 1).to_string()),
        p("DesiredCapacity", CAPACITY.to_string()),
        p("VPCZoneIdentifier", subnet),
    ];
    let (status, body) = query(router, "CreateAutoScalingGroup", &borrowed(&params)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateAutoScalingGroup expected 200, got {status}: {body}"
    );
    let (status, body) = query(
        router,
        "PutWarmPool",
        &[
            ("AutoScalingGroupName", group),
            ("MinSize", POOL_SIZE.to_string().as_str()),
            ("PoolState", POOL_STATE),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: PutWarmPool expected 200, got {status}: {body}"
    );
    let members = serving_members_of(router, case, group).await;
    prepared_pool(router, case, group).await;
    members
}

/// The members of the group that are SERVING, as a client reads them.
pub(crate) async fn serving(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
) -> Vec<String> {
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
    crate::support::list_members(&body, "Instances")
        .into_iter()
        .filter(|member| tag_value(member, "LifecycleState") == "InService")
        .map(|member| tag_value(member, "InstanceId"))
        .collect()
}

/// Look again until the group serves [`CAPACITY`] members, and answer them.
pub(crate) async fn serving_members_of(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
) -> Vec<String> {
    let deadline = ::std::time::Instant::now() + POLL_DEADLINE;
    loop {
        let members = serving(router, case, group).await;
        if members.len() == CAPACITY {
            return members;
        }
        assert!(
            ::std::time::Instant::now() < deadline,
            "case {case:?}: the group never served {CAPACITY} member(s), it serves {members:?}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// Look again until the warm pool has prepared the instances it maintains.
///
/// At least [`POOL_SIZE`] of them: how deep the pool really runs is the pool's own business — the
/// capacity it is configured for — and what matters here is that the refresh has an instance in
/// it to move on to.
pub(crate) async fn prepared_pool(router: &MultiServiceRouter, case: &str, group: &str) {
    let warmed = format!("Warmed:{POOL_STATE}");
    let deadline = ::std::time::Instant::now() + POLL_DEADLINE;
    loop {
        let (status, body) = query(
            router,
            "DescribeWarmPool",
            &[("AutoScalingGroupName", group)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeWarmPool expected 200, got {status}: {body}"
        );
        let ready = tag_values(&body, "LifecycleState")
            .into_iter()
            .filter(|state| *state == warmed)
            .count();
        if ready >= POOL_SIZE {
            return;
        }
        assert!(
            ::std::time::Instant::now() < deadline,
            "case {case:?}: the warm pool never prepared {POOL_SIZE} instance(s) in {warmed}, it \
             reports {body}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// Start one refresh of `group` under [`LONG_WARMUP`], with a desired configuration — the
/// refresh's own record of what it is moving the group to, which is what a rollback goes back
/// from.
pub(crate) async fn start_refresh(router: &MultiServiceRouter, case: &str, group: &str) {
    let params = vec![
        p("AutoScalingGroupName", group),
        p("Preferences.InstanceWarmup", LONG_WARMUP),
        p(
            "DesiredConfiguration.LaunchTemplate.LaunchTemplateName",
            TEMPLATE,
        ),
        p("DesiredConfiguration.LaunchTemplate.Version", VERSION),
    ];
    let (status, body) = query(router, "StartInstanceRefresh", &borrowed(&params)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: StartInstanceRefresh expected 200, got {status}: {body}"
    );
}

/// The `Status` the group's one instance refresh reports, and the whole answer it came in.
pub(crate) async fn reported_refresh(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
) -> (String, String) {
    let (status, body) = query(
        router,
        "DescribeInstanceRefreshes",
        &[("AutoScalingGroupName", group)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeInstanceRefreshes expected 200, got {status}: {body}"
    );
    (tag_value(&body, "Status"), body)
}

/// Look again until none of `originals` is serving any more, which is the refresh having replaced
/// every MEMBER of the group — the point at which the pool is all it has left.
pub(crate) async fn every_member_replaced(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
    originals: &[String],
) {
    let deadline = ::std::time::Instant::now() + POLL_DEADLINE;
    loop {
        let members = serving(router, case, group).await;
        if !members.iter().any(|member| originals.contains(member)) {
            return;
        }
        assert!(
            ::std::time::Instant::now() < deadline,
            "case {case:?}: the refresh never replaced {originals:?}, the group serves {members:?}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// RULE: with every member of the group replaced the refresh still has the warm pool's own
/// instances to replace, so it holds for the warmup before them rather than completing.
#[tokio::test]
async fn a_refresh_holds_for_the_warmup_before_the_warm_pool_it_moves_on_to() {
    let case = "one member replaced, a warm pool still to replace";
    let (router, engine) = crate::support::emulator();
    let subnet = crate::support::seed_subnets(&engine, 1)
        .first()
        .expect("one seeded subnet")
        .id
        .clone();
    let group = "asg-refresh-warmup-before-the-pool";
    let originals = group_with_a_warm_pool(&router, case, group, &subnet).await;

    start_refresh(&router, case, group).await;
    every_member_replaced(&router, case, group, &originals).await;

    // The refresh is HOLDING, not merely between two of its own moves: for a window many times
    // the span one move takes — and a small fraction of the warmup it runs under — every read
    // reports it still in progress with the pool's own half not begun. A refresh that owed no
    // warmup here would have taken its pool step one move later and completed well inside this
    // window, so looking once would not have told the two apart.
    let window_ends = ::std::time::Instant::now() + HELD_WINDOW;
    while ::std::time::Instant::now() < window_ends {
        let (status, body) = reported_refresh(&router, case, group).await;
        assert_eq!(
            status, "InProgress",
            "case {case:?}: expected the refresh to be holding for the warmup it waits before \
             the pool, got {status:?}: {body}"
        );
        let pool = crate::support::element_body(&body, "WarmPoolProgress").unwrap_or_default();
        assert_eq!(
            tag_value(pool, "PercentageComplete"),
            "0",
            "case {case:?}: the pool's own replacement waits out that warmup, so none of it has \
             been made, got {body}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }

    let (status, body) = reported_refresh(&router, case, group).await;
    assert_eq!(
        status, "InProgress",
        "case {case:?}: expected the refresh to be holding for the warmup it waits before the \
         pool, got {status:?}: {body}"
    );
}
