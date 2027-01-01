// SPDX-License-Identifier: CC0-1.0

//! WHICH failure `TestState` reports for the one state it ran, driven over this service's
//! own wire protocol (`awsJson1_0`, `POST /` with
//! `X-Amz-Target: AWSStepFunctions.TestState`) through the production
//! `MultiServiceRouter`, so what is asserted is what a signed AWS SDK request observes.
//!
//! Two rules, each asserted over a table:
//!
//! 1. a reference-path step that cannot be APPLIED reports the WHOLE document the path
//!    expression was applied to — the state's input for the paths read out of it, the
//!    document a result is placed into for a `ResultPath` — and never the sub-document the
//!    traversal had narrowed to by the step that failed. The diagnosis exists to tell the
//!    author which document lacked the step, so a path that is legal against the
//!    document's own shape is never shown as having been applied to a value nested inside
//!    it;
//! 2. the tolerated-failure threshold's own error reports a failure budget that was
//!    EXCEEDED, so it is reported only where the state's threshold admitted a failed
//!    iteration at all: a state whose threshold tolerates none — the figure zero, a share
//!    no single item of the state fits inside, a member the definition never wrote — has
//!    no budget for a failure to go past, and the error and cause its failing ITERATION
//!    raised are what the state's failure carries, which is what a `Retry` and a `Catch`
//!    of that state are matched against.
//!
//! The harness (`Emulator`, `string`, `ROLE_ARN`) is the one `state_machine_lifecycle`
//! builds; `tests/all/main.rs` is this binary's crate root, so it is reached through
//! `crate::<suite>`.

use serde_json::{json, Value};

use crate::state_machine_lifecycle::{string, Emulator, ROLE_ARN};

/// The error a reference-path step that could not be applied reports.
const CONFLICT: &str = "States.ReferencePathConflict";

/// `States.ExceedToleratedFailureThreshold`, and the service's fixed sentence for it.
const THRESHOLD_ERROR: &str = "States.ExceedToleratedFailureThreshold";
const THRESHOLD_CAUSE: &str = "The specified tolerated failure threshold was exceeded";

/// The `ItemProcessor` every `Map` state of this suite iterates with: one state that
/// carries its item through, since what is under test is the state around it.
const PROCESSOR: &str =
    r#""ItemProcessor":{"StartAt":"P","States":{"P":{"Type":"Pass","End":true}}}"#;

/// `TestState`'s request body for one single-state definition and one input.
fn request(definition: &str, input: &str) -> Value {
    json!({
        "definition": definition,
        "input": input,
        "roleArn": ROLE_ARN,
        "inspectionLevel": "DEBUG",
    })
}

// ---------------------------------------------------------------------------
// Rule 1: the cause names the document the path was APPLIED TO
// ---------------------------------------------------------------------------

/// Where the failing reference path sits in the state's data flow, which decides the
/// document it is applied to.
enum Applied {
    /// A `ResultPath`, applied to the document the state's result is placed into.
    Placed,
    /// A `Map` state's `ItemsPath`, applied to the state's effective input.
    Read,
}

/// One row: the path the state declares, where it sits, the input it is applied to and
/// the step the service could not apply.
struct PathRow {
    case: &'static str,
    applied: Applied,
    path: &'static str,
    input: &'static str,
    step: &'static str,
}

