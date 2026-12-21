// SPDX-License-Identifier: CC0-1.0

//! A step scaling policy driven by an alarm that NEVER LEAVES `ALARM`, held across the scalable
//! dimensions whose resources this emulator owns.
//!
//! The rule under test. An alarm invokes the actions its state names — "The actions to execute
//! when this alarm transitions to the ALARM state from any other state. Each action is specified
//! as an Amazon Resource Name (ARN)" (`PutMetricAlarmInput$AlarmActions`) — and a breach that
//! keeps being measured goes on invoking them while the alarm stands in `ALARM`. What those
//! invocations do to the capacity is the policy's wait: "The amount of time, in seconds, to wait
//! for a previous scaling activity to take effect" (`StepScalingPolicyConfiguration$Cooldown`),
//! measured from the instant the previous activity took effect. So the first invocation applies
//! the step adjustment whose threshold-relative interval the breach falls in, and the first
//! invocation raised after that wait has run applies the step AFRESH to the capacity the scaled
//! resource then holds, clamped into the registered `MinCapacity`/`MaxCapacity` window — each
//! movement recorded as ONE scaling activity whose `Cause` names the alarm and the policy.
//!
//! And that rule is a rule about a POLICY, not about one service's capacity: a scalable target is
//! a capacity dimension of a resource in another service ("consists of the service namespace,
//! resource type, and scaling property", `RegisterScalableTarget$ScalableDimension`), so the same
//! arc holds for every dimension — the capacity moving in the service that owns the resource and
//! the activity naming it in that dimension's own property words ("Setting desired count to 1.",
//! the model's own `DescribeScalingActivities` example).
//!
//! The suites beside this one hold the same arc on `ecs:service:DesiredCount` alone
//! ([`crate::standing_alarm_reinvocation`], [`crate::continuing_breach_cooldown_arc`]); the rows
//! here span the dimension, the owning service and the words its activities use, so a policy
//! executed for one namespace and not another cannot pass.
//!
//! Every case goes through the front door a client uses — the resource, the scalable target, the
//! policy, the alarm, the published datapoints and the read-back of the capacity are all requests
//! — so a capacity that is not computed from persisted state cannot pass.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::emulator::{alarm_triggered_cause, describes_the_trigger, resource_id_for, Emulator};

/// The metric namespace every row's alarm watches: a customer namespace, so its datapoints are
/// published over the wire the way a client publishes them.
const METRIC_NAMESPACE: &str = "Emulator/StandingDimensionSteps";

/// The metric those alarms watch inside it.
const METRIC_NAME: &str = "Load";

/// The `Threshold` every alarm compares against, so a step's interval is a difference from this
/// value.
const THRESHOLD: f64 = 50.0;

/// How far ABOVE that threshold each published datapoint is, which is the difference a step
/// adjustment's interval is an interval of.
const BREACH: f64 = 25.0;

/// The `Period` the rows' alarms are evaluated on, in seconds: "Valid values are 10, 20, 30, and
/// any multiple of 60" (`PutMetricAlarmInput$Period`), of which this is the shortest — so a
/// datapoint published for one of them is graded that often.
const ALARM_PERIOD_SECS: i64 = 10;

/// The policy name every row puts, which is the name a movement's `Cause` attributes it to.
const POLICY_NAME: &str = "step-policy";

/// How often a row publishes the datapoint that keeps its breach alive, and looks again at the
/// capacity that breach drives.
const POLL: Duration = Duration::from_millis(500);

/// How long a row waits for the movement the FIRST invocation makes.
///
/// The test waiting for clocks of the emulator's own — the alarm's evaluation, the policy's
/// execution and the owning service's fulfilment — none of which anything sleeps for, so a row
/// fails on a capacity that never moved rather than on a host that was busy.
const FIRST_STEP_WAIT: Duration = Duration::from_secs(30);

/// How long a row waits for the movement the next invocation of the STANDING alarm makes.
///
/// Longer than the first by the interval at which an alarm standing in a state invokes the
/// actions that state names, and then generous again on top of it.
const NEXT_STEP_WAIT: Duration = Duration::from_secs(100);

