// SPDX-License-Identifier: CC0-1.0

//! What a drift check says about the NUMERIC properties of a stack-managed
//! `AWS::CloudWatch::Alarm`, end to end over each service's own wire.
//!
//! **The rule under test.** A drift check compares a declared property against the value the
//! service that owns the resource reports for it BY VALUE, not by the decimal spelling either
//! side renders it in: a property either side carries as a number denotes the number it names,
//! so an integer literal in a template and the double the owning service reports for it
//! (`0` against `0.0`, `60` against `60.0`), a number a template quoted, and a whole number
//! written with a fractional part are all one configuration value. A resource nobody touched
//! therefore reports `StackResourceDriftStatus` `IN_SYNC` with NO `PropertyDifferences` — "the
//! resource's actual configuration matches its expected template configuration" — and only a
//! different NUMBER is `MODIFIED` with a `PropertyDifference` of `NOT_EQUAL` at that property's
//! path, since `PropertyDifferences` is carried "only for resources whose
//! StackResourceDriftStatus is MODIFIED"
//! (`smithy_query(query="shape",shape="StackResourceDriftStatus")`,
//! `smithy_query(query="doc",shape="StackResourceDrift",member="PropertyDifferences")`).
//!
//! Why it matters: drift detection is what a client asks before it gates a deployment or runs a
//! remediation. A freshly deployed stack reported `DRIFTED` on a property nothing has changed
//! fails that gate permanently, and a real out-of-band change can no longer be told apart from
//! the noise.
//!
//! The rows differ along what the rule generalises over rather than repeating one recorded
//! case: the SPELLING each side gives one number — an integer literal against the `Double`
//! `PutMetricAlarmInput$Threshold` reports it back as, a whole number written with a fractional
//! part, a number the template quoted, a fractional number, a negative one, zero, and a large
//! whole one — and WHICH property carries it, a double-modelled `Threshold` beside the
//! integer-modelled `Period`, `EvaluationPeriods` and `DatapointsToAlarm`
//! (`smithy_query(query="operation",operation="PutMetricAlarm")`).
//!
//! Everything goes through the one router the harness builds: CloudFormation over awsQuery and
//! Amazon CloudWatch as a client's SDK calls it.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::cloudwatch_alarm_and_ecs_service_resources::cloudwatch;
use crate::ec2_network_stack_drift::{drift_report, physical_id, record_of, settled_detection};
use crate::elbv2_resource_provisioning::poll_to_terminal;
use crate::stack_lifecycle::{create_stack, router, xml_text};
use service_com_amazonaws_cloudformation_cloudformation::state::{
    drift::difference_type, drift_detection_status, resource_drift_status, DRIFT_STATUS_DRIFTED,
    DRIFT_STATUS_IN_SYNC,
};

/// The resource type every row declares.
const ALARM_TYPE: &str = "AWS::CloudWatch::Alarm";

/// The series every row's alarm watches, and how it grades it: the text properties each row
/// shares, so what differs between rows is only the numbers.
const NAMESPACE: &str = "AWS/ApplicationELB";
const METRIC_NAME: &str = "HTTPCode_ELB_5XX_Count";
const COMPARISON_OPERATOR: &str = "GreaterThanThreshold";
const STATISTIC: &str = "Sum";
const TREAT_MISSING_DATA: &str = "notBreaching";

/// The cadence and the evaluation-period count a row that states no numbers of its own for them
/// declares: one minute, graded over one period ("Valid values are 10, 20, 30, and any multiple
/// of 60.", `PutMetricAlarmInput$Period`).
const PERIOD: i64 = 60;
const EVALUATION_PERIODS: i64 = 1;

/// One row: the alarm it declares and the numeric properties its declaration states.
struct Row {
    case: &'static str,
    logical_id: &'static str,
    /// The `AlarmName` the declaration states, which is the name CloudWatch holds it under.
    alarm: &'static str,
    /// The numeric properties the declaration carries, each in the spelling the row is about.
    /// They override the shared cadence where the row names it.
    numbers: Value,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a threshold declared as the integer zero, reported as a double",
            logical_id: "ZeroThreshold",
            alarm: "numeric-drift-zero",
            numbers: json!({"Threshold": 0}),
        },
        Row {
            case: "a whole threshold the template wrote with a fractional part",
            logical_id: "FractionalSpelling",
            alarm: "numeric-drift-fractional-spelling",
            numbers: json!({"Threshold": 2.0}),
        },
        Row {
            case: "a threshold the template quoted",
            logical_id: "QuotedThreshold",
            alarm: "numeric-drift-quoted",
            numbers: json!({"Threshold": "1"}),
        },
        Row {
            case: "a threshold that really has a fractional part",
            logical_id: "FractionalThreshold",
            alarm: "numeric-drift-fraction",
            numbers: json!({"Threshold": 0.5}),
        },
        Row {
            case: "a negative integer threshold",
            logical_id: "NegativeThreshold",
            alarm: "numeric-drift-negative",
            numbers: json!({"Threshold": -4}),
        },
        Row {
            case: "a large whole threshold",
            logical_id: "LargeThreshold",
            alarm: "numeric-drift-large",
            numbers: json!({"Threshold": 1_000_000}),
        },
        Row {
            case: "the integer-modelled properties beside the double-modelled one",
            logical_id: "IntegerMembers",
            alarm: "numeric-drift-integer-members",
            numbers: json!({
                "Threshold": 60,
                "Period": 300,
                "EvaluationPeriods": 3,
                "DatapointsToAlarm": 2,
            }),
        },
        Row {
            case: "the integer-modelled properties quoted by the template",
            logical_id: "QuotedIntegerMembers",
            alarm: "numeric-drift-quoted-integer-members",
            numbers: json!({"Threshold": 1, "Period": "60", "EvaluationPeriods": "2"}),
        },
    ]
}

