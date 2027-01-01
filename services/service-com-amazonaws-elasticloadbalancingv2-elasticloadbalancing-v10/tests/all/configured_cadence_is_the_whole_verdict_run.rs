// SPDX-License-Identifier: CC0-1.0

//! That the RUN of health checks a target-health verdict is counted from is the client's OWN
//! arithmetic — `UnhealthyThresholdCount`/`HealthyThresholdCount` checks, one
//! `HealthCheckIntervalSeconds` apart — never a single probe, and never longer than a client
//! polling for that verdict can wait, read over the wire and out of the one store the handlers
//! write.
//!
//! RULE under test: **the cadence a create asked for is a duration the CALLER configured, so the
//! checks of a registration are made exactly that far apart —
//! `HealthCheckIntervalSeconds` is "the approximate amount of time, in seconds, between health
//! checks of an individual target" (range 5-300) — and the verdict a run of consecutive checks
//! decides (`UnhealthyThresholdCount`, "the number of consecutive health check failures required
//! before considering a target unhealthy", range 2-10, and the successes `HealthyThresholdCount`
//! counts) is therefore reached no sooner than that many of those cadences after checking on the
//! registration began — for as long as the whole run is one a client POLLING for that verdict can
//! reach. A configuration whose run would outlast the span this emulator holds such a client at is
//! paced to it: the checks still come one spacing apart and the verdict still takes as many of
//! them as the threshold counts, at the widest spacing that keeps the whole run inside that span.
//! A group whose create asked for NO cadence is checked at the span this emulator owes a move of
//! its own clock in: the figure such a create materialised is the documented default a READ
//! answers rather than a duration a client is waiting out.**
//!
//! Why it matters: those two members exist so a client can decide how fast this one signal may
//! move — how long a target that answers 404 on the checked path stays in service, how much
//! flapping is tolerated, how long a deployment gate waits. A verdict shortened to a span of the
//! emulator's own answers `unhealthy` to a client polling for it before the load balancer could
//! have found the target failing as many times as that client's own threshold asks for, so code
//! that measures time-to-unhealthy, or that expects the `initial` window in which the target is
//! still in service, behaves differently here than against the real service.
//!
//! The rows differ along what the rule generalises over: the cadence the create asks for (both
//! published bounds of the member, the value one past each of them, the documented default, one
//! in between that no recording of this emulator cites, and none at all) crossed with the run its
//! thresholds count (both published bounds of the threshold range and one between them).
//!
//! Nothing here asserts on elapsed time: the SCHEDULE is read out of the store and held against
//! the arithmetic each row's own configuration states, and the verdict is POLLED for — on the
//! rows whose whole run the clock owes well inside a generous deadline — until it arrives or that
//! deadline passes.

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use service_com_amazonaws_elasticloadbalancingv2_elasticloadbalancing_v10::state as elb;
use smithy_server_runtime::MultiServiceRouter;

use crate::listener_rules::{create_listener, create_load_balancer};
use crate::provisioning_loop::{action, call, emulator, first_text, health_block, members, p};

/// How long a verdict is waited for, and how often it is looked for. Many times the longest run
/// any row below is polled on: the deadline is only here so a run that never reaches its verdict
/// fails the row instead of hanging it.
const DEADLINE: Duration = Duration::from_secs(60);
const POLL: Duration = Duration::from_millis(50);

/// The span this emulator owes a move of its own clock in, stated here rather than read back from
/// the handler: the run a group that asked for no cadence makes fits inside it.
const CLOCK_OWED_SPAN: Duration = Duration::from_secs(3);

/// The longest run of checks a client POLLING for the verdict is held at, stated here for the same
/// reason: a group that DID ask for a cadence is checked at it, up to the point where the run its
/// own arithmetic asks for would outlast this — past which the run is paced to it rather than left
/// beyond every poll loop a client runs.
const POLLED_RUN: Duration = Duration::from_secs(15);

/// The `TargetHealthStateEnum` values this suite reads: the transient state a registration is
/// reported in while the run deciding its verdict is being made, and the verdict these checks
/// reach (`smithy_query(query="shape",shape="TargetHealthStateEnum")`).
const INITIAL: &str = "initial";
const HEALTHY: &str = "healthy";

/// The network every group below is created in, and the instance each registers. Only this
/// service is mounted, so the account holds no Amazon EC2 record contradicting the registration:
/// a check of it finds the port its group takes traffic on and passes, which is what makes the
/// `healthy` the polled rows reach the finding of checks that were really made at the row's own
/// cadence.
const VPC: &str = "vpc-0runarithmetic01";
const TARGET: &str = "i-0aaaaaaaaaaaaab77";

/// One row: the cadence its create carries (`None` for a create that names none at all) and the
/// run both of its thresholds count.
struct Row {
    case: &'static str,
    slug: &'static str,
    interval: Option<&'static str>,
    threshold: &'static str,
}

