// SPDX-License-Identifier: CC0-1.0

//! WHEN the first run of a maintenance window opens: the occurrence a window is created INSIDE.
//!
//! RULE under test: an occurrence of a window's schedule opens one run of that window once the
//! clock has reached it, and the instants a `cron(...)` body states are MINUTES — "[Minutes]
//! [Hours] [Day_of_Month] [Month] [Day_of_Week] [Year]" is the layout it states, minutes being its
//! finest field, and every instant this service reports a window at is written to that same minute
//! (`smithy_query(query="shape",shape="MaintenanceWindowStringDateTime")` is a plain string the
//! service writes). So a window created inside a minute its own schedule names was created inside
//! that occurrence and opens its run at it, rather than sitting out the rest of that minute and
//! waiting for the next one — while a schedule stating an instant INSIDE a minute (a `cron(...)`
//! body carrying its own seconds field) or anchored at the window's own creation (a `rate(...)`
//! series) is read to the second exactly as it states it, so an occurrence of one the clock has not
//! reached, standing past the lead a window's first run is brought forward from, opens no run.
//!
//! The run such an occurrence opens never stands before the window existed: it opens at the
//! create, so a caller reading straight after it still sees the run `PENDING`.
//!
//! Every occurrence a row here expects NO run for stands further ahead of the create than the
//! lead-in this emulator compresses
//! (`service_com_amazonaws_ssm_amazonssm::state::maintenance_window_runs::FIRST_RUN_LEAD`, pinned
//! by `all/maintenance_window_first_run_inside_the_lead.rs`), so what each of those rows is about
//! is the minute its schedule names and nothing else. Which instant a schedule's own search for the
//! first occurrence starts after — the minute the window was created in, or the create itself for a
//! body stating a second of its own — is pinned per schedule form by the unit table of
//! `MaintenanceWindowRecord::first_run_searches_after`.
//!
//! The rows span the class the rule generalises over: WHICH minutes the schedule names relative to
//! the one the window is created in (every minute, this minute by name, a minute that is not this
//! one) and WHETHER the schedule states its occurrences to the minute at all (a body stating its own
//! seconds, a rate anchored at the create). Every row
//! goes through the front door a client uses, and nothing here sleeps for a transition or asserts
//! on elapsed time: the minutes a row names are taken off the clock, so the row holds however it
//! is timed.

use serde_json::json;
use service_com_amazonaws_ssm_amazonssm::state::maintenance_window_runs::FIRST_RUN_LEAD;

use crate::maintenance_window_first_run_lead::{runs, upcoming, window_on, LOOKS};
use crate::parameter_store::{call, router_with_engine};

/// Every `MaintenanceWindowExecutionStatus` the modelled enum declares
/// (`smithy_query(query="shape",shape="MaintenanceWindowExecutionStatus")`), so a row can pin that
/// a reported status is one of them.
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

/// How many minutes the hour holds, which is the field a `cron(...)` body names its minute in.
const MINUTES_IN_AN_HOUR: u32 = 60;

/// How many seconds the minute holds, the unit a `cron(...)` body states a SECONDS field of its
/// own in.
const SECONDS_IN_A_MINUTE: u32 = 60;

/// Half a minute, in seconds: how far from the clock a row places an instant INSIDE a minute, so
/// that the row is never timed into that instant either side of it.
const HALF_A_MINUTE: u32 = SECONDS_IN_A_MINUTE / 2;

/// How many minutes ahead of the create a row places an occurrence it expects NO run for: past the
/// lead the first run of a window is brought forward from, with two minutes to spare so the row
/// holds however the create falls against the minute boundary.
fn minutes_past_the_lead() -> u32 {
    (FIRST_RUN_LEAD.as_secs() / u64::from(SECONDS_IN_A_MINUTE)) as u32 + 2
}

/// The minute of the hour the clock stands in.
fn this_minute() -> u32 {
    ::chrono::Timelike::minute(&::chrono::Utc::now())
}

/// The second of the minute the clock stands in.
fn this_second() -> u32 {
    ::chrono::Timelike::second(&::chrono::Utc::now())
}

/// A `cron(...)` body naming the minute `ahead` minutes past the one the clock stands in and the
/// one after it.
///
/// TWO minutes, so the body states the minute the window is created in however the create falls
/// against the boundary: `ahead` of zero names the creation minute whether or not the clock rolls
/// over during the create, and `ahead` of two names neither of them.
fn cron_naming_minutes_from_now(ahead: u32) -> String {
    let first = (this_minute() + ahead) % MINUTES_IN_AN_HOUR;
    let second = (first + 1) % MINUTES_IN_AN_HOUR;
    format!("cron({first},{second} * * * ? *)")
}