/// The logical id, the name and the declared threshold of the row ONE out-of-band change is
/// made to, and the number it is moved to: the threshold a client reads as `0` and the owning
/// service holds as a double.
const CHANGED_ROW: &str = "ZeroThreshold";
const DECLARED_THRESHOLD: f64 = 0.0;
const CHANGED_THRESHOLD: f64 = 5.0;

/// One row's resource declaration, as its template carries it.
fn declaration(row: &Row) -> Value {
    let mut properties = json!({
        "AlarmName": row.alarm,
        "Namespace": NAMESPACE,
        "MetricName": METRIC_NAME,
        "ComparisonOperator": COMPARISON_OPERATOR,
        "Statistic": STATISTIC,
        "TreatMissingData": TREAT_MISSING_DATA,
        "Period": PERIOD,
        "EvaluationPeriods": EVALUATION_PERIODS,
    });
    let members = properties
        .as_object_mut()
        .expect("the declaration is an object");
    for (property, value) in row
        .numbers
        .as_object()
        .expect("a row's numbers are an object")
    {
        members.insert(property.clone(), value.clone());
    }
    json!({"Type": ALARM_TYPE, "Properties": properties})
}

/// The template the rows deploy: one alarm per row.
fn template(rows: &[Row]) -> String {
    let mut resources = serde_json::Map::new();
    for row in rows {
        resources.insert(row.logical_id.to_string(), declaration(row));
    }
    json!({"Resources": resources}).to_string()
}

/// Deploy the template and hold the create to completion.
async fn deploy(case: &str, router: &MultiServiceRouter, stack: &str, body: &str) {
    let (status, answered) = create_stack(router, stack, body, &[]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateStack({stack}) must answer 200, got {status} {answered}"
    );
    let described = poll_to_terminal(router, case, stack).await;
    let settled = xml_text(&described, "StackStatus").unwrap_or_default();
    assert_eq!(
        settled, "CREATE_COMPLETE",
        "case {case:?}: expected {stack} to settle in CREATE_COMPLETE, got {settled:?} from \
         {described}"
    );
}

/// Put the whole configuration of the changed row's alarm with `threshold`, the way an operator
/// changing it outside the stack does, and hold Amazon CloudWatch to reporting that number back
/// — so the check below is about an alarm whose live value really is this one.
async fn put_threshold(case: &str, router: &MultiServiceRouter, alarm: &str, threshold: f64) {
    let request = json!({
        "AlarmName": alarm,
        "Namespace": NAMESPACE,
        "MetricName": METRIC_NAME,
        "ComparisonOperator": COMPARISON_OPERATOR,
        "Statistic": STATISTIC,
        "TreatMissingData": TREAT_MISSING_DATA,
        "Period": PERIOD,
        "EvaluationPeriods": EVALUATION_PERIODS,
        "Threshold": threshold,
    });
    let (status, answered) = cloudwatch(router, "PutMetricAlarm", &request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: PutMetricAlarm({alarm}, {threshold}) must answer 200, got {status} with \
         {answered}"
    );
    let reported = reported_threshold(case, router, alarm).await;
    assert_eq!(
        reported,
        Some(threshold),
        "case {case:?}: expected CloudWatch to report the threshold {threshold} for {alarm}, got \
         {reported:?}"
    );
}

/// The `Threshold` Amazon CloudWatch reports for `alarm` right now, as the number it denotes.
async fn reported_threshold(case: &str, router: &MultiServiceRouter, alarm: &str) -> Option<f64> {
    let (status, document) =
        cloudwatch(router, "DescribeAlarms", &json!({"AlarmNames": [alarm]})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeAlarms({alarm}) must answer 200, got {status} with {document}"
    );
    document
        .get("MetricAlarms")
        .and_then(Value::as_array)
        .and_then(|alarms| {
            alarms
                .iter()
                .find(|entry| entry.get("AlarmName").and_then(Value::as_str) == Some(alarm))
        })
        .and_then(|entry| entry.get("Threshold"))
        .and_then(Value::as_f64)
}