/// RULE 1: the document a path-conflict cause names is the WHOLE document the path was
/// applied to, whichever step of the path failed.
///
/// The rows differ along what the rule generalises over: which side of the data flow the
/// path belongs to (a result placed through one, a `Map` state's items read through one),
/// HOW DEEP in the path the failing step sits (the first step, the second, the third),
/// WHICH step it is (a member, an index), WHY it failed (the value it reached is of the
/// wrong kind, or does not carry the place it names), the kind of value it reached (a
/// string, a number, a boolean, an object, an array) and the shape of the document as a
/// whole (an object, an array).
#[tokio::test]
async fn a_path_conflict_names_the_document_the_path_was_applied_to() {
    let rows = [
        PathRow {
            case: "a second member of a string the input carries",
            applied: Applied::Placed,
            path: "$.s.deeper",
            input: r#"{"a":[1,2],"s":"a,b,,c","keep":1}"#,
            step: "deeper",
        },
        PathRow {
            case: "a second member of a number the input carries",
            applied: Applied::Placed,
            path: "$.n.y",
            input: r#"{"n":5,"keep":1}"#,
            step: "y",
        },
        PathRow {
            case: "a second member of a boolean the input carries",
            applied: Applied::Placed,
            path: "$.b.c",
            input: r#"{"b":true,"keep":1}"#,
            step: "c",
        },
        PathRow {
            case: "a THIRD member, inside an object the input carries",
            applied: Applied::Placed,
            path: "$.o.x.y",
            input: r#"{"o":{"x":1},"p":{"y":2}}"#,
            step: "y",
        },
        PathRow {
            case: "an index of an object the input carries",
            applied: Applied::Placed,
            path: "$.o[0]",
            input: r#"{"o":{"x":1}}"#,
            step: "0",
        },
        PathRow {
            case: "an index past the end of an array the input carries",
            applied: Applied::Placed,
            path: "$.a[7]",
            input: r#"{"a":[1,2,2,3]}"#,
            step: "7",
        },
        // The FIRST step of the path: the document it is applied to is the one the cause
        // names there as well, so the rule reads the same whichever step failed.
        PathRow {
            case: "the first member step, applied to the array the state was given",
            applied: Applied::Placed,
            path: "$.notExist.notExist",
            input: "[1,2]",
            step: "notExist",
        },
        // And the input side of the data flow, where the path is READ rather than placed
        // through: the document is the state's own input, not the value the step reached.
        PathRow {
            case: "a Map state's ItemsPath, a second member of a nested object",
            applied: Applied::Read,
            path: "$.batch.items",
            input: r#"{"batch":{"other":[1]}}"#,
            step: "items",
        },
        PathRow {
            case: "a Map state's ItemsPath, an index of a nested array",
            applied: Applied::Read,
            path: "$.batch[2]",
            input: r#"{"batch":[1],"keep":1}"#,
            step: "2",
        },
        PathRow {
            case: "a Map state's ItemsPath, a member of a nested string",
            applied: Applied::Read,
            path: "$.s.items",
            input: r#"{"s":"text"}"#,
            step: "items",
        },
    ];

    let emulator = Emulator::new();
    for PathRow {
        case,
        applied,
        path,
        input,
        step,
    } in rows
    {
        let mut body = match applied {
            Applied::Placed => request(
                &format!(r#"{{"Type":"Pass","Result":1,"ResultPath":"{path}","End":true}}"#),
                input,
            ),
            Applied::Read => {
                let definition =
                    format!(r#"{{"Type":"Map","ItemsPath":"{path}",{PROCESSOR},"End":true}}"#);
                let mut body = request(&definition, input);
                // A `Map` state is tested through the mocked outcome of its iterations;
                // nothing is iterated here, since the items could not be selected at all.
                body["mock"] = json!({ "result": "[]" });
                body
            }
        };
        body["inspectionLevel"] = json!("DEBUG");
        let answered = emulator.ok("TestState", &body).await;

        assert_eq!(
            (
                answered.get("status").and_then(Value::as_str),
                answered.get("error").and_then(Value::as_str),
            ),
            (Some("FAILED"), Some(CONFLICT)),
            "case {case:?}: expected FAILED with {CONFLICT}, got {answered:?}"
        );
        // The document is the one the request supplied, in the bytes it supplied it in.
        let expected = format!("Unable to apply step \"{step}\" to input {input}");
        let cause = string(&answered, "cause");
        assert_eq!(
            cause, expected,
            "case {case:?}: expected the cause {expected:?}, got {cause:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// Rule 2: the breach is reported only where the budget admitted a failure
// ---------------------------------------------------------------------------

/// The mocked failure of a `Map` iteration, which the state's threshold decides the fate
/// of: two rows carry a different one, so what the state reports is the failing
/// iteration's own and not a sentence of this service's.
const ITEM_ERROR: &str = "Item.Bad";
const ITEM_CAUSE: &str = "the item failed";

/// One row of the threshold table: the threshold members the `Map` state declares, how
/// many items it iterates, how many of its iterations the request counts as failed, and
/// the failure the state must report.
struct ThresholdRow {
    case: &'static str,
    members: &'static str,
    items: &'static str,
    failures: i64,
    error: &'static str,
    cause: &'static str,
}

/// RULE 2: the tolerated-failure error is reported only where the state's threshold
/// ADMITTED a failed iteration and the count went past it; a threshold that admits none
/// leaves the failing iteration's own error and cause standing.
///
/// Every row mocks the failure for the STATE's own invocation, attributing it to no state
/// inside it: a failure the request attributes to a nested state is a CHILD's and is
/// weighed against the threshold whatever it admits, which
/// `test_state_child_failure_attribution` holds to.
///
/// The rows differ along what the rule generalises over: which member states the threshold
/// (the count, the percentage, both, neither), the figure it states (none at all, a share
/// too small for one item of this state, a share one item fits inside, every item), how
/// many items the share is read off, where the failed count falls against the budget
/// (inside it, at it, past it) and which error the mocked iteration raised.
#[tokio::test]
async fn the_threshold_error_is_reported_only_where_the_budget_admitted_a_failure() {
    let rows = [
        ThresholdRow {
            case: "a count of none admits no failure, so the item's own error stands",
            members: r#""ToleratedFailureCount":0"#,
            items: "[1,2,3]",
            failures: 1,
            error: ITEM_ERROR,
            cause: ITEM_CAUSE,
        },
        ThresholdRow {
            case: "a count of none, with every iteration failed",
            members: r#""ToleratedFailureCount":0"#,
            items: "[1,2,3]",
            failures: 3,
            error: ITEM_ERROR,
            cause: ITEM_CAUSE,
        },
        ThresholdRow {
            case: "no threshold written down at all",
            members: r#""MaxConcurrency":2"#,
            items: "[1,2,3]",
            failures: 2,
            error: ITEM_ERROR,
            cause: ITEM_CAUSE,
        },
        ThresholdRow {
            case: "a count of one, with the one failure it admits",
            members: r#""ToleratedFailureCount":1"#,
            items: "[1,2,3]",
            failures: 1,
            error: ITEM_ERROR,
            cause: ITEM_CAUSE,
        },
        ThresholdRow {
            case: "a count of one, with one failure more than it admits",
            members: r#""ToleratedFailureCount":1"#,
            items: "[1,2,3]",
            failures: 2,
            error: THRESHOLD_ERROR,
            cause: THRESHOLD_CAUSE,
        },
        ThresholdRow {
            case: "a share of none admits no failure either",
            members: r#""ToleratedFailurePercentage":0"#,
            items: "[1,2,3]",
            failures: 1,
            error: ITEM_ERROR,
            cause: ITEM_CAUSE,
        },
        ThresholdRow {
            case: "a share too small for one item of three admits no failure",
            members: r#""ToleratedFailurePercentage":25"#,
            items: "[1,2,3]",
            failures: 1,
            error: ITEM_ERROR,
            cause: ITEM_CAUSE,
        },
        ThresholdRow {
            case: "the same share, over four items, admits the one that fits inside it",
            members: r#""ToleratedFailurePercentage":25"#,
            items: "[1,2,3,4]",
            failures: 1,
            error: ITEM_ERROR,
            cause: ITEM_CAUSE,
        },
        ThresholdRow {
            case: "and is gone past by the second failure of four",
            members: r#""ToleratedFailurePercentage":25"#,
            items: "[1,2,3,4]",
            failures: 2,
            error: THRESHOLD_ERROR,
            cause: THRESHOLD_CAUSE,
        },
        ThresholdRow {
            case: "a share of every item admits every failed iteration",
            members: r#""ToleratedFailurePercentage":100"#,
            items: "[1,2,3]",
            failures: 3,
            error: ITEM_ERROR,
            cause: ITEM_CAUSE,
        },
        ThresholdRow {
            case: "either member on its own admits the failures the other does not",
            members: r#""ToleratedFailureCount":0,"ToleratedFailurePercentage":75"#,
            items: "[1,2,3,4]",
            failures: 3,
            error: ITEM_ERROR,
            cause: ITEM_CAUSE,
        },
        ThresholdRow {
            case: "and both of them past it is the breach",
            members: r#""ToleratedFailureCount":1,"ToleratedFailurePercentage":50"#,
            items: "[1,2,3,4]",
            failures: 3,
            error: THRESHOLD_ERROR,
            cause: THRESHOLD_CAUSE,
        },
    ];

    let emulator = Emulator::new();
    for ThresholdRow {
        case,
        members,
        items,
        failures,
        error,
        cause,
    } in rows
    {
        let definition = format!(
            r#"{{"Type":"Map","ItemsPath":"$.refs",{members},{PROCESSOR},"End":true}}"#
        );
        let mut body = request(&definition, &format!(r#"{{"refs":{items}}}"#));
        body["mock"] = json!({
            "errorOutput": { "error": ITEM_ERROR, "cause": ITEM_CAUSE },
        });
        body["stateConfiguration"] = json!({ "mapIterationFailureCount": failures });
        let answered = emulator.ok("TestState", &body).await;

        assert_eq!(
            (
                answered.get("status").and_then(Value::as_str),
                answered.get("error").and_then(Value::as_str),
                answered.get("cause").and_then(Value::as_str),
            ),
            (Some("FAILED"), Some(error), Some(cause)),
            "case {case:?}: expected FAILED with {error:?} and {cause:?}, got {answered:?}"
        );
    }
}

/// The failing iteration's error and cause are the state's OWN, verbatim: the names a
/// `Retry` and a `Catch` of the state are matched against are the mock's, not a sentence
/// of this service's.
///
/// Rows differ in the error name and the cause the mocked iteration raised — including one
/// naming the threshold error itself, which is reported for the ITEM that raised it rather
/// than for a breach that did not happen.
#[tokio::test]
async fn the_failing_iterations_own_error_is_reported_verbatim() {
    let raised = [
        ("a service error name", "States.TaskFailed", "the task failed"),
        ("a name of the author's own", "Item.Bad", "i"),
        (
            "the threshold's own name, raised by the item",
            THRESHOLD_ERROR,
            "the item said so",
        ),
    ];

    let emulator = Emulator::new();
    for (case, error, cause) in raised {
        let definition = format!(
            r#"{{"Type":"Map","ItemsPath":"$.refs","ToleratedFailureCount":0,{PROCESSOR},"End":true}}"#
        );
        let mut body = request(&definition, r#"{"refs":[1,2]}"#);
        body["mock"] = json!({ "errorOutput": { "error": error, "cause": cause } });
        body["stateConfiguration"] = json!({ "mapIterationFailureCount": 1 });
        let answered = emulator.ok("TestState", &body).await;

        assert_eq!(
            (
                answered.get("error").and_then(Value::as_str),
                answered.get("cause").and_then(Value::as_str),
            ),
            (Some(error), Some(cause)),
            "case {case:?}: expected the iteration's own {error:?} and {cause:?}, got \
             {answered:?}"
        );
        // A state that failed puts out no document and transitions nowhere.
        for member in ["output", "nextState"] {
            assert_eq!(
                answered.get(member),
                None,
                "case {case:?}: expected a failed state to report no {member}, got {answered:?}"
            );
        }
    }
}
