// SPDX-License-Identifier: CC0-1.0

//! The INSTANTS a scaling activity reports, and which record of a capacity movement a client
//! finds them on.
//!
//! Two rules, both read off `ScalingActivity`
//! (`smithy_query(query="shape",shape="com.amazonaws.applicationautoscaling#ScalingActivity")`):
//!
//! * `StartTime` is "the Unix timestamp for when the scaling activity began" and `EndTime` "the
//!   Unix timestamp for when the scaling activity ended". An activity that is still in flight has
//!   not ended, so it reports NO `EndTime`; one that has ended began and then ended, so its
//!   `EndTime` is STRICTLY after its `StartTime` — a zero-duration activity would anchor every
//!   window a client derives from the end of a movement (a step scaling cooldown is measured from
//!   it) to the instant the movement started instead.
//! * `Description` is "a simple description of what action the scaling activity intends to
//!   accomplish" and `Cause` "a simple description of what caused the scaling activity to happen",
//!   so ONE capacity movement leaves ONE record, which names the capacity it set
//!   (`Setting <scaling property> to <N>.`) and carries the alarm and the policy that caused it in
//!   `Cause`. The record of a decision that moved NOTHING carries its `NotScaledReasons` and never
//!   ended at all, so the newest record a client finds an `EndTime` on is always a movement that
//!   names a capacity — which is how a client learns the instant a movement completed and the
//!   capacity it completed on.
//!
//! The first suite's rows differ along what the first rule generalises over: the DIRECTION the
//! movement goes, its MAGNITUDE, whether the step lands inside the registered window or is held at
//! one of its bounds, and the NAMESPACE — so both fulfilment paths are covered, the one whose
//! owning service confirms the capacity it realised and the one this emulator can only give its
//! own span. The second suite puts a not-scaled record beside a movement, which is the only way a
//! target's log holds a record that never ends.
//!
//! The other halves of these rules are pinned beside this file: `crate::movement_fulfilment` for
//! WHICH status a movement settles on and when, `crate::one_activity_per_movement` for the
//! wording of the one record a movement leaves, and `crate::not_scaled_activities` for the record
//! a registered bound withholds.

use std::time::{Duration, SystemTime};

use serde_json::{json, Value};

use crate::emulator::{
    alarm_triggered_cause, is_not_scaled_record, resource_id_for, Emulator, PolicyAlarm,
    NOT_SCALED_DESCRIPTION,
};

/// The status a movement carries until the capacity it set is in effect.
const IN_PROGRESS: &str = "InProgress";
/// The status it reaches once that capacity is. See [`IN_PROGRESS`].
const SUCCESSFUL: &str = "Successful";

/// How long a case polls for what the clock performs: far past the quarter-second the in-process
/// clock waits between passes and the span this service gives a movement, so a loaded host is
/// slow rather than failing. Nothing in the emulator sleeps for it — every wait below is on the
/// CONDITION the case is about.
const POLL_FOR: Duration = Duration::from_secs(60);

/// How long a poll sleeps between reads.
const POLL_EVERY: Duration = Duration::from_millis(200);

/// The metric the suites' alarms watch, and the threshold a step's interval is measured from.
/// Nothing is published for it: each case drives its alarm into `ALARM` directly, which is how a
/// client breaches one without a datapoint.
const METRIC_NAMESPACE: &str = "Emulator/ActivityTimestampOrdering";
/// See [`METRIC_NAMESPACE`].
const METRIC_NAME: &str = "Load";
/// See [`METRIC_NAMESPACE`].
const THRESHOLD: f64 = 50.0;

/// The policy each case puts, and the alarm whose `AlarmActions` name it.
const POLICY: &str = "timestamps";
/// See [`POLICY`].
const ALARM: &str = "timestamps-alarm";

