// SPDX-License-Identifier: CC0-1.0

//! Whose failure a composite state tested by `TestState` reports — its own or a CHILD's —
//! driven over this service's own wire protocol through the production router, so what is
//! asserted is what a signed AWS SDK request observes.
//!
//! The rule under test: `stateConfiguration.errorCausedByState` is "the name of the state
//! from which an error originates when an error is mocked for a Map or Parallel state"
//! (`smithy_query(query="shape",shape="TestStateConfiguration")`), so a mocked error output
//! the request ATTRIBUTES to a nested state is one of the tested state's CHILDREN failing,
//! folded back into the state that ran it: such a failure is weighed against the
//! tolerated-failure threshold the state declares, whatever that threshold is, so a state
//! allowed no failed child at all has its budget exhausted by the count the request
//! carries, and the state fails with `States.ExceedToleratedFailureThreshold` under the
//! service's fixed sentence for that exhaustion — which carries nothing of the child, not
//! its cause text and not the name it raised. A count the threshold still admits leaves
//! the child's own error and cause standing, and a mocked error the request attributes to
//! NO nested state is the tested state's own report of its invocation, which stands as the
//! request wrote it, whatever the threshold and whichever name it carries.
//!
//! The harness (`Emulator`) is the one `state_machine_lifecycle` builds; `tests/all/main.rs`
//! is this binary's crate root, so it is reached through `crate::<suite>`.

use serde_json::{json, Value};

use crate::state_machine_lifecycle::{Emulator, ROLE_ARN};

/// The `ItemProcessor` every `Map` state of this suite iterates with: one state that
/// carries its item through, since what is under test is the state around it.
const PROCESSOR: &str =
    r#""ItemProcessor":{"StartAt":"Inner","States":{"Inner":{"Type":"Pass","End":true}}}"#;

/// The state inside the tested one that a row attributes the mocked error to: the
/// `ItemProcessor`'s own state, which the submitted definition declares.
const CHILD_STATE: &str = "Inner";

/// The failure a mocked child raised: a name of the definition author's own, and the text
/// it carried.
const CHILD_ERROR: &str = "Item.Bad";
const CHILD_CAUSE: &str = "the child said so";

/// `States.ExceedToleratedFailureThreshold`, and the service's fixed sentence for it.
const THRESHOLD_ERROR: &str = "States.ExceedToleratedFailureThreshold";
const THRESHOLD_CAUSE: &str = "The specified tolerated failure threshold was exceeded";

