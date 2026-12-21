// SPDX-License-Identifier: CC0-1.0

//! What the activity log holds when an alarm's ACTION SWITCH withheld a step scaling policy and
//! was then switched back on, end to end over the wire.
//!
//! The rule under test: an alarm whose actions are switched off invokes NONE of them — "indicates
//! whether actions should be executed during any changes to the alarm state"
//! (`MetricAlarm$ActionsEnabled`), "the actions to execute when this alarm transitions to the ALARM
//! state from any other state" (`PutMetricAlarmInput$AlarmActions`) — so the policy an action ARN
//! points at records nothing at all while the switch is off, and the TRANSITION made once it is
//! back on executes that policy exactly once. That one execution leaves exactly ONE record in the
//! log `DescribeScalingActivities` reports: the movement's own, whose `Description` ("a simple
//! description of what action the scaling activity intends to accomplish") names the capacity it
//! SET — `Setting <scaling property> to <N>.` — and whose `StatusMessage` ("a simple message about
//! the current status of the scaling activity") reports the outcome of setting it, with the alarm
//! and the policy carried by `Cause` ("a simple description of what caused the scaling activity to
//! happen"). The fixed text that names the trigger instead of a capacity belongs to a record that
//! carries `NotScaledReasons` and moved nothing, so no record of a delivered movement carries it,
//! and no record that reports a terminal `Successful` is published without the message that reports
//! its outcome.
//!
//! Members read off
//! `smithy_query(query="shape",shape="com.amazonaws.applicationautoscaling#ScalingActivity")`.
//!
//! What this suite covers that the sibling activity-log suites do not: the ACTION SWITCH, which is
//! the gate a client mutes a policy with while it tunes it. The rows span what the rule generalises
//! over rather than one recorded call: how the switch came to be off (the create states it, and
//! `DisableAlarmActions` turns it off on an alarm created with it on), how the transition made with
//! the actions back on is raised (a datapoint the alarm grades, and a state a caller forces), the
//! scalable dimension and so the property phrasing the movement is described by, and the direction
//! and magnitude of the step.

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};

use crate::emulator::{alarm_triggered_cause, describes_the_trigger, resource_id_for, Emulator};

/// The metric the rows' alarms watch, in a customer namespace so a published datapoint goes over
/// the wire exactly as a client's does.
const METRIC_NAMESPACE: &str = "Emulator/MutedAlarmActivityLog";
/// See [`METRIC_NAMESPACE`].
const METRIC_NAME: &str = "Load";
/// The threshold the rows' alarms compare against, and a value that breaches it.
const THRESHOLD: f64 = 50.0;
/// See [`THRESHOLD`].
const BREACHING_VALUE: f64 = 100.0;

/// The alarm's evaluation cadence, in seconds: the shortest regular-resolution period, which is
/// what a client writes when it watches a per-minute series (`PutMetricAlarmInput$Period`: "Valid
/// values are 10, 20, 30, and any multiple of 60").
const ALARM_PERIOD_SECS: i32 = 60;

/// The policy every row puts.
const POLICY: &str = "muted-gate";

/// The terminal `ScalingActivityStatusCode` of a movement whose capacity took effect.
const SUCCESSFUL: &str = "Successful";

/// How long a poll keeps looking for what the CLOCK performs, and how long it sleeps between
/// looks.
///
/// Generous: every leg of this chain is owed by a clock — the evaluation that grades a published
/// datapoint, the evaluation that takes a forced state back, the execution the transition raises
/// and the fulfilment that ends the activity — and each poll stops the instant its own condition
/// holds, so the deadline only turns a failure into a failure rather than a hang. Nothing in the
/// emulator is slept for.
const POLL_FOR: Duration = Duration::from_secs(90);
/// See [`POLL_FOR`].
const POLL_EVERY: Duration = Duration::from_millis(200);

