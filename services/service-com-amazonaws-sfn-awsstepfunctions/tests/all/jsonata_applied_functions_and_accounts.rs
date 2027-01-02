// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what a JSONata expression of a state computes when it APPLIES a
//! caller's own function, for the signature a call is read against, and for how a failed
//! evaluation is accounted for — driven over this service's own wire protocol
//! (`awsJson1_0`, `POST /` with `X-Amz-Target: AWSStepFunctions.<Operation>`) through the
//! production `MultiServiceRouter`.
//!
//! FOUR rules:
//!
//! 1. a function of the library that applies a caller's own function answers the VALUE
//!    that function computed, so a transform built on one produces its document instead of
//!    failing the state with a result type no document carries;
//! 2. a call handing MORE arguments than the function's signature declares parameters for
//!    is refused in the language's own terms, naming the position after its last
//!    parameter, rather than being computed with the extra argument ignored;
//! 3. the cause of a failed evaluation carries the LANGUAGE's own account of the failure —
//!    its message as the language words it, with every number written as a JSON number,
//!    and the language's own sentence for a recursion that does not terminate;
//! 4. a `Map` state that fails on a field of its OWN records the event a `Map` state
//!    writes for having failed, so the history attributes the failure to the state that
//!    raised it.
//!
//! The harness (`Emulator`, `create_machine`, `settled_execution`, `start_execution`,
//! `string`) is the one `state_machine_lifecycle` builds and the history reader is
//! `execution_history`'s; `tests/all/main.rs` picks this file up, so each is reached
//! through `crate::<suite>`.

use serde_json::{json, Value};

use crate::execution_history::history;
use crate::state_machine_lifecycle::{
    create_machine, settled_execution, start_execution, string, Emulator,
};

/// The error name an expression that could not be evaluated fails an execution under.
const QUERY_EVALUATION_ERROR: &str = "States.QueryEvaluationError";

/// The one state every single-state definition below runs, and the id of the event it is
/// entered at: the events are numbered from one and an execution opens with its own
/// `ExecutionStarted`.
const STATE: &str = "Render";
const ENTERED_AT: i64 = 2;

/// The member of the state's `Output` every expression below is written in, and the field
/// of the definition a diagnosis names it as.
const MEMBER: &str = "produced";
const FIELD: &str = "Output/produced";

/// A one-state definition whose `Pass` state puts out one member, written as `expression`.
fn definition(expression: &str) -> String {
    json!({
        "QueryLanguage": "JSONata",
        "StartAt": STATE,
        "States": {
            STATE: {
                "Type": "Pass",
                "Output": { MEMBER: format!("{{% {expression} %}}") },
                "End": true,
            },
        },
    })
    .to_string()
}

/// The whole cause this service reports for `expression`, written in [`FIELD`], that THREW
/// a failure the language states by one of its own error CODES: the code and its message
/// open a clause of their own after the sentence.
fn threw_coded(expression: &str, account: &str) -> String {
    threw(expression, ". ", account)
}

/// The same, for a failure the language carries no code for: the message is all the
/// language states of it, so the sentence runs into that message.
fn threw_worded(expression: &str, account: &str) -> String {
    threw(expression, ": ", account)
}

/// The cause itself: the state, the event it was entered at, the expression, the field it
/// is written in, and `account` after `between`.
fn threw(expression: &str, between: &str, account: &str) -> String {
    format!(
        "An error occurred while executing the state '{STATE}' (entered at the event id \
         #{ENTERED_AT}). The JSONata expression '{expression}' specified for the field \
         '{FIELD}' threw an error during evaluation{between}{account}"
    )
}

/// The output of a settled execution, as the document it carries.
fn output_of(described: &Value) -> Value {
    serde_json::from_str(&string(described, "output")).expect("the output is JSON")
}

/// Start one execution per row against a definition built from the row's expression, and
/// answer the settled record of each, in the rows' own order.
async fn settled_rows(
    emulator: &Emulator,
    prefix: &str,
    rows: &[(&str, &str)],
    input: &str,
) -> Vec<Value> {
    let mut started = Vec::with_capacity(rows.len());
    for (index, (_, expression)) in rows.iter().enumerate() {
        let machine = create_machine(
            emulator,
            &format!("{prefix}-{index}"),
            &definition(expression),
        )
        .await;
        started.push(start_execution(emulator, &machine, "only", input).await);
    }
    let mut settled = Vec::with_capacity(rows.len());
    for ((case, _), execution) in rows.iter().zip(started) {
        settled.push(settled_execution(emulator, case, &execution).await);
    }
    settled
}

// ---------------------------------------------------------------------------
// Rule 1: a function applied per member answers the value it computed
// ---------------------------------------------------------------------------

