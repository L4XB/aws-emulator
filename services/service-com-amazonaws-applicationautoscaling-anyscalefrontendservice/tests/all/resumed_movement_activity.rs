// SPDX-License-Identifier: CC0-1.0

//! What the activity log holds for the capacity movement delivered once a SUSPENDED dynamic
//! direction has been resumed.
//!
//! The rule under test: a delivered capacity movement records exactly ONE scaled activity — one
//! carrying no `NotScaledReasons`, "only available when IncludeNotScaledActivities is set to
//! true" — and that activity NAMES the capacity it set. `ScalingActivity$Description` is "a
//! simple description of what action the scaling activity intends to accomplish", rendered as
//! `Setting <scaling property> to <N>.` from the property phrasing of the scalable dimension and
//! the capacity the resource actually ended at, while the alarm and the policy that asked for the
//! movement are carried by `ScalingActivity$Cause`, "a simple description of what caused the
//! scaling activity to happen". The fixed text that names the trigger instead of a capacity
//! belongs only to a record that moved NOTHING and carries its `NotScaledReasons`.
//!
//! Which holds on the SUSPEND/RESUME path too, where the delivered-versus-withheld distinction is
//! the whole point: `SuspendedState$DynamicScalingOutSuspended` is "whether scale out by a target
//! tracking scaling policy or a step scaling policy is suspended […] if you don't want
//! Application Auto Scaling to add capacity when a scaling policy is triggered" (and
//! `DynamicScalingInSuspended` the same for removing capacity), so the policy and its CloudWatch
//! alarms survive the suspension and only the ACTION is withheld. The movement the resumed
//! direction then delivers is a movement like any other: one scaled record, naming the capacity
//! it set.
//!
//! The rows differ along what the rule generalises over: the scalable DIMENSION, and so the
//! property phrasing its activities use and which service owns the scaled resource; the DIRECTION
//! that was suspended and resumed; whether the tracked metric counts consumed units or is already
//! the percentage the target value is expressed in; and the target value the control loop answers.
//!
//! `crate::not_scaled_activities` pins the other half — the record a decision that moved nothing
//! leaves — and `crate::target_tracking_execution` pins that the resume itself replays nothing.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::emulator::{alarm_kind, alarm_triggered_cause, is_not_scaled_record, Emulator};

/// How long a poll that waits for a clock keeps looking, and how long it sleeps between looks.
///
/// Generous: the alarm clock, the scaling clock and the owning service's own fulfilment each wake
/// up several times inside this window and nothing in the emulator sleeps for them, so a row
/// fails on a movement that never arrived rather than on a host that was busy.
const CLOCK_WAIT: Duration = Duration::from_secs(30);
/// See [`CLOCK_WAIT`].
const CLOCK_POLL: Duration = Duration::from_millis(100);

/// How long a suspended target is WATCHED for the movement its suspension must withhold.
///
/// Generous against the in-process scaling clock, which wakes up several times a second: the watch
/// covers many passes over the invocation the alarm raised while the direction was suspended.
const WITHHELD_WATCH: Duration = Duration::from_secs(5);

/// How many closed period windows a row seeds its tracked series into.
///
/// The scale-in alarm of a tracked metric is evaluated over fifteen periods and the scale-out
/// alarms over two or three, so seeding this many covers every window any of them grades.
const SEEDED_WINDOWS: i64 = 18;

/// How wide one period of the seeded series is, in seconds: the minute a regular-resolution
/// series is aggregated into.
const PERIOD_SECS: f64 = 60.0;

/// The policy name every row puts.
const POLICY: &str = "tracker";

/// The status a movement the owning service has taken the capacity on reaches.
const SUCCESSFUL: &str = "Successful";

/// Which alarm of the pair a target-tracking policy mints on the metric it tracks a row breaches,
/// and so which dynamic direction the row suspends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Direction {
    /// `AlarmHigh`: the metric is above the target, so the policy ADDS capacity.
    Out,
    /// `AlarmLow`: the metric is below the buffered target, so the policy REMOVES capacity.
    In,
}

impl Direction {
    /// The kind segment the alarm of this direction carries in its name.
    fn alarm_kind(self) -> &'static str {
        match self {
            Self::Out => "AlarmHigh",
            Self::In => "AlarmLow",
        }
    }

    /// The `SuspendedState` member that withholds a movement in this direction: "whether scale
    /// out by a target tracking scaling policy or a step scaling policy is suspended"
    /// (`SuspendedState$DynamicScalingOutSuspended`), and its scale-in counterpart.
    fn suspended_member(self) -> &'static str {
        match self {
            Self::Out => "DynamicScalingOutSuspended",
            Self::In => "DynamicScalingInSuspended",
        }
    }
}