/// One movement whose instants are pinned.
struct Row {
    case: &'static str,
    /// The dimension the target is registered on, which decides the property phrasing and
    /// whether the service owning the scaled resource confirms the capacity it realised.
    dimension: &'static str,
    /// The capacity the resource holds going in, inside the registered window.
    starting: i64,
    /// The window the target is registered with.
    window: (i64, i64),
    /// The `ScalingAdjustment` of the policy's single step, read as `ChangeInCapacity`.
    adjustment: i64,
    /// Whether the step covers the interval ABOVE the alarm's threshold, which is also the side
    /// the alarm's comparison breaches on.
    above: bool,
    /// The capacity the movement lands on: the adjustment applied to `starting`, clamped into
    /// `window`.
    scaled: i64,
    /// The scaling property the activity's `Description` names, in the words that namespace's own
    /// activities use.
    ///
    /// Source: the model's `DescribeScalingActivities` example sentence for
    /// `ecs:service:DesiredCount` ("Setting desired count to 1.") and the scaling property each
    /// `ScalableDimension` value names
    /// (`smithy_query(query="shape",shape="com.amazonaws.applicationautoscaling#ScalableDimension")`).
    property: &'static str,
}

/// The rows span both directions, three magnitudes (a single unit, a few units, and a step that
/// asks past a registered bound and is held there), and both fulfilment paths: an
/// `ecs:service:DesiredCount` movement is confirmed by the service that realises the task count,
/// while a `dynamodb:table:*CapacityUnits` movement is given this service's own span.
const CATALOG: &[Row] = &[
    Row {
        case: "an ECS task count scaled out by two tasks",
        dimension: "ecs:service:DesiredCount",
        starting: 3,
        window: (1, 10),
        adjustment: 2,
        above: true,
        scaled: 5,
        property: "desired count",
    },
    Row {
        case: "an ECS task count scaled in by two tasks",
        dimension: "ecs:service:DesiredCount",
        starting: 5,
        window: (1, 10),
        adjustment: -2,
        above: false,
        scaled: 3,
        property: "desired count",
    },
    Row {
        case: "a DynamoDB table's read capacity scaled out by a single unit",
        dimension: "dynamodb:table:ReadCapacityUnits",
        starting: 2,
        window: (1, 10),
        adjustment: 1,
        above: true,
        scaled: 3,
        property: "read capacity units",
    },
    Row {
        case: "a DynamoDB table's write capacity scaled in to the registered floor",
        dimension: "dynamodb:table:WriteCapacityUnits",
        starting: 6,
        window: (2, 10),
        adjustment: -8,
        above: false,
        scaled: 2,
        property: "write capacity units",
    },
];

#[tokio::test]
async fn a_movement_reports_no_end_time_until_it_ends_and_then_one_after_it_began() {
    for row in CATALOG {
        a_movement_ends_strictly_after_it_began(row).await;
    }
}

