// SPDX-License-Identifier: CC0-1.0

//! That the health checks of a registration are really made at the cadence its target group was
//! created with — read over the wire, with no assertion on elapsed time anywhere.
//!
//! The RULE asserted here: **`HealthCheckIntervalSeconds` is "the approximate amount of time, in
//! seconds, between health checks of an individual target", so the checks of a registration are
//! spaced by the cadence the caller asked for and the Nth of them falls N cadences into the
//! checking. A registration of a group checked every five seconds therefore reaches the finding
//! its first check makes while a registration of a group checked every minute or more is still
//! one whose health the load balancer has not determined — the first check of THAT group has not
//! come due yet.**
//!
//! Why it matters: a client configures a short cadence precisely so a verdict arrives soon, and
//! reads a long one as the promise that a target is not condemned on one stale look. An emulator
//! that spaces every group's checks alike reports a verdict for the second kind of group long
//! before any run of checks at its own cadence could have been made — which a client that waits
//! for `unhealthy_threshold × interval` seconds of real checking before believing the answer
//! sees as a verdict about nothing.
//!
//! How it is asserted WITHOUT a clock assertion: the groups are registered together and the
//! finding of the short-cadence group's checks is POLLED for; the states of the long-cadence
//! groups are then read at that same instant. The condition is therefore an ORDER between two
//! registrations rather than a span — it holds however fast or slow the host runs, since every
//! long cadence here needs more than one short-cadence verdict's worth of time before even its
//! FIRST check comes due. The stored schedule each group holds is read out of the one store the
//! handlers write, against the crate's own reading of the group's cadence, so nothing here
//! restates the handler's arithmetic.
//!
//! The rows differ along what the rule generalises over: the long cadence the row configures (a
//! minute, two minutes, and the longest the member admits), each crossed with the same
//! short-cadence group.

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use service_com_amazonaws_elasticloadbalancingv2_elasticloadbalancing_v10::state as elb;
use smithy_server_runtime::MultiServiceRouter;

use crate::listener_rules::{create_listener, create_load_balancer};
use crate::provisioning_loop::{action, call, emulator, first_text, health_block, members, p};

/// How long the finding of the SHORT-cadence group's checks is waited for, and how often it is
/// looked for. Many times that group's own cadence, because the deadline is only here so a
/// failure is a failure rather than a hang: the wait looks for its CONDITION.
const DEADLINE: Duration = Duration::from_secs(60);
const POLL: Duration = Duration::from_millis(50);

/// The `TargetHealthStateEnum` values this suite reads back.
const INITIAL: &str = "initial";
const HEALTHY: &str = "healthy";

/// The network the target groups are created in, and the instance every group registers. The
/// account's EC2 inventory holds nothing for either — only this service is mounted — so a check
/// of such a registration observes nothing contradicting it and passes, which is what makes the
/// `healthy` below the finding of a check that was really made.
const VPC: &str = "vpc-0cadence00000007";
const TARGET: &str = "i-0aaaaaaaaaaaaaad1";

/// The cadence the SHORT-cadence group is checked at: the shortest
/// `HealthCheckIntervalSeconds` admits ("the range is 5-300"), so its first check is the soonest
/// any group's can be.
const SHORT_CADENCE: &str = "5";

/// The long cadences the rows configure, each one many times [`SHORT_CADENCE`]: a minute, two
/// minutes, and the longest the member admits.
const LONG_CADENCES: [&str; 3] = ["60", "120", "300"];

/// Create an HTTP target group checked every `interval` seconds, and answer its ARN.
async fn target_group(router: &MultiServiceRouter, case: &str, name: &str, interval: &str) -> String {
    let mut form = action("CreateTargetGroup");
    form.push(p("Name", name));
    form.push(p("Protocol", "HTTP"));
    form.push(p("Port", "80"));
    form.push(p("TargetType", "instance"));
    form.push(p("VpcId", VPC));
    form.push(p("HealthCheckIntervalSeconds", interval));
    form.push(p("HealthCheckTimeoutSeconds", "2"));
    form.push(p("HealthyThresholdCount", "2"));
    form.push(p("UnhealthyThresholdCount", "2"));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from CreateTargetGroup, got {} body {}",
        reply.status, reply.body
    );
    reply
        .text("TargetGroupArn")
        .unwrap_or_else(|| panic!("case {case:?}: no TargetGroupArn in {}", reply.body))
}