/// One `Map` state's definition, from the threshold members a row declares.
fn map_state(members: &str) -> String {
    let separator = if members.is_empty() { "" } else { "," };
    format!(r#"{{"Type":"Map","ItemsPath":"$.refs"{separator}{members},{PROCESSOR},"End":true}}"#)
}

/// A `Parallel` state over one branch, which counts no iterations of its own.
fn parallel_state() -> String {
    format!(
        r#"{{"Type":"Parallel","Branches":[{{"StartAt":"{CHILD_STATE}","States":{{"{CHILD_STATE}":{{"Type":"Pass","End":true}}}}}}],"End":true}}"#
    )
}

/// One row: the state under test, what the request says about the failure its children's
/// invocation produced, and the failure the state must report for it.
struct Row {
    case: &'static str,
    /// The whole `definition` the request carries.
    definition: String,
    /// The items the state iterates.
    items: &'static str,
    /// The error and cause the request mocks for the state's invocation.
    error: &'static str,
    cause: &'static str,
    /// Whether the request attributes that error to the state INSIDE the tested one.
    attributed: bool,
    /// `stateConfiguration.mapIterationFailureCount`, where the request states one.
    failures: Option<i64>,
    /// What the state reports.
    expected_error: &'static str,
    expected_cause: &'static str,
}

/// A child's failure the state was allowed none of exhausts the state's failure budget,
/// and the state reports that exhaustion; one the budget admits, and a failure the request
/// attributes to no child at all, leave the failure the request named standing.
///
/// The rows differ along what the rule generalises over: whether the failure is attributed
/// to a nested state at all, which member states the threshold (the count, the percentage,
/// both, neither) and what it states (none at all, one, a share too small for one item, a
/// share every item fits inside), how many items the share is read off, where the failed
/// count falls against the budget (none counted, none failed, inside it, at it, past it),
/// which error the child raised — including the threshold's own name, whose cause is the
/// service's sentence and not the text the request wrote beside it — and the state type,
/// since only a `Map` state counts iterations.
#[tokio::test]
async fn a_childs_failure_is_weighed_against_the_states_own_failure_budget() {
    let rows = vec![
        Row {
            case: "a child's failure where the state declares no threshold at all",
            definition: map_state(""),
            items: "[1,2,3]",
            error: CHILD_ERROR,
            cause: CHILD_CAUSE,
            attributed: true,
            failures: Some(1),
            expected_error: THRESHOLD_ERROR,
            expected_cause: THRESHOLD_CAUSE,
        },
        Row {
            case: "a child's failure where the state declares a count of none",
            definition: map_state(r#""ToleratedFailureCount":0"#),
            items: "[1,2,3]",
            error: CHILD_ERROR,
            cause: CHILD_CAUSE,
            attributed: true,
            failures: Some(1),
            expected_error: THRESHOLD_ERROR,
            expected_cause: THRESHOLD_CAUSE,
        },
        Row {
            case: "the one failed child a count of one admits",
            definition: map_state(r#""ToleratedFailureCount":1"#),
            items: "[1,2,3]",
            error: CHILD_ERROR,
            cause: CHILD_CAUSE,
            attributed: true,
            failures: Some(1),
            expected_error: CHILD_ERROR,
            expected_cause: CHILD_CAUSE,
        },
        Row {
            case: "one failed child more than that count admits",
            definition: map_state(r#""ToleratedFailureCount":1"#),
            items: "[1,2,3]",
            error: CHILD_ERROR,
            cause: CHILD_CAUSE,
            attributed: true,
            failures: Some(2),
            expected_error: THRESHOLD_ERROR,
            expected_cause: THRESHOLD_CAUSE,
        },
        Row {
            case: "a share of none admits no failed child either",
            definition: map_state(r#""ToleratedFailurePercentage":0"#),
            items: "[1,2,3]",
            error: CHILD_ERROR,
            cause: CHILD_CAUSE,
            attributed: true,
            failures: Some(1),
            expected_error: THRESHOLD_ERROR,
            expected_cause: THRESHOLD_CAUSE,
        },
        Row {
            case: "a share one failed child of three fits inside",
            definition: map_state(r#""ToleratedFailurePercentage":50"#),
            items: "[1,2,3]",
            error: CHILD_ERROR,
            cause: CHILD_CAUSE,
            attributed: true,
            failures: Some(1),
            expected_error: CHILD_ERROR,
            expected_cause: CHILD_CAUSE,
        },
        Row {
            case: "the same share, gone past by the second of three",
            definition: map_state(r#""ToleratedFailurePercentage":50"#),
            items: "[1,2,3]",
            error: CHILD_ERROR,
            cause: CHILD_CAUSE,
            attributed: true,
            failures: Some(2),
            expected_error: THRESHOLD_ERROR,
            expected_cause: THRESHOLD_CAUSE,
        },
        Row {
            case: "a share of every item admits every failed child",
            definition: map_state(r#""ToleratedFailurePercentage":100"#),
            items: "[1,2,3]",
            error: CHILD_ERROR,
            cause: CHILD_CAUSE,
            attributed: true,
            failures: Some(3),
            expected_error: CHILD_ERROR,
            expected_cause: CHILD_CAUSE,
        },
        Row {
            case: "either member on its own admits the failures the other does not",
            definition: map_state(r#""ToleratedFailureCount":0,"ToleratedFailurePercentage":75"#),
            items: "[1,2,3,4]",
            error: CHILD_ERROR,
            cause: CHILD_CAUSE,
            attributed: true,
            failures: Some(3),
            expected_error: CHILD_ERROR,
            expected_cause: CHILD_CAUSE,
        },
        Row {
            case: "a child's failure with no count of failed iterations stated at all",
            definition: map_state(r#""ToleratedFailureCount":0"#),
            items: "[1,2,3]",
            error: CHILD_ERROR,
            cause: CHILD_CAUSE,
            attributed: true,
            failures: None,
            expected_error: CHILD_ERROR,
            expected_cause: CHILD_CAUSE,
        },
        Row {
            case: "a count of no failed iteration exhausts no budget",
            definition: map_state(r#""ToleratedFailureCount":0"#),
            items: "[1,2,3]",
            error: CHILD_ERROR,
            cause: CHILD_CAUSE,
            attributed: true,
            failures: Some(0),
            expected_error: CHILD_ERROR,
            expected_cause: CHILD_CAUSE,
        },
        // The sentence belongs to the EXHAUSTION and not to the child that exhausted the
        // budget, so a child raising the threshold's own name is reported under the
        // service's own sentence rather than under the text the request wrote beside it.
        Row {
            case: "a child raising the threshold's own name, its budget exhausted",
            definition: map_state(r#""ToleratedFailureCount":0"#),
            items: "[1,2,3]",
            error: THRESHOLD_ERROR,
            cause: "the child's own text",
            attributed: true,
            failures: Some(1),
            expected_error: THRESHOLD_ERROR,
            expected_cause: THRESHOLD_CAUSE,
        },
        // And the counter-case: the same mocked pair, attributed to no nested state, is
        // the tested state's own report of its invocation and stands as it was written.
        Row {
            case: "the same pair as the state's own report of its invocation",
            definition: map_state(r#""ToleratedFailureCount":0"#),
            items: "[1,2,3]",
            error: THRESHOLD_ERROR,
            cause: "the child's own text",
            attributed: false,
            failures: Some(1),
            expected_error: THRESHOLD_ERROR,
            expected_cause: "the child's own text",
        },
        Row {
            case: "a state's own report where its budget admits no failure",
            definition: map_state(r#""ToleratedFailureCount":0"#),
            items: "[1,2,3]",
            error: CHILD_ERROR,
            cause: CHILD_CAUSE,
            attributed: false,
            failures: Some(1),
            expected_error: CHILD_ERROR,
            expected_cause: CHILD_CAUSE,
        },
        Row {
            case: "a state's own report past the budget its definition declares",
            definition: map_state(r#""ToleratedFailureCount":1"#),
            items: "[1,2,3]",
            error: CHILD_ERROR,
            cause: CHILD_CAUSE,
            attributed: false,
            failures: Some(2),
            expected_error: THRESHOLD_ERROR,
            expected_cause: THRESHOLD_CAUSE,
        },
        // A `Parallel` state runs branches rather than iterations, so no failed-iteration
        // count is weighed for it and the failure its branch raised is what it reports.
        Row {
            case: "a Parallel state's attributed branch failure",
            definition: parallel_state(),
            items: "[1,2,3]",
            error: CHILD_ERROR,
            cause: CHILD_CAUSE,
            attributed: true,
            failures: None,
            expected_error: CHILD_ERROR,
            expected_cause: CHILD_CAUSE,
        },
    ];

    let emulator = Emulator::new();
    for row in &rows {
        let case = row.case;
        let mut request = json!({
            "definition": row.definition,
            "input": format!(r#"{{"refs":{}}}"#, row.items),
            "roleArn": ROLE_ARN,
            "inspectionLevel": "DEBUG",
            "mock": { "errorOutput": { "error": row.error, "cause": row.cause } },
        });
        let mut configuration = json!({});
        if row.attributed {
            configuration["errorCausedByState"] = json!(CHILD_STATE);
        }
        if let Some(failures) = row.failures {
            configuration["mapIterationFailureCount"] = json!(failures);
        }
        if configuration.as_object().is_some_and(|set| !set.is_empty()) {
            request["stateConfiguration"] = configuration;
        }
        let answered = emulator.ok("TestState", &request).await;

        assert_eq!(
            (
                answered.get("status").and_then(Value::as_str),
                answered.get("error").and_then(Value::as_str),
                answered.get("cause").and_then(Value::as_str),
            ),
            (
                Some("FAILED"),
                Some(row.expected_error),
                Some(row.expected_cause)
            ),
            "case {case:?}: expected FAILED with {:?} and {:?}, got {answered:?}",
            row.expected_error,
            row.expected_cause
        );
        // "If you haven't defined a next state in your definition or if the execution of
        // the state fails, this field doesn't contain a value": a state that failed
        // produced no document and transitioned nowhere, whichever failure it reports.
        for member in ["output", "nextState"] {
            assert_eq!(
                answered.get(member),
                None,
                "case {case:?}: expected a failed state to report no {member}, got {answered:?}"
            );
        }
    }
}

/// The exhaustion a child's failure reports is the state's own outcome, so what the
/// state's own `Catch` declares for the error that child raised does not take it over:
/// the state ended at its exhausted budget and not at the child's error.
///
/// Rows vary along which error the catcher names — the child's own, the exhaustion's, and
/// the language's wildcard — and whether the budget was exhausted at all.
#[tokio::test]
async fn the_exhausted_budget_ends_the_state_whatever_it_declares_a_catcher_for() {
    // (case, the catcher's `ErrorEquals` entry, the count of failed iterations, the status,
    // the error and the cause the state reports)
    let rows: [(&str, &str, i64, &str, &str, &str); 4] = [
        (
            "a catcher naming the child's own error, the budget exhausted",
            CHILD_ERROR,
            1,
            "FAILED",
            THRESHOLD_ERROR,
            THRESHOLD_CAUSE,
        ),
        (
            "a catcher naming the exhaustion itself",
            THRESHOLD_ERROR,
            1,
            "FAILED",
            THRESHOLD_ERROR,
            THRESHOLD_CAUSE,
        ),
        (
            "a catcher naming every error",
            "States.ALL",
            1,
            "FAILED",
            THRESHOLD_ERROR,
            THRESHOLD_CAUSE,
        ),
        (
            "the same catcher where no iteration is counted as failed",
            CHILD_ERROR,
            0,
            "CAUGHT_ERROR",
            CHILD_ERROR,
            CHILD_CAUSE,
        ),
    ];

    let emulator = Emulator::new();
    for (case, named, failures, status, error, cause) in rows {
        let definition = map_state(&format!(
            r#""ToleratedFailureCount":0,"Catch":[{{"ErrorEquals":["{named}"],"Next":"Handle"}}]"#
        ));
        let request = json!({
            "definition": definition,
            "input": r#"{"refs":[1,2,3]}"#,
            "roleArn": ROLE_ARN,
            "mock": { "errorOutput": { "error": CHILD_ERROR, "cause": CHILD_CAUSE } },
            "stateConfiguration": {
                "errorCausedByState": CHILD_STATE,
                "mapIterationFailureCount": failures,
            },
        });
        let answered = emulator.ok("TestState", &request).await;
        assert_eq!(
            (
                answered.get("status").and_then(Value::as_str),
                answered.get("error").and_then(Value::as_str),
                answered.get("cause").and_then(Value::as_str),
            ),
            (Some(status), Some(error), Some(cause)),
            "case {case:?}: expected {status} with {error:?} and {cause:?}, got {answered:?}"
        );
    }
}
