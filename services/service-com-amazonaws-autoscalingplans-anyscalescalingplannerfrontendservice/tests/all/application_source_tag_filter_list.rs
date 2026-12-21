// SPDX-License-Identifier: CC0-1.0

//! The tag-filter list of an application source a plan reports is always THERE.
//!
//! `ApplicationSource$TagFilters` targets a list — "A set of tags (up to 50)"
//! (`smithy_query(query="shape",shape="ApplicationSource,TagFilters")`: `TagFilters` is a
//! `list` of `TagFilter`, beside the string member `CloudFormationStackARN`) — and the set
//! of tags a source names none of is the EMPTY set rather than no member at all, so every
//! read of a plan answers that member: the filters the source names, or an empty list when
//! it names none. The string member beside it is reported only when it was written: there
//! is no empty string standing for a stack nothing named.
//!
//! The rule is asserted over a TABLE whose rows differ along what the source names (a stack
//! ARN, one tag filter, several), along the SPELLING of a source that names no tags (the
//! member left out, or written as an empty list), and along how many values each filter
//! carries — and over every read path a plan's source reaches a caller through: the
//! name-selected read, the source-selected read, the unfiltered read, the read taken while
//! the plan is still being created, and the read after an update has been applied.
//!
//! The harness (router, dispatch, the describe helpers) is reused from
//! [`crate::scaling_plan_lifecycle`]; nothing here builds a second one.

use serde_json::{json, Value};

use crate::scaling_plan_lifecycle::{simple_instructions, stack_source, Emulator};

/// The plan every row creates.
const PLAN: &str = "tag-filter-list";

/// One row: an application source a request writes, and the tag-filter list a plan over it
/// must report.
struct Row {
    label: &'static str,
    /// The `ApplicationSource` the request carries.
    source: Value,
    /// The `TagFilters` member every read of the plan must answer.
    reported_filters: Value,
}

/// The rows the rule is asserted over.
fn rows() -> Vec<Row> {
    vec![
        Row {
            label: "a stack ARN alone: the member is left out of the request",
            source: stack_source(1),
            reported_filters: json!([]),
        },
        Row {
            label: "a stack ARN beside an empty tag-filter list",
            source: json!({
                "CloudFormationStackARN":
                    "arn:aws:cloudformation:us-east-1:000000000000:stack/s2/abc",
                "TagFilters": [],
            }),
            reported_filters: json!([]),
        },
        Row {
            label: "one tag filter with one value",
            source: json!({ "TagFilters": [{ "Key": "env", "Values": ["prod"] }] }),
            reported_filters: json!([{ "Key": "env", "Values": ["prod"] }]),
        },
        Row {
            label: "one tag filter with no values",
            source: json!({ "TagFilters": [{ "Key": "env" }] }),
            reported_filters: json!([{ "Key": "env" }]),
        },
        Row {
            label: "several tag filters, one of them with several values",
            source: json!({ "TagFilters": [
                { "Key": "env", "Values": ["prod", "staging"] },
                { "Key": "tier", "Values": ["web"] },
            ]}),
            reported_filters: json!([
                { "Key": "env", "Values": ["prod", "staging"] },
                { "Key": "tier", "Values": ["web"] },
            ]),
        },
    ]
}

/// Create [`PLAN`] over `source`, without settling it.
async fn create_plan(emulator: &Emulator, source: &Value) {
    emulator
        .ok(
            "CreateScalingPlan",
            json!({
                "ScalingPlanName": PLAN,
                "ApplicationSource": source,
                "ScalingInstructions": simple_instructions(),
            }),
        )
        .await;
}

/// The one plan `DescribeScalingPlans` answers for `request`.
async fn described(emulator: &Emulator, request: Value) -> Value {
    let described = emulator.ok("DescribeScalingPlans", request).await;
    described["ScalingPlans"][0].clone()
}