/// How many rounds the muted leg is WATCHED over before the action is called withheld.
///
/// A watch and not a sleep: every round re-reads the activity log and the scaled capacity and
/// fails on the first one that shows a withheld action carried out, over many passes of the
/// scaling clock and several alarm evaluations.
const WITHHELD_ROUNDS: usize = 15;

/// How the transition that is made with the actions switched back ON is raised.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Raised {
    /// By the datapoints a client publishes: the alarm grades its own series and moves itself.
    PublishedDatapoint,
    /// By `SetAlarmState`, the way a client breaches an alarm without publishing for it.
    ForcedState,
}

/// One row: how the switch came off, how the enabled transition is raised, and what the one
/// record it leaves must say.
struct Row {
    case: &'static str,
    /// Whether the create states the switch off, as against `DisableAlarmActions` turning it off
    /// on an alarm created with it on.
    muted_at_creation: bool,
    /// How the transition made with the actions back on is raised.
    raised: Raised,
    /// The dimension the target is registered on, which decides the namespace the scaled resource
    /// lives in and the property phrasing its activities use.
    dimension: &'static str,
    /// The capacity the resource holds going in.
    starting: i64,
    /// The window the target is registered with.
    window: (i64, i64),
    /// The `ScalingAdjustment` of the policy's single step, read as `ChangeInCapacity`.
    adjustment: i64,
    /// The capacity the delivered movement sets: the adjustment applied to `starting`, clamped
    /// into the registered window.
    delivered: i64,
    /// The scaling property that capacity is named by, in the words that namespace's own
    /// activities use — the model's `DescribeScalingActivities` example sentence ("Setting desired
    /// count to 1.") over the property each `ScalableDimension` value names.
    property: &'static str,
    /// Which capacity of a DynamoDB table this row scales, for reading the movement back in the
    /// service that OWNS the resource: `Some(true)` the read capacity, `Some(false)` the write
    /// capacity, and `None` for the ECS task count.
    reads_capacity: Option<bool>,
}

const CATALOG: &[Row] = &[
    Row {
        // The recorded shape: an alarm created with its actions off over a service of one task,
        // which scales in to none once they are on.
        case: "an alarm created with its actions off, breached by a published datapoint",
        muted_at_creation: true,
        raised: Raised::PublishedDatapoint,
        dimension: "ecs:service:DesiredCount",
        starting: 1,
        window: (0, 1),
        adjustment: -1,
        delivered: 0,
        property: "desired count",
        reads_capacity: None,
    },
    Row {
        // The other way the switch comes off, the other direction, another namespace's property
        // phrasing, and a transition a caller forces rather than one a datapoint decides.
        case: "an alarm DisableAlarmActions switched off, breached by a forced state",
        muted_at_creation: false,
        raised: Raised::ForcedState,
        dimension: "dynamodb:table:ReadCapacityUnits",
        starting: 4,
        window: (1, 10),
        adjustment: 6,
        delivered: 10,
        property: "read capacity units",
        reads_capacity: Some(true),
    },
];

#[tokio::test]
async fn the_switched_on_transition_records_one_movement_and_the_muted_one_records_nothing() {
    for row in CATALOG {
        drive(row).await;
    }
}