/// The shortest and the longest cadence `HealthCheckIntervalSeconds` admits ("the range is 5-300
/// seconds"), which is the range a write outside is refused at: a request carrying a figure past
/// either end is held to the end it passed.
const SHORTEST_CADENCE: &str = "5";
const LONGEST_CADENCE: &str = "300";

/// The rows: both published bounds of the cadence member, one past each of them, the documented
/// default, a value in between that no recording cites and a create that asks for no cadence at
/// all — crossed with both published bounds of the threshold range and one between them.
const ROWS: [Row; 8] = [
    Row {
        case: "the shortest cadence the member admits at the fewest consecutive checks",
        slug: "low",
        interval: Some(SHORTEST_CADENCE),
        threshold: "2",
    },
    Row {
        case: "the shortest cadence the member admits at the most consecutive checks",
        slug: "lowrun",
        interval: Some(SHORTEST_CADENCE),
        threshold: "10",
    },
    Row {
        case: "a ten-second cadence at the fewest consecutive checks",
        slug: "ten",
        interval: Some("10"),
        threshold: "2",
    },
    Row {
        case: "the documented default cadence at five consecutive checks",
        slug: "default",
        interval: Some("30"),
        threshold: "5",
    },
    Row {
        case: "a cadence between the bounds that no recording cites",
        slug: "mid",
        interval: Some("42"),
        threshold: "2",
    },
    Row {
        case: "the longest cadence the member admits at the most consecutive checks",
        slug: "high",
        interval: Some(LONGEST_CADENCE),
        threshold: "10",
    },
    Row {
        case: "no cadence asked for at all, at the fewest consecutive checks",
        slug: "unasked2",
        interval: None,
        threshold: "2",
    },
    Row {
        case: "no cadence asked for at all, at the most consecutive checks",
        slug: "unasked10",
        interval: None,
        threshold: "10",
    },
];

impl Row {
    /// How many consecutive checks this row's verdict is counted from.
    fn checks(&self) -> u32 {
        self.threshold
            .parse::<u32>()
            .expect("the row states a threshold")
    }

    /// The cadence this row's create asked for, and `None` for one that asked for none.
    fn asked_for(&self) -> Option<Duration> {
        self.interval.map(|interval| {
            Duration::from_secs(interval.parse::<u64>().expect("the row states a cadence"))
        })
    }

    /// The whole run this row's configuration asks for, held to the longest run a polling client
    /// is kept at — and, for a row that asked for no cadence, the span this emulator owes a move
    /// of its own clock in.
    fn run(&self) -> Duration {
        self.asked_for().map_or(CLOCK_OWED_SPAN, |cadence| {
            (cadence * self.checks()).min(POLLED_RUN)
        })
    }

    /// The spacing this row's checks really come at: the cadence its create asked for, and the
    /// widest spacing that still keeps the whole run inside [`POLLED_RUN`] where that cadence
    /// would carry the run past it.
    fn spacing(&self) -> Option<Duration> {
        self.asked_for()
            .map(|cadence| cadence.min(POLLED_RUN / self.checks()))
    }

    /// Whether that run is owed well inside [`DEADLINE`], which is what decides whether this row's
    /// verdict is polled for or only the schedule behind it read.
    fn verdict_is_waited_for(&self) -> bool {
        self.run() * 3 <= DEADLINE
    }
}

/// Create one row's HTTP target group and answer its ARN.
async fn target_group(router: &MultiServiceRouter, row: &Row) -> String {
    let mut form = action("CreateTargetGroup");
    form.push(p("Name", &format!("run-arith-{}-tg", row.slug)));
    form.push(p("Protocol", "HTTP"));
    form.push(p("Port", "80"));
    form.push(p("TargetType", "instance"));
    form.push(p("VpcId", VPC));
    if let Some(interval) = row.interval {
        form.push(p("HealthCheckIntervalSeconds", interval));
    }
    // Shorter than the shortest cadence a row asks for: the service refuses a timeout at or above
    // the interval ("health check interval must be greater than the timeout").
    form.push(p("HealthCheckTimeoutSeconds", "2"));
    form.push(p("HealthyThresholdCount", row.threshold));
    form.push(p("UnhealthyThresholdCount", row.threshold));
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

/// Put a load balancer in front of `group` — which is what starts the checks of its
/// registrations — and register [`TARGET`] with it.
async fn attach_and_register(router: &MultiServiceRouter, row: &Row, group: &str, port: i32) {
    let balancer = create_load_balancer(router, &format!("run-arith-{}-alb", row.slug)).await;
    create_listener(router, &balancer, group, port).await;
    let mut form = action("RegisterTargets");
    form.push(p("TargetGroupArn", group));
    form.push(p("Targets.member.1.Id", TARGET));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {:?}: expected 200 from RegisterTargets, got {} body {}",
        row.case, reply.status, reply.body
    );
}

/// `(the instant the registration was made, the instant its next counted check is due, the spacing
/// this group's checks come at)`, read out of the one store the handlers write.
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