/// Assert the application source `plan` reports names `stack_arn` (when it names a stack at
/// all) and carries `filters` as its tag-filter list.
fn assert_reported_source(case: &str, plan: &Value, stack_arn: Option<&Value>, filters: &Value) {
    let source = &plan["ApplicationSource"];
    assert_eq!(
        source.get("TagFilters"),
        Some(filters),
        "case {case}: the reported application source must carry its tag-filter list, \
         expected {filters:?}, got {source:?}"
    );
    assert_eq!(
        source.get("CloudFormationStackARN"),
        stack_arn,
        "case {case}: the reported application source must name the stack the request \
         named and no other, expected {stack_arn:?}, got {source:?}"
    );
}

#[tokio::test]
async fn every_read_of_a_plan_reports_the_tag_filter_list_of_its_application_source() {
    for row in rows() {
        let label = row.label;
        let emulator = Emulator::new();
        create_plan(&emulator, &row.source).await;
        let stack_arn = row.source.get("CloudFormationStackARN");

        // The read taken while the plan is still being created answers the member too: the
        // source is the plan's from the instant it is accepted.
        assert_reported_source(
            &format!("{label}/while being created"),
            &described(&emulator, json!({ "ScalingPlanNames": [PLAN] })).await,
            stack_arn,
            &row.reported_filters,
        );

        emulator.make_all_due();

        // Every selector the operation serves reaches the same projection.
        for (path, request) in [
            ("by name", json!({ "ScalingPlanNames": [PLAN] })),
            (
                "by application source",
                json!({ "ApplicationSources": [row.source.clone()] }),
            ),
            ("unfiltered", json!({})),
        ] {
            assert_reported_source(
                &format!("{label}/{path}"),
                &described(&emulator, request).await,
                stack_arn,
                &row.reported_filters,
            );
        }
    }
}

#[tokio::test]
async fn an_applied_update_reports_the_tag_filter_list_of_the_source_it_put_in_force() {
    // Every row's source is reached by an UPDATE as well as by a create: the member the
    // plan reports is the one of the source in force, however that source got there.
    for row in rows() {
        let label = row.label;
        let emulator = Emulator::new();
        // A source the row's own does not name, so each update really moves the source.
        create_plan(&emulator, &stack_source(42)).await;
        emulator.make_all_due();

        emulator
            .ok(
                "UpdateScalingPlan",
                json!({
                    "ScalingPlanName": PLAN,
                    "ScalingPlanVersion": 1,
                    "ApplicationSource": row.source,
                }),
            )
            .await;
        emulator.make_all_due();

        assert_reported_source(
            &format!("{label}/after an update"),
            &described(&emulator, json!({ "ScalingPlanNames": [PLAN] })).await,
            row.source.get("CloudFormationStackARN"),
            &row.reported_filters,
        );
    }
}

#[tokio::test]
async fn a_source_read_back_is_the_source_a_caller_can_resubmit() {
    // What the round trip is FOR: the application source a read answers selects the same
    // plan when it is sent back as a selector, and re-claims the same plan when it is sent
    // back as a write — so a client that compares or resubmits what it read is answered the
    // same plan rather than a refusal.
    for row in rows() {
        let label = row.label;
        let emulator = Emulator::new();
        create_plan(&emulator, &row.source).await;
        emulator.make_all_due();

        let read_back = described(&emulator, json!({ "ScalingPlanNames": [PLAN] })).await
            ["ApplicationSource"]
            .clone();

        let selected = described(
            &emulator,
            json!({ "ApplicationSources": [read_back.clone()] }),
        )
        .await;
        assert_eq!(
            selected.get("ScalingPlanName"),
            Some(&json!(PLAN)),
            "case {label}: the source as the service reports it must select the plan it \
             was read from, got {selected:?}"
        );

        emulator
            .ok(
                "UpdateScalingPlan",
                json!({
                    "ScalingPlanName": PLAN,
                    "ScalingPlanVersion": 1,
                    "ApplicationSource": read_back.clone(),
                }),
            )
            .await;
        emulator.make_all_due();
        let after = described(&emulator, json!({ "ScalingPlanNames": [PLAN] })).await;
        assert_eq!(
            after.get("ApplicationSource"),
            Some(&read_back),
            "case {label}: resubmitting the source as reported must leave it in force, \
             got {after:?}"
        );
    }
}