/// Drive ONE row end to end and assert the rule on it.
async fn drive(row: &Row) {
    let case = row.case;
    let emulator = Emulator::empty();
    let namespace = row.dimension.split(':').next().unwrap_or_default();
    let resource_id = resource_id_for(row.dimension);
    emulator
        .given_resource(namespace, &resource_id, row.starting)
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
    let policy_arn = given_policy(&emulator, &target, row).await;
    let alarm_name = given_muted_alarm(&emulator, row, &policy_arn).await;

    // The MUTED leg: the alarm reaches `ALARM` and invokes none of the actions that state names.
    breach(&emulator, row, &alarm_name).await;
    let state = awaited_alarm_state(&emulator, &alarm_name, "ALARM", case).await;
    assert_eq!(
        state, "ALARM",
        "case {case:?}: expected the muted alarm to reach ALARM over its breach, got {state:?}"
    );
    for round in 0..WITHHELD_ROUNDS {
        let withheld = activities(&emulator, &target, case).await;
        assert!(
            withheld.is_empty(),
            "case {case:?}: round {round}: expected an alarm whose actions are switched off to \
             record no scaling activity, got {withheld:?}"
        );
        let held = scaled_capacity(&emulator, row).await;
        assert_eq!(
            held, row.starting,
            "case {case:?}: round {round}: expected the scaled resource to keep its {} unit(s), \
             got {held}",
            row.starting
        );
        tokio::time::sleep(POLL_EVERY).await;
    }

    // The switch goes back ON, which carries out nothing that was withheld — the actions belong to
    // the transition — so the alarm is re-armed and the NEXT transition into `ALARM` is the one the
    // policy owes.
    let (status, body) = emulator
        .call_cloudwatch("EnableAlarmActions", json!({"AlarmNames": [&alarm_name]}))
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected EnableAlarmActions to answer 200, got {status} {body:?}"
    );
    let switch = reported_alarm(&emulator, &alarm_name, case).await["ActionsEnabled"].clone();
    assert_eq!(
        switch,
        json!(true),
        "case {case:?}: expected the alarm to report its actions switched on, got {switch:?}"
    );
    emulator.set_alarm_state(&alarm_name, "OK").await;
    breach(&emulator, row, &alarm_name).await;
    let state = awaited_alarm_state(&emulator, &alarm_name, "ALARM", case).await;
    assert_eq!(
        state, "ALARM",
        "case {case:?}: expected the re-armed alarm to transition back into ALARM, got {state:?}"
    );

    // That transition executed the policy ONCE, and the capacity really moved.
    let moved = awaited_capacity(&emulator, row).await;
    assert_eq!(
        moved, row.delivered,
        "case {case:?}: expected the owning service to hold the {} unit(s) the step resolves to, \
         got {moved} (activities {:?})",
        row.delivered,
        activities(&emulator, &target, case).await
    );
    let listed = awaited_settled(&emulator, &target, case).await;
    assert_eq!(
        listed.len(),
        1,
        "case {case:?}: expected the one transition made with the actions enabled to record \
         exactly one scaling activity, got {listed:?}"
    );
    let recorded = &listed[0];
    let expected_description = format!("Setting {} to {}.", row.property, row.delivered);
    assert_eq!(
        recorded["Description"],
        json!(expected_description),
        "case {case:?}: expected Description {expected_description:?}, got {recorded:?}"
    );
    let expected_cause = alarm_triggered_cause(&alarm_name, POLICY);
    assert_eq!(
        recorded["Cause"],
        json!(expected_cause),
        "case {case:?}: expected Cause {expected_cause:?}, got {recorded:?}"
    );
    let expected_message = format!(
        "Successfully set {} to {}. Change successfully fulfilled by {namespace}.",
        row.property, row.delivered
    );
    assert_eq!(
        recorded["StatusMessage"],
        json!(expected_message),
        "case {case:?}: expected StatusMessage {expected_message:?}, got {recorded:?}"
    );
    assert!(
        !recorded["EndTime"].is_null(),
        "case {case:?}: expected the settled movement to report an EndTime, got {recorded:?}"
    );

    // And in EITHER view of the log: the trigger wording is on a not-scaled record alone, and a
    // record reporting a terminal success reports the message that says what it did.
    for include_not_scaled in [false, true] {
        let mut request = target.clone();
        request["IncludeNotScaledActivities"] = json!(include_not_scaled);
        let (status, body) = emulator.call("DescribeScalingActivities", request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected DescribeScalingActivities to answer 200, got {status} \
             {body:?}"
        );
        let view = body["ScalingActivities"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        for activity in &view {
            assert_eq!(
                describes_the_trigger(activity),
                activity["NotScaledReasons"].is_array(),
                "case {case:?}: expected the trigger wording on a not-scaled record alone with \
                 IncludeNotScaledActivities {include_not_scaled}, got {activity:?}"
            );
            if activity["StatusCode"] == json!(SUCCESSFUL) {
                assert!(
                    activity["StatusMessage"].is_string(),
                    "case {case:?}: expected every {SUCCESSFUL} record to report a StatusMessage \
                     with IncludeNotScaledActivities {include_not_scaled}, got {activity:?}"
                );
            }
        }
        assert_eq!(
            view.len(),
            1,
            "case {case:?}: expected the one record of the execution with \
             IncludeNotScaledActivities {include_not_scaled}, got {view:?}"
        );
    }
}