/// Drive ONE row end to end: breach its alarm once, watch the record the movement leaves while it
/// is in flight, and pin the instants it reports once it has ended.
async fn a_movement_ends_strictly_after_it_began(row: &Row) {
    let case = row.case;
    let emulator = Emulator::empty();
    let resource_id = resource_id_for(row.dimension);
    let target = given_target(&emulator, row, &resource_id).await;
    given_breaching_policy(&emulator, row, &target).await;

    // While the movement is in flight it has not ended, so it reports no `EndTime` at all; the
    // walk ends on the read that finds it terminal.
    let ended = poll_until_ended(&emulator, &target, case).await;
    assert_eq!(
        ended["StatusCode"],
        json!(SUCCESSFUL),
        "case {case:?}: expected the movement to settle {SUCCESSFUL}, got {ended:?}"
    );
    let expected_description = format!("Setting {} to {}.", row.property, row.scaled);
    assert_eq!(
        ended["Description"],
        json!(expected_description),
        "case {case:?}: expected Description {expected_description:?}, got {ended:?}"
    );
    let expected_cause = alarm_triggered_cause(ALARM, POLICY);
    assert_eq!(
        ended["Cause"],
        json!(expected_cause),
        "case {case:?}: expected the alarm and the policy to be named by Cause as \
         {expected_cause:?}, got {ended:?}"
    );
    assert_eq!(
        ended["NotScaledReasons"],
        Value::Null,
        "case {case:?}: expected a delivered movement to carry no NotScaledReasons, got {ended:?}"
    );
    let (started_at, ended_at) = instants(&ended, case);
    assert!(
        ended_at > started_at,
        "case {case:?}: expected EndTime {ended_at} strictly after StartTime {started_at}, \
         got {ended:?}"
    );

    // The capacity those instants are about: the resource the target scales really holds it, read
    // in the service that owns it.
    let realised = poll_for_realised_capacity(&emulator, row, &resource_id).await;
    assert_eq!(
        realised, row.scaled,
        "case {case:?}: expected the service owning the scaled resource to hold {}, got \
         {realised}",
        row.scaled
    );

    // And the instants are a FACT about that movement rather than something each read recomputes:
    // the same record answers the same two instants to a later reader.
    let reread = sole_activity(&emulator, &target, case).await;
    assert_eq!(
        reread["ActivityId"], ended["ActivityId"],
        "case {case:?}: expected the same activity to be the one the log holds, got {reread:?}"
    );
    assert_eq!(
        instants(&reread, case),
        (started_at, ended_at),
        "case {case:?}: expected the movement's instants to stay {started_at} and {ended_at}, \
         got {reread:?}"
    );
}

// ---------------------------------------------------------------------------
// The record a client finds an `EndTime` on
// ---------------------------------------------------------------------------
//
// The same log with a NOT-SCALED record beside the movement, which is what a target whose
// registered ceiling withholds a continuing breach ends up holding. A record of a decision that
// moved nothing never ended, so it carries no `EndTime` however new it is — and the newest record
// a client does find one on is the movement, whose `Description` names the capacity that movement
// set. It is the read a client takes to learn the instant a movement completed.

/// The capacity the second suite's ECS service starts at, the window it is registered with, and
/// the step it is given: the step asks past the registered ceiling, so the first breach is held at
/// that ceiling and the second moves nothing at all.
const CEILING_START: i64 = 2;
/// See [`CEILING_START`].
const CEILING_WINDOW: (i64, i64) = (1, 4);
/// See [`CEILING_START`].
const CEILING_STEP: i64 = 5;