/// A state whose `Output` is built by a function of the library applied to each member of
/// a collection puts out the values those applications produced.
///
/// The rows span the functions that apply a caller's own function, and each is driven by a
/// function whose body ENDS IN A CALL — the shape this engine answers a deferred
/// application for, which is what a state used to fail on — over objects and arrays of
/// more than one member as well as of exactly one.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_state_built_by_applying_a_function_per_member_puts_out_what_it_computed() {
    // (case, the expression the Output member is, the value the member carries)
    let rows: [(&str, &str, Value); 7] = [
        (
            "the kinds of every value of an object",
            "$each($states.input.record, function($v) { $type($v) })",
            json!(["number", "string"]),
        ),
        (
            "the pairs of that object, named",
            "$each($states.input.record, function($v, $k) { $k & '=' & $string($v) })",
            json!(["amount=1", "note=x"]),
        ),
        (
            "an object of one pair, which is the single value",
            "$each($states.input.single, function($v) { $type($v) })",
            json!("boolean"),
        ),
        (
            "the members of an array a predicate keeps",
            "$filter($states.input.items, function($v) { $boolean($v > 1) })",
            json!([2, 3]),
        ),
        (
            "the one member a predicate selects",
            "$single($states.input.items, function($v) { $boolean($v = 2) })",
            json!(2),
        ),
        (
            "the pairs of an object a predicate keeps",
            "$sift($states.input.record, function($v) { $boolean($type($v) = 'number') })",
            json!({ "amount": 1 }),
        ),
        (
            "the members of an array a function maps",
            "$map($states.input.items, function($v) { $string($v) })",
            json!(["1", "2", "3"]),
        ),
    ];

    let emulator = Emulator::new();
    let input = json!({
        "record": { "amount": 1, "note": "x" },
        "single": { "only": true },
        "items": [1, 2, 3],
    })
    .to_string();
    let cases: Vec<(&str, &str)> = rows
        .iter()
        .map(|(case, expression, _)| (*case, *expression))
        .collect();
    let settled = settled_rows(&emulator, "applied", &cases, &input).await;

    for ((case, _, expected), described) in rows.iter().zip(settled) {
        assert_eq!(
            described.get("status").and_then(Value::as_str),
            Some("SUCCEEDED"),
            "case {case:?}: expected the execution to succeed, got {described:?}"
        );
        let produced = output_of(&described);
        let wanted = json!({ MEMBER: expected });
        assert_eq!(
            produced, wanted,
            "case {case:?}: expected the output {wanted}, got {produced}"
        );
    }
}

// ---------------------------------------------------------------------------
// Rule 2: a call the signature does not admit is refused
// ---------------------------------------------------------------------------

