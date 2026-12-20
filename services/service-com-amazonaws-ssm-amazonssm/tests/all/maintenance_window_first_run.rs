// SPDX-License-Identifier: CC0-1.0

//! A maintenance window records a run of itself only once an occurrence of its own schedule has
//! come round.
//!
//! RULE under test: "Describes the information about an execution of a maintenance window"
//! (`smithy_query(query="shape",shape="MaintenanceWindowExecution")`) — an execution record, and
//! the `WindowExecutionId` and `StartTime` ("the time the execution started") it carries, exists
//! for an occurrence of the window that has BEGUN and for nothing else. So a window whose next
//! occurrence is still ahead reports `WindowExecutions: []`, however much is registered with it:
//! creating the window, registering a target and registering a task start no occurrence of it, and
//! the occurrences it is still going to open at are reported by a DIFFERENT operation,
//! `DescribeMaintenanceWindowSchedule`, as `ScheduledWindowExecutions`. Once the clock HAS reached
//! an occurrence, that occurrence opens exactly one run, which the clock carries to a terminal
//! `MaintenanceWindowExecutionStatus` and which reads back by the id it was executed under.
//!
//! Every occurrence a row here is about stands FURTHER ahead of the create than the lead-in this
//! emulator compresses, or has already passed; the one occurrence inside that lead — a window
//! created to run within minutes — is pinned by `all/maintenance_window_first_run_inside_the_lead.rs`.
//!
//! The rows span the class the rule generalises over: the FORM of the schedule (a one-time
//! `at(...)` instant, a rate in minutes and in days and in months, a daily cron, a weekly cron, a
//! body in this service's own cron dialect) and how far ahead of the create its first occurrence
//! stands (minutes, an hour, half a day, days, a month, a year).
//!
//! The harness is the one in `all/maintenance_window_first_run_lead.rs`, which pins the other side
//! of the same rule — which occurrence a window that HAS run will run at next. The ONE thing
//! reached through the engine is the window's `CreatedDate`, moved BACK so an occurrence its own
//! schedule names has already passed: the schedule is read against the clock, so ageing the window
//! is how a row asks about an occurrence the clock has reached without waiting one out. Nothing
//! here sleeps for a transition and nothing asserts on elapsed time: a read that waits looks AGAIN
//! until the condition holds or the shared deadline passes.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ec2_instance_managed_nodes::Emulator;
use crate::maintenance_window_first_run_lead::{
    opened_runs, runs, upcoming, window_on, DEADLINE, LOOKS, NON_TERMINAL, POLL_PAUSE,
};
use crate::maintenance_window_waits_for_the_work_it_started::{
    automation_task, given_runbook, is_terminal, reported_actions, run_until, ssm, status_of,
    window_past_its_first_group, window_service_role,
};
use crate::parameter_store::{call, router_with_engine};

/// Every `MaintenanceWindowExecutionStatus` the modelled enum declares
/// (`smithy_query(query="shape",shape="MaintenanceWindowExecutionStatus")`), so a row can pin
/// that a reported status is one of them.
const EXECUTION_STATUSES: [&str; 8] = [
    "PENDING",
    "IN_PROGRESS",
    "SUCCESS",
    "FAILED",
    "TIMED_OUT",
    "CANCELLING",
    "CANCELLED",
    "SKIPPED_OVERLAPPING",
];

/// The length the modelled `MaintenanceWindowExecutionId` states (@length 36..36), which the id
/// a run is issued carries.
const EXECUTION_ID_LENGTH: usize = 36;

/// A day, as a span.
const ONE_DAY: Duration = Duration::from_secs(24 * 3_600);

/// A one-time `at(...)` body naming the instant `ahead` from now, in the local-date-and-time
/// form that expression states its instant in (`at(yyyy-mm-ddThh:mm:ss)`, read in the window's
/// own zone, which is UTC when it states none).
pub(crate) fn at_in(ahead: Duration) -> String {
    let at = ::chrono::Utc::now()
        + ::chrono::Duration::from_std(ahead).expect("the span is a chrono duration");
    format!("at({})", at.format("%Y-%m-%dT%H:%M:%S"))
}

