// SPDX-License-Identifier: CC0-1.0

//! What a `PutMetricAlarm` the service REFUSES does to the alarm it names, end to end over the
//! wire.
//!
//! ONE rule, asserted over a table: **a write CloudWatch refuses stores nothing — the request has
//! to identify the series the alarm grades (a `MetricName` and a `Namespace` that name something,
//! unless a `Metrics` array or an `EvaluationCriteria` states what is graded instead), state the
//! `ComparisonOperator` every verdict is reached by, and name each action by an ARN; a request
//! that does none of those is answered 400 `ValidationException` and the alarm it would have
//! replaced keeps its configuration, its state AND its configuration history, so the next write
//! that really changes a member records exactly one item whose delta names that member with the
//! value it had before.**
//!
//! Where it comes from. "The arithmetic operation to use when comparing the specified statistic
//! and threshold" (`MetricAlarm$ComparisonOperator`) is the whole of how a metric alarm reaches a
//! verdict; "For each PutMetricAlarm operation, you must specify either MetricName, a Metrics
//! array, or an EvaluationCriteria" (`PutMetricAlarmInput$Metrics`) and "a metric is uniquely
//! defined by a name, a namespace, and zero or more dimensions"
//! (`smithy_query(query="doc",shape="Dimension")`) are what says which series is graded; "Each
//! action is specified as an Amazon Resource Name (ARN)"
//! (`smithy_query(query="doc",shape="PutMetricAlarmInput",member="AlarmActions")`) is what names
//! an action. The model leaves all four members optional, so the requirement is the service's and
//! the refusal is the service's too — and because "the update completely overwrites the previous
//! configuration of the alarm" (`PutMetricAlarm`), a write of this kind that was STORED instead of
//! refused would leave the alarm watching a series it was never configured for and would record a
//! configuration change that never happened.
//!
//! The rows differ along what the rule generalises over: which member is at fault, the FORM of the
//! fault (a member left out, one carrying no characters, one carrying only spaces, a value in the
//! wrong form), and which of the three action lists carries it — beside the accepted rows that
//! pin the other side of each rule: every operator of the modelled catalog, an alarm whose series
//! comes from a `Metrics` array instead of from the metric members, and an action named by an ARN.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    alarm_history_items, build_router, call, error_code, error_message, merged,
    metric_alarm_request, ok, AlarmKind,
};

/// The `ComparisonOperator` values a static-threshold alarm may carry, in the order the model
/// declares them (`smithy_query(query="shape",shape="ComparisonOperator")`): the four that compare
/// against a threshold VALUE, which the enum lists ahead of the three band operators.
const STATIC_OPERATORS: [&str; 4] = [
    "GreaterThanOrEqualToThreshold",
    "GreaterThanThreshold",
    "LessThanThreshold",
    "LessThanOrEqualToThreshold",
];

/// The namespace the accepted rows watch.
const NAMESPACE: &str = "Custom/Refused";

/// An action named by an ARN of this account, in the Region the harness serves: the accepted side
/// of the action rule.
const TOPIC_ARN: &str = "arn:aws:sns:us-east-1:000000000000:refused-probe-alerts";

/// The refusal CloudWatch answers a write that states no comparison with: the member and the
/// operators it may carry.
fn no_comparison_message() -> String {
    format!("ComparisonOperator must be one of {}", STATIC_OPERATORS.join(", "))
}

/// The refusal it answers a member that has to name something and names nothing with.
fn blank_message(member: &str) -> String {
    format!("{member} must not be blank")
}

/// The refusal it answers an action value that is no ARN with.
fn invalid_arn_message(value: &str) -> String {
    format!("Invalid arn syntax: {value}")
}

/// One refused row: what it changes on a well-formed request, and what the refusal carries.
///
/// A row whose message is `None` is one answered by the constraint in front of the service rather
/// than by the service's own rule, so what it pins is the refusal itself: the write is answered
/// 400 and stores nothing, which is the half of the rule every row shares.
struct Refused {
    /// What this row varies, named by every assertion it makes.
    case: &'static str,
    /// The members it changes on [`crate::harness::metric_alarm_request`]; a `null` removes one.
    patch: Value,
    /// The message the refusal must carry.
    message: Option<String>,
}