/// The `TargetHealth$State` of every registration of `group`, as a client reads it.
async fn states(router: &MultiServiceRouter, case: &str, group: &str) -> Vec<String> {
    let mut form = action("DescribeTargetHealth");
    form.push(p("TargetGroupArn", group));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from DescribeTargetHealth, got {} body {}",
        reply.status, reply.body
    );
    members(&reply.body, "TargetHealthDescriptions")
        .iter()
        // The health's own element, because the administrative override beside it carries members
        // of the same names ([`health_block`]).
        .map(|description| first_text(&health_block(description), "State").unwrap_or_default())
        .collect()
}

/// RULE: the checks of a registration are spaced by exactly the cadence its create asked for, so
/// the run its thresholds count takes that many of those cadences end to end — never a span of
/// this emulator's own, which is what only a group that asked for no cadence is checked at.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_run_a_verdict_takes_is_the_cadence_and_threshold_the_create_asked_for() {
    let (router, engine) = emulator();

    // Every group is stood up and registered before any verdict is waited for, so their checks
    // run on the one clock rather than one row waiting out the next row's setup.
    let mut groups: Vec<(&Row, String)> = Vec::new();
    for (index, row) in ROWS.iter().enumerate() {
        let group = target_group(&router, row).await;
        let port = 8_100 + i32::try_from(index).expect("the row count fits an i32");
        attach_and_register(&router, row, &group, port).await;
        groups.push((row, group));
    }

    for (row, group) in &groups {
        let case = row.case;
        let (registered_at, first_due, spacing) = scheduled(&engine, case, group);

        // THE SPACING: the cadence the create asked for wherever the run it makes is one a poll
        // loop reaches, the widest spacing that keeps that run inside [`POLLED_RUN`] past it, and a
        // span of this emulator's own where the create asked for no cadence at all.
        match row.spacing() {
            Some(expected) => assert_eq!(
                spacing, expected,
                "case {case:?}: expected the checks {expected:?} apart, got {spacing:?}"
            ),
            None => assert!(
                spacing <= CLOCK_OWED_SPAN,
                "case {case:?}: expected a group that asked for no cadence to be checked inside \
                 {CLOCK_OWED_SPAN:?}, got {spacing:?}"
            ),
        }

        // THE FIRST CHECK is one spacing into the checking rather than at the instant it began, so
        // a caller acting straight after the call that began it still reads the transient state.
        let into = first_due.duration_since(registered_at).unwrap_or_default();
        assert_eq!(
            into, spacing,
            "case {case:?}: expected the first check one spacing of {spacing:?} into the \
             checking, got it {into:?} in"
        );

        // THE RUN: that many checks of that spacing, which is the client's own arithmetic wherever
        // a poll loop reaches it — and, past that, a run paced to the span such a loop is held at
        // rather than one shortened to a single probe or to a move of this emulator's own clock.
        let run = spacing * row.checks();
        match row.asked_for() {
            Some(cadence) => {
                assert_eq!(
                    run,
                    row.run(),
                    "case {case:?}: expected the run of {} checks the verdict counts to be {:?}, \
                     got {} checks {spacing:?} apart, which is {run:?}",
                    row.checks(),
                    row.run(),
                    row.checks()
                );
                let asked = cadence * row.checks();
                assert!(
                    asked <= CLOCK_OWED_SPAN || run > CLOCK_OWED_SPAN,
                    "case {case:?}: expected a run its own configuration asks {asked:?} for to \
                     outlast {CLOCK_OWED_SPAN:?}, got {run:?}"
                );
            }
            None => assert!(
                run <= CLOCK_OWED_SPAN,
                "case {case:?}: expected the run of {} checks of a group that asked for no \
                 cadence to be owed inside {CLOCK_OWED_SPAN:?}, got {run:?}",
                row.checks()
            ),
        }
    }

    for (row, group) in &groups {
        let case = row.case;
        // THE CONDITION, on every row whose whole run the clock owes inside the deadline: the
        // verdict those checks reach is really reached, which is what makes the schedule above a
        // schedule really walked.
        if !row.verdict_is_waited_for() {
            let found = states(&router, case, group).await;
            assert!(
                !found.is_empty() && found.iter().all(|state| state == INITIAL),
                "case {case:?}: expected the registration to stay in {INITIAL} until the run of \
                 {} checks its own configuration asks for is in, got {found:?}",
                row.checks()
            );
            continue;
        }
        let deadline = Instant::now() + DEADLINE;
        loop {
            let found = states(&router, case, group).await;
            let settled = found.iter().any(|state| state == HEALTHY);
            if settled || Instant::now() >= deadline {
                assert!(
                    settled,
                    "case {case:?}: expected the registration to leave {INITIAL} for the verdict \
                     its run of {} checks makes, got {found:?}",
                    row.checks()
                );
                break;
            }
            ::tokio::time::sleep(POLL).await;
        }
    }

    // Nothing above depends on the engine outliving the router; naming it keeps the store the
    // schedule was read from alive for the whole run.
    drop::<Arc<engine::InMemoryEngine>>(engine);
}