#[tokio::test]
async fn the_newest_record_carrying_an_end_time_is_the_movement_that_named_a_capacity() {
    let case = "a continuing breach held at the registered ceiling";
    let emulator = Emulator::empty();
    let dimension = "ecs:service:DesiredCount";
    let resource_id = resource_id_for(dimension);
    emulator
        .given_resource("ecs", &resource_id, CEILING_START)
        .await;
    let target = json!({
        "ServiceNamespace": "ecs",
        "ResourceId": resource_id,
        "ScalableDimension": dimension,
    });
    let mut registration = target.clone();
    registration["MinCapacity"] = json!(CEILING_WINDOW.0);
    registration["MaxCapacity"] = json!(CEILING_WINDOW.1);
    let (status, body) = emulator.call("RegisterScalableTarget", registration).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected RegisterScalableTarget to answer 200, got {status} {body:?}"
    );
    // No wait at all, so the only thing that can withhold the second breach is the registered
    // ceiling the first one left the capacity at.
    put_step_policy(&emulator, &target, CEILING_STEP, true, 0, case).await;
    emulator.set_alarm_state(ALARM, "ALARM").await;

    // The movement the ceiling held, settled: the one record of this target, with its two
    // instants.
    let movement = poll_until_ended(&emulator, &target, case).await;
    let expected_description = format!("Setting desired count to {}.", CEILING_WINDOW.1);
    assert_eq!(
        movement["Description"],
        json!(expected_description),
        "case {case:?}: expected Description {expected_description:?}, got {movement:?}"
    );
    let (started_at, ended_at) = instants(&movement, case);
    assert!(
        ended_at > started_at,
        "case {case:?}: expected EndTime {ended_at} strictly after StartTime {started_at}, \
         got {movement:?}"
    );

    // A second transition of the same alarm now asks for a capacity the registered ceiling the
    // target already sits at withholds, which is recorded as the not-scaled activity.
    emulator.set_alarm_state(ALARM, "OK").await;
    emulator.set_alarm_state(ALARM, "ALARM").await;
    let held = poll_for_activities(&emulator, &target, 2, case).await;
    assert_eq!(
        held.len(),
        2,
        "case {case:?}: expected the movement and the withheld decision beside it, got {held:?}"
    );

    // The withheld decision never started, so it has no `EndTime` to report however new it is …
    let withheld: Vec<&Value> = held.iter().filter(|a| is_not_scaled_record(a)).collect();
    assert_eq!(
        withheld.len(),
        1,
        "case {case:?}: expected exactly one record of a decision that moved nothing, got {held:?}"
    );
    assert_eq!(
        withheld[0]["Description"],
        json!(NOT_SCALED_DESCRIPTION),
        "case {case:?}: expected the withheld decision to describe the attempt, got {withheld:?}"
    );
    assert!(
        withheld[0]["NotScaledReasons"].is_array(),
        "case {case:?}: expected the withheld decision to carry its NotScaledReasons, got \
         {withheld:?}"
    );
    assert_eq!(
        withheld[0]["EndTime"],
        Value::Null,
        "case {case:?}: expected a decision that never started to carry no EndTime, got \
         {withheld:?}"
    );

    // … so the newest record a client finds an `EndTime` on is the movement, which names the
    // capacity it set. The log is newest first, and the withheld decision is the newer of the two.
    // Read as a number rather than as one JSON shape: an instant that falls on a whole second is
    // rendered without a fraction, so an epoch-seconds timestamp can arrive either way.
    let ended: Vec<&Value> = held
        .iter()
        .filter(|activity| activity["EndTime"].as_f64().is_some())
        .collect();
    assert_eq!(
        ended.len(),
        1,
        "case {case:?}: expected only the movement to report an EndTime, got {held:?}"
    );
    assert_eq!(
        ended[0]["Description"],
        json!(expected_description),
        "case {case:?}: expected the newest record carrying an EndTime to name the capacity it \
         set, got {ended:?}"
    );
    assert_eq!(
        ended[0]["ActivityId"], movement["ActivityId"],
        "case {case:?}: expected that record to be the movement's own, got {ended:?}"
    );

    // And the default view of the log holds the movement alone: the withheld decision is reported
    // "only when IncludeNotScaledActivities is set to true".
    let default_view = activities(&emulator, &target, false, case).await;
    assert_eq!(
        default_view.len(),
        1,
        "case {case:?}: expected the default view to hold the movement alone, got {default_view:?}"
    );
    assert_eq!(
        default_view[0]["ActivityId"], movement["ActivityId"],
        "case {case:?}: expected the default view to hold the movement, got {default_view:?}"
    );
}

// ---------------------------------------------------------------------------
// Driving one case
// ---------------------------------------------------------------------------

/// Create the resource the row's dimension names, register the scalable target on it, and answer
/// the three identity members of that target.
async fn given_target(emulator: &Emulator, row: &Row, resource_id: &str) -> Value {
    let case = row.case;
    let namespace = row.dimension.split(':').next().unwrap_or_default();
    emulator
        .given_resource(namespace, resource_id, row.starting)
        .await;
    let target = json!({
        "ServiceNamespace": namespace,
        "ResourceId": resource_id,
        "ScalableDimension": row.dimension,
    });
    let mut registration = target.clone();
    registration["MinCapacity"] = json!(row.window.0);
    registration["MaxCapacity"] = json!(row.window.1);
    let (status, body) = emulator.call("RegisterScalableTarget", registration).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected RegisterScalableTarget to answer 200, got {status} {body:?}"
    );
    let listed = activities(emulator, &target, true, case).await;
    assert!(
        listed.is_empty(),
        "case {case:?}: expected a registration inside the window to record nothing, got {listed:?}"
    );
    target
}