/// The same two minutes, with a SECONDS field of its own in front of the six documented ones: an
/// occurrence standing HALF A MINUTE from the clock inside each of those minutes rather than at
/// the minute itself, so the row stands half a minute clear of that instant whichever side of it
/// the create falls.
fn cron_naming_a_second_inside_minutes_from_now(ahead: u32) -> String {
    let second = (this_second() + HALF_A_MINUTE) % SECONDS_IN_A_MINUTE;
    let body = cron_naming_minutes_from_now(ahead);
    let fields = body
        .trim_start_matches("cron(")
        .trim_end_matches(')')
        .to_string();
    format!("cron({second} {fields})")
}

/// RULE: a window created inside a minute its own schedule names opens its run at that occurrence,
/// and one created inside a minute its schedule does not name opens none.
#[tokio::test]
async fn a_window_runs_at_the_occurrence_it_was_created_inside() {
    // (case, the schedule, whether the occurrence the window was created inside opened a run)
    let rows: [(&str, String, bool); 6] = [
        (
            "a cron naming every minute",
            "cron(0/1 * * * ? *)".to_string(),
            true,
        ),
        (
            "a cron naming every minute as a wildcard",
            "cron(* * * * ? *)".to_string(),
            true,
        ),
        (
            "a cron naming the minute of the hour the window is created in",
            cron_naming_minutes_from_now(0),
            true,
        ),
        (
            "a cron naming a minute of the hour that is not the one the window is created in",
            cron_naming_minutes_from_now(minutes_past_the_lead()),
            false,
        ),
        (
            // A body stating its own seconds names an instant INSIDE the minute, so the minute it
            // names is no occurrence of it: the window runs at the instant itself, which stands
            // past the lead here.
            "a cron stating a second of its own inside a minute past the lead",
            cron_naming_a_second_inside_minutes_from_now(minutes_past_the_lead()),
            false,
        ),
        (
            // A rate series is anchored at the window's own creation, so its first occurrence
            // stands a whole period after the create however the create is timed — a period past
            // the lead here.
            "a rate of ten minutes, anchored at the window's creation",
            "rate(10 minutes)".to_string(),
            false,
        ),
    ];

    for (ordinal, (case, schedule, opens_a_run)) in rows.into_iter().enumerate() {
        let (router, engine) = router_with_engine();
        let window_id = window_on(
            &router,
            &engine,
            case,
            &format!("created-inside-window-{ordinal}"),
            &schedule,
            // Nothing is aged: the row is about the occurrence the CREATE itself fell inside.
            std::time::Duration::ZERO,
            true,
        )
        .await;

        // The run is owed from the create, so the first read reports it: a window the clock has
        // left alone reports none, and neither of them changes with how often it is read.
        for look in 0..LOOKS {
            let listed = runs(&router, case, &window_id).await;
            assert_eq!(
                !listed.is_empty(),
                opens_a_run,
                "case {case:?}: look {look} expected the runs the occurrence the window was \
                 created inside owes, got {listed:?}"
            );
        }

        // A window still waiting for an occurrence reports the ones it is going to open at, and
        // nothing more is asked of it.
        let scheduled = upcoming(&router, case, &window_id).await;
        assert!(
            !scheduled.is_empty()
                && scheduled
                    .iter()
                    .all(|at| at["ExecutionTime"].as_str().is_some()),
            "case {case:?}: the occurrences the window is going to open at are reported as its \
             upcoming executions, got {scheduled:?}"
        );
        if !opens_a_run {
            continue;
        }

        let listed = runs(&router, case, &window_id).await;
        let run = listed
            .first()
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: the window opened its run, got {listed:?}"));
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

        // The run stands where the window does: "the time the execution started"
        // (`MaintenanceWindowExecution$StartTime`) is never before the window that opened it was
        // created, so the spans the clock gives the run are counted from the create.
        let (status_code, read_window) = call(
            &router,
            "GetMaintenanceWindow",
            &json!({ "WindowId": window_id }),
        )
        .await;
        assert_eq!(
            status_code, 200,
            "case {case:?}: the window must be readable, got {status_code} {read_window}"
        );
        let created = read_window["CreatedDate"].as_f64().unwrap_or_else(|| {
            panic!("case {case:?}: the window reports its CreatedDate, got {read_window}")
        });
        let started = run["StartTime"]
            .as_f64()
            .unwrap_or_else(|| panic!("case {case:?}: the run reports its StartTime, got {run}"));
        assert!(
            started >= created,
            "case {case:?}: a run never starts before the window existed, got StartTime \
             {started} against CreatedDate {created}"
        );

        // And it is a run backed by state of its own: it reads back by the id it was executed
        // under, reporting the same status the listing did.
        let execution_id = run["WindowExecutionId"].as_str().unwrap_or_default();
        let (status_code, read_run) = call(
            &router,
            "GetMaintenanceWindowExecution",
            &json!({ "WindowExecutionId": execution_id }),
        )
        .await;
        assert_eq!(
            status_code, 200,
            "case {case:?}: the run must read back by its id, got {status_code} {read_run}"
        );
        assert_eq!(
            read_run["WindowExecutionId"].as_str(),
            Some(execution_id),
            "case {case:?}: the read reports the run the listing did, got {read_run}"
        );
    }
}