/// Put the row's step scaling policy and answer the `PolicyARN` the alarm names as its action.
async fn given_policy(emulator: &Emulator, target: &Value, row: &Row) -> String {
    let case = row.case;
    let mut request = target.clone();
    request["PolicyName"] = json!(POLICY);
    request["PolicyType"] = json!("StepScaling");
    request["StepScalingPolicyConfiguration"] = json!({
        "AdjustmentType": "ChangeInCapacity",
        "MetricAggregationType": "Maximum",
        // "The amount of time, in seconds, to wait for a previous scaling activity to take
        // effect": each row drives one movement, so nothing waits on another.
        "Cooldown": 0,
        // "If the metric value is above the breach threshold, the lower bound is inclusive"
        // (`StepAdjustment$MetricIntervalLowerBound`): the breach is above the threshold, so the
        // step is the interval that opens at it whichever direction the adjustment moves capacity.
        "StepAdjustments": [{
            "MetricIntervalLowerBound": 0,
            "ScalingAdjustment": row.adjustment,
        }],
    });
    let (status, body) = emulator.call("PutScalingPolicy", request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected PutScalingPolicy to answer 200, got {status} {body:?}"
    );
    body["PolicyARN"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a PolicyARN, got {body:?}"))
        .to_string()
}

/// Create the alarm whose `AlarmActions` name `policy_arn` with its action switch OFF, the way the
/// row states — in the create, or by `DisableAlarmActions` afterwards — and answer its name.
async fn given_muted_alarm(emulator: &Emulator, row: &Row, policy_arn: &str) -> String {
    let case = row.case;
    let alarm_name = format!("{}-alarm", case.replace(' ', "-"));
    let (status, body) = emulator
        .call_cloudwatch(
            "PutMetricAlarm",
            json!({
                "AlarmName": &alarm_name,
                "Namespace": METRIC_NAMESPACE,
                "MetricName": METRIC_NAME,
                "Statistic": "Maximum",
                "Period": ALARM_PERIOD_SECS,
                "EvaluationPeriods": 1,
                "DatapointsToAlarm": 1,
                "Threshold": THRESHOLD,
                "ComparisonOperator": "GreaterThanOrEqualToThreshold",
                // "ignore - the current alarm state is maintained": the state this suite watches
                // for is one a graded datapoint decided rather than one an empty window stood in
                // for.
                "TreatMissingData": "ignore",
                "ActionsEnabled": !row.muted_at_creation,
                "AlarmActions": [policy_arn],
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected PutMetricAlarm to answer 200, got {status} {body:?}"
    );
    if !row.muted_at_creation {
        let (status, body) = emulator
            .call_cloudwatch("DisableAlarmActions", json!({"AlarmNames": [&alarm_name]}))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected DisableAlarmActions to answer 200, got {status} {body:?}"
        );
    }
    alarm_name
}

/// Raise the breach the row states: publish a datapoint the alarm grades, or force the state.
async fn breach(emulator: &Emulator, row: &Row, alarm_name: &str) {
    match row.raised {
        Raised::ForcedState => emulator.set_alarm_state(alarm_name, "ALARM").await,
        Raised::PublishedDatapoint => {
            let (status, body) = emulator
                .call_cloudwatch(
                    "PutMetricData",
                    json!({
                        "Namespace": METRIC_NAMESPACE,
                        "MetricData": [{
                            "MetricName": METRIC_NAME,
                            "Value": BREACHING_VALUE,
                            "Timestamp": graded_window_stamp(),
                        }],
                    }),
                )
                .await;
            assert_eq!(
                status,
                200,
                "case {:?}: expected PutMetricData to answer 200, got {status} {body:?}",
                row.case
            );
        }
    }
}

/// A time stamp inside the newest period an evaluation GRADES: the middle of the newest window
/// that has already closed.
///
/// An evaluation grades the periods that have CLOSED, so a datapoint meant to be graded at the
/// next evaluation is stamped here rather than inside the period still being published into —
/// which is what keeps these rows about the ACTION SWITCH rather than about where in a period they
/// happen to run.
fn graded_window_stamp() -> f64 {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |since| since.as_secs_f64());
    let period = f64::from(ALARM_PERIOD_SECS);
    (now / period).floor() * period - period / 2.0
}

/// The alarm as `DescribeAlarms` reports it.
async fn reported_alarm(emulator: &Emulator, alarm_name: &str, case: &str) -> Value {
    let (status, body) = emulator
        .call_cloudwatch("DescribeAlarms", json!({"AlarmNames": [alarm_name]}))
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DescribeAlarms to answer 200, got {status} {body:?}"
    );
    body["MetricAlarms"][0].clone()
}

