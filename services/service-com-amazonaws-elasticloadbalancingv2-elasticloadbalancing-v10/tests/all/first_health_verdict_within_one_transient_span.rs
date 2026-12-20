// SPDX-License-Identifier: CC0-1.0

//! That the verdict a registration's own checks make is REACHED, at the cadence its target
//! group's checks were configured at — and, for a group no caller asked a cadence of, inside the
//! span this emulator settles a transition of its own in.
//!
//! The rule asserted here: **the first check of a registration is owed at the instant this
//! crate's own reading of the group's cadence says it is (`state::first_check_due_at` over
//! `state::health_check_interval`), and the registration then reaches the verdict that check
//! makes with NO further call — the clock materialises it, so a client that registered a target
//! and polls `DescribeTargetHealth` is answered `healthy` for a target that answers.**
//!
//! `HealthCheckIntervalSeconds` is "the approximate amount of time, in seconds, between health
//! checks of an individual target" (the range is 5-300) and `HealthyThresholdCount` "the number
//! of consecutive health check successes required before considering an unhealthy target
//! healthy" (`smithy_query(query="operation",operation="CreateTargetGroup")`). What a client
//! DOES with that verdict is wait for it — a container deployment behind a load balancer waits
//! for one per revision it rolls out — so a registration whose verdict never arrives is a chain
//! that never settles.
//!
//! What this suite holds that [`crate::registration_health_check_schedule`] does not: that the
//! verdict arrives with nothing called in between, read through the wire alone, for a group no
//! caller asked a cadence of as well as for the configured ones. The rows are therefore the
//! cadences whose first check falls inside the span one test may wait: the longer cadences the
//! member admits are asserted on their stored SCHEDULE by that sibling suite, and the run of
//! checks at every cadence is driven on stored instants by this crate's own
//! `state::target_health` tests. The instants are read out of the ONE store the handlers
//! write, against the crate's own reading of the group's cadence, so nothing here restates the
//! handler's arithmetic; nothing asserts on elapsed time, and every wait polls its CONDITION.

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use service_com_amazonaws_elasticloadbalancingv2_elasticloadbalancing_v10::state as elb;
use smithy_server_runtime::MultiServiceRouter;

use crate::listener_rules::{create_listener, create_load_balancer};
use crate::provisioning_loop::{action, call, emulator, first_text, health_block, members, p};

/// How long a leg waits for the finding a registration's own checks make, and how often it
/// looks. Many times the longest cadence a row configures, because the deadline is only here so
/// a failure is a failure rather than a hang: every wait looks for its CONDITION.
const DEADLINE: Duration = Duration::from_secs(90);
const POLL: Duration = Duration::from_millis(50);

/// The `TargetHealthStateEnum` value a registration a check has found passing is reported in.
const HEALTHY: &str = "healthy";

/// The network the target groups below are created in, and the instance every row registers.
/// The account's EC2 inventory holds nothing for either — only this service is mounted — so a
/// check of such a registration observes nothing contradicting it and passes, which is what
/// makes a row's `healthy` the finding of a check that was really made.
const VPC: &str = "vpc-0c0un70000000007";
const TARGET: &str = "i-0aaaaaaaaaaaaaac7";

/// One row: the cadence and thresholds its target group is created with.
struct Row {
    case: &'static str,
    /// What this row's resources are named after.
    slug: &'static str,
    /// `HealthCheckIntervalSeconds` as the create asks for it, and `None` for a create that
    /// asks for no cadence at all.
    interval: Option<&'static str>,
    /// `(HealthyThresholdCount, UnhealthyThresholdCount)`, or `None` for a create that leaves
    /// both at their documented defaults.
    thresholds: Option<(&'static str, &'static str)>,
}

