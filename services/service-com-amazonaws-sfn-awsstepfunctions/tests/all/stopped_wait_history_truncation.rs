// SPDX-License-Identifier: CC0-1.0

//! What a `StopExecution` leaves in the history of an execution it caught parked in a
//! top-level `Wait` state, read back the way a client reads it: `GetExecutionHistory`
//! forwards (`reverseOrder=false`), page by page, through the production router.
//!
//! RULE: the history of an execution a stop ended is TRUNCATED at the state the run was
//! still inside — that state is entered and never left, no per-state abort event of any
//! kind is recorded for it, and no state the run had not reached is entered at all — so
//! the execution-level `ExecutionAborted` is the only abort such a history holds, and the
//! events before the interrupted state are exactly the ones the run had already
//! finished.
//!
//! The rows differ along what the rule generalises over: whether the interrupted `Wait`
//! has a `Next` successor at all and what kind of state that successor is, which states
//! the run had already finished before it reached the `Wait` (none, a `Pass`, a
//! `Choice`), how the `Wait`'s span is written (`Seconds`, and `SecondsPath` read from
//! the input), and how long that span is. Every row's span is far longer than this suite
//! runs, so each run really is parked at the `Wait` when the stop reaches it.
//!
//! Beside the history, each row asserts what the same stop reports elsewhere: the caller's
//! `error` and `cause` come back from `DescribeExecution` with no `output` member, and a
//! second stop of the now-terminal execution rewrites neither of them, moves no
//! `stopDate` and appends nothing.
//!
//! Nothing here waits a fixed span: every wait is for a CONDITION — the `Wait` state being
//! entered, the execution leaving `RUNNING` — with a generous deadline as a backstop.
//!
//! The harness (`Emulator`, `create_machine`, `start_execution`, `describe_execution`,
//! `settled_execution`) is the one `state_machine_lifecycle` builds; `tests/all/main.rs`
//! picks every suite of this target up, so each is reached through `crate::<suite>`.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::state_machine_lifecycle::{
    create_machine, describe_execution, settled_execution, start_execution, Emulator,
};

/// The event types this suite expects, spelled out here rather than imported from the
/// implementation, so a wrong constant in the service cannot make a row pass.
const EXECUTION_STARTED: &str = "ExecutionStarted";
const EXECUTION_ABORTED: &str = "ExecutionAborted";
const WAIT_STATE_ENTERED: &str = "WaitStateEntered";
const WAIT_STATE_EXITED: &str = "WaitStateExited";
const PASS_STATE_ENTERED: &str = "PassStateEntered";
const PASS_STATE_EXITED: &str = "PassStateExited";
const CHOICE_STATE_ENTERED: &str = "ChoiceStateEntered";
const CHOICE_STATE_EXITED: &str = "ChoiceStateExited";

/// The suffix of every `<Type>StateAborted` event type `HistoryEventType` models, which is
/// what makes the whole set of them readable off a history: a stopped execution's history
/// holds none of them.
const STATE_ABORTED_SUFFIX: &str = "StateAborted";

/// The statuses an execution reports before and after the stop.
const RUNNING: &str = "RUNNING";
const ABORTED: &str = "ABORTED";

/// The `error` and `cause` the first stop names, and the ones a second stop names so a
/// rewrite would be visible.
const FIRST_ERROR: &str = "OperatorAbort";
const FIRST_CAUSE: &str = "stopped by the reconciliation operator";
const SECOND_ERROR: &str = "SecondAbort";
const SECOND_CAUSE: &str = "stopped again, after the execution was already terminal";

/// How many events one page of the forward read carries, small enough that every row's
/// history is read over more than one page.
const PAGE: u64 = 2;

/// The most pages one read follows, a backstop against a cursor that never ends rather
/// than a bound the service publishes.
const MAX_PAGES: usize = 64;