/// Put the row's step scaling policy, wire the alarm whose actions name it, and breach it.
///
/// The wait the policy asks for ("the amount of time, in seconds, to wait for a previous scaling
/// activity to take effect", `StepScalingPolicyConfiguration$Cooldown`) is far longer than a case
/// lives, so the one movement a case drives is the only thing its log can hold.
async fn given_breaching_policy(emulator: &Emulator, row: &Row, target: &Value) {
    put_step_policy(emulator, target, row.adjustment, row.above, 900, row.case).await;
    emulator.set_alarm_state(ALARM, "ALARM").await;
}

/// Put one single-step `StepScaling` policy on `target` and wire [`ALARM`] to it.
async fn put_step_policy(
    emulator: &Emulator,
    target: &Value,
    adjustment: i64,
    above: bool,
    cooldown: i64,
    case: &str,
) {
    let mut policy = target.clone();
    policy["PolicyName"] = json!(POLICY);
    policy["PolicyType"] = json!("StepScaling");
    // "If the metric value is above the breach threshold, the lower bound is inclusive […]
    // Otherwise, it's exclusive" (`StepAdjustment$MetricIntervalLowerBound`), so the step of a
    // breach above the threshold is the interval that opens at it and the step of one below is the
    // interval that closes there.
    let mut step = json!({"ScalingAdjustment": adjustment});
    if above {
        step["MetricIntervalLowerBound"] = json!(0);
    } else {
        step["MetricIntervalUpperBound"] = json!(0);
    }
    policy["StepScalingPolicyConfiguration"] = json!({
        "AdjustmentType": "ChangeInCapacity",
        "Cooldown": cooldown,
        "StepAdjustments": [step],
    });
    let (status, body) = emulator.call("PutScalingPolicy", policy).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected PutScalingPolicy to answer 200, got {status} {body:?}"
    );
    let policy_arn = body["PolicyARN"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a PolicyARN, got {body:?}"))
        .to_string();
    emulator
        .given_policy_alarm(&PolicyAlarm {
            name: ALARM,
            policy_arn: &policy_arn,
            metric_namespace: METRIC_NAMESPACE,
            metric_name: METRIC_NAME,
            threshold: THRESHOLD,
            comparison_operator: if above {
                "GreaterThanThreshold"
            } else {
                "LessThanThreshold"
            },
        })
        .await;
}

// ---------------------------------------------------------------------------
// Reading the log
// ---------------------------------------------------------------------------

/// Poll until the one activity of `target` has ENDED, and answer it.
///
/// Every read on the way asserts what the rule says about a record that has not ended yet: the log
/// holds the one record of that movement, and while it reports the non-terminal status it reports
/// no `EndTime` at all. The wait is on that CONDITION — the clock performs the breach and the
/// fulfilment at instants of its own — bounded by [`POLL_FOR`] so a failure is a failure rather
/// than a hang.
async fn poll_until_ended(emulator: &Emulator, target: &Value, case: &str) -> Value {
    let deadline = SystemTime::now() + POLL_FOR;
    loop {
        let listed = activities(emulator, target, true, case).await;
        assert!(
            listed.len() <= 1,
            "case {case:?}: expected one capacity movement to leave one record, got {listed:?}"
        );
        if let Some(activity) = listed.first() {
            if activity["StatusCode"] == json!(IN_PROGRESS) {
                assert_eq!(
                    activity["EndTime"],
                    Value::Null,
                    "case {case:?}: expected a movement that has not ended to carry no EndTime, \
                     got {activity:?}"
                );
            } else {
                return activity.clone();
            }
        }
        assert!(
            SystemTime::now() < deadline,
            "case {case:?}: expected the breach's movement to end inside {POLL_FOR:?}, the log \
             holds {listed:?}"
        );
        tokio::time::sleep(POLL_EVERY).await;
    }
}