/// Re-read the alarm until it reports `wanted`, and answer what it last reported.
async fn awaited_alarm_state(
    emulator: &Emulator,
    alarm_name: &str,
    wanted: &str,
    case: &str,
) -> String {
    let deadline = Instant::now() + POLL_FOR;
    loop {
        let reported = reported_alarm(emulator, alarm_name, case).await["StateValue"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        if reported == wanted || Instant::now() >= deadline {
            return reported;
        }
        tokio::time::sleep(POLL_EVERY).await;
    }
}

/// The capacity the service that OWNS the scaled resource reports for it.
async fn scaled_capacity(emulator: &Emulator, row: &Row) -> i64 {
    let resource_id = resource_id_for(row.dimension);
    match row.reads_capacity {
        Some(reads) => emulator.provisioned_capacity(&resource_id, reads).await,
        None => {
            let (cluster, service) = resource_id
                .strip_prefix("service/")
                .and_then(|rest| rest.split_once('/'))
                .unwrap_or_else(|| panic!("case {:?}: expected an ECS resource id", row.case));
            emulator.ecs_desired_count(cluster, service).await
        }
    }
}

/// Poll until the owning service holds the capacity the row's step resolves to, answering what it
/// last reported — a wait on that CONDITION, bounded so a failure is a failure rather than a hang.
async fn awaited_capacity(emulator: &Emulator, row: &Row) -> i64 {
    let deadline = Instant::now() + POLL_FOR;
    let mut last = scaled_capacity(emulator, row).await;
    while last != row.delivered && Instant::now() < deadline {
        tokio::time::sleep(POLL_EVERY).await;
        last = scaled_capacity(emulator, row).await;
    }
    last
}

/// Poll until the movement of `target` has settled in its terminal status, and answer the whole
/// log.
async fn awaited_settled(emulator: &Emulator, target: &Value, case: &str) -> Vec<Value> {
    let deadline = Instant::now() + POLL_FOR;
    loop {
        let listed = activities(emulator, target, case).await;
        let settled = listed
            .first()
            .is_some_and(|activity| activity["StatusCode"] == json!(SUCCESSFUL));
        if settled {
            return listed;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the movement to reach {SUCCESSFUL}, the log holds {listed:?}"
        );
        tokio::time::sleep(POLL_EVERY).await;
    }
}

/// The scaling activities of `target`, the ones that were not scaled included.
async fn activities(emulator: &Emulator, target: &Value, case: &str) -> Vec<Value> {
    let mut request = target.clone();
    request["IncludeNotScaledActivities"] = json!(true);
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