/// The rows span what the rule generalises over: a group no caller asked a cadence of, the
/// shortest cadence the member admits and the ten seconds a client watching a rollout
/// configures, crossed with the runs the thresholds ask for (the fewest either admits, the
/// documented defaults written out, and neither member named at all).
const ROWS: [Row; 4] = [
    Row {
        case: "no cadence asked for at all, at the documented default thresholds",
        slug: "unasked",
        interval: None,
        thresholds: None,
    },
    Row {
        case: "the shortest cadence the member admits, at the fewest consecutive checks",
        slug: "soonest",
        interval: Some("5"),
        thresholds: Some(("2", "2")),
    },
    Row {
        case: "the shortest cadence the member admits, at the documented default thresholds",
        slug: "soonest-default",
        interval: Some("5"),
        thresholds: None,
    },
    Row {
        case: "a ten-second cadence at the documented default thresholds, written out",
        slug: "ten-seconds",
        interval: Some("10"),
        thresholds: Some(("5", "2")),
    },
];

/// Create this row's HTTP target group and answer its ARN.
async fn target_group(router: &MultiServiceRouter, row: &Row) -> String {
    let mut form = action("CreateTargetGroup");
    form.push(p("Name", &format!("span-{}-tg", row.slug)));
    form.push(p("Protocol", "HTTP"));
    form.push(p("Port", "80"));
    form.push(p("TargetType", "instance"));
    form.push(p("VpcId", VPC));
    if let Some(interval) = row.interval {
        form.push(p("HealthCheckIntervalSeconds", interval));
    }
    if let Some((healthy, unhealthy)) = row.thresholds {
        form.push(p("HealthyThresholdCount", healthy));
        form.push(p("UnhealthyThresholdCount", unhealthy));
    }
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {:?}: expected 200 from CreateTargetGroup, got {} body {}",
        row.case, reply.status, reply.body
    );
    reply
        .text("TargetGroupArn")
        .unwrap_or_else(|| panic!("case {:?}: no TargetGroupArn in {}", row.case, reply.body))
}

/// Register [`TARGET`] with the target group `arn` names, on the group's own port.
async fn register(router: &MultiServiceRouter, case: &str, arn: &str) {
    let mut form = action("RegisterTargets");
    form.push(p("TargetGroupArn", arn));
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

/// `(registered_at, checks_due_at, owed_at)` for the one registration of `arn`, read out of the
/// store the handlers write and against the crate's own reading of the schedule.
fn scheduled(
    engine: &Arc<engine::InMemoryEngine>,
    case: &str,
    arn: &str,
) -> (SystemTime, SystemTime, SystemTime) {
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
        elb::first_check_due_at(group, target.registered_at),
    )
}

/// RULE: whatever cadence a group's checks were configured at, its registration's first check is
/// owed at the instant the schedule says and the registration reaches the verdict that check
/// makes with no further call.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_registration_reaches_the_verdict_its_first_check_makes() {
    let (router, engine) = emulator();

    // Every row stood up first, so their checks run over the same span rather than one row
    // waiting out the next row's.
    let mut groups: Vec<(&Row, String)> = Vec::new();
    for row in &ROWS {
        let group = target_group(&router, row).await;
        let balancer = create_load_balancer(&router, &format!("span-{}-alb", row.slug)).await;
        create_listener(&router, &balancer, &group, 80).await;
        register(&router, row.case, &group).await;

        let (registered_at, checks_due_at, owed_at) = scheduled(&engine, row.case, &group);
        assert_eq!(
            checks_due_at,
            owed_at,
            "case {:?}: expected the first check at the instant the schedule owes it, got it {:?} \
             into the checking",
            row.case,
            checks_due_at
                .duration_since(registered_at)
                .unwrap_or_default()
        );
        groups.push((row, group));
    }

    // And the verdict that check makes is reached with nothing else called: the poll looks for
    // the CONDITION, and the deadline is only here so a schedule that never reaches it fails.
    for (row, group) in &groups {
        let deadline = Instant::now() + DEADLINE;
        loop {
            let found = states(&router, row.case, group).await;
            let settled = found.iter().any(|state| state == HEALTHY);
            if settled || Instant::now() >= deadline {
                assert!(
                    settled,
                    "case {:?}: expected the registration to reach {HEALTHY} on the verdict its \
                     first check makes, got {found:?}",
                    row.case
                );
                break;
            }
            ::tokio::time::sleep(POLL).await;
        }
    }
}