/// The resource a row scales, and the series its policy tracks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tracked {
    /// A PROVISIONED DynamoDB table's read capacity, tracked by
    /// `DynamoDBReadCapacityUtilization`: a Sum of the units consumed over each period.
    DynamodbRead,
    /// The same table's WRITE capacity, the other half of the same provisioned throughput.
    DynamodbWrite,
    /// An ECS service's task count, tracked by `ECSServiceAverageCPUUtilization`: an Average
    /// percentage, which is already the quantity the target value is expressed in.
    EcsCpu,
}

/// One resumed delivery to pin.
struct Row {
    case: &'static str,
    tracked: Tracked,
    /// The direction the registration suspends and the resume lifts.
    direction: Direction,
    /// The capacity the resource holds going in, inside the registered window.
    starting: i64,
    /// The window the target is registered with.
    window: (i64, i64),
    /// The target value the policy tracks.
    target_value: f64,
    /// The value the tracked series takes in every graded window.
    measured: f64,
    /// The capacity the resumed movement lands on: what the control loop asks for of that
    /// reading, clamped into the registered window.
    capacity: i64,
    /// The scaling property the delivered activity's `Description` names, in the words that
    /// namespace's own activities use.
    ///
    /// Source: the model's `DescribeScalingActivities` example sentence for
    /// `ecs:service:DesiredCount` ("Setting desired count to 1.") and the scaling property each
    /// `ScalableDimension` value names — "this string consists of the service namespace, resource
    /// type, and scaling property"
    /// (`smithy_query(query="shape",shape="com.amazonaws.applicationautoscaling#ScalableDimension")`).
    property: &'static str,
}

/// The deliveries whose withheld direction was scale OUT.
const RESUMED_SCALE_OUTS: &[Row] = &[
    // 300 consumed units a minute at a 50% target is 10 units of provisioned capacity:
    // 300 / (0.5 * 60).
    Row {
        case: "a DynamoDB table's read capacity, resumed after DynamicScalingOutSuspended",
        tracked: Tracked::DynamodbRead,
        direction: Direction::Out,
        starting: 2,
        window: (1, 50),
        target_value: 50.0,
        measured: 300.0,
        capacity: 10,
        property: "read capacity units",
    },
    // The other half of the same provisioned throughput, at a different target: 300 / (0.25 * 60)
    // is 20 units.
    Row {
        case: "a DynamoDB table's write capacity, resumed at a 25% target",
        tracked: Tracked::DynamodbWrite,
        direction: Direction::Out,
        starting: 2,
        window: (1, 50),
        target_value: 25.0,
        measured: 300.0,
        capacity: 20,
        property: "write capacity units",
    },
    // A metric that already IS the quantity the target names: 4 tasks averaging 75% CPU against a
    // 50% target need 4 * 75 / 50 = 6 tasks.
    Row {
        case: "an ECS service's task count, resumed on a percentage metric",
        tracked: Tracked::EcsCpu,
        direction: Direction::Out,
        starting: 4,
        window: (1, 20),
        target_value: 50.0,
        measured: 75.0,
        capacity: 6,
        property: "desired count",
    },
];

/// The delivery whose withheld direction was scale IN: 60 consumed units a minute is below the
/// scale-in alarm's threshold, and the capacity that puts that load at the target is 60 / 30 = 2
/// units.
const RESUMED_SCALE_INS: &[Row] = &[Row {
    case: "a DynamoDB table's read capacity, resumed after DynamicScalingInSuspended",
    tracked: Tracked::DynamodbRead,
    direction: Direction::In,
    starting: 10,
    window: (1, 50),
    target_value: 50.0,
    measured: 60.0,
    capacity: 2,
    property: "read capacity units",
}];

#[tokio::test]
async fn a_resumed_scale_out_records_one_activity_naming_the_capacity_it_set() {
    for row in RESUMED_SCALE_OUTS {
        a_resumed_movement_records_one_activity(row).await;
    }
}

#[tokio::test]
async fn a_resumed_scale_in_records_one_activity_naming_the_capacity_it_set() {
    for row in RESUMED_SCALE_INS {
        a_resumed_movement_records_one_activity(row).await;
    }
}