/// A call handing an argument the function's signature declares no parameter for fails the
/// execution with the language's signature refusal, naming the position after the last
/// parameter the reading reached.
///
/// The rows vary along how many parameters the signature declares — none, one, two — so
/// the position each refusal names differs.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_call_handing_an_argument_too_many_fails_the_execution() {
    // (case, the expression, the account the cause ends with)
    let rows: [(&str, &str, &str); 3] = [
        (
            "a negation, which takes one argument",
            "$not($states.input.value, $states.input.value)",
            "T0410: Argument 2 of function \"not\" does not match function signature",
        ),
        (
            "a mapping over an object, which takes two",
            "$each($states.input.record, function($v) { $v }, 1)",
            "T0410: Argument 3 of function \"each\" does not match function signature",
        ),
        (
            "the clock, which takes none",
            "$millis($states.input.value)",
            "T0410: Argument 1 of function \"millis\" does not match function signature",
        ),
    ];

    let emulator = Emulator::new();
    let input = json!({ "value": true, "record": { "amount": 1 } }).to_string();
    let cases: Vec<(&str, &str)> = rows
        .iter()
        .map(|(case, expression, _)| (*case, *expression))
        .collect();
    let settled = settled_rows(&emulator, "arity", &cases, &input).await;

    for ((case, expression, account), described) in rows.iter().zip(settled) {
        let expected = threw_coded(expression, account);
        assert_eq!(
            (
                described.get("status").and_then(Value::as_str),
                described.get("error").and_then(Value::as_str),
                described.get("cause").and_then(Value::as_str),
            ),
            (
                Some("FAILED"),
                Some(QUERY_EVALUATION_ERROR),
                Some(expected.as_str()),
            ),
            "case {case:?}: expected the execution to fail with {expected:?}, got {described:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// Rule 3: the account a failed evaluation carries
// ---------------------------------------------------------------------------

/// The cause of a failed evaluation carries the language's own account of the failure: its
/// message as the language words it, with every number it substitutes written as a JSON
/// number, and the language's own sentence for a recursion that does not terminate.
///
/// The rows vary along the failure's own class — a value outside the range a function is
/// defined over, a result no JSON number holds, a recursion that does not terminate — and,
/// inside each, along the figures the message substitutes.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_cause_carries_the_account_the_language_words() {
    /// The language's own sentence for a recursion that does not terminate, which it
    /// carries no error code for — so the diagnosis runs into it with a colon rather than
    /// opening a clause of its own with a code.
    const STACK_OVERFLOW: &str = "Stack overflow error: Check for non-terminating recursive \
                                  function. Consider rewriting as tail-recursive";

    // (case, the expression, the account the cause ends with, whether the language states
    //  that failure by an error code of its own)
    let rows: [(&str, &str, &str, bool); 6] = [
        (
            "a base below the least the language writes a number in",
            "$formatBase($states.input.amount, 1)",
            "D3100: The radix of the formatBase function must be between 2 and 36.  It was \
             given 1",
            true,
        ),
        (
            "a base above the most it writes one in",
            "$formatBase($states.input.amount, 37)",
            "D3100: The radix of the formatBase function must be between 2 and 36.  It was \
             given 37",
            true,
        ),
        (
            "a power of a whole base no JSON number holds",
            "$power(-8, 0.5)",
            "D3061: The power function has resulted in a value that cannot be represented as \
             a JSON number: base=-8, exponent=0.5",
            true,
        ),
        (
            "a power of two whole figures",
            "$power(10, 400)",
            "D3061: The power function has resulted in a value that cannot be represented as \
             a JSON number: base=10, exponent=400",
            true,
        ),
        (
            "a recursion that is not tail-recursive",
            "( $f := function($n) { $n = 0 ? 0 : 1 + $f($n - 1) }; $f($states.input.depth) )",
            STACK_OVERFLOW,
            false,
        ),
        (
            "the same recursion driven deeper",
            "( $f := function($n) { $n = 0 ? 0 : 1 + $f($n - 1) }; $f(500) )",
            STACK_OVERFLOW,
            false,
        ),
    ];

    let emulator = Emulator::new();
    let input = json!({ "amount": 255, "depth": 100 }).to_string();
    let cases: Vec<(&str, &str)> = rows
        .iter()
        .map(|(case, expression, _, _)| (*case, *expression))
        .collect();
    let settled = settled_rows(&emulator, "account", &cases, &input).await;

    for ((case, expression, account, coded), described) in rows.iter().zip(settled) {
        let expected = match coded {
            true => threw_coded(expression, account),
            false => threw_worded(expression, account),
        };
        assert_eq!(
            (
                described.get("status").and_then(Value::as_str),
                described.get("error").and_then(Value::as_str),
                described.get("cause").and_then(Value::as_str),
            ),
            (
                Some("FAILED"),
                Some(QUERY_EVALUATION_ERROR),
                Some(expected.as_str()),
            ),
            "case {case:?}: expected the execution to fail with {expected:?}, got {described:?}"
        );
    }

    // And the TAIL-recursive form of the same computation, which the account above asks a
    // caller to rewrite into: it computes its value rather than overflowing, so the rows
    // above are about the recursion and not about the depth the expression counts to.
    let machine = create_machine(
        &emulator,
        "account-tail",
        &definition(
            "( $f := function($n, $c) { $n = 0 ? $c : $f($n - 1, $c + 1) }; \
             $f($states.input.depth, 0) )",
        ),
    )
    .await;
    let execution = start_execution(&emulator, &machine, "only", &input).await;
    let described = settled_execution(&emulator, "the tail-recursive form", &execution).await;
    assert_eq!(
        described.get("status").and_then(Value::as_str),
        Some("SUCCEEDED"),
        "the tail-recursive form is expected to compute its value, got {described:?}"
    );
    let produced = output_of(&described);
    let wanted = json!({ MEMBER: 100 });
    assert_eq!(
        produced, wanted,
        "the tail-recursive form is expected to put out {wanted}, got {produced}"
    );
}

// ---------------------------------------------------------------------------
// Rule 4: the event a Map state writes for having failed
// ---------------------------------------------------------------------------

/// The name of the `Map` state the rows below run.
const MAP_STATE: &str = "Fan";

/// A definition of one inline `Map` state whose own concurrency bound and tolerated-failure
/// members are written as JSONata expressions over the execution's input.
fn map_definition(members: &Value) -> String {
    let mut state = json!({
        "Type": "Map",
        "Items": "{% $states.input.items %}",
        "ItemProcessor": {
            "ProcessorConfig": { "Mode": "INLINE" },
            "StartAt": "Hold",
            "States": { "Hold": { "Type": "Pass", "End": true } },
        },
        "End": true,
    });
    let written = state.as_object_mut().expect("the state is an object");
    for (member, value) in members.as_object().expect("the members are an object") {
        written.insert(member.clone(), value.clone());
    }
    json!({
        "QueryLanguage": "JSONata",
        "StartAt": MAP_STATE,
        "States": { MAP_STATE: state },
    })
    .to_string()
}

/// A `Map` state whose own field could not be read fails under the error an expression
/// that could not be evaluated carries and records the event a `Map` state writes for
/// having FAILED, with the event the field's own evaluation failure writes in front of it.
///
/// The rows vary along WHICH of the state's own fields could not be read and along what is
/// wrong with what it resolved to — a value of another type, a negative count, a fraction,
/// a figure past the range the member publishes — so what the history shows is the state
/// recording its failure and not one field or one figure.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_map_state_that_fails_on_its_own_field_records_its_failure() {
    /// What the history of such a failure holds, in order: the execution started, the
    /// state was entered, the field's own expression failed, the state failed and the
    /// execution failed with it.
    const EXPECTED: [&str; 5] = [
        "ExecutionStarted",
        "MapStateEntered",
        "EvaluationFailed",
        "MapStateFailed",
        "ExecutionFailed",
    ];

    // (case, the state's own members, the input the figure is read out of, the diagnosis
    //  the cause ends with)
    let rows: [(&str, Value, Value, &str); 5] = [
        (
            "a concurrency bound that is no number at all",
            json!({ "MaxConcurrency": "{% $states.input.mc %}" }),
            json!({ "items": [1, 2], "mc": "two" }),
            "returned an unexpected result type. Expected 'number', but was 'string' for \
             value: \"two\"",
        ),
        (
            "a negative concurrency bound",
            json!({ "MaxConcurrency": "{% $states.input.mc %}" }),
            json!({ "items": [1, 2], "mc": -1 }),
            "MaxConcurrency cannot be negative but was: -1",
        ),
        (
            "a concurrency bound carrying a fraction",
            json!({ "MaxConcurrency": "{% $states.input.mc %}" }),
            json!({ "items": [1, 2], "mc": 1.5 }),
            "The MaxConcurrency field cannot be parsed as an integer: 1.5",
        ),
        (
            "a tolerated-failure count that is no number",
            json!({ "ToleratedFailureCount": "{% $states.input.tolerated %}" }),
            json!({ "items": [1, 2], "tolerated": "none" }),
            "returned an unexpected result type. Expected 'number', but was 'string' for \
             value: \"none\"",
        ),
        (
            "a tolerated-failure percentage past the range the member publishes",
            json!({ "ToleratedFailurePercentage": "{% $states.input.tolerated %}" }),
            json!({ "items": [1, 2], "tolerated": 101 }),
            "ToleratedFailurePercentage must be between 0 and 100.",
        ),
    ];

    let emulator = Emulator::new();
    let mut started = Vec::with_capacity(rows.len());
    for (index, (_, members, input, _)) in rows.iter().enumerate() {
        let machine = create_machine(
            &emulator,
            &format!("map-own-field-{index}"),
            &map_definition(members),
        )
        .await;
        started.push(
            start_execution(&emulator, &machine, "only", &input.to_string()).await,
        );
    }

    for ((case, _, _, diagnosis), execution) in rows.iter().zip(started) {
        let described = settled_execution(&emulator, case, &execution).await;
        assert_eq!(
            (
                described.get("status").and_then(Value::as_str),
                described.get("error").and_then(Value::as_str),
            ),
            (Some("FAILED"), Some(QUERY_EVALUATION_ERROR)),
            "case {case:?}: expected the execution to fail with \
             {QUERY_EVALUATION_ERROR}, got {described:?}"
        );
        // The cause names the state and the event it was entered at, then the diagnosis of
        // the member that could not be read.
        let cause = string(&described, "cause");
        let opening = format!(
            "An error occurred while executing the state '{MAP_STATE}' (entered at the event \
             id #{ENTERED_AT}). "
        );
        assert!(
            cause.starts_with(&opening) && cause.ends_with(diagnosis),
            "case {case:?}: expected a cause opening {opening:?} and ending {diagnosis:?}, \
             got {cause:?}"
        );
        let events = history(&emulator, &execution, json!({})).await;
        let kinds: Vec<&str> = events
            .iter()
            .filter_map(|event| event.get("type").and_then(Value::as_str))
            .collect();
        assert_eq!(
            kinds,
            EXPECTED.to_vec(),
            "case {case:?}: expected the history {EXPECTED:?}, got {kinds:?}"
        );
    }
}
