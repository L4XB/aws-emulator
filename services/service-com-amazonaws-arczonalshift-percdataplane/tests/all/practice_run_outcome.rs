// SPDX-License-Identifier: CC0-1.0

//! The OUTCOME a practice run reports, driven end to end over the wire.
//!
//! RULE: every practice run reports the verdict it has reached in `practiceRunOutcome`, and
//! the two reads that report a shift — `GetManagedResource`'s `zonalShifts` entries and
//! `ListZonalShifts`'s items — report the same one: `PENDING` while the run is `ACTIVE`
//! ("Outcome value when a practice run is in progress"), then the terminal value the end of
//! the run decides — `FAILED` when the outcome alarm the configuration names goes into the
//! `ALARM` state during the run, `INTERRUPTED` when the run is stopped before its 30
//! minutes are up (a blocking alarm raised mid-run, or a caller's `CancelPracticeRun`), and
//! `SUCCEEDED` when those 30 minutes go by with neither happening. A run ARC itself brought
//! to an end reports `EXPIRED`, the status of a shift that is no longer running; `CANCELED`
//! is what a shift a CALLER canceled reports.
//!
//! The alarms belong to CloudWatch, so this suite mounts both services on ONE shared engine
//! — the way the router mounts them — and creates each alarm and forces its state through
//! CloudWatch's own front door (`PutMetricAlarm`, `SetAlarmState`), never by reaching into a
//! store.
//!
//! The rows differ along what the rule generalises over: WHAT ends the run (an outcome
//! alarm, a blocking alarm, a cancel, the clock, nothing yet), WHICH list the alarm that
//! ends it sits in and how many entries that list holds, and WHICH state the alarm is moved
//! into (`ALARM`, and the states that are not it).

use std::time::{Duration, SystemTime};

use serde_json::{json, Value};

use service_com_amazonaws_arczonalshift_percdataplane::ops::types::PRACTICE_RUN_OUTCOME_VALUES;
use service_com_amazonaws_arczonalshift_percdataplane::state::{
    PRACTICE_RUN_DURATION, PRACTICE_RUN_OUTCOME_FAILED, PRACTICE_RUN_OUTCOME_INTERRUPTED,
    PRACTICE_RUN_OUTCOME_PENDING, PRACTICE_RUN_OUTCOME_SUCCEEDED,
};
use service_com_amazonaws_arczonalshift_percdataplane::ComAmazonawsArczonalshiftPercdataplaneState as ZonalShiftStore;
use smithy_server_runtime::MultiServiceRouter;

use super::practice_run_alarm_blockers::{emulator_with_cloudwatch, given_alarm};
use super::practice_run_configuration::{alarm_arn, get_managed_resource};
use super::practice_run_cancel::cancel_practice_run;
use super::practice_run_start::start_practice_run;
use super::registered_managed_resources::register;
use super::zonal_shift_lifecycle::call;

/// The Availability Zones every resource under test is deployed in; traffic moves away from
/// the first.
const ZONES: &[&str] = &["use1-az1", "use1-az2"];

/// The status and outcome `ListZonalShifts` reports for one shift.
async fn listed(router: &MultiServiceRouter, zonal_shift_id: &str) -> (Option<String>, Option<String>) {
    let (status, body) = call(router, "GET", "/zonalshifts", "").await;
    assert_eq!(
        status, 200,
        "ListZonalShifts: expected 200, got {status} {body}"
    );
    let item = body["items"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .find(|item| item["zonalShiftId"].as_str() == Some(zonal_shift_id))
        .unwrap_or_else(|| panic!("ListZonalShifts reports {zonal_shift_id}, got {body}"));
    (
        item["status"].as_str().map(str::to_string),
        item["practiceRunOutcome"].as_str().map(str::to_string),
    )
}

/// The `appliedStatus` and outcome `GetManagedResource` reports for the shift in progress
/// for a resource; `None` once the run is over, which that read no longer reports. The
/// entry carries no `status` of its own: `ZonalShiftInResource` reports a shift in progress,
/// so what it states is which of them is in effect.
async fn on_resource(
    router: &MultiServiceRouter,
    resource: &str,
    zonal_shift_id: &str,
) -> Option<(Option<String>, Option<String>)> {
    let (status, body) = get_managed_resource(router, resource).await;
    assert_eq!(
        status, 200,
        "GetManagedResource: expected 200, got {status} {body}"
    );
    body["zonalShifts"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .find(|shift| shift["zonalShiftId"].as_str() == Some(zonal_shift_id))
        .map(|shift| {
            (
                shift["appliedStatus"].as_str().map(str::to_string),
                shift["practiceRunOutcome"].as_str().map(str::to_string),
            )
        })
}

/// Hold a practice run configuration naming `outcome_alarms` and `blocking_alarms` by their
/// ARNs, and start a run for `resource`, answering the shift it minted.
async fn given_run(
    router: &MultiServiceRouter,
    resource: &str,
    outcome_alarms: &[&str],
    blocking_alarms: &[&str],
) -> String {
    let conditions = |names: &[&str]| -> Value {
        Value::Array(
            names
                .iter()
                .map(|name| json!({"type": "CLOUDWATCH", "alarmIdentifier": alarm_arn(name)}))
                .collect(),
        )
    };
    let mut body = serde_json::Map::new();
    body.insert("resourceIdentifier".to_string(), json!(resource));
    body.insert("outcomeAlarms".to_string(), conditions(outcome_alarms));
    if !blocking_alarms.is_empty() {
        body.insert("blockingAlarms".to_string(), conditions(blocking_alarms));
    }
    let (status, created) = call(
        router,
        "POST",
        "/configuration",
        &Value::Object(body).to_string(),
    )
    .await;
    assert_eq!(
        status, 201,
        "setup for {resource}: the configuration is created first, got {status} {created}"
    );
    let (status, started) = start_practice_run(router, resource, ZONES[0], "an outcome run").await;
    assert_eq!(
        status, 200,
        "setup for {resource}: the practice run starts, got {status} {started}"
    );
    started["zonalShiftId"]
        .as_str()
        .unwrap_or_else(|| panic!("setup for {resource}: zonalShiftId is required, got {started}"))
        .to_string()
}

/// What one row does to a run in progress, and the status and outcome it then reports.
struct Row {
    case: &'static str,
    outcome_alarms: &'static [&'static str],
    blocking_alarms: &'static [&'static str],
    /// The alarm moved after the run started, and the state it is moved into.
    raised: Option<(&'static str, &'static str)>,
    /// Whether the caller cancels the run.
    canceled: bool,
    /// Whether the run's 30 minutes are made to have gone by.
    run_out: bool,
    status: &'static str,
    outcome: &'static str,
}