/// One dimension's whole arc to pin: the window the target is registered with, the policy the
/// breaching alarm invokes, and the two capacities the standing alarm has to drive the resource
/// through.
struct DimensionRow {
    case: &'static str,
    /// The `ScalableDimension` the row registers, whose resource this emulator's own services
    /// own — so the capacity is read back where a client reads it.
    dimension: &'static str,
    /// The words that dimension's activities name the scaled property by, which is what a
    /// movement's `Description` and `StatusMessage` are built around: the scaling property read
    /// as words (`ecs:service:DesiredCount` -> "desired count", as in the model's own
    /// `DescribeScalingActivities` example "Setting desired count to 1.").
    noun: &'static str,
    /// The window the target is registered with. The resource is created AT the floor, so that
    /// is also the capacity the first invocation is computed from.
    min: i64,
    max: i64,
    adjustment_type: &'static str,
    /// The `ScalingAdjustment` of the one step, whose interval is every difference at or above
    /// the threshold.
    adjustment: i64,
    /// The policy's `Cooldown`, in seconds: the wait the first movement starts, which the second
    /// movement has to come after.
    cooldown: i64,
    /// The capacity the first invocation lands the resource on, and the one the first invocation
    /// after the wait lands it on.
    capacities: [i64; 2],
}

/// The rows differ along what the rule generalises over: the scalable DIMENSION and the service
/// that owns its resource, the words that service's activities use, how the adjustment is
/// interpreted, its magnitude, the length of the wait, and whether the step after the wait lands
/// exactly ON the registered ceiling or asks PAST it and is performed at it.
///
/// Every row's second step lands ON that ceiling, so the arc each one drives is the whole of what
/// its policy can move: a further invocation of the standing alarm asks for a capacity the
/// registered window withholds, which moves nothing and records no movement — which is what lets
/// a row assert the movements it expects EXACTLY rather than as a prefix.
const DIMENSION_CATALOG: &[DimensionRow] = &[
    // "ecs:service:DesiredCount - The task count of an ECS service", one task per invocation, the
    // second landing exactly on the registered ceiling.
    DimensionRow {
        case: "an ECS service's task count, one task per invocation",
        dimension: "ecs:service:DesiredCount",
        noun: "desired count",
        min: 1,
        max: 3,
        adjustment_type: "ChangeInCapacity",
        adjustment: 1,
        cooldown: 20,
        capacities: [2, 3],
    },
    // "dynamodb:table:ReadCapacityUnits - The provisioned read capacity for a DynamoDB table",
    // two units per invocation — the second asking PAST the ceiling, so it is performed at the
    // ceiling: "Application Auto Scaling will not scale capacity to values that are outside of
    // the minimum and maximum range".
    DimensionRow {
        case: "a DynamoDB table's read capacity, clamped at the ceiling",
        dimension: "dynamodb:table:ReadCapacityUnits",
        noun: "read capacity units",
        min: 1,
        max: 4,
        adjustment_type: "ChangeInCapacity",
        adjustment: 2,
        cooldown: 10,
        capacities: [3, 4],
    },
    // "dynamodb:index:WriteCapacityUnits - The provisioned write capacity for a DynamoDB global
    // secondary index", as a PERCENTAGE of the capacity each invocation finds: 100% of the 2 the
    // first one finds is 2, and 100% of the 4 the next one finds is 4.
    DimensionRow {
        case: "a DynamoDB index's write capacity, doubled per invocation",
        dimension: "dynamodb:index:WriteCapacityUnits",
        noun: "write capacity units",
        min: 2,
        max: 8,
        adjustment_type: "PercentChangeInCapacity",
        adjustment: 100,
        cooldown: 15,
        capacities: [4, 8],
    },
];

impl DimensionRow {
    /// The resource id the row's dimension names, in the form that resource type documents.
    fn resource_id(&self) -> String {
        resource_id_for(self.dimension)
    }

    /// The alarm name the row wires to its policy.
    fn alarm_name(&self) -> String {
        format!("{}-alarm", self.dimension.replace(':', "-"))
    }

    /// What a movement of this row's resource to `capacity` is described as.
    fn description(&self, capacity: i64) -> String {
        format!("Setting {} to {capacity}.", self.noun)
    }

    /// What a movement of this row's resource to `capacity` reports once the owning service has
    /// made that capacity take effect.
    fn status_message(&self, capacity: i64) -> String {
        format!(
            "Successfully set {} to {capacity}. Change successfully fulfilled by {}.",
            self.noun,
            self.dimension.split(':').next().unwrap_or_default()
        )
    }
}