/// A daily cron naming ONE hour of the day — the hour standing half a day from the clock, so the
/// occurrence it names is always far ahead whenever the row runs.
fn daily_cron() -> String {
    let hour = (::chrono::Timelike::hour(&::chrono::Utc::now()) + 12) % 24;
    format!("cron(0 {hour} ? * * *)")
}

/// A weekly cron naming ONE weekday — the day three days from today, so the occurrence it names
/// is always days ahead whenever the row runs. The day-of-week field states the three-letter
/// name the service's cron reference documents.
fn weekly_cron() -> String {
    const WEEKDAYS: [&str; 7] = ["SUN", "MON", "TUE", "WED", "THU", "FRI", "SAT"];
    let today = ::chrono::Datelike::weekday(&::chrono::Utc::now()).num_days_from_sunday() as usize;
    let day = WEEKDAYS[(today + 3) % WEEKDAYS.len()];
    format!("cron(0 2 ? * {day} *)")
}

/// Look at `window_id`'s runs again until one of them reports a terminal status, or until
/// [`DEADLINE`] passes, and answer every run the window holds then.
pub(crate) async fn settled_runs(router: &MultiServiceRouter, case: &str, window_id: &str) -> Vec<Value> {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let listed = runs(router, case, window_id).await;
        if listed.iter().any(|run| {
            run["Status"]
                .as_str()
                .is_some_and(|status| !NON_TERMINAL.contains(&status))
        }) {
            return listed;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the window's run to settle with nothing but the clock \
             running, got {listed:?}"
        );
        ::tokio::time::sleep(POLL_PAUSE).await;
    }
}