/// The refused table.
fn refused_rows() -> Vec<Refused> {
    vec![
        Refused {
            case: "no comparison operator at all",
            patch: json!({"ComparisonOperator": null}),
            message: Some(no_comparison_message()),
        },
        Refused {
            case: "the metric name left out",
            patch: json!({"MetricName": null}),
            message: Some(blank_message("MetricName")),
        },
        Refused {
            case: "a metric name of spaces",
            patch: json!({"MetricName": "   "}),
            message: Some(blank_message("MetricName")),
        },
        Refused {
            // A `MetricName` of no characters never reaches the service's own rule: the layer in
            // front of it answers a member supplied with nothing at all, so what this row pins is
            // that the write is refused and stores nothing.
            case: "a metric name with no characters",
            patch: json!({"MetricName": ""}),
            message: None,
        },
        Refused {
            case: "the namespace left out",
            patch: json!({"Namespace": null}),
            message: Some(blank_message("Namespace")),
        },
        Refused {
            case: "a namespace of spaces",
            patch: json!({"Namespace": "  "}),
            message: Some(blank_message("Namespace")),
        },
        Refused {
            case: "an alarm action named by a bare topic name",
            patch: json!({"AlarmActions": ["refused-probe-alerts"]}),
            message: Some(invalid_arn_message("refused-probe-alerts")),
        },
        Refused {
            case: "an OK action named by a queue URL",
            patch: json!({
                "OKActions": ["https://sqs.us-east-1.amazonaws.com/000000000000/refused-probe"],
            }),
            message: Some(invalid_arn_message(
                "https://sqs.us-east-1.amazonaws.com/000000000000/refused-probe",
            )),
        },
        Refused {
            case: "an insufficient-data action short of the fields an ARN carries",
            patch: json!({"InsufficientDataActions": ["arn:aws:sns:us-east-1"]}),
            message: Some(invalid_arn_message("arn:aws:sns:us-east-1")),
        },
    ]
}

/// A `Metrics` array stating the series an alarm grades, for the accepted row that names no
/// metric members of its own.
fn metrics_array() -> Value {
    json!([{
        "Id": "watched",
        "MetricStat": {
            "Metric": {"Namespace": NAMESPACE, "MetricName": "Latency"},
            "Period": 60,
            "Stat": "Average",
        },
        "ReturnData": true,
    }])
}

/// The accepted table: the other side of each rule.
fn accepted_rows() -> Vec<(String, Value)> {
    let mut rows: Vec<(String, Value)> = STATIC_OPERATORS
        .iter()
        .map(|operator| {
            (
                format!("the comparison {operator}"),
                json!({"ComparisonOperator": operator, "Namespace": NAMESPACE}),
            )
        })
        .collect();
    rows.push((
        "a series stated by a Metrics array instead of by the metric members".to_string(),
        json!({
            "Metrics": metrics_array(),
            "MetricName": null,
            "Namespace": null,
            "Statistic": null,
            "Period": null,
        }),
    ));
    rows.push((
        "an action named by an ARN".to_string(),
        json!({"Namespace": NAMESPACE, "AlarmActions": [TOPIC_ARN], "OKActions": [TOPIC_ARN]}),
    ));
    rows
}

/// RULE, first half: each refused row is answered 400 `ValidationException` and stores no alarm,
/// while each accepted row is stored and read back.
#[tokio::test]
async fn a_write_the_service_refuses_stores_no_alarm() {
    let router = build_router();

    for (index, row) in refused_rows().iter().enumerate() {
        let case = row.case;
        let name = format!("refused-{index}");
        let request = merged(metric_alarm_request(&name), &row.patch);
        let (status, body) = call(&router, "PutMetricAlarm", &request).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the write to be refused, got {status} with {body}"
        );
        if let Some(message) = row.message.as_deref() {
            assert_eq!(
                error_code(&body),
                "ValidationException",
                "case {case:?}: expected the service's own refusal class, got {body}"
            );
            assert_eq!(
                error_message(&body),
                message,
                "case {case:?}: expected the refusal {message:?}, got {body}"
            );
        }
        // Nothing was stored: a refused write leaves no alarm of that name behind.
        let reported = alarm_names(&router, &name).await;
        assert!(
            reported.is_empty(),
            "case {case:?}: a refused write stores no alarm, got {reported:?}"
        );
    }

    for (index, (case, patch)) in accepted_rows().iter().enumerate() {
        let name = format!("accepted-{index}");
        let request = merged(metric_alarm_request(&name), patch);
        let (status, body) = call(&router, "PutMetricAlarm", &request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the write to be stored, got {status} with {body}"
        );
        let reported = alarm_names(&router, &name).await;
        assert_eq!(
            reported,
            vec![name.clone()],
            "case {case:?}: expected the alarm to be read back, got {reported:?}"
        );
    }
}