/// How long a wait for a condition may take, and how often it looks again. Generous: the
/// deadline is a backstop against something that never happens, not a measurement.
const PATIENCE: Duration = Duration::from_secs(90);
const LOOK: Duration = Duration::from_millis(25);

/// One row: a definition whose run parks in a `Wait`, and what the stop of it must leave.
struct Row {
    case: &'static str,
    definition: Value,
    input: Value,
    /// The name of the `Wait` state the stop catches: entered, and never left.
    held: &'static str,
    /// Every event type the stopped execution's history holds, in the order a forward
    /// read reports them.
    expected: &'static [&'static str],
    /// The states the run had not reached when the stop caught it: never entered.
    never_entered: &'static [&'static str],
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a Wait whose Next is a Succeed state",
            definition: json!({
                "StartAt": "HoldForOperator",
                "States": {
                    "HoldForOperator": {
                        "Type": "Wait",
                        "Seconds": 120,
                        "Next": "TaskSucceeded",
                    },
                    "TaskSucceeded": { "Type": "Succeed" },
                },
            }),
            input: json!({}),
            held: "HoldForOperator",
            expected: &[EXECUTION_STARTED, WAIT_STATE_ENTERED, EXECUTION_ABORTED],
            never_entered: &["TaskSucceeded"],
        },
        Row {
            case: "a Wait that ends the definition, so there is no successor at all",
            definition: json!({
                "StartAt": "Hold",
                "States": {
                    "Hold": { "Type": "Wait", "Seconds": 45, "End": true },
                },
            }),
            input: json!({}),
            held: "Hold",
            expected: &[EXECUTION_STARTED, WAIT_STATE_ENTERED, EXECUTION_ABORTED],
            never_entered: &[],
        },
        Row {
            case: "a Pass finished before the Wait, and a Pass after it the run never reaches",
            definition: json!({
                "StartAt": "Prime",
                "States": {
                    "Prime": { "Type": "Pass", "Result": { "ready": true }, "Next": "Hold" },
                    "Hold": { "Type": "Wait", "Seconds": 300, "Next": "After" },
                    "After": { "Type": "Pass", "End": true },
                },
            }),
            input: json!({}),
            held: "Hold",
            expected: &[
                EXECUTION_STARTED,
                PASS_STATE_ENTERED,
                PASS_STATE_EXITED,
                WAIT_STATE_ENTERED,
                EXECUTION_ABORTED,
            ],
            never_entered: &["After"],
        },
        Row {
            case: "a Choice routing into a Wait whose span is read from the input",
            definition: json!({
                "StartAt": "Pick",
                "States": {
                    "Pick": {
                        "Type": "Choice",
                        "Choices": [{
                            "Variable": "$.route",
                            "StringEquals": "hold",
                            "Next": "Hold",
                        }],
                        "Default": "Done",
                    },
                    "Hold": { "Type": "Wait", "SecondsPath": "$.seconds", "Next": "Done" },
                    "Done": { "Type": "Succeed" },
                },
            }),
            input: json!({ "route": "hold", "seconds": 240 }),
            held: "Hold",
            expected: &[
                EXECUTION_STARTED,
                CHOICE_STATE_ENTERED,
                CHOICE_STATE_EXITED,
                WAIT_STATE_ENTERED,
                EXECUTION_ABORTED,
            ],
            never_entered: &["Done"],
        },
    ]
}

/// Every event of `execution_arn`'s history, read forwards one small page at a time and
/// following `nextToken` to the end — the way a client that pages through a history reads
/// it.
async fn paged_history(emulator: &Emulator, case: &str, execution_arn: &str) -> Vec<Value> {
    let mut events: Vec<Value> = Vec::new();
    let mut token: Option<String> = None;
    for _page in 0..MAX_PAGES {
        let mut request = json!({
            "executionArn": execution_arn,
            "reverseOrder": false,
            "maxResults": PAGE,
        });
        if let Some(token) = token.as_deref() {
            request
                .as_object_mut()
                .expect("the request is an object")
                .insert("nextToken".to_string(), json!(token));
        }
        let answered = emulator.ok("GetExecutionHistory", &request).await;
        let page = answered
            .get("events")
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("case {case:?}: expected an events list, got {answered:?}"));
        events.extend(page.iter().cloned());
        match answered.get("nextToken").and_then(Value::as_str) {
            Some(next) => token = Some(next.to_string()),
            None => return events,
        }
    }
    panic!("case {case:?}: the forward read never reached the end of {execution_arn}");
}

