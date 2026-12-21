// SPDX-License-Identifier: CC0-1.0

//! That the cadence a READ of a target group reports is the one the caller asked for — the
//! value the create stored, the value a later modify replaced it with, and the documented
//! default for a create that named none.
//!
//! The RULE asserted here: **`HealthCheckIntervalSeconds` is "the approximate amount of time,
//! in seconds, between health checks of an individual target" and its own documented range is
//! 5-300 seconds, so what `DescribeTargetGroups` answers for it is exactly what the last write
//! of the target group stored — and `CreateTargetGroup` materialises the documented default
//! (30) for a request that names no cadence at all, so a client reads a cadence either way.**
//!
//! Why it matters: a client that configures a cadence reads it back to confirm the
//! configuration it deployed, and tooling that reconciles a target group against a desired
//! state diffs exactly this member. The span this emulator's own clock spaces the checks by is
//! a separate question — it is the span it settles every transition of its own in, which
//! `health_check_schedule_window.rs` beside this one asserts — and it must not change what a
//! read reports: the configuration is the caller's, the schedule is the emulator's.
//!
//! The rows differ along what the rule generalises over: each published bound of the member,
//! the documented default, a cadence between them, and a create that names none — each read
//! back after the create and again after a modify writes another of those values onto it.

use smithy_server_runtime::MultiServiceRouter;

use crate::provisioning_loop::{action, call, emulator, first_text, p};

/// The network the target groups are created in.
const VPC: &str = "vpc-0cadence00000007";

/// The cadence `CreateTargetGroup` materialises for a request that names none, which is the
/// documented default of the member.
const DEFAULT_CADENCE: &str = "30";

/// The cadences the rows write: each published bound of the member ("the range is 5-300"), the
/// documented default, and one between them.
const CADENCES: [&str; 4] = ["5", "30", "60", "300"];

/// Create an HTTP target group named `name`, carrying `interval` as its cadence when the row
/// names one at all, and answer its ARN.
async fn create_group(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    interval: Option<&str>,
) -> String {
    let mut form = action("CreateTargetGroup");
    form.push(p("Name", name));
    form.push(p("Protocol", "HTTP"));
    form.push(p("Port", "80"));
    form.push(p("TargetType", "instance"));
    form.push(p("VpcId", VPC));
    if let Some(interval) = interval {
        form.push(p("HealthCheckIntervalSeconds", interval));
    }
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

/// What `DescribeTargetGroups` reports for the cadence of `arn`.
async fn reported_cadence(router: &MultiServiceRouter, case: &str, arn: &str) -> String {
    let mut form = action("DescribeTargetGroups");
    form.push(p("TargetGroupArns.member.1", arn));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from DescribeTargetGroups, got {} body {}",
        reply.status, reply.body
    );
    first_text(&reply.body, "HealthCheckIntervalSeconds").unwrap_or_else(|| {
        panic!(
            "case {case:?}: no HealthCheckIntervalSeconds in {}",
            reply.body
        )
    })
}

/// Write `interval` onto the target group `arn` through `ModifyTargetGroup`.
async fn modify_cadence(router: &MultiServiceRouter, case: &str, arn: &str, interval: &str) {
    let mut form = action("ModifyTargetGroup");
    form.push(p("TargetGroupArn", arn));
    form.push(p("HealthCheckIntervalSeconds", interval));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from ModifyTargetGroup, got {} body {}",
        reply.status, reply.body
    );
}

/// RULE: the cadence a read reports is the one the last write stored, and the documented
/// default for a target group no write named one on.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_cadence_a_read_reports_is_the_one_the_caller_asked_for() {
    let (router, _engine) = emulator();

    // (case, the cadence the create names, the cadence a read must report after it)
    let mut rows: Vec<(String, Option<&str>, &str)> = CADENCES
        .iter()
        .map(|cadence| {
            (
                format!("created at a cadence of {cadence} seconds"),
                Some(*cadence),
                *cadence,
            )
        })
        .collect();
    rows.push((
        "created naming no cadence at all".to_string(),
        None,
        DEFAULT_CADENCE,
    ));

    for (index, (case, asked_for, expected)) in rows.iter().enumerate() {
        let group = create_group(
            &router,
            case,
            &format!("cadence-read-{index}-tg"),
            *asked_for,
        )
        .await;
        let reported = reported_cadence(&router, case, &group).await;
        assert_eq!(
            reported, *expected,
            "case {case:?}: expected the read to report {expected:?}, got {reported:?}"
        );

        // And a MODIFY writes another of those values onto the same group: the read follows the
        // last write, not the create.
        for replacement in CADENCES {
            if replacement == *expected {
                continue;
            }
            modify_cadence(&router, case, &group, replacement).await;
            let reported = reported_cadence(&router, case, &group).await;
            assert_eq!(
                reported, replacement,
                "case {case:?}: after a modify to {replacement:?} the read must report it, got \
                 {reported:?}"
            );
        }
    }
}
