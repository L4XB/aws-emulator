// SPDX-License-Identifier: CC0-1.0

//! The dimensions `ListEfficiencyMetrics` groups its series by, driven
//! end-to-end over the wire (`awsJson1_0`) through the same multi-service
//! router the emulator boots.
//!
//! The rule under test: a `groupBy` is resolved against the dimensions the
//! ASKING operation's own model documentation states as valid, so a value
//! naming a dimension of a recommendation that this operation's member does not
//! state is refused (HTTP 400 `ValidationException` attributed to `groupBy`,
//! stating the value) rather than served a series grouped along it — while the
//! same value is still served by the aggregated read whose own `groupBy`
//! documents no such set.
//!
//! The table spans the class on both sides: every dimension of a recommendation
//! this service can group an aggregate by, each one judged against both grouped
//! reads, plus the per-resource identifiers, the continuous members and a value
//! naming no dimension at all. The accepted values are checked against another
//! view of the SAME store — the rows `ListRecommendations` reports, grouped by
//! the test — so no group label is a value written into this file.

use serde_json::{json, Value};

use crate::cost_optimization_hub::{assert_stated_rule_refusal, call, enrolled_router, fields, ok};
use crate::efficiency_metrics::{deduped, groups, label, last_month_request};

/// One dimension of a recommendation, named as a `groupBy` names it, with the
/// `Recommendation` member it names and whether THIS operation's `groupBy`
/// states it as valid.
#[derive(Debug, Clone, Copy)]
struct Grouping {
    /// The value a request sets `groupBy` to.
    named: &'static str,
    /// The `Recommendation` member it names, for grouping the oracle rows by.
    member: &'static str,
    /// Whether `ListEfficiencyMetrics` states this dimension as valid.
    served_by_metrics: bool,
}

/// Every dimension this service can group an aggregate by, with the two sets
/// that judge it apart.
///
/// The dimensions are the categorical `Recommendation` members the summaries
/// group by (`state::GROUP_DIMENSIONS`), named as the model names the member
/// (`smithy_query(query="shape", shape="Recommendation")`) plus `ResourceType`,
/// the name `smithy_query(query="shape", shape="Filter")` gives the type the
/// resource has today. `served_by_metrics` is true for exactly the two values
/// this operation's own member states: "The dimension by which to group the cost
/// efficiency metrics. Valid values include account ID, Amazon Web Services
/// Region." (`smithy_query(query="doc", shape="ListEfficiencyMetricsRequest",
/// member="groupBy")`).
const GROUPINGS: &[Grouping] = &[
    Grouping {
        named: "AccountId",
        member: "accountId",
        served_by_metrics: true,
    },
    Grouping {
        named: "Region",
        member: "region",
        served_by_metrics: true,
    },
    Grouping {
        named: "ResourceType",
        member: "currentResourceType",
        served_by_metrics: false,
    },
    Grouping {
        named: "CurrentResourceType",
        member: "currentResourceType",
        served_by_metrics: false,
    },
    Grouping {
        named: "RecommendedResourceType",
        member: "recommendedResourceType",
        served_by_metrics: false,
    },
    Grouping {
        named: "ActionType",
        member: "actionType",
        served_by_metrics: false,
    },
    Grouping {
        named: "ImplementationEffort",
        member: "implementationEffort",
        served_by_metrics: false,
    },
    Grouping {
        named: "Source",
        member: "source",
        served_by_metrics: false,
    },
    Grouping {
        named: "CurrencyCode",
        member: "currencyCode",
        served_by_metrics: false,
    },
    Grouping {
        named: "RestartNeeded",
        member: "restartNeeded",
        served_by_metrics: false,
    },
    Grouping {
        named: "RollbackPossible",
        member: "rollbackPossible",
        served_by_metrics: false,
    },
];