/// Drive ONE row end to end: suspend the direction, breach it, resume, and assert the rule on the
/// movement the resumed direction delivers.
async fn a_resumed_movement_records_one_activity(row: &Row) {
    let case = row.case;
    let emulator = Emulator::empty();
    let resource = "subject";
    let resource_id = given_resource(&emulator, row, resource).await;
    let target = json!({
        "ServiceNamespace": namespace_of(row.tracked),
        "ResourceId": resource_id,
        "ScalableDimension": dimension_of(row.tracked),
    });

    register(&emulator, &target, row, true).await;
    put_policy(&emulator, row, &target).await;
    seed_load(&emulator, row, resource);

    // The policy's own alarm for the suspended direction reaches `ALARM`: the suspension neither
    // deletes the policy nor its alarms, so the invocation really is raised and WITHHELD.
    let alarm_name = await_alarm(&emulator, row.direction.alarm_kind(), case).await;

    // And withheld for the whole watch: nothing moves, and no activity is recorded in either view
    // of the log.
    let deadline = Instant::now() + WITHHELD_WATCH;
    loop {
        let held = capacity_of(&emulator, row, resource).await;
        assert_eq!(
            held, row.starting,
            "case {case:?}: expected the suspended direction to leave the capacity at {}, got \
             {held}",
            row.starting
        );
        for include_not_scaled in [false, true] {
            let listed = activities(&emulator, &target, include_not_scaled).await;
            assert!(
                listed.is_empty(),
                "case {case:?}: expected no activity with IncludeNotScaledActivities \
                 {include_not_scaled} while the direction was suspended, got {listed:?}"
            );
        }
        if Instant::now() >= deadline {
            break;
        }
        tokio::time::sleep(CLOCK_POLL).await;
    }

    // The resume, which the target reports as every dynamic direction running again.
    register(&emulator, &target, row, false).await;
    let described = suspended_state(&emulator, &target, case).await;
    let resumed = json!({
        "DynamicScalingInSuspended": false,
        "DynamicScalingOutSuspended": false,
        "ScheduledScalingSuspended": false,
    });
    assert_eq!(
        described, resumed,
        "case {case:?}: expected the resumed target to report {resumed:?}, got {described:?}"
    );

    // The load has not let up, so the alarm goes on breaching: its next transition into `ALARM`
    // is an invocation of its own, and the resumed direction performs it.
    emulator.set_alarm_state(&alarm_name, "OK").await;
    emulator.set_alarm_state(&alarm_name, "ALARM").await;

    let moved = await_capacity(&emulator, row, resource, row.capacity).await;
    assert_eq!(
        moved, row.capacity,
        "case {case:?}: expected the resumed direction to move the capacity to {}, got {moved}",
        row.capacity
    );

    // The record a client reads for the delivered movement — the newest with no
    // `NotScaledReasons`, which is the documented way to tell a delivered movement from a withheld
    // one — names the capacity the resource ended at, and the alarm and policy that asked for it.
    let delivered = await_settled_activity(&emulator, &target, case).await;
    let expected_description = format!("Setting {} to {moved}.", row.property);
    assert_eq!(
        delivered["Description"],
        json!(expected_description),
        "case {case:?}: expected Description {expected_description:?}, got {delivered:?}"
    );
    assert!(
        !is_not_scaled_record(&delivered),
        "case {case:?}: expected the delivered movement to name the capacity it set rather than \
         carry the wording of a decision that moved nothing, got {delivered:?}"
    );
    let expected_cause = alarm_triggered_cause(&alarm_name, POLICY);
    assert_eq!(
        delivered["Cause"],
        json!(expected_cause),
        "case {case:?}: expected Cause {expected_cause:?}, got {delivered:?}"
    );
    assert_eq!(
        delivered["NotScaledReasons"],
        Value::Null,
        "case {case:?}: expected a delivered movement to carry no NotScaledReasons, got \
         {delivered:?}"
    );
    assert_eq!(
        delivered["StatusCode"],
        json!(SUCCESSFUL),
        "case {case:?}: expected the delivered movement to reach {SUCCESSFUL}, got {delivered:?}"
    );

    // One movement, one scaled record.
    let scaled = activities(&emulator, &target, false).await;
    assert_eq!(
        scaled.len(),
        1,
        "case {case:?}: expected the one scaled record of the delivered movement, got {scaled:?}"
    );
    // And the wording that names the trigger instead of a capacity is carried only by a record
    // that moved nothing, whatever else the resumed target's log holds.
    for activity in activities(&emulator, &target, true).await {
        let withheld = activity["NotScaledReasons"].is_array();
        assert_eq!(
            is_not_scaled_record(&activity),
            withheld,
            "case {case:?}: expected the wording of a decision that moved nothing on exactly the \
             records carrying NotScaledReasons, got {activity:?}"
        );
    }
}