/// The `type` of each event, in the order the history reports them.
fn types(events: &[Value]) -> Vec<String> {
    events
        .iter()
        .filter_map(|event| event.get("type").and_then(Value::as_str))
        .map(str::to_string)
        .collect()
}

/// The name of every state `events` reports as ENTERED, and of every one it reports as
/// LEFT: `HistoryEvent` carries a detail structure for each, whose `name` member is the
/// state's own name (`smithy_query(query="shape",shape="HistoryEvent")`).
fn entered_and_left(events: &[Value]) -> (Vec<String>, Vec<String>) {
    let named = |member: &str| -> Vec<String> {
        events
            .iter()
            .filter_map(|event| event.get(member))
            .filter_map(|details| details.get("name").and_then(Value::as_str))
            .map(str::to_string)
            .collect()
    };
    (
        named("stateEnteredEventDetails"),
        named("stateExitedEventDetails"),
    )
}

/// Look at the history again until it reports the `Wait` state as entered, which is what
/// says the run really is parked inside it.
async fn parked_in_the_wait(emulator: &Emulator, case: &str, execution_arn: &str) {
    let deadline = Instant::now() + PATIENCE;
    loop {
        let events = paged_history(emulator, case, execution_arn).await;
        if types(&events).iter().any(|seen| seen == WAIT_STATE_ENTERED) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {execution_arn} to enter its Wait state, last saw \
             {:?}",
            types(&events)
        );
        ::tokio::time::sleep(LOOK).await;
    }
}

/// Assert that `events` are ONE unbroken series: numbered from 1, each naming the one
/// before it, so arithmetic over the ids and the `previousEventId` chain reads the same
/// history the types do.
fn numbered_unbroken(events: &[Value], case: &str) {
    let ids: Vec<i64> = events
        .iter()
        .filter_map(|event| event.get("id").and_then(Value::as_i64))
        .collect();
    let expected: Vec<i64> = (1..=i64::try_from(events.len()).unwrap_or(0)).collect();
    assert_eq!(
        ids, expected,
        "case {case:?}: expected one unbroken series of event ids, got {ids:?}"
    );
    for pair in events.windows(2) {
        let [before, after] = pair else { continue };
        // The event after an `ExecutionStarted` names the sentinel the service reports
        // for "no previous event" rather than that event.
        if before.get("type").and_then(Value::as_str) == Some(EXECUTION_STARTED) {
            continue;
        }
        assert_eq!(
            after.get("previousEventId").and_then(Value::as_i64),
            before.get("id").and_then(Value::as_i64),
            "case {case:?}: expected {after:?} to name {before:?} as its predecessor"
        );
    }
}

