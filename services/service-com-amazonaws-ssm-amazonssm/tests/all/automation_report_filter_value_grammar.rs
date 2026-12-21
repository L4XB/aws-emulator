// SPDX-License-Identifier: CC0-1.0

//! What the two Automation reports do with the VALUES a filter carries: which of them they
//! hold to the member the key narrows by, which they simply match, and how many of them one
//! key may carry.
//!
//! RULE under test: **a filter value that names a STATUS is matched against the records
//! rather than validated against the status vocabulary — so a value naming no status is
//! served and selects nothing — while a value the key reads as an INSTANT is held to being
//! one, refused `InvalidFilterValue` naming the member it narrows by and the format such a
//! value is written in, and carries exactly ONE bound, a filter carrying a second value for
//! it being refused instead of served under one of them.**
//!
//! Why it matters: a caller that filters by a status string it composed (or by one a newer
//! API version added) gets an empty page from the real service and a hard failure here, so
//! listing code that is correct against AWS crashes; and a caller that sends two bounds for
//! one instant reads results computed from a filter the real service would not honour.
//!
//! The rows differ along what the rule generalises over: the report the filter is sent to,
//! the key (a status key, each instant key of each report), whether the value is readable as
//! what the key narrows by, and how many values the filter carries. Every case goes through
//! the front door a client uses — `POST /` with `X-Amz-Target: AmazonSSM.<Operation>` — and
//! the executions the filters select are ones this suite started through that same door.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::automation_step_actions::{at_rest, pick_up, runbook, started, text};
use crate::parameter_store::{call, error_code, error_message, router_with_engine};

/// The runbook every case here starts: one `aws:sleep` step, so the execution reaches a
/// terminal status with one step execution to report.
fn one_step_runbook() -> Value {
    json!({
        "schemaVersion": "0.3",
        "description": "one wait",
        "mainSteps": [{
            "name": "hold",
            "action": "aws:sleep",
            "inputs": {"Duration": "PT0S"},
        }],
    })
}

/// The ids `DescribeAutomationExecutions` reports for `filters`.
async fn listed(router: &MultiServiceRouter, filters: &Value) -> (u16, Value) {
    call(
        router,
        "DescribeAutomationExecutions",
        &json!({"Filters": filters}),
    )
    .await
}

/// What `DescribeAutomationStepExecutions` reports for `filters`, for one execution.
async fn stepped(
    router: &MultiServiceRouter,
    execution_id: &str,
    filters: &Value,
) -> (u16, Value) {
    call(
        router,
        "DescribeAutomationStepExecutions",
        &json!({"AutomationExecutionId": execution_id, "Filters": filters}),
    )
    .await
}

/// An execution of the runbook above, brought to rest, and the router it ran in.
async fn a_settled_execution() -> (MultiServiceRouter, String) {
    let (router, engine) = router_with_engine();
    runbook(&router, "Filter-Grammar", &one_step_runbook()).await;
    let id = started(
        &router,
        "the execution the filters select",
        &json!({"DocumentName": "Filter-Grammar"}),
    )
    .await;
    pick_up(&engine);
    let execution = at_rest(&router, "the execution the filters select", &id).await;
    assert_eq!(
        text(&execution, "AutomationExecutionStatus"),
        "Success",
        "setup: the one-step runbook must reach Success, got {execution}"
    );
    (router, id)
}

/// RULE: a status filter value is MATCHED, so one naming no status at all is served and
/// selects nothing, in both reports.
#[tokio::test]
async fn a_status_filter_value_naming_no_status_selects_nothing() {
    let (router, id) = a_settled_execution().await;

    // (case, the status key's value, how many executions it selects)
    let rows: Vec<(&str, &str, usize)> = vec![
        ("the status the execution really holds", "Success", 1),
        ("a status no execution of this Region holds", "Cancelled", 0),
        ("a word that names no status at all", "Finished", 0),
        ("the right status in the wrong case", "success", 0),
        ("a value that is no word of the vocabulary", "done-ish", 0),
    ];

    for (case, value, selected) in rows {
        let (status, report) = listed(
            &router,
            &json!([{"Key": "ExecutionStatus", "Values": [value]}]),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the report to be served, got {status} with {report}"
        );
        let rows = report["AutomationExecutionMetadataList"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            rows.len(),
            selected,
            "case {case:?}: expected ExecutionStatus={value:?} to select {selected} \
             execution(s), got {report}"
        );

        let (status, steps) = stepped(
            &router,
            &id,
            &json!([{"Key": "StepExecutionStatus", "Values": [value]}]),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the step report to be served, got {status} with {steps}"
        );
        let reported = steps["StepExecutions"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            reported.len(),
            selected,
            "case {case:?}: expected StepExecutionStatus={value:?} to select {selected} \
             step(s), got {steps}"
        );
    }
}