/// Values no grouped read of this service admits: the per-resource identifiers
/// (`recommendationId`, `resourceId`, `resourceArn`), the members carrying a
/// quantity rather than a category (the money figures, the lookback period and
/// the refresh timestamp), the two per-resource configuration summaries, and a
/// value naming no member at all. The names are the model's own
/// (`smithy_query(query="shape", shape="Recommendation")`).
const NEITHER_READ: &[&str] = &[
    "RecommendationId",
    "ResourceId",
    "ResourceArn",
    "CurrentResourceSummary",
    "RecommendedResourceSummary",
    "EstimatedMonthlyCost",
    "EstimatedMonthlySavings",
    "EstimatedSavingsPercentage",
    "RecommendationLookbackPeriodInDays",
    "LastRefreshTimestamp",
    "NotADimension",
];

/// The label a recommendation falls under for one member: its value as text,
/// whatever type the member carries, which is how a group reports it.
fn member_label(row: &Value, member: &str) -> String {
    match &row[member] {
        Value::String(text) => text.clone(),
        Value::Bool(flag) => flag.to_string(),
        other => panic!("case member {member:?}: no label for {other}"),
    }
}

/// The distinct values of one member across the rows, sorted — the groups an
/// answer grouped by that member must report.
fn distinct(rows: &[Value], member: &str) -> Vec<String> {
    let mut labels: Vec<String> = rows.iter().map(|row| member_label(row, member)).collect();
    labels.sort();
    labels.dedup();
    labels
}

/// A monthly request for the whole month before this one, grouped by `group_by`.
fn grouped(group_by: &str) -> Value {
    let mut body = last_month_request();
    body["groupBy"] = json!(group_by);
    body
}

/// The one refusal clause an answer carries, as `(fieldName, message)`.
fn only_field(payload: &Value, case: &str) -> (String, String) {
    let entries = fields(payload);
    assert_eq!(
        entries.len(),
        1,
        "case {case:?}: expected exactly one fields entry, got {payload}"
    );
    entries
        .into_iter()
        .next()
        .expect("the entry just counted is there")
}

/// Assert the metrics read refuses `group_by`: HTTP 400 `ValidationException`
/// attributed to `groupBy`, stating the rejected value, and carrying no series.
async fn assert_refused(router: &smithy_server_runtime::MultiServiceRouter, group_by: &str) {
    let case = format!("ListEfficiencyMetrics groupBy {group_by:?}");
    let (status, payload) = call(router, "ListEfficiencyMetrics", &grouped(group_by)).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400, got {status} with {payload}"
    );
    assert_stated_rule_refusal(&payload, &case, "groupBy");
    let message = payload["message"].as_str().unwrap_or_default();
    assert!(
        message.contains(group_by),
        "case {case:?}: expected the refusal to state the rejected value, got {message:?}"
    );
    let (_, clause) = only_field(&payload, &case);
    assert!(
        clause.contains(group_by),
        "case {case:?}: expected the entry to state the rejected value, got {clause:?}"
    );
    assert!(
        payload["efficiencyMetricsByGroup"].is_null(),
        "case {case:?}: expected a refusal rather than a series, got {payload}"
    );
}

