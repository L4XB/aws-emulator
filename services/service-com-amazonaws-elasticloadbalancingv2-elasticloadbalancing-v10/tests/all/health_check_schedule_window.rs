// SPDX-License-Identifier: CC0-1.0

//! That the health checks of a registration are really MADE, and that the run of them a
//! verdict takes lands inside the window a client polling `DescribeTargetHealth` for that
//! verdict waits — read over the wire, with no assertion on elapsed time anywhere.
//!
//! The RULE asserted here: **a verdict is a RUN of consecutive checks —
//! `UnhealthyThresholdCount` is "the number of consecutive health check failures required
//! before considering a target unhealthy" and `HealthyThresholdCount` the successes its
//! counterpart takes — and each check of that run is a step this emulator's own clock owes
//! after the one before it, spaced by the span it settles every transition of its own in.
//! The cadence a caller configured (`HealthCheckIntervalSeconds`, "the approximate amount of
//! time, in seconds, between health checks of an individual target") is held INSIDE that
//! span: a group carrying the documented thirty-second cadence reaches the finding of its
//! checks in the same window as one carrying the shortest cadence the member admits, and what
//! a read reports for the member is the value the write stored either way.**
//!
//! Why it matters: `DescribeTargetHealth` is the only signal a client has for whether a load
//! balancer will route to a target, and every deployment gate, blue/green cutover and
//! stale-target sweep polls it for a verdict. A target group created with the cadences AWS
//! documents would, if those cadences were the spans this emulator's clock really waited out,
//! hold its registrations in `initial` for minutes — longer than any client polls — so the
//! verdict would never be observed at all.
//!
//! How it is asserted WITHOUT a clock assertion: every group is stood up and registered, and
//! each one's verdict is POLLED for until it arrives or a generous deadline passes. The
//! condition is the state each registration reaches, never how fast this host reached it. The
//! stored schedule is read out of the one store the handlers write, against the crate's own
//! reading of the group's spacing, so nothing here restates the handler's arithmetic.
//!
//! The rows differ along what the rule generalises over: the cadence the group was created
//! with (the shortest the member admits, the documented default, a minute, and the longest it
//! admits), a group created with no cadence at all, and the thresholds the verdict's run is
//! counted to. What a READ reports for the member is the subject of
//! `health_check_cadence_is_the_configured_one.rs` beside this one.

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use service_com_amazonaws_elasticloadbalancingv2_elasticloadbalancing_v10::state as elb;
use smithy_server_runtime::MultiServiceRouter;

use crate::listener_rules::{create_listener, create_load_balancer};
use crate::provisioning_loop::{action, call, emulator, first_text, health_block, members, p};

/// How long a verdict is waited for, and how often it is looked for. Generous: the deadline is
/// only here so a failure is a failure rather than a hang — the wait looks for its CONDITION.
const DEADLINE: Duration = Duration::from_secs(60);
const POLL: Duration = Duration::from_millis(50);

/// The `TargetHealthStateEnum` value this suite polls for.
const HEALTHY: &str = "healthy";

/// The network the target groups are created in, and the instance every group registers. The
/// account's EC2 inventory holds nothing for either — only this service is mounted — so a check
/// of such a registration observes nothing contradicting it and passes, which is what makes the
/// `healthy` below the finding of a check that was really made.
const VPC: &str = "vpc-0cadence00000007";
const TARGET: &str = "i-0aaaaaaaaaaaaaad1";

/// One row: the case, the `HealthCheckIntervalSeconds` the create carries (`None` for a create
/// that names none at all, which is left at the documented default), and the
/// `(HealthyThresholdCount, UnhealthyThresholdCount)` the verdict's run is counted to.
type Row = (&'static str, Option<&'static str>, (&'static str, &'static str));

/// The cadences and thresholds the rows drive: the ends of the member's published range ("the
/// range is 5-300"), the cadence AWS documents as the default, a minute, a create naming no
/// cadence, and the ends of the threshold range ("the range is 2-10").
const ROWS: [Row; 6] = [
    ("the shortest cadence the member admits", Some("5"), ("2", "2")),
    ("the documented default cadence", Some("30"), ("2", "2")),
    ("a one-minute cadence", Some("60"), ("2", "2")),
    (
        "the longest cadence the member admits",
        Some("300"),
        ("2", "2"),
    ),
    ("no cadence asked for at all", None, ("2", "2")),
    (
        "the longest cadence at the most consecutive checks the thresholds admit",
        Some("300"),
        ("10", "10"),
    ),
];

/// Create an HTTP target group under one row's schedule, and answer its ARN.
async fn target_group(router: &MultiServiceRouter, row: &Row, name: &str) -> String {
    let (case, interval, (healthy, unhealthy)) = row;
    let mut form = action("CreateTargetGroup");
    form.push(p("Name", name));
    form.push(p("Protocol", "HTTP"));
    form.push(p("Port", "80"));
    form.push(p("TargetType", "instance"));
    form.push(p("VpcId", VPC));
    if let Some(interval) = interval {
        form.push(p("HealthCheckIntervalSeconds", interval));
    }
    form.push(p("HealthCheckTimeoutSeconds", "2"));
    form.push(p("HealthyThresholdCount", healthy));
    form.push(p("UnhealthyThresholdCount", unhealthy));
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
async fn attach_and_register(router: &MultiServiceRouter, case: &str, slug: &str, group: &str) {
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

/// RULE: whatever cadence a target group carries, its registrations' checks are spaced by the
/// span this emulator settles a transition of its own in, so the run of them a verdict takes
/// lands inside the window a client polling for that verdict waits.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn every_configured_cadence_reaches_its_verdict_inside_the_window_a_client_polls() {
    let (router, engine) = emulator();

    // Every group stood up and registered before anything is waited for, so their checks run on
    // the one clock rather than one row waiting out the next row's setup.
    let mut groups: Vec<(&Row, String)> = Vec::new();
    for (index, row) in ROWS.iter().enumerate() {
        let group = target_group(&router, row, &format!("cadence-window-{index}-tg")).await;
        attach_and_register(&router, row.0, &format!("window-{index}"), &group).await;
        groups.push((row, group));
    }

    for (row, group) in &groups {
        let (case, _, _) = row;
        // THE SCHEDULE the group stored: the checks are spaced by the settling span, and the
        // first of them is owed one such spacing into the checking rather than at the instant it
        // began — so a caller acting straight after the call still reads the transient state.
        let (registered_at, checks_due_at, spacing) = scheduled(&engine, case, group);
        assert_eq!(
            spacing,
            elb::SETTLE_AFTER,
            "case {case:?}: expected the checks one settling span apart, got {spacing:?}"
        );
        let into = checks_due_at
            .duration_since(registered_at)
            .unwrap_or_default();
        assert_eq!(
            into, spacing,
            "case {case:?}: expected the first check one spacing of {spacing:?} into the \
             checking, got it {into:?} in"
        );
    }

    // THE CONDITION: every group — the one checked every five seconds and the one checked every
    // five minutes alike — reaches the finding its checks make, inside the window a client polls.
    for (row, group) in &groups {
        let case = row.0;
        let deadline = Instant::now() + DEADLINE;
        loop {
            let found = states(&router, case, group).await;
            let settled = found.iter().any(|state| state == HEALTHY);
            if settled || Instant::now() >= deadline {
                assert!(
                    settled,
                    "case {case:?}: expected the registration to reach {HEALTHY} on the verdict \
                     its run of checks makes, got {found:?}"
                );
                break;
            }
            ::tokio::time::sleep(POLL).await;
        }
    }
}