/// Register one node target with `window_id` — the shape a client registers before it registers a
/// task — and answer the `WindowTargetId`.
async fn register_target(router: &MultiServiceRouter, case: &str, window_id: &str) -> String {
    let (status, registered) = call(
        router,
        "RegisterTargetWithMaintenanceWindow",
        &json!({
            "WindowId": window_id,
            "ResourceType": "INSTANCE",
            "Targets": [{ "Key": "InstanceIds", "Values": ["i-0123456789abcdef0"] }],
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the target must be registered, got {status} {registered}"
    );
    registered["WindowTargetId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the register reports a WindowTargetId, got {registered}"))
        .to_string()
}

/// RULE: a window whose next occurrence is still AHEAD has opened no run — the create and the
/// registrations started none — while the occurrences it is going to open at are reported as its
/// upcoming executions.
#[tokio::test]
async fn a_window_whose_occurrence_is_still_ahead_opens_no_run() {
    // (case, the schedule, how far the window's creation is moved back)
    let rows: [(&str, String, Duration); 8] = [
        (
            "a one-time instant an hour ahead",
            at_in(Duration::from_secs(3_600)),
            Duration::ZERO,
        ),
        (
            "a one-time instant a year ahead",
            at_in(365 * ONE_DAY),
            Duration::ZERO,
        ),
        (
            // One occurrence a day, half a day ahead of the create: the schedule the reported
            // defect was filed about.
            "a daily cron at a fixed hour",
            daily_cron(),
            Duration::ZERO,
        ),
        (
            "a weekly cron on one weekday",
            weekly_cron(),
            Duration::ZERO,
        ),
        (
            "a rate of one day",
            "rate(1 day)".to_string(),
            Duration::ZERO,
        ),
        (
            "a rate of thirty days",
            "rate(30 days)".to_string(),
            Duration::ZERO,
        ),
        (
            // The series is anchored at the creation, so a window created a fifth of a period ago
            // has its first occurrence four fifths of a period ahead.
            "a rate in minutes whose first occurrence is still ahead",
            "rate(10 minutes)".to_string(),
            Duration::from_secs(120),
        ),
        (
            // A body in this service's own cron dialect, naming the last day of one January
            // years from now.
            "a dialect cron naming an instant years ahead",
            "cron(0 0 L 1 ? 2099)".to_string(),
            Duration::ZERO,
        ),
    ];

    for (ordinal, (case, schedule, aged)) in rows.into_iter().enumerate() {
        let (router, engine) = router_with_engine();
        let window_id = window_on(
            &router,
            &engine,
            case,
            &format!("never-run-window-{ordinal}"),
            &schedule,
            aged,
            true,
        )
        .await;
        // A registered target as well as a registered task: neither registration starts an
        // occurrence of the window.
        register_target(&router, case, &window_id).await;

        // However often the window is read it holds no run: one opened by the READING rather than
        // by the clock shows up as a later look answering differently.
        for look in 0..LOOKS {
            let listed = runs(&router, case, &window_id).await;
            assert!(
                listed.is_empty(),
                "case {case:?}: look {look} expected no execution of a window that has never run, \
                 got {listed:?}"
            );
            ::tokio::time::sleep(POLL_PAUSE).await;
        }

        // What the window IS waiting for is reported where a client reads it: the occurrences
        // ahead of it, as `ScheduledWindowExecutions`.
        let scheduled = upcoming(&router, case, &window_id).await;
        assert!(
            !scheduled.is_empty()
                && scheduled
                    .iter()
                    .all(|at| at["ExecutionTime"].as_str().is_some()),
            "case {case:?}: the occurrences the window is still going to open at are reported as \
             its upcoming executions, got {scheduled:?}"
        );
    }
}

/// RULE, the other way round: an occurrence the clock HAS reached opens exactly one run, whatever
/// form the schedule takes — and reading the window again neither opens another nor replaces it.
#[tokio::test]
async fn an_occurrence_the_clock_has_reached_opens_one_run() {
    // (case, the schedule, how far the window's creation is moved back) — each row is moved back
    // just past ONE occurrence of its own series, so exactly one of them has come round.
    let rows: [(&str, &str, Duration); 4] = [
        (
            "a rate in minutes, just past its first occurrence",
            "rate(4 minutes)",
            Duration::from_secs(4 * 60 + 30),
        ),
        (
            "a rate of thirty days, just past its first occurrence",
            "rate(30 days)",
            30 * ONE_DAY + Duration::from_secs(30),
        ),
        (
            "a rate of one hour, just past its first occurrence",
            "rate(1 hour)",
            Duration::from_secs(3_600 + 30),
        ),
        (
            "a rate of one day, just past its first occurrence",
            "rate(1 day)",
            ONE_DAY + Duration::from_secs(30),
        ),
    ];

    for (ordinal, (case, schedule, aged)) in rows.into_iter().enumerate() {
        let (router, engine) = router_with_engine();
        let window_id = window_on(
            &router,
            &engine,
            case,
            &format!("occurred-window-{ordinal}"),
            schedule,
            aged,
            true,
        )
        .await;

        let listed = opened_runs(&router, case, &window_id).await;
        assert_eq!(
            listed.len(),
            1,
            "case {case:?}: one occurrence opens one run, got {listed:?}"
        );
        let run = &listed[0];
        assert_eq!(
            run["WindowId"].as_str(),
            Some(window_id.as_str()),
            "case {case:?}: the run names the window it is a run of, got {run}"
        );
        let status = run["Status"].as_str().unwrap_or_default();
        assert!(
            EXECUTION_STATUSES.contains(&status),
            "case {case:?}: a run reports a modelled status, got {run}"
        );
        let first = run["WindowExecutionId"].as_str().unwrap_or_default();
        assert_eq!(
            first.len(),
            EXECUTION_ID_LENGTH,
            "case {case:?}: the run is issued an execution id of the modelled length, got {run}"
        );

        // And the run stays the one run of that occurrence: reading again neither opens another
        // nor replaces it.
        for look in 0..LOOKS {
            let again = runs(&router, case, &window_id).await;
            let ids: Vec<&str> = again
                .iter()
                .filter_map(|run| run["WindowExecutionId"].as_str())
                .collect();
            assert_eq!(
                ids,
                vec![first],
                "case {case:?}: look {look} must report the same single run, got {again:?}"
            );
        }
    }
}

/// RULE, for what that run DOES: the run an occurrence that has come round opened is a real run of
/// the window — the clock carries it to a terminal status from the instant the occurrence stood
/// at, and it reads back by the id it was executed under.
#[tokio::test]
async fn the_run_of_an_occurrence_that_has_come_round_reaches_an_outcome() {
    // (case, the schedule, how far the window's creation is moved back)
    let rows: [(&str, &str, Duration); 2] = [
        (
            "a daily rate one period past its first occurrence",
            "rate(1 day)",
            ONE_DAY + Duration::from_secs(30),
        ),
        (
            "a rate of thirty days past its first occurrence",
            "rate(30 days)",
            30 * ONE_DAY + Duration::from_secs(30),
        ),
    ];

    for (ordinal, (case, schedule, aged)) in rows.into_iter().enumerate() {
        let (router, engine) = router_with_engine();
        let window_id = window_on(
            &router,
            &engine,
            case,
            &format!("settling-window-{ordinal}"),
            schedule,
            aged,
            true,
        )
        .await;

        let settled = settled_runs(&router, case, &window_id).await;
        assert_eq!(
            settled.len(),
            1,
            "case {case:?}: the settled window still holds its one run, got {settled:?}"
        );
        let run = &settled[0];
        assert_eq!(
            run["Status"].as_str(),
            Some("SUCCESS"),
            "case {case:?}: a run nothing failed and nothing cancelled settles on SUCCESS, got \
             {run}"
        );
        // "The time the execution started" and "The time the execution finished"
        // (`MaintenanceWindowExecution$StartTime` / `$EndTime`) are both known of a run that is
        // over.
        assert!(
            run["StartTime"].is_number() && run["EndTime"].is_number(),
            "case {case:?}: a run that is over reports when it started and when it finished, got \
             {run}"
        );

        // The run is backed by state of its own: it reads back by the id it was executed under,
        // carrying the task execution its dispatch recorded.
        let execution_id = run["WindowExecutionId"].as_str().unwrap_or_default();
        let (status, read) = call(
            &router,
            "GetMaintenanceWindowExecution",
            &json!({ "WindowExecutionId": execution_id }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the run must read back by its id, got {status} {read}"
        );
        assert_eq!(
            (
                read["WindowExecutionId"].as_str(),
                read["Status"].as_str(),
            ),
            (Some(execution_id), Some("SUCCESS")),
            "case {case:?}: the read reports the run the listing did, got {read}"
        );
        assert!(
            read["TaskIds"]
                .as_array()
                .is_some_and(|task_ids| !task_ids.is_empty()),
            "case {case:?}: the run carries the task execution it dispatched, got {read}"
        );
    }
}

/// RULE, end to end for the shape a client that schedules automation uses: the occurrence a
/// window's schedule has reached really starts the runbook the task registered with it names, in
/// Automation, and the run reports what that execution came to.
///
/// The runbook is created over this service's own `CreateDocument` and the service role the task
/// runs as over IAM's `CreateRole`, through the harness in `all/ec2_instance_managed_nodes.rs`;
/// nothing of the window is reached through the engine except its `CreatedDate`, so the whole
/// shape goes through the front door.
#[tokio::test]
async fn an_occurrence_runs_the_automation_task_registered_with_it() {
    let emulator = Emulator::new();
    let case = "a window carrying one AUTOMATION task, past an occurrence";
    let role = window_service_role(&emulator, case, "occurrence-automation-role").await;
    let runbook = "occurrence-window-runbook";
    given_runbook(&emulator, case, runbook, "PT0S").await;

    let window = window_past_its_first_group(
        &emulator,
        case,
        "occurrence-automation-window",
        &[automation_task(runbook, 1, &role)],
    )
    .await;

    let settled = run_until(&emulator, case, &window, "the run to settle", |run| {
        is_terminal(&status_of(run))
    })
    .await;
    assert_eq!(
        status_of(&settled),
        "SUCCESS",
        "case {case:?}: the run reports what the runbook its task started came to, got {settled}"
    );

    // The work really ran where that work lives: the dispatch reports the Automation execution
    // that handled it, and that execution is Automation's own record of this runbook.
    let run_id = settled["WindowExecutionId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the run reports its id, got {settled}"));
    let actions = reported_actions(&emulator, case, run_id, runbook).await;
    assert_eq!(
        actions.len(),
        1,
        "case {case:?}: the task reports the one action that handled it, got {actions:?}"
    );
    let execution = ssm(
        &emulator,
        case,
        "GetAutomationExecution",
        &json!({ "AutomationExecutionId": actions[0] }),
    )
    .await;
    assert_eq!(
        (
            execution["AutomationExecution"]["AutomationExecutionStatus"].as_str(),
            execution["AutomationExecution"]["DocumentName"].as_str(),
        ),
        (Some("Success"), Some(runbook)),
        "case {case:?}: the run settled, so the execution it started has finished its own \
         runbook, got {execution}"
    );
}