/// Rule: `ListEfficiencyMetrics` groups by the dimensions its own member states
/// and refuses every other dimension of a recommendation, while the summaries —
/// whose `groupBy` states no set — still group by all of them.
///
/// Spanned over every dimension this service can group an aggregate by, each
/// checked against both grouped reads, so the table carries the narrowing and
/// its complement in one row.
#[tokio::test]
async fn the_metrics_group_by_the_dimensions_their_own_member_states() {
    let router = enrolled_router().await;
    let rows = deduped(&router).await;
    assert!(
        !rows.is_empty(),
        "case setup: expected the catalog to hold rows to group"
    );

    for grouping in GROUPINGS {
        let case = format!("groupBy {:?}", grouping.named);
        if grouping.served_by_metrics {
            let answered = groups(&ok(&router, "ListEfficiencyMetrics", &grouped(grouping.named)).await);
            let mut reported: Vec<String> = answered
                .iter()
                .map(|group| {
                    label(group).unwrap_or_else(|| {
                        panic!("case {case:?}: expected a grouped answer to report its dimension value, got {group}")
                    })
                })
                .collect();
            reported.sort();
            let wanted = distinct(&rows, grouping.member);
            assert_eq!(
                reported, wanted,
                "case {case:?}: expected one group per value of {:?} ({wanted:?}), got {reported:?}",
                grouping.member
            );
        } else {
            assert_refused(&router, grouping.named).await;
        }

        // The complement: the other aggregated read of the same store groups by
        // every one of these dimensions, so what refuses the value above is this
        // operation's own documented set and not the service's reading of the
        // name.
        let summarised = ok(
            &router,
            "ListRecommendationSummaries",
            &json!({"groupBy": grouping.named}),
        )
        .await;
        let mut summary_groups: Vec<String> = summarised["items"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: expected a list of groups in {summarised}"))
            .iter()
            .map(|item| item["group"].as_str().unwrap_or_default().to_string())
            .collect();
        summary_groups.sort();
        assert_eq!(
            summary_groups,
            distinct(&rows, grouping.member),
            "case {case:?}: expected the summaries to keep grouping by {:?}, got {summarised}",
            grouping.member
        );
    }
}

/// The same rule read from the other side: a dimension NEITHER grouped read
/// admits is refused by both, so the narrowing of the metrics' set did not widen
/// anything.
#[tokio::test]
async fn a_dimension_no_grouped_read_admits_is_refused_by_both() {
    let router = enrolled_router().await;

    for named in NEITHER_READ {
        assert_refused(&router, named).await;

        let case = format!("ListRecommendationSummaries groupBy {named:?}");
        let (status, payload) = call(
            &router,
            "ListRecommendationSummaries",
            &json!({"groupBy": named}),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {payload}"
        );
        assert_stated_rule_refusal(&payload, &case, "groupBy");
    }
}

/// A value is judged on the dimension it NAMES: the accepted values are read
/// case-insensitively and with the surrounding whitespace a JSON string may
/// carry, as every other dimension of this service is, and a value outside the
/// set stays refused however it is spelled.
#[tokio::test]
async fn the_accepted_set_is_read_from_what_the_value_names() {
    let router = enrolled_router().await;
    let rows = deduped(&router).await;

    // Every spelling of one of the two accepted dimensions names that dimension.
    for (spelling, member) in [
        ("accountid", "accountId"),
        ("ACCOUNTID", "accountId"),
        ("  AccountId  ", "accountId"),
        ("region", "region"),
        ("REGION", "region"),
        ("\tRegion\n", "region"),
    ] {
        let case = format!("groupBy {spelling:?}");
        let answered = groups(&ok(&router, "ListEfficiencyMetrics", &grouped(spelling)).await);
        let mut reported: Vec<String> = answered.iter().filter_map(label).collect();
        reported.sort();
        assert_eq!(
            reported,
            distinct(&rows, member),
            "case {case:?}: expected the groups of {member:?}, got {reported:?}"
        );
    }

    // And every spelling of one outside the set still names a dimension this
    // read does not group by.
    for spelling in [
        "actiontype",
        "ACTIONTYPE",
        "  ActionType  ",
        "resourcetype",
        "\tRollbackPossible\n",
    ] {
        assert_refused(&router, spelling).await;
    }
}

/// A request that names NO dimension is unaffected by the set: it asks for
/// "metrics aggregated across all resources in the specified time period", so it
/// is served one group covering every resource and reporting no dimension value.
#[tokio::test]
async fn a_request_naming_no_dimension_is_still_aggregated_across_all_resources() {
    let router = enrolled_router().await;

    let answered = groups(&ok(&router, "ListEfficiencyMetrics", &last_month_request()).await);
    assert_eq!(
        answered.len(),
        1,
        "case no groupBy: expected one group covering every resource, got {answered:?}"
    );
    assert_eq!(
        label(&answered[0]),
        None,
        "case no groupBy: expected no dimension value, got {:?}",
        answered[0]
    );
}
