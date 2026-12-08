// SPDX-License-Identifier: CC0-1.0

//! The ORDER an alarm-history item's alarm snapshot states its members in, end to end over the
//! wire.
//!
//! ONE rule, asserted over a table: **the snapshot a `ConfigurationUpdate` item carries — the
//! `createdAlarm` of a creation and the `updatedAlarm` of an overwrite — states the members it
//! holds in the order a decision document of this service states them: the alarm's name, its
//! description and its ARN, the instant its configuration was updated at, the metric it watches
//! (namespace, metric name, statistic), the width of a period and the dimension set, the
//! threshold and the comparison read against it, the counts the verdict is made over, and last
//! the state the alarm stands in and the actions it carries.**
//!
//! Where it comes from. `AlarmHistoryItem$HistoryData` is "Data about the alarm, in JSON format."
//! (`smithy_query(query="shape",shape="AlarmHistoryItem")`) and the model fixes nothing inside it,
//! so the layout is recorded behaviour: the documents CloudWatch records carry these members in
//! this order. It is a requirement because a document is read as the TEXT it is — a consumer that
//! diffs two records, or a schema that round-trips one, sees the order the members were written in
//! — which is the same reason the decision record's own order is pinned
//! (`crate::alarm_document_member_naming`).
//!
//! The rows differ along what the rule generalises over: which statistic member the alarm
//! configured, whether it carries a description, a dimension set, a unit, actions and a
//! missing-data treatment at all (a member the alarm does not carry is absent from the document,
//! so the order is over the members PRESENT), and whether the item records a creation or an
//! overwrite.

use serde_json::{json, Value};

use crate::harness::{
    alarm_history_items, build_router, merged, metric_alarm_request, ok, AlarmKind,
};

/// The members an alarm-history snapshot states, in the order it writes them.
///
/// The configuration members first, the state and the action lists last; the OK action list is
/// spelled all in lower case, which is the spelling an alarm-history document uses for it
/// (`crate::alarm_document_member_naming` owns that naming rule).
const SNAPSHOT_MEMBER_ORDER: &[&str] = &[
    "alarmName",
    "alarmDescription",
    "alarmArn",
    "alarmConfigurationUpdatedTimestamp",
    "namespace",
    "metricName",
    "extendedStatistic",
    "period",
    "dimensions",
    "threshold",
    "comparisonOperator",
    "evaluationPeriods",
    "datapointsToAlarm",
    "unit",
    "treatMissingData",
    "stateValue",
    "stateUpdatedTimestamp",
    "actionsEnabled",
    "alarmActions",
    "insufficientDataActions",
    "okactions",
];

/// The namespace every row watches.
const NAMESPACE: &str = "Custom/SnapshotOrder";

/// An action ARN of this account, in the Region the harness serves.
const TOPIC_ARN: &str = "arn:aws:sns:us-east-1:000000000000:snapshot-order-alerts";

/// One row: what it changes on a well-formed request.
struct Row {
    /// What this row varies, named by every assertion it makes.
    case: &'static str,
    /// The members it changes on [`crate::harness::metric_alarm_request`].
    patch: Value,
}

/// The table.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the smallest alarm: a basic statistic and nothing optional",
            patch: json!({"Namespace": NAMESPACE}),
        },
        Row {
            case: "a percentile statistic, a dimension set and a unit",
            patch: json!({
                "Namespace": NAMESPACE,
                "Statistic": null,
                "ExtendedStatistic": "p90",
                "Dimensions": [{"Name": "Component", "Value": "pipeline"}],
                "Unit": "Milliseconds",
            }),
        },
        Row {
            case: "a described alarm with actions and a missing-data treatment",
            patch: json!({
                "Namespace": NAMESPACE,
                "AlarmDescription": "the latency of the pipeline",
                "TreatMissingData": "breaching",
                "DatapointsToAlarm": 1,
                "AlarmActions": [TOPIC_ARN],
                "OKActions": [TOPIC_ARN],
                "InsufficientDataActions": [TOPIC_ARN],
            }),
        },
    ]
}

/// RULE: every snapshot an alarm's configuration history records states its members in
/// [`SNAPSHOT_MEMBER_ORDER`], whichever members the alarm carries and whether the item records the
/// creation or the overwrite.
#[tokio::test]
async fn an_alarm_history_snapshot_states_its_members_in_the_recorded_order() {
    let router = build_router();

    for (index, row) in rows().iter().enumerate() {
        let case = row.case;
        let name = format!("snapshot-order-{index}");
        let created = merged(metric_alarm_request(&name), &row.patch);
        ok(&router, "PutMetricAlarm", &created).await;
        // The overwrite changes one member, so the alarm records a second item beside the
        // creation and both snapshots are read.
        ok(
            &router,
            "PutMetricAlarm",
            &merged(created, &json!({"Threshold": 42.5})),
        )
        .await;

        let items = alarm_history_items(&router, AlarmKind::Metric, &name, "ConfigurationUpdate")
            .await;
        assert_eq!(
            items.len(),
            2,
            "case {case:?}: a creation and an overwrite record two items, got {items:?}"
        );
        for (item, member) in [(&items[1], "createdAlarm"), (&items[0], "updatedAlarm")] {
            let stated = snapshot_members(case, item, member);
            assert_follows_the_order(case, member, &stated);
        }
    }
}

/// The members the snapshot `member` of one history item states, in the order the document writes
/// them.
///
/// `HistoryData` is "Data about the alarm, in JSON format."
/// (`AlarmHistoryItem$HistoryData`), so it is read as the document it is — and read with the
/// member order the document carries, which this crate's JSON codec preserves (its `serde_json`
/// is built with `preserve_order` for exactly these documents).
fn snapshot_members(case: &str, item: &Value, member: &str) -> Vec<String> {
    let raw = item
        .get("HistoryData")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: expected HistoryData, got {item}"));
    let document: Value = serde_json::from_str(raw)
        .unwrap_or_else(|_| panic!("case {case:?}: expected a JSON document, got {raw}"));
    document
        .get(member)
        .and_then(Value::as_object)
        .map(|snapshot| snapshot.keys().cloned().collect())
        .unwrap_or_else(|| panic!("case {case:?}: expected a {member} snapshot, got {raw}"))
}

/// Assert that `stated` is the members [`SNAPSHOT_MEMBER_ORDER`] names, in that order: every
/// member the snapshot carries is one the recorded order names, and none of them is written out of
/// place.
fn assert_follows_the_order(case: &str, member: &str, stated: &[String]) {
    let mut placed: Vec<usize> = Vec::with_capacity(stated.len());
    for name in stated {
        let at = SNAPSHOT_MEMBER_ORDER
            .iter()
            .position(|known| *known == name.as_str())
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: {member} states {name:?}, which the recorded order does not \
                     name, got {stated:?}"
                )
            });
        placed.push(at);
    }
    for pair in placed.windows(2) {
        assert!(
            pair[0] < pair[1],
            "case {case:?}: {member} states its members out of the recorded order \
             ({:?} before {:?}), got {stated:?}",
            SNAPSHOT_MEMBER_ORDER[pair[0]],
            SNAPSHOT_MEMBER_ORDER[pair[1]]
        );
    }
}