/// A stop that catches a run parked in a `Wait` truncates the history at that state: the
/// `Wait` is entered and never left, nothing of its own is recorded for it, the states
/// after it are never entered, and the execution's own `ExecutionAborted` is the only
/// abort the history holds.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_stop_inside_a_wait_truncates_the_history_at_that_state() {
    let emulator = Emulator::new();
    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let name = format!("stopped-in-wait-{index}");
        let machine = create_machine(&emulator, &name, &row.definition.to_string()).await;
        let execution =
            start_execution(&emulator, &machine, "only", &row.input.to_string()).await;

        // The run really is parked: its `Wait` is entered, and the span it asks for is far
        // longer than this suite runs, so nothing but the stop below can end it.
        parked_in_the_wait(&emulator, case, &execution).await;
        let running = describe_execution(&emulator, &execution).await;
        assert_eq!(
            running.get("status").and_then(Value::as_str),
            Some(RUNNING),
            "case {case:?}: expected the run to be {RUNNING} before it is stopped, got {running:?}"
        );

        let stopped = emulator
            .ok(
                "StopExecution",
                &json!({
                    "executionArn": execution,
                    "error": FIRST_ERROR,
                    "cause": FIRST_CAUSE,
                }),
            )
            .await;
        let stop_date = stopped.get("stopDate").cloned();
        assert!(
            stop_date.is_some(),
            "case {case:?}: expected the stop to report a stopDate, got {stopped:?}"
        );

        // The execution reports the stop: the caller's own error and cause, and no output
        // — a run that was stopped reached none.
        let described = settled_execution(&emulator, case, &execution).await;
        assert_eq!(
            (
                described.get("status").and_then(Value::as_str),
                described.get("error").and_then(Value::as_str),
                described.get("cause").and_then(Value::as_str),
                described.get("output"),
            ),
            (Some(ABORTED), Some(FIRST_ERROR), Some(FIRST_CAUSE), None),
            "case {case:?}: expected the stop's own error and cause with no output, got \
             {described:?}"
        );

        // The history is exactly the events the run had finished, the entry of the state
        // it was inside, and the end of the execution itself.
        let events = paged_history(&emulator, case, &execution).await;
        let reported = types(&events);
        assert_eq!(
            reported, row.expected,
            "case {case:?}: expected the history {:?}, got {reported:?}",
            row.expected
        );
        numbered_unbroken(&events, case);
        let per_state_aborts: Vec<&String> = reported
            .iter()
            .filter(|seen| seen.ends_with(STATE_ABORTED_SUFFIX))
            .collect();
        assert!(
            per_state_aborts.is_empty(),
            "case {case:?}: expected the stop to record no per-state abort, got \
             {per_state_aborts:?} in {reported:?}"
        );
        assert!(
            !reported.iter().any(|seen| seen == WAIT_STATE_EXITED),
            "case {case:?}: expected the interrupted Wait never to be left, got {reported:?}"
        );

        // The state the stop caught was entered and never left, and no state the run had
        // not reached was entered at all.
        let (entered, left) = entered_and_left(&events);
        assert!(
            entered.contains(&row.held.to_string()) && !left.contains(&row.held.to_string()),
            "case {case:?}: expected {:?} entered and never left, got entered {entered:?} and \
             left {left:?}",
            row.held
        );
        for state in row.never_entered {
            assert!(
                !entered.contains(&(*state).to_string()),
                "case {case:?}: expected {state:?} never to be entered, got {entered:?}"
            );
        }

        // A second stop of the now-terminal execution is a no-op: it answers the same
        // stopDate, rewrites neither the error nor the cause, and appends nothing.
        let again = emulator
            .ok(
                "StopExecution",
                &json!({
                    "executionArn": execution,
                    "error": SECOND_ERROR,
                    "cause": SECOND_CAUSE,
                }),
            )
            .await;
        assert_eq!(
            again.get("stopDate").cloned(),
            stop_date,
            "case {case:?}: expected the second stop to answer the first stopDate, got {again:?}"
        );
        let after = describe_execution(&emulator, &execution).await;
        assert_eq!(
            (
                after.get("status").and_then(Value::as_str),
                after.get("error").and_then(Value::as_str),
                after.get("cause").and_then(Value::as_str),
                after.get("stopDate").cloned(),
            ),
            (
                Some(ABORTED),
                Some(FIRST_ERROR),
                Some(FIRST_CAUSE),
                described.get("stopDate").cloned(),
            ),
            "case {case:?}: expected the second stop to change nothing, got {after:?} after \
             {described:?}"
        );
        let unchanged = types(&paged_history(&emulator, case, &execution).await);
        assert_eq!(
            unchanged, reported,
            "case {case:?}: expected the second stop to append nothing, got {unchanged:?}"
        );
    }
}