/// RULE: a value the key reads as an instant is held to being one, and the refusal names the
/// MEMBER the key narrows by and the format the service asks such a value to be written in.
#[tokio::test]
async fn an_instant_filter_value_that_is_no_instant_is_refused_in_the_services_words() {
    let (router, id) = a_settled_execution().await;

    // (case, the report, the key, the value, the member the refusal names)
    let rows: Vec<(&str, &str, &str, &str, &str)> = vec![
        (
            "a word where the execution report wants a floor",
            "DescribeAutomationExecutions",
            "StartTimeAfter",
            "yesterday",
            "StartTime",
        ),
        (
            "an epoch count where it wants a ceiling",
            "DescribeAutomationExecutions",
            "StartTimeBefore",
            "1717200000",
            "StartTime",
        ),
        (
            "a word under the scheduled-time floor",
            "DescribeAutomationExecutions",
            "ScheduledTimeAfter",
            "soon",
            "ScheduledTime",
        ),
        (
            "a date with no time under the step report's floor",
            "DescribeAutomationStepExecutions",
            "StartTimeAfter",
            "1 July 2024",
            "StartTime",
        ),
        (
            "an empty-ish value under its ceiling",
            "DescribeAutomationStepExecutions",
            "StartTimeBefore",
            "-",
            "StartTime",
        ),
    ];

    for (case, operation, key, value, member) in rows {
        let filters = json!([{"Key": key, "Values": [value]}]);
        let (status, refused) = if operation == "DescribeAutomationExecutions" {
            listed(&router, &filters).await
        } else {
            stepped(&router, &id, &filters).await
        };
        let expected = format!(
            "Fail to parse the {member} filter value: {value}. Please use date time in format \
             2018-01-01T00:00:00Z"
        );
        assert_eq!(
            (status, error_code(&refused), error_message(&refused)),
            (400, "InvalidFilterValue".to_string(), expected.clone()),
            "case {case:?}: expected a 400 InvalidFilterValue stating {expected:?}, got \
             {status} with {refused}"
        );
    }

    // An instant the service reads is served, so the refusal is about the value and not about
    // the key: one row per report.
    for (operation, key) in [
        ("DescribeAutomationExecutions", "StartTimeAfter"),
        ("DescribeAutomationStepExecutions", "StartTimeBefore"),
    ] {
        let filters = json!([{"Key": key, "Values": ["2018-01-01T00:00:00Z"]}]);
        let (status, served) = if operation == "DescribeAutomationExecutions" {
            listed(&router, &filters).await
        } else {
            stepped(&router, &id, &filters).await
        };
        assert_eq!(
            status, 200,
            "case {operation:?}/{key:?}: expected a readable instant to be served, got {status} \
             with {served}"
        );
    }
}

/// RULE: a key that bounds an instant carries ONE bound — a filter carrying a second value for
/// it is refused — while a key that narrows by a SET of values carries as many as the caller
/// sends.
#[tokio::test]
async fn an_instant_filter_key_carries_one_bound() {
    let (router, id) = a_settled_execution().await;
    let first = "2018-01-01T00:00:00Z";
    let second = "2019-01-01T00:00:00Z";

    // (case, the report, the key, the values, whether the filter is refused)
    let rows: Vec<(&str, &str, &str, Vec<&str>, bool)> = vec![
        (
            "two floors in one step filter",
            "DescribeAutomationStepExecutions",
            "StartTimeAfter",
            vec![first, second],
            true,
        ),
        (
            "two ceilings in one step filter",
            "DescribeAutomationStepExecutions",
            "StartTimeBefore",
            vec![first, second],
            true,
        ),
        (
            "the same floor sent twice",
            "DescribeAutomationStepExecutions",
            "StartTimeAfter",
            vec![first, first],
            true,
        ),
        (
            "two floors in the execution report",
            "DescribeAutomationExecutions",
            "StartTimeAfter",
            vec![first, second],
            true,
        ),
        (
            "two scheduled-time floors beside them",
            "DescribeAutomationExecutions",
            "ScheduledTimeAfter",
            vec![first, second],
            true,
        ),
        (
            "one floor, which is what the key takes",
            "DescribeAutomationStepExecutions",
            "StartTimeAfter",
            vec![first],
            false,
        ),
        (
            "two statuses, a key that narrows by a set",
            "DescribeAutomationExecutions",
            "ExecutionStatus",
            vec!["Success", "Cancelled"],
            false,
        ),
        (
            "two step statuses beside them",
            "DescribeAutomationStepExecutions",
            "StepExecutionStatus",
            vec!["Success", "Cancelled"],
            false,
        ),
    ];

    for (case, operation, key, values, refused) in rows {
        let filters = json!([{"Key": key, "Values": values}]);
        let (status, answered) = if operation == "DescribeAutomationExecutions" {
            listed(&router, &filters).await
        } else {
            stepped(&router, &id, &filters).await
        };
        if refused {
            let expected = format!("Cannot specify duplicate filter values for {key}");
            assert_eq!(
                (status, error_code(&answered), error_message(&answered)),
                (400, "InvalidFilterValue".to_string(), expected.clone()),
                "case {case:?}: expected a 400 InvalidFilterValue stating {expected:?}, got \
                 {status} with {answered}"
            );
            continue;
        }
        assert_eq!(
            status, 200,
            "case {case:?}: expected the filter to be served, got {status} with {answered}"
        );
    }
}