/// Attach a load balancer to `group` — which is what starts its checks — and register [`TARGET`]
/// with it.
async fn attach_and_register(
    router: &MultiServiceRouter,
    case: &str,
    slug: &str,
    group: &str,
) {
    let balancer = create_load_balancer(router, &format!("cadence-{slug}-alb")).await;
    create_listener(router, &balancer, group, 80).await;
    let mut form = action("RegisterTargets");
    form.push(p("TargetGroupArn", group));
    form.push(p("Targets.member.1.Id", TARGET));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from RegisterTargets, got {} body {}",
        reply.status, reply.body
    );
}

/// The `TargetHealth$State` of every registration the target group `arn` holds, as a client
/// reads it.
async fn states(router: &MultiServiceRouter, case: &str, arn: &str) -> Vec<String> {
    let mut form = action("DescribeTargetHealth");
    form.push(p("TargetGroupArn", arn));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from DescribeTargetHealth, got {} body {}",
        reply.status, reply.body
    );
    members(&reply.body, "TargetHealthDescriptions")
        .iter()
        // The health's own element, because the override beside it carries members of the same
        // names ([`health_block`]).
        .map(|description| first_text(&health_block(description), "State").unwrap_or_default())
        .collect()
}

/// `(the instant the registration was made, the instant its next check is due, the spacing the
/// group's checks come at)` for the one registration of `arn`, read out of the store the
/// handlers write.
fn scheduled(
    engine: &Arc<engine::InMemoryEngine>,
    case: &str,
    arn: &str,
) -> (SystemTime, SystemTime, Duration) {
    let state = elb::service_state(&**engine).expect("the shared engine holds the ELBv2 store");
    let store = state.lock();
    let group = store
        .target_groups
        .get(arn)
        .unwrap_or_else(|| panic!("case {case:?}: the store holds the target group"));
    let target = group
        .targets
        .values()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: the group holds the registration"));
    (
        target.registered_at,
        target.checks_due_at,
        elb::health_check_interval(group),
    )
}

/// RULE: the checks are made at the cadence the caller asked for, so a group checked every five
/// seconds reaches the finding of its first check while a group checked every minute or more is
/// still one whose health has not been determined.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_checks_of_a_registration_come_at_the_cadence_its_group_asked_for() {
    let (router, engine) = emulator();

    // Every group stood up and registered before anything is waited for, so their checks run on
    // the one clock rather than one row waiting out the next row's setup.
    let short = target_group(&router, SHORT_CADENCE, "cadence-short-tg", SHORT_CADENCE).await;
    attach_and_register(&router, SHORT_CADENCE, "short", &short).await;
    let mut long: Vec<(&str, String)> = Vec::new();
    for cadence in LONG_CADENCES {
        let group = target_group(
            &router,
            cadence,
            &format!("cadence-long-{cadence}-tg"),
            cadence,
        )
        .await;
        attach_and_register(&router, cadence, &format!("long-{cadence}"), &group).await;
        long.push((cadence, group));
    }

    // THE SCHEDULE each group stored: the first check of its registration is one of that group's
    // own cadences into the checking, and not at the instant it began.
    for (case, group) in std::iter::once((SHORT_CADENCE, &short))
        .chain(long.iter().map(|(cadence, group)| (*cadence, group)))
    {
        let (registered_at, checks_due_at, spacing) = scheduled(&engine, case, group);
        let configured = Duration::from_secs(case.parse::<u64>().expect("a cadence in seconds"));
        assert_eq!(
            spacing, configured,
            "case {case:?}: expected the checks {configured:?} apart, got {spacing:?}"
        );
        let into = checks_due_at
            .duration_since(registered_at)
            .unwrap_or_default();
        assert_eq!(
            into, configured,
            "case {case:?}: expected the first check one cadence of {configured:?} into the \
             checking, got it {into:?} in"
        );
    }

    // The CONDITION: the short-cadence group reaches the finding its own first check makes.
    let deadline = Instant::now() + DEADLINE;
    loop {
        let found = states(&router, SHORT_CADENCE, &short).await;
        let settled = found.iter().any(|state| state == HEALTHY);
        if settled || Instant::now() >= deadline {
            assert!(
                settled,
                "case {SHORT_CADENCE:?}: expected the registration to reach {HEALTHY} on the \
                 verdict its first check makes, got {found:?}"
            );
            break;
        }
        ::tokio::time::sleep(POLL).await;
    }

    // ...and at that same instant every long-cadence group is still one whose health the load
    // balancer has not determined: its first check has not come due.
    for (case, group) in &long {
        let found = states(&router, case, group).await;
        assert!(
            found.iter().all(|state| state == INITIAL),
            "case {case:?}: a group checked every {case} seconds cannot have reached a verdict \
             while one checked every {SHORT_CADENCE} seconds has only just reached its first, \
             got {found:?}"
        );
    }
}