/// Put the row's step scaling policy and answer the `PolicyARN` it reports, which is the action
/// an alarm executes to invoke it.
async fn put_step_policy(emulator: &Emulator, row: &DimensionRow, target: &Value) -> String {
    let case = row.case;
    let mut request = target.clone();
    request["PolicyName"] = json!(POLICY_NAME);
    request["PolicyType"] = json!("StepScaling");
    request["StepScalingPolicyConfiguration"] = json!({
        "AdjustmentType": row.adjustment_type,
        "MetricAggregationType": "Maximum",
        "Cooldown": row.cooldown,
        // One step, whose interval is every difference at or above the threshold: "If the metric
        // value is above the breach threshold, the lower bound is inclusive"
        // (`StepAdjustment$MetricIntervalLowerBound`), and a null upper bound "indicates positive
        // infinity".
        "StepAdjustments": [{"MetricIntervalLowerBound": 0.0, "ScalingAdjustment": row.adjustment}],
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

/// Create the alarm whose move into `ALARM` invokes `policy_arn`.
async fn given_alarm(emulator: &Emulator, row: &DimensionRow, policy_arn: &str) {
    let case = row.case;
    let (status, body) = emulator
        .call_cloudwatch(
            "PutMetricAlarm",
            json!({
                "AlarmName": row.alarm_name(),
                "Namespace": METRIC_NAMESPACE,
                "MetricName": METRIC_NAME,
                "Statistic": "Average",
                "Period": ALARM_PERIOD_SECS,
                "EvaluationPeriods": 1,
                "DatapointsToAlarm": 1,
                "Threshold": THRESHOLD,
                "ComparisonOperator": "GreaterThanThreshold",
                // The series is published into throughout, so no period of it is missing.
                "TreatMissingData": "notBreaching",
                "AlarmActions": [policy_arn],
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected PutMetricAlarm to answer 200, got {status} {body:?}"
    );
}

/// The middle of the newest [`ALARM_PERIOD_SECS`]-second window that has already CLOSED.
///
/// A metric is aggregated into periods anchored at multiples of the period and an alarm grades
/// the periods that are complete, so a datapoint meant to decide an alarm now is stamped here
/// rather than in the period the clock is still in. The stamp MOVES with the clock, one period at
/// a time, which is what makes each publish a measurement the alarm has not graded yet.
fn graded_window_stamp() -> f64 {
    let period = ALARM_PERIOD_SECS as f64;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("the clock is after the epoch")
        .as_secs_f64();
    ((now / period).floor() - 1.0) * period + period / 2.0
}

/// Publish one breaching datapoint, the way a client under a load that does not let up keeps
/// publishing the series its alarm grades.
///
/// High resolution, so the datapoint stands for the second it was taken at rather than for the
/// whole minute — which is what a sub-minute period grades.
async fn publish_breach(emulator: &Emulator, case: &str) {
    let (status, body) = emulator
        .call_cloudwatch(
            "PutMetricData",
            json!({
                "Namespace": METRIC_NAMESPACE,
                "MetricData": [{
                    "MetricName": METRIC_NAME,
                    "Value": THRESHOLD + BREACH,
                    "Timestamp": graded_window_stamp(),
                    "StorageResolution": 1,
                }],
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected PutMetricData to answer 200, got {status} {body:?}"
    );
}

/// The state one alarm reports now, and the instant its `StateValue` last CHANGED — the pair that
/// says whether a further step came from a fresh transition or from the alarm standing where it
/// was ("The time stamp of the last change to the alarm's StateValue",
/// `MetricAlarm$StateTransitionedTimestamp`).
async fn alarm_state(emulator: &Emulator, row: &DimensionRow) -> (String, Value) {
    let case = row.case;
    let (status, body) = emulator
        .call_cloudwatch("DescribeAlarms", json!({"AlarmNames": [row.alarm_name()]}))
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DescribeAlarms to answer 200, got {status} {body:?}"
    );
    let reported = &body["MetricAlarms"][0];
    (
        reported["StateValue"]
            .as_str()
            .unwrap_or_default()
            .to_string(),
        reported["StateTransitionedTimestamp"].clone(),
    )
}

/// The capacity the service that OWNS the row's resource reports for the property its dimension
/// names, read back the way a client reads it.
async fn capacity(emulator: &Emulator, row: &DimensionRow) -> i64 {
    let resource_id = row.resource_id();
    match row.dimension.split(':').next().unwrap_or_default() {
        "ecs" => {
            let (cluster, service) = resource_id
                .strip_prefix("service/")
                .and_then(|rest| rest.split_once('/'))
                .unwrap_or_else(|| {
                    panic!("case {:?}: expected a cluster and service in {resource_id:?}", row.case)
                });
            emulator.ecs_desired_count(cluster, service).await
        }
        "dynamodb" => {
            emulator
                .provisioned_capacity(&resource_id, row.dimension.ends_with("ReadCapacityUnits"))
                .await
        }
        other => panic!("case {:?}: this suite reads no capacity for {other:?}", row.case),
    }
}

/// The activities that record a capacity MOVEMENT of the row's target, oldest first: a decision
/// that moved nothing is described by its trigger instead, so those are filtered out.
async fn movements(emulator: &Emulator, row: &DimensionRow, target: &Value) -> Vec<Value> {
    let case = row.case;
    let (status, body) = emulator
        .call("DescribeScalingActivities", target.clone())
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DescribeScalingActivities to answer 200, got {status} {body:?}"
    );
    let mut listed = body["ScalingActivities"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    listed.reverse();
    listed
        .into_iter()
        .filter(|activity| !describes_the_trigger(activity))
        .filter(|activity| activity["NotScaledReasons"] == Value::Null)
        .collect()
}

/// Keep the row's breach alive and wait for the owning service's capacity to reach `expected`,
/// answering what it last read.
///
/// The poll is the TEST waiting for the clocks that grade the alarm and execute its invocation —
/// nothing in the emulator sleeps for either — and every look publishes the datapoint that keeps
/// the alarm breaching, so what the row waits on is the next invocation of a standing alarm.
async fn await_while_breaching(
    emulator: &Emulator,
    row: &DimensionRow,
    expected: i64,
    wait: Duration,
) -> i64 {
    let deadline = Instant::now() + wait;
    loop {
        publish_breach(emulator, row.case).await;
        let last = capacity(emulator, row).await;
        if last == expected || Instant::now() >= deadline {
            return last;
        }
        tokio::time::sleep(POLL).await;
    }
}

/// Keep the breach alive and wait until the row's `count` movements have each TAKEN EFFECT —
/// which is what a cooldown is measured from — answering them oldest first.
async fn await_fulfilled_movements(
    emulator: &Emulator,
    row: &DimensionRow,
    target: &Value,
    count: usize,
    wait: Duration,
) -> Vec<Value> {
    let deadline = Instant::now() + wait;
    loop {
        publish_breach(emulator, row.case).await;
        let moved = movements(emulator, row, target).await;
        let fulfilled = moved.len() >= count
            && moved
                .iter()
                .take(count)
                .all(|activity| activity["EndTime"].as_f64().is_some());
        if fulfilled || Instant::now() >= deadline {
            return moved;
        }
        tokio::time::sleep(POLL).await;
    }
}

/// Drive one row of [`DIMENSION_CATALOG`] through the whole arc and hold the rule at each step.
async fn drive_dimension_row(row: &DimensionRow) {
    let case = row.case;
    let emulator = Emulator::empty();
    let target = emulator.given_target(row.dimension, row.min, row.max).await;
    let policy_arn = put_step_policy(&emulator, row, &target).await;
    given_alarm(&emulator, row, &policy_arn).await;

    // The alarm's move into `ALARM` invokes the policy, and the step whose interval the breach
    // falls in moves the capacity of the resource the target scales, in the service that owns it.
    let first = row.capacities[0];
    let reached = await_while_breaching(&emulator, row, first, FIRST_STEP_WAIT).await;
    assert_eq!(
        reached, first,
        "case {case:?}: expected the alarm's first invocation to move the {} of {} to {first}, \
         got {reached:?}",
        row.noun,
        row.resource_id()
    );
    let fulfilled = await_fulfilled_movements(&emulator, row, &target, 1, FIRST_STEP_WAIT).await;
    let first_end = fulfilled
        .first()
        .and_then(|activity| activity["EndTime"].as_f64())
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected the first movement to report an EndTime, {fulfilled:?}")
        });
    // The transition the first invocation was raised by: what the alarm must NOT do again for the
    // second step to be the work of an alarm that merely STANDS in `ALARM`.
    let (state, transitioned) = alarm_state(&emulator, row).await;
    assert_eq!(
        state, "ALARM",
        "case {case:?}: expected the alarm to report ALARM after the first step, got {state:?}"
    );

    // And the breach does not let up: the alarm goes on reporting `ALARM` over the datapoints the
    // poll keeps publishing, so it invokes the policy again — and the first invocation after the
    // wait has elapsed applies the next step, clamped into the registered window.
    let next = row.capacities[1];
    let climbed = await_while_breaching(&emulator, row, next, NEXT_STEP_WAIT).await;
    assert_eq!(
        climbed, next,
        "case {case:?}: expected the standing alarm's next invocation to move the {} of {} to \
         {next}, got {climbed:?}",
        row.noun,
        row.resource_id()
    );

    // With no transition of the alarm anywhere in it: the same state, reached at the same instant
    // as before the second step.
    let (state, still_transitioned) = alarm_state(&emulator, row).await;
    assert_eq!(
        state, "ALARM",
        "case {case:?}: expected the alarm never to have left ALARM, got {state:?}"
    );
    assert_eq!(
        still_transitioned, transitioned,
        "case {case:?}: expected the second step to come with NO fresh transition of the alarm, \
         but its StateTransitionedTimestamp moved from {transitioned:?} to {still_transitioned:?}"
    );

    // The ledger says what the capacity says: ONE activity per movement, each naming the capacity
    // it set in the owning service's own words, attributing it to the alarm and the policy, and
    // reporting the change as fulfilled by that service.
    let moved = await_fulfilled_movements(&emulator, row, &target, 2, FIRST_STEP_WAIT).await;
    let described: Vec<&str> = moved
        .iter()
        .map(|activity| activity["Description"].as_str().unwrap_or_default())
        .collect();
    let expected: Vec<String> = row
        .capacities
        .iter()
        .map(|capacity| row.description(*capacity))
        .collect();
    assert_eq!(
        described, expected,
        "case {case:?}: expected one movement per step of the arc, got {moved:?}"
    );
    let cause = alarm_triggered_cause(&row.alarm_name(), POLICY_NAME);
    for (activity, capacity) in moved.iter().zip(row.capacities) {
        assert_eq!(
            activity["Cause"],
            json!(cause),
            "case {case:?}: expected every movement's Cause to name the alarm and the policy as \
             {cause:?}, got {activity:?}"
        );
        assert_eq!(
            activity["StatusCode"],
            json!("Successful"),
            "case {case:?}: expected every movement to report Successful once the owning service \
             made it take effect, got {activity:?}"
        );
        assert_eq!(
            activity["StatusMessage"],
            json!(row.status_message(capacity)),
            "case {case:?}: expected the movement to {capacity} to report the capacity it set and \
             the service that fulfilled it, got {activity:?}"
        );
    }

    // And the second movement came no earlier than the wait the first one armed: the span runs
    // from the instant that activity TOOK EFFECT, read off the LEDGER rather than being a span of
    // the row's own.
    let due = first_end + row.cooldown as f64;
    let started = moved
        .get(1)
        .and_then(|second| second["StartTime"].as_f64())
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected a StartTime on the second movement, got {moved:?}")
        });
    assert!(
        started >= due,
        "case {case:?}: expected the second movement to start no earlier than the first one's \
         EndTime {first_end} plus the {}s cooldown ({due}), got {started}",
        row.cooldown
    );
}

#[tokio::test]
async fn a_standing_alarm_steps_every_dimension_once_each_wait_has_elapsed() {
    // The rows are driven TOGETHER, each on an emulator of its own: every row waits for clocks
    // rather than for work, so overlapping them is what keeps the suite's wall time to one row's
    // however many threads the harness gives it.
    let (ecs_service, dynamodb_table, dynamodb_index) = (
        &DIMENSION_CATALOG[0],
        &DIMENSION_CATALOG[1],
        &DIMENSION_CATALOG[2],
    );
    tokio::join!(
        drive_dimension_row(ecs_service),
        drive_dimension_row(dynamodb_table),
        drive_dimension_row(dynamodb_index),
    );
}