/// Poll until the log holds at least `wanted` activities of `target`, and answer what it holds.
async fn poll_for_activities(
    emulator: &Emulator,
    target: &Value,
    wanted: usize,
    case: &str,
) -> Vec<Value> {
    let deadline = SystemTime::now() + POLL_FOR;
    let mut listed = activities(emulator, target, true, case).await;
    while listed.len() < wanted && SystemTime::now() < deadline {
        tokio::time::sleep(POLL_EVERY).await;
        listed = activities(emulator, target, true, case).await;
    }
    listed
}

/// The ONE activity the log holds for `target`.
async fn sole_activity(emulator: &Emulator, target: &Value, case: &str) -> Value {
    let listed = activities(emulator, target, true, case).await;
    assert_eq!(
        listed.len(),
        1,
        "case {case:?}: expected the log to hold the one movement, got {listed:?}"
    );
    listed[0].clone()
}

/// The scaling activities of `target`, newest first, in the view `include_not_scaled` asks for.
async fn activities(
    emulator: &Emulator,
    target: &Value,
    include_not_scaled: bool,
    case: &str,
) -> Vec<Value> {
    let mut request = target.clone();
    request["IncludeNotScaledActivities"] = json!(include_not_scaled);
    let (status, body) = emulator.call("DescribeScalingActivities", request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DescribeScalingActivities to answer 200, got {status} {body:?}"
    );
    body["ScalingActivities"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// The two instants `activity` reports, as the epoch seconds the protocol rendered them as.
fn instants(activity: &Value, case: &str) -> (f64, f64) {
    let started = activity["StartTime"].as_f64().unwrap_or_else(|| {
        panic!("case {case:?}: expected an activity to carry a StartTime, got {activity:?}")
    });
    let ended = activity["EndTime"].as_f64().unwrap_or_else(|| {
        panic!("case {case:?}: expected an ended activity to carry an EndTime, got {activity:?}")
    });
    (started, ended)
}

/// Poll until the service that OWNS the scaled resource holds the capacity the row's movement set,
/// and answer the capacity it holds.
async fn poll_for_realised_capacity(emulator: &Emulator, row: &Row, resource_id: &str) -> i64 {
    let deadline = SystemTime::now() + POLL_FOR;
    let mut held = realised_capacity(emulator, row, resource_id).await;
    while held != row.scaled && SystemTime::now() < deadline {
        tokio::time::sleep(POLL_EVERY).await;
        held = realised_capacity(emulator, row, resource_id).await;
    }
    held
}

/// The capacity the service that owns the scaled resource reports for the property the row's
/// dimension scales, read where a client reads it.
async fn realised_capacity(emulator: &Emulator, row: &Row, resource_id: &str) -> i64 {
    match row.dimension {
        "ecs:service:DesiredCount" => {
            let (cluster, service) = resource_id
                .trim_start_matches("service/")
                .split_once('/')
                .unwrap_or_else(|| {
                    panic!(
                        "case {:?}: expected an ECS resource id of the form \
                         service/<cluster>/<service>, got {resource_id:?}",
                        row.case
                    )
                });
            emulator.ecs_desired_count(cluster, service).await
        }
        "dynamodb:table:ReadCapacityUnits" => emulator.provisioned_capacity(resource_id, true).await,
        "dynamodb:table:WriteCapacityUnits" => {
            emulator.provisioned_capacity(resource_id, false).await
        }
        other => panic!(
            "case {:?}: this suite reads the capacity of {other:?} nowhere",
            row.case
        ),
    }
}