/// The service namespace a row's target is registered in.
fn namespace_of(tracked: Tracked) -> &'static str {
    match tracked {
        Tracked::DynamodbRead | Tracked::DynamodbWrite => "dynamodb",
        Tracked::EcsCpu => "ecs",
    }
}

/// The scalable dimension a row scales.
fn dimension_of(tracked: Tracked) -> &'static str {
    match tracked {
        Tracked::DynamodbRead => "dynamodb:table:ReadCapacityUnits",
        Tracked::DynamodbWrite => "dynamodb:table:WriteCapacityUnits",
        Tracked::EcsCpu => "ecs:service:DesiredCount",
    }
}

/// The predefined metric type a row's policy tracks.
fn metric_type(tracked: Tracked) -> &'static str {
    match tracked {
        Tracked::DynamodbRead => "DynamoDBReadCapacityUtilization",
        Tracked::DynamodbWrite => "DynamoDBWriteCapacityUtilization",
        Tracked::EcsCpu => "ECSServiceAverageCPUUtilization",
    }
}

/// The ECS cluster a row's own service is created in.
const CLUSTER: &str = "resumed";

/// Stand up the resource a row scales, in the service that OWNS it, and answer the `ResourceId` a
/// scalable target names it by.
async fn given_resource(emulator: &Emulator, row: &Row, resource: &str) -> String {
    match row.tracked {
        Tracked::DynamodbRead | Tracked::DynamodbWrite => {
            emulator
                .create_provisioned_table(resource, row.starting, row.starting)
                .await;
            format!("table/{resource}")
        }
        Tracked::EcsCpu => {
            emulator
                .given_ecs_service(CLUSTER, resource, row.starting)
                .await
        }
    }
}

/// Register the row's scalable target, with its direction suspended or resumed.
async fn register(emulator: &Emulator, target: &Value, row: &Row, suspended: bool) {
    let case = row.case;
    let mut request = target.clone();
    request["MinCapacity"] = json!(row.window.0);
    request["MaxCapacity"] = json!(row.window.1);
    // The three members are independent flags, so the registration states all of them: this one
    // direction is the one suspended, and the resume puts every one of them back to running.
    let mut state = json!({
        "DynamicScalingInSuspended": false,
        "DynamicScalingOutSuspended": false,
        "ScheduledScalingSuspended": false,
    });
    state[row.direction.suspended_member()] = json!(suspended);
    request["SuspendedState"] = state;
    let (status, body) = emulator.call("RegisterScalableTarget", request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the registration (suspended {suspended}) to answer 200, got \
         {status} {body:?}"
    );
}

/// Put the row's target-tracking policy, with both cooldowns at zero so no row waits on a
/// previous scaling activity.
async fn put_policy(emulator: &Emulator, row: &Row, target: &Value) {
    let case = row.case;
    let mut request = target.clone();
    request["PolicyName"] = json!(POLICY);
    request["PolicyType"] = json!("TargetTrackingScaling");
    request["TargetTrackingScalingPolicyConfiguration"] = json!({
        "TargetValue": row.target_value,
        "ScaleOutCooldown": 0,
        "ScaleInCooldown": 0,
        "PredefinedMetricSpecification": {"PredefinedMetricType": metric_type(row.tracked)},
    });
    let (status, body) = emulator.call("PutScalingPolicy", request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected PutScalingPolicy to answer 200, got {status} {body:?}"
    );
}

/// The series a row's policy tracks, as the service that OWNS the scaled resource publishes it.
fn tracked_series_of<'a>(
    row: &Row,
    resource: &'a str,
) -> (&'static str, &'static str, Vec<(&'a str, &'a str)>) {
    match row.tracked {
        Tracked::DynamodbRead => (
            "AWS/DynamoDB",
            "ConsumedReadCapacityUnits",
            vec![("TableName", resource)],
        ),
        Tracked::DynamodbWrite => (
            "AWS/DynamoDB",
            "ConsumedWriteCapacityUnits",
            vec![("TableName", resource)],
        ),
        Tracked::EcsCpu => (
            "AWS/ECS",
            "CPUUtilization",
            vec![("ClusterName", CLUSTER), ("ServiceName", resource)],
        ),
    }
}

/// The middle of the `index`-th most recent period window that has already CLOSED.
///
/// A metric is aggregated into periods anchored at multiples of the period and an alarm grades the
/// periods that are complete, so a datapoint meant to decide an alarm now is stamped in a closed
/// window rather than in the one the clock is still in.
fn graded_window_stamp(index: i64) -> f64 {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("the clock is after the epoch")
        .as_secs_f64();
    ((now / PERIOD_SECS).floor() - index as f64) * PERIOD_SECS + PERIOD_SECS / 2.0
}