/// RULE, second half: a refused re-put changes NOTHING about the alarm it names — not its
/// configuration, not its state and not its configuration history — so the next write that really
/// changes a member records exactly one item, whose delta names that member and the instant the
/// configuration was updated at.
#[tokio::test]
async fn a_refused_re_put_leaves_the_alarm_and_its_history_as_they_were() {
    let router = build_router();
    let name = "kept-by-the-refusals";
    let created = merged(
        metric_alarm_request(name),
        &json!({"Namespace": NAMESPACE, "AlarmDescription": "the configuration to keep"}),
    );
    ok(&router, "PutMetricAlarm", &created).await;
    let before = described(&router, name).await;

    for row in refused_rows() {
        let case = row.case;
        let (status, body) = call(
            &router,
            "PutMetricAlarm",
            &merged(created.clone(), &row.patch),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the re-put to be refused, got {status} with {body}"
        );
        let after = described(&router, name).await;
        assert_eq!(
            after, before,
            "case {case:?}: a refused re-put leaves the alarm as it was, got {after}"
        );
        let items = alarm_history_items(&router, AlarmKind::Metric, name, "ConfigurationUpdate")
            .await;
        assert_eq!(
            items.len(),
            1,
            "case {case:?}: a refused re-put records no configuration item, got {items:?}"
        );
    }

    // The write that really changes the alarm records the one item, and its delta names the
    // member it changed with the value the alarm had — the comparison the refused re-puts never
    // replaced.
    ok(
        &router,
        "PutMetricAlarm",
        &merged(created, &json!({"ComparisonOperator": "LessThanThreshold"})),
    )
    .await;
    let items = alarm_history_items(&router, AlarmKind::Metric, name, "ConfigurationUpdate").await;
    assert_eq!(
        items.len(),
        2,
        "one real change records one item beside the creation, got {items:?}"
    );
    let document = history_document(&items[0]);
    let delta = document
        .get("originalUpdatedFields")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_else(|| panic!("expected the update's delta, got {document}"));
    let mut named: Vec<&str> = delta.keys().map(String::as_str).collect();
    named.sort_unstable();
    assert_eq!(
        named,
        vec!["alarmConfigurationUpdatedTimestamp", "comparisonOperator"],
        "expected the delta to name the member the write changed, got {document}"
    );
    assert_eq!(
        delta.get("comparisonOperator").and_then(Value::as_str),
        Some("GreaterThanThreshold"),
        "expected the comparison the alarm had before the write, got {document}"
    );
}

/// The names `DescribeAlarms` reports for `name`.
async fn alarm_names(router: &MultiServiceRouter, name: &str) -> Vec<String> {
    let body = ok(router, "DescribeAlarms", &json!({"AlarmNames": [name]})).await;
    body.get("MetricAlarms")
        .and_then(Value::as_array)
        .map(|alarms| {
            alarms
                .iter()
                .filter_map(|alarm| alarm.get("AlarmName").and_then(Value::as_str))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// The alarm `name` as `DescribeAlarms` reports it, without the members an evaluation moves on:
/// what a refused write must leave untouched is the CONFIGURATION, and the state members carry
/// the instant the alarm was last evaluated at.
async fn described(router: &MultiServiceRouter, name: &str) -> Value {
    let body = ok(router, "DescribeAlarms", &json!({"AlarmNames": [name]})).await;
    let mut alarm = body
        .pointer("/MetricAlarms/0")
        .cloned()
        .unwrap_or_else(|| panic!("expected {name} to be reported, got {body}"));
    if let Some(members) = alarm.as_object_mut() {
        for moved_on in ["StateUpdatedTimestamp", "StateTransitionedTimestamp"] {
            members.remove(moved_on);
        }
    }
    alarm
}

/// The `HistoryData` of one history item, parsed: it is "Data about the alarm, in JSON format."
/// (`AlarmHistoryItem$HistoryData`), so a consumer reads it as a document.
fn history_document(item: &Value) -> Value {
    let raw = item
        .get("HistoryData")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("expected HistoryData, got {item}"));
    serde_json::from_str(raw)
        .unwrap_or_else(|_| panic!("expected HistoryData to be a JSON document, got {raw}"))
}