/// Hold one settled detection over the stack to a verdict in which every row but `changed` is
/// `IN_SYNC` with no differences, and answer the report it read.
///
/// Every row is asserted to be PRESENT in the report, so an `IN_SYNC` verdict is one the
/// comparison really reached rather than a resource nothing was checked for.
async fn assert_detection(
    case: &str,
    router: &MultiServiceRouter,
    stack: &str,
    rows: &[Row],
    changed: Option<&str>,
) -> Vec<(String, crate::ec2_network_stack_drift::ReportedDrift)> {
    let (detection, stack_drift, count) = settled_detection(case, router, stack).await;
    assert_eq!(
        detection,
        drift_detection_status::DETECTION_COMPLETE,
        "case {case:?}: expected the detection to complete, got {detection:?}"
    );
    let (wanted_status, wanted_count) = match changed {
        Some(_) => (DRIFT_STATUS_DRIFTED, "1"),
        None => (DRIFT_STATUS_IN_SYNC, "0"),
    };
    let report = drift_report(case, router, stack).await;
    let rendered: Vec<String> = report
        .iter()
        .map(|(id, record)| format!("{id}={} {:?}", record.status, record.differences))
        .collect();
    assert_eq!(
        stack_drift, wanted_status,
        "case {case:?}: expected the stack to report {wanted_status}, got {stack_drift:?}; its \
         report: {rendered:?}"
    );
    assert_eq!(
        count, wanted_count,
        "case {case:?}: expected {wanted_count} drifted resource(s), got {count:?}; its report: \
         {rendered:?}"
    );
    for row in rows {
        let record = record_of(case, &report, row.logical_id);
        if Some(row.logical_id) == changed {
            continue;
        }
        assert!(
            record.status == resource_drift_status::IN_SYNC && record.differences.is_empty(),
            "case {case:?} ({}): expected {} with no property differences, got {} with {:?}",
            row.case,
            resource_drift_status::IN_SYNC,
            record.status,
            record.differences
        );
    }
    report
}

/// RULE: a numeric property is compared by the number it denotes, so an alarm nothing touched
/// is `IN_SYNC` with no `PropertyDifferences` whatever spelling the template and the owning
/// service give its numbers; a threshold really moved outside the stack is `MODIFIED` with one
/// `NOT_EQUAL` difference at `/Threshold`; and putting that number back returns the alarm — and
/// the stack — to `IN_SYNC`.
#[tokio::test]
async fn an_untouched_alarm_is_in_sync_whatever_spelling_its_numbers_take() {
    let router = router();
    let stack = "alarm-numeric-drift";
    let rows = rows();
    deploy("the deployment", &router, stack, &template(&rows)).await;

    // Nothing has been touched: every alarm matches its declaration.
    let report = assert_detection("as deployed", &router, stack, &rows, None).await;
    for row in &rows {
        let published = physical_id(row.case, &router, stack, row.logical_id).await;
        assert_eq!(
            published, row.alarm,
            "case {:?}: expected the stack to publish {}, got {published:?}",
            row.case, row.alarm
        );
        let record = record_of(row.case, &report, row.logical_id);
        assert_eq!(
            record.physical_resource_id, row.alarm,
            "case {:?}: expected the record to name {}, got {:?}",
            row.case, row.alarm, record.physical_resource_id
        );
    }

    // One threshold really moved, in the service that owns the alarm.
    let changed_row = rows
        .iter()
        .find(|row| row.logical_id == CHANGED_ROW)
        .expect("the row the change is made to");
    let case = changed_row.case;
    put_threshold(case, &router, changed_row.alarm, CHANGED_THRESHOLD).await;
    let report = assert_detection(
        "a threshold changed outside the stack",
        &router,
        stack,
        &rows,
        Some(CHANGED_ROW),
    )
    .await;
    let record = record_of(case, &report, CHANGED_ROW);
    assert_eq!(
        record.status,
        resource_drift_status::MODIFIED,
        "case {case:?}: expected {} once the threshold moved, got {} with {:?}",
        resource_drift_status::MODIFIED,
        record.status,
        record.differences
    );
    let [(path, expected_value, actual_value, kind)] = record.differences.as_slice() else {
        panic!(
            "case {case:?}: expected exactly one property difference, got {:?}",
            record.differences
        )
    };
    assert_eq!(
        (path.as_str(), kind.as_str()),
        ("/Threshold", difference_type::NOT_EQUAL),
        "case {case:?}: expected a {} difference at /Threshold, got {path:?} {kind:?}",
        difference_type::NOT_EQUAL
    );
    // The two sides are the two NUMBERS, whichever spelling each is rendered in.
    assert_eq!(
        (
            expected_value.parse::<f64>().ok(),
            actual_value.parse::<f64>().ok()
        ),
        (Some(DECLARED_THRESHOLD), Some(CHANGED_THRESHOLD)),
        "case {case:?}: expected the difference to carry {DECLARED_THRESHOLD} against \
         {CHANGED_THRESHOLD}, got {expected_value:?} against {actual_value:?}"
    );

    // Put the number back: the comparison is carried out live, and the integer the template
    // declares is the double the service reports.
    put_threshold(case, &router, changed_row.alarm, DECLARED_THRESHOLD).await;
    assert_detection("the threshold put back", &router, stack, &rows, None).await;
}