/// Seed the series a row's policy tracks, in every window its alarms grade.
///
/// `PutMetricData` refuses an `AWS/` namespace ("to avoid conflicts with Amazon Web Services
/// service namespaces, you should not specify a namespace that begins with AWS/"), so the series
/// the alarms watch is written the way the service that OWNS the metric writes it.
fn seed_load(emulator: &Emulator, row: &Row, resource: &str) {
    let (namespace, metric, dimensions) = tracked_series_of(row, resource);
    for index in 1..=SEEDED_WINDOWS {
        emulator.seed_metric_data(
            namespace,
            metric,
            &dimensions,
            graded_window_stamp(index),
            &[row.measured],
        );
    }
}

/// Wait for the alarm of `kind` to be evaluated into `ALARM`, answering its `AlarmName`.
async fn await_alarm(emulator: &Emulator, kind: &str, case: &str) -> String {
    let deadline = Instant::now() + CLOCK_WAIT;
    loop {
        let alarms = emulator.target_tracking_alarms().await;
        let breaching = alarms
            .iter()
            .find(|alarm| alarm_kind(alarm) == kind && alarm["StateValue"] == json!("ALARM"));
        if let Some(alarm) = breaching {
            return alarm["AlarmName"]
                .as_str()
                .unwrap_or_default()
                .to_string();
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the {kind} alarm to be evaluated into ALARM, got {alarms:?}"
        );
        tokio::time::sleep(CLOCK_POLL).await;
    }
}

/// The capacity the service that owns a row's resource holds for it right now.
async fn capacity_of(emulator: &Emulator, row: &Row, resource: &str) -> i64 {
    match row.tracked {
        Tracked::DynamodbRead | Tracked::DynamodbWrite => {
            let reads = row.tracked == Tracked::DynamodbRead;
            emulator
                .provisioned_capacity(&format!("table/{resource}"), reads)
                .await
        }
        Tracked::EcsCpu => emulator.ecs_desired_count(CLUSTER, resource).await,
    }
}

/// Wait for that capacity to reach `expected`, answering what it last read.
async fn await_capacity(emulator: &Emulator, row: &Row, resource: &str, expected: i64) -> i64 {
    let deadline = Instant::now() + CLOCK_WAIT;
    let mut last = capacity_of(emulator, row, resource).await;
    while last != expected && Instant::now() < deadline {
        tokio::time::sleep(CLOCK_POLL).await;
        last = capacity_of(emulator, row, resource).await;
    }
    last
}

/// The scaling activities of `target`, newest first, in the view `include_not_scaled` asks for.
async fn activities(emulator: &Emulator, target: &Value, include_not_scaled: bool) -> Vec<Value> {
    let mut request = target.clone();
    request["IncludeNotScaledActivities"] = json!(include_not_scaled);
    let (status, body) = emulator.call("DescribeScalingActivities", request).await;
    assert_eq!(
        status, 200,
        "expected DescribeScalingActivities to answer 200, got {status} {body:?}"
    );
    body["ScalingActivities"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// Poll the log until the newest SCALED record of `target` has settled, and answer it.
///
/// The wait is on that CONDITION — the owning service realises the capacity on a clock of its own
/// and nothing in the emulator sleeps for it — bounded by [`CLOCK_WAIT`] so a failure is a failure
/// rather than a hang.
async fn await_settled_activity(emulator: &Emulator, target: &Value, case: &str) -> Value {
    let deadline = Instant::now() + CLOCK_WAIT;
    loop {
        let listed = activities(emulator, target, false).await;
        let newest = listed.first().cloned();
        if newest
            .as_ref()
            .is_some_and(|activity| activity["StatusCode"] == json!(SUCCESSFUL))
        {
            return newest.unwrap_or_default();
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the delivered movement to be recorded and reach \
             {SUCCESSFUL}, got {listed:?}"
        );
        tokio::time::sleep(CLOCK_POLL).await;
    }
}

/// The `SuspendedState` `DescribeScalableTargets` reports for `target`.
async fn suspended_state(emulator: &Emulator, target: &Value, case: &str) -> Value {
    let request = json!({
        "ServiceNamespace": target["ServiceNamespace"].clone(),
        "ResourceIds": [target["ResourceId"].clone()],
        "ScalableDimension": target["ScalableDimension"].clone(),
    });
    let (status, body) = emulator.call("DescribeScalableTargets", request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DescribeScalableTargets to answer 200, got {status} {body:?}"
    );
    body["ScalableTargets"][0]["SuspendedState"].clone()
}