/// RULE (above), over the table this suite's module documentation describes.
#[tokio::test]
async fn a_practice_run_reports_the_verdict_it_has_reached() {
    let rows: &[Row] = &[
        Row {
            case: "a run in progress, with nothing sounding",
            outcome_alarms: &["outcome-quiet"],
            blocking_alarms: &["outcome-quiet-blocking"],
            raised: None,
            canceled: false,
            run_out: false,
            status: "ACTIVE",
            outcome: PRACTICE_RUN_OUTCOME_PENDING,
        },
        Row {
            case: "an alarm moved into a state that is not ALARM leaves the run in progress",
            outcome_alarms: &["outcome-insufficient"],
            blocking_alarms: &[],
            raised: Some(("outcome-insufficient", "INSUFFICIENT_DATA")),
            canceled: false,
            run_out: false,
            status: "ACTIVE",
            outcome: PRACTICE_RUN_OUTCOME_PENDING,
        },
        Row {
            case: "the outcome alarm breaches mid-run",
            outcome_alarms: &["outcome-breaching"],
            blocking_alarms: &[],
            raised: Some(("outcome-breaching", "ALARM")),
            canceled: false,
            run_out: false,
            status: "EXPIRED",
            outcome: PRACTICE_RUN_OUTCOME_FAILED,
        },
        Row {
            case: "the third of three outcome alarms breaches mid-run",
            outcome_alarms: &["outcome-three-a", "outcome-three-b", "outcome-three-c"],
            blocking_alarms: &[],
            raised: Some(("outcome-three-c", "ALARM")),
            canceled: false,
            run_out: false,
            status: "EXPIRED",
            outcome: PRACTICE_RUN_OUTCOME_FAILED,
        },
        Row {
            case: "a blocking alarm is raised mid-run",
            outcome_alarms: &["outcome-blocked-outcome"],
            blocking_alarms: &["outcome-blocked-blocking"],
            raised: Some(("outcome-blocked-blocking", "ALARM")),
            canceled: false,
            run_out: false,
            status: "EXPIRED",
            outcome: PRACTICE_RUN_OUTCOME_INTERRUPTED,
        },
        Row {
            case: "the caller cancels the run",
            outcome_alarms: &["outcome-canceled"],
            blocking_alarms: &[],
            raised: None,
            canceled: true,
            run_out: false,
            status: "CANCELED",
            outcome: PRACTICE_RUN_OUTCOME_INTERRUPTED,
        },
        Row {
            case: "the run's 30 minutes go by with nothing sounding",
            outcome_alarms: &["outcome-completed"],
            blocking_alarms: &["outcome-completed-blocking"],
            raised: None,
            canceled: false,
            run_out: true,
            status: "EXPIRED",
            outcome: PRACTICE_RUN_OUTCOME_SUCCEEDED,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let (router, engine) = emulator_with_cloudwatch();
        let resource = format!("arn:aws:eks:us-east-1:000000000000:cluster/outcome-{index}");
        register(&engine, &resource, &format!("outcome-{index}"), ZONES);
        for alarm in row.outcome_alarms.iter().chain(row.blocking_alarms) {
            given_alarm(&router, alarm, "OK").await;
        }

        let zonal_shift_id = given_run(
            &router,
            &resource,
            row.outcome_alarms,
            row.blocking_alarms,
        )
        .await;

        // Before anything ends it, the run in progress carries PENDING through both reads.
        let before = on_resource(&router, &resource, &zonal_shift_id).await;
        assert_eq!(
            before
                .as_ref()
                .map(|(applied, outcome)| (applied.as_deref(), outcome.as_deref())),
            Some((Some("APPLIED"), Some(PRACTICE_RUN_OUTCOME_PENDING))),
            "case {:?}: a run in progress reads APPLIED and PENDING, got {before:?}",
            row.case
        );
        let before_listed = listed(&router, &zonal_shift_id).await;
        assert_eq!(
            (before_listed.0.as_deref(), before_listed.1.as_deref()),
            (Some("ACTIVE"), Some(PRACTICE_RUN_OUTCOME_PENDING)),
            "case {:?}: the listing reports the same run in progress, got {before_listed:?}",
            row.case
        );

        if let Some((alarm, state)) = row.raised {
            given_alarm(&router, alarm, state).await;
        }
        if row.canceled {
            let (status, canceled) = cancel_practice_run(&router, &zonal_shift_id).await;
            assert_eq!(
                status, 200,
                "case {:?}: the cancel answers 200, got {status} {canceled}",
                row.case
            );
        }
        if row.run_out {
            // No modelled operation moves the clock, so the stored run is started far
            // enough in the past that its 30 minutes are up — the seam the clock-driven
            // cases of the sibling suites use.
            let over = SystemTime::now()
                .checked_sub(PRACTICE_RUN_DURATION + Duration::from_secs(60))
                .expect("an instant half an hour ago is representable");
            let state = engine.state::<ZonalShiftStore>();
            let mut store = state.lock();
            let shift = store
                .zonal_shifts
                .get_mut(&zonal_shift_id)
                .unwrap_or_else(|| panic!("case {:?}: the run is stored", row.case));
            shift.start_time = over;
            shift.expiry_time = over;
        }

        let after = listed(&router, &zonal_shift_id).await;
        assert_eq!(
            (after.0.as_deref(), after.1.as_deref()),
            (Some(row.status), Some(row.outcome)),
            "case {:?}: expected ({:?}, {:?}), got {after:?}",
            row.case,
            row.status,
            row.outcome
        );
        assert!(
            PRACTICE_RUN_OUTCOME_VALUES.contains(&row.outcome),
            "case {:?}: {} is not a PracticeRunOutcome the model declares",
            row.case,
            row.outcome
        );
        // The resource's own read agrees: it reports the run while it is in progress, and
        // reports no shift at all once the run is over.
        let on_resource_after = on_resource(&router, &resource, &zonal_shift_id).await;
        let expected = (row.status == "ACTIVE").then(|| {
            (
                Some("APPLIED".to_string()),
                Some(row.outcome.to_string()),
            )
        });
        assert_eq!(
            on_resource_after, expected,
            "case {:?}: expected GetManagedResource to report {expected:?}, got \
             {on_resource_after:?}",
            row.case
        );
    }
}

/// RULE: the verdict follows the alarm's own state at the instant it is asked for, so a run
/// an alarm ended stays ended once that alarm recovers — a terminal outcome is not
/// re-decided — and the resource is free for another run.
#[tokio::test]
async fn a_run_an_alarm_ended_keeps_its_verdict_once_the_alarm_recovers() {
    let (router, engine) = emulator_with_cloudwatch();
    let resource = "arn:aws:eks:us-east-1:000000000000:cluster/outcome-recovery";
    register(&engine, resource, "outcome-recovery", ZONES);
    given_alarm(&router, "outcome-recovery-outcome", "OK").await;
    let zonal_shift_id = given_run(&router, resource, &["outcome-recovery-outcome"], &[]).await;

    given_alarm(&router, "outcome-recovery-outcome", "ALARM").await;
    let ended = listed(&router, &zonal_shift_id).await;
    assert_eq!(
        (ended.0.as_deref(), ended.1.as_deref()),
        (Some("EXPIRED"), Some(PRACTICE_RUN_OUTCOME_FAILED)),
        "case the outcome alarm breaches: expected the run FAILED, got {ended:?}"
    );

    given_alarm(&router, "outcome-recovery-outcome", "OK").await;
    let after = listed(&router, &zonal_shift_id).await;
    assert_eq!(
        after, ended,
        "case the alarm recovers: the ended run keeps its verdict, got {after:?}"
    );

    // The resource is free again, so another run starts against the same configuration.
    let (status, started) = start_practice_run(&router, resource, ZONES[0], "a second run").await;
    assert_eq!(
        status, 200,
        "case the alarm recovers: a second run starts, got {status} {started}"
    );
    assert_eq!(
        started["status"].as_str(),
        Some("ACTIVE"),
        "case the alarm recovers: the second run is ACTIVE, got {started}"
    );
}
