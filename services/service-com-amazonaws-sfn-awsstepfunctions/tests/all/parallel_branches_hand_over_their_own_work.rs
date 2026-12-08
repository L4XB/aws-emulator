// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for a `Parallel` state SEVERAL of whose branches reach work that is
//! answered from outside the execution, driven over this service's own wire protocol
//! (`awsJson1_0`, `POST /` with `X-Amz-Target: AWSStepFunctions.<Operation>`) through the
//! production `MultiServiceRouter`.
//!
//! RULE: the branches of a `Parallel` state run concurrently, so EVERY branch that enters a
//! `Task` state naming an activity schedules that state's task as it enters it, whatever a
//! sibling branch is doing: the execution is then waiting at one task per such branch, each
//! claimable by a worker polling its own activity and settled by its own `taskToken`, and
//! the state produces its gathered result — one element per branch, in branch order — only
//! once every one of those tasks has been answered.
//!
//! The rows differ along what the rule generalises over: HOW MANY branches hand work over
//! (two, and three beside a branch that finishes at once), the ORDER the workers answer
//! them in (branch order, and reversed, so no row turns on the order the walk lists them
//! in), and HOW DEEP the handing-over branches are nested (a `Parallel`, and a `Parallel`
//! inside a `Parallel` branch).
//!
//! The last test reads the emulator's OWN bound on that concurrency — how many units of
//! work one execution may have handed over at once — which the nesting above is what can
//! reach: a definition asking for more than the bound allows fails at the state that would
//! have gone past it instead of handing the work over.
//!
//! The harness (`Emulator`, `create_machine`, `start_execution`, `describe_execution`,
//! `string`) is the one `state_machine_lifecycle` builds and the activity helpers are
//! `activity_tasks`'; `tests/all/main.rs` picks every suite of this target up, so each is
//! reached through `crate::<suite>`.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::activity_tasks::{claimed, create_activity};
use crate::state_machine_lifecycle::{
    create_machine, describe_execution, start_execution, string, Emulator,
};

/// How long a poll waits for the status the clock owes before giving up.
///
/// Generous: what the loop waits for is the CONDITION, so no row turns on how fast this
/// host runs.
const PATIENCE: Duration = Duration::from_secs(90);

/// How long one poll pauses between two looks.
const POLL_PAUSE: Duration = Duration::from_millis(25);

/// The result the branch that does NOT hand anything over produces, so a row can show that
/// a branch which finished keeps what it produced while its siblings wait.
const FAST_RESULT: &str = "fast";

/// One branch of a row: either it hands its work to a worker polling the activity at
/// `position` in the row's activity list, or it finishes at once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Branch {
    /// A `Task` state naming the row's activity at this position.
    HandsOver(usize),
    /// A `Pass` state, which produces [`FAST_RESULT`] and ends.
    Finishes,
}

/// One row: how the branches are laid out, how deep they are nested, and the order the
/// workers answer the handed-over tasks in (by activity position).
struct Row {
    case: &'static str,
    branches: &'static [Branch],
    /// Whether each handing-over branch is wrapped in a `Parallel` of its own, so the
    /// task's own frames name two levels rather than one.
    nested: bool,
    answer_order: &'static [usize],
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "two branches hand over and are answered in branch order",
            branches: &[Branch::HandsOver(0), Branch::HandsOver(1)],
            nested: false,
            answer_order: &[0, 1],
        },
        Row {
            case: "two branches hand over and are answered in reverse order",
            branches: &[Branch::HandsOver(0), Branch::HandsOver(1)],
            nested: false,
            answer_order: &[1, 0],
        },
        Row {
            case: "three branches hand over beside one that finishes at once",
            branches: &[
                Branch::HandsOver(0),
                Branch::Finishes,
                Branch::HandsOver(1),
                Branch::HandsOver(2),
            ],
            nested: false,
            answer_order: &[2, 0, 1],
        },
        Row {
            case: "each handing-over branch is a Parallel of its own, two levels down",
            branches: &[Branch::HandsOver(0), Branch::HandsOver(1)],
            nested: true,
            answer_order: &[1, 0],
        },
    ]
}

impl Row {
    /// The activity positions this row's branches hand work over at.
    fn handed_over(&self) -> Vec<usize> {
        self.branches
            .iter()
            .filter_map(|branch| match branch {
                Branch::HandsOver(position) => Some(*position),
                Branch::Finishes => None,
            })
            .collect()
    }

    /// The output the execution must end with: one element per branch, in BRANCH order —
    /// what each worker reported for the branch that handed over, and [`FAST_RESULT`] for
    /// the branch that finished at once.
    fn output(&self) -> Value {
        Value::Array(
            self.branches
                .iter()
                .map(|branch| match branch {
                    Branch::HandsOver(position) => reported(*position),
                    Branch::Finishes => json!(FAST_RESULT),
                })
                .collect(),
        )
    }
}

/// What the worker holding the task of the activity at `position` reports.
fn reported(position: usize) -> Value {
    json!({ "worker": position })
}

/// The state machine one handing-over branch runs: a `Task` state naming `activity`.
fn handing_over(activity: &str) -> Value {
    json!({
        "StartAt": "Waits",
        "States": { "Waits": { "Type": "Task", "Resource": activity, "End": true } },
    })
}

/// That branch wrapped in a `Parallel` of its own, whose `OutputPath` unwraps the
/// one-branch array so the document the branch produces is the same at either depth.
///
/// Its state name differs per position, because "state names must be unique within the
/// scope of the whole state machine".
fn nested_handing_over(activity: &str, position: usize) -> Value {
    json!({
        "StartAt": format!("Nested{position}"),
        "States": {
            format!("Nested{position}"): {
                "Type": "Parallel",
                "Branches": [handing_over(activity)],
                "OutputPath": "$[0]",
                "End": true,
            }
        },
    })
}

/// A branch that finishes at once.
fn finishing() -> Value {
    json!({
        "StartAt": "Fast",
        "States": { "Fast": { "Type": "Pass", "Result": FAST_RESULT, "End": true } },
    })
}

/// The definition a row runs: one `Parallel` over the branches the row lays out.
fn definition(activities: &[String], row: &Row) -> String {
    let branches: Vec<Value> = row
        .branches
        .iter()
        .map(|branch| match branch {
            Branch::HandsOver(position) => {
                let activity = &activities[*position];
                match row.nested {
                    true => nested_handing_over(activity, *position),
                    false => handing_over(activity),
                }
            }
            Branch::Finishes => finishing(),
        })
        .collect();
    json!({
        "StartAt": "Fan",
        "States": { "Fan": { "Type": "Parallel", "Branches": branches, "End": true } },
    })
    .to_string()
}

/// Describe `execution` until it reports `status`, and answer what it then said.
async fn reported_as(emulator: &Emulator, case: &str, execution: &str, status: &str) -> Value {
    let deadline = Instant::now() + PATIENCE;
    loop {
        let described = describe_execution(emulator, execution).await;
        if described.get("status").and_then(Value::as_str) == Some(status) {
            return described;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {execution} to report {status}, got {described:?}"
        );
        ::tokio::time::sleep(POLL_PAUSE).await;
    }
}

/// Every branch of a `Parallel` that reaches an activity `Task` state hands that state's
/// task to a worker of its own, and the state's gathered result is produced once every one
/// of those tasks has been answered.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn every_branch_of_a_parallel_hands_its_own_task_to_a_worker() {
    let emulator = Emulator::new();
    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let handed_over = row.handed_over();
        let mut activities: Vec<String> = Vec::new();
        for position in 0..=handed_over.iter().copied().max().unwrap_or(0) {
            activities.push(create_activity(&emulator, &format!("fan-{index}-{position}")).await);
        }
        let name = format!("fan-{index}");
        let machine = create_machine(&emulator, &name, &definition(&activities, &row)).await;
        let execution = start_execution(&emulator, &machine, "only", "{}").await;

        // Every handing-over branch really scheduled its own task, under its own activity:
        // a worker polling each is handed a token and the state's effective input. Each
        // poll is a long poll that answers as soon as a task is available, so a poll that
        // had to wait out its whole window would answer no task at all.
        let mut tokens: Vec<(usize, String)> = Vec::new();
        for position in &handed_over {
            let worker = format!("worker-{position}");
            let (token, input) =
                claimed(&emulator, case, &activities[*position], Some(&worker)).await;
            assert_eq!(
                input,
                json!({}),
                "case {case:?}: expected the state's effective input on the task of activity \
                 {position}, got {input:?}"
            );
            tokens.push((*position, token));
        }

        // While any of them is outstanding the execution has reached no outcome at all.
        let waiting = describe_execution(&emulator, &execution).await;
        assert_eq!(
            waiting.get("status").and_then(Value::as_str),
            Some("RUNNING"),
            "case {case:?}: expected the execution to wait at its tasks, got {waiting:?}"
        );

        // The workers answer in the row's own order, and the execution stays RUNNING until
        // the last of them has: a branch whose task is still outstanding has produced
        // nothing, so the state has no result.
        let last = row.answer_order.len().saturating_sub(1);
        for (answered, position) in row.answer_order.iter().copied().enumerate() {
            let token = tokens
                .iter()
                .find(|(claimed, _)| *claimed == position)
                .map(|(_, token)| token.clone())
                .unwrap_or_else(|| {
                    panic!("case {case:?}: expected a claimed task for activity {position}")
                });
            emulator
                .ok(
                    "SendTaskSuccess",
                    &json!({
                        "taskToken": token,
                        "output": reported(position).to_string(),
                    }),
                )
                .await;
            if answered < last {
                let still = describe_execution(&emulator, &execution).await;
                assert_eq!(
                    still.get("status").and_then(Value::as_str),
                    Some("RUNNING"),
                    "case {case:?}: expected the execution to wait for the branches still \
                     outstanding after answering activity {position}, got {still:?}"
                );
            }
        }

        // And the gathered result is one element per branch, in BRANCH order: what each
        // worker reported, beside what the branch that finished at once produced.
        let ended = reported_as(&emulator, case, &execution, "SUCCEEDED").await;
        let output: Value =
            serde_json::from_str(&string(&ended, "output")).unwrap_or_else(|why| {
                panic!("case {case:?}: expected JSON output, got {why} for {ended:?}")
            });
        assert_eq!(
            output,
            row.output(),
            "case {case:?}: expected the Parallel to put out {}, got {output:?}",
            row.output()
        );
        assert!(
            ended.get("error").is_none_or(Value::is_null),
            "case {case:?}: expected no error on a run every branch of which succeeded, got \
             {ended:?}"
        );
    }
}

/// The history of such a run reports EACH branch's task once — scheduled, taken by its own
/// worker and answered — in ONE unbroken series of event ids, and enters the `Parallel`
/// only once however many answers continued the execution.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn each_branch_task_is_reported_once_in_one_unbroken_history() {
    let emulator = Emulator::new();
    let case = "two branches each handing over to a worker of its own";
    let row = Row {
        case,
        branches: &[Branch::HandsOver(0), Branch::HandsOver(1)],
        nested: false,
        answer_order: &[1, 0],
    };
    let activities = vec![
        create_activity(&emulator, "fan-history-0").await,
        create_activity(&emulator, "fan-history-1").await,
    ];
    let machine = create_machine(&emulator, "fan-history", &definition(&activities, &row)).await;
    let execution = start_execution(&emulator, &machine, "only", "{}").await;

    let mut tokens: Vec<String> = Vec::new();
    for (position, activity) in activities.iter().enumerate() {
        let worker = format!("worker-{position}");
        let (token, _input) = claimed(&emulator, case, activity, Some(&worker)).await;
        tokens.push(token);
    }
    for position in row.answer_order.iter().copied() {
        emulator
            .ok(
                "SendTaskSuccess",
                &json!({
                    "taskToken": &tokens[position],
                    "output": reported(position).to_string(),
                }),
            )
            .await;
    }
    reported_as(&emulator, case, &execution, "SUCCEEDED").await;

    let history = emulator
        .ok(
            "GetExecutionHistory",
            &json!({ "executionArn": execution, "maxResults": 200 }),
        )
        .await;
    let events = history
        .get("events")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: expected a history, got {history:?}"))
        .clone();
    let types: Vec<&str> = events
        .iter()
        .filter_map(|event| event.get("type").and_then(Value::as_str))
        .collect();
    let counted = |kind: &str| types.iter().filter(|seen| **seen == kind).count();
    // One per branch that handed over: scheduled once, claimed once, answered once.
    for (kind, expected) in [
        ("ActivityScheduled", 2),
        ("ActivityStarted", 2),
        ("ActivitySucceeded", 2),
        ("ParallelStateEntered", 1),
        ("ParallelStateExited", 1),
    ] {
        assert_eq!(
            counted(kind),
            expected,
            "case {case:?}: expected exactly {expected} {kind} event(s), got {types:?}"
        );
    }
    // Each scheduling event names the activity its OWN branch handed work to.
    let scheduled: Vec<&str> = events
        .iter()
        .filter(|event| event.get("type").and_then(Value::as_str) == Some("ActivityScheduled"))
        .filter_map(|event| {
            event
                .get("activityScheduledEventDetails")
                .and_then(|details| details.get("resource"))
                .and_then(Value::as_str)
        })
        .collect();
    for activity in &activities {
        assert!(
            scheduled.contains(&activity.as_str()),
            "case {case:?}: expected a scheduling event naming {activity}, got {scheduled:?}"
        );
    }
    // And each claim names the worker that took it.
    let workers: Vec<&str> = events
        .iter()
        .filter(|event| event.get("type").and_then(Value::as_str) == Some("ActivityStarted"))
        .filter_map(|event| {
            event
                .get("activityStartedEventDetails")
                .and_then(|details| details.get("workerName"))
                .and_then(Value::as_str)
        })
        .collect();
    for position in 0..activities.len() {
        let worker = format!("worker-{position}");
        assert!(
            workers.contains(&worker.as_str()),
            "case {case:?}: expected a claim naming {worker}, got {workers:?}"
        );
    }
    // The ids are one unbroken series, and every event names the one before it.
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
        // An `ExecutionStarted` is no predecessor: the event after it reports the sentinel
        // this service reports for "no previous event".
        if before.get("type").and_then(Value::as_str) == Some("ExecutionStarted") {
            continue;
        }
        assert_eq!(
            after.get("previousEventId").and_then(Value::as_i64),
            before.get("id").and_then(Value::as_i64),
            "case {case:?}: expected {after:?} to name {before:?} as its predecessor"
        );
    }
}

/// How many units of work one execution may have handed over at once, as
/// `crate::state::asl::MAX_OUTSTANDING_WORK` states it. Spelled out here rather than
/// imported, so the bound a client can really reach is what these rows read.
const MAX_OUTSTANDING_WORK: usize = 64;

/// A `Parallel` of `branches` branches, each one `Task` state naming `activity`.
///
/// Several `Task` states may name the SAME activity — a `Resource` names the queue, not a
/// state — so one activity is enough to drive any number of concurrent tasks, and each
/// branch's state carries a name of its own, as "state names must be unique within the scope
/// of the whole state machine".
fn fan_of(activity: &str, label: &str, branches: usize) -> Value {
    let branches: Vec<Value> = (0..branches)
        .map(|index| {
            let name = format!("{label}-{index}");
            json!({
                "StartAt": name,
                "States": {
                    name: { "Type": "Task", "Resource": activity, "End": true }
                },
            })
        })
        .collect();
    json!({
        "StartAt": label,
        "States": {
            label: { "Type": "Parallel", "Branches": branches, "End": true }
        },
    })
}

/// RULE's bound: one execution may have at most [`MAX_OUTSTANDING_WORK`] units of work handed
/// over at once, so a definition whose concurrent branches would hand over MORE fails at the
/// state that would have gone past it — and one that stays inside the bound hands every one
/// of them over.
///
/// The two rows differ along the one thing that decides it: how many tasks the nested
/// `Parallel` states together reach, just inside the bound and just past it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn one_execution_hands_over_at_most_the_bound_this_emulator_holds() {
    let emulator = Emulator::new();
    // (case, how many branches each of the two nested fans declares, whether the execution
    // is expected to fail at the bound)
    let rows: [(&str, usize, bool); 2] = [
        (
            "two fans whose tasks together sit just inside the bound",
            MAX_OUTSTANDING_WORK / 2,
            false,
        ),
        (
            "two fans whose tasks together go one past the bound",
            MAX_OUTSTANDING_WORK / 2 + 1,
            true,
        ),
    ];
    for (index, (case, per_fan, refused)) in rows.into_iter().enumerate() {
        let name = format!("outstanding-bound-{index}");
        let activity = create_activity(&emulator, &name).await;
        let definition = json!({
            "StartAt": "Both",
            "States": {
                "Both": {
                    "Type": "Parallel",
                    "Branches": [
                        fan_of(&activity, "left", per_fan),
                        fan_of(&activity, "right", per_fan),
                    ],
                    "End": true,
                }
            },
        })
        .to_string();
        let machine = create_machine(&emulator, &name, &definition).await;
        let execution = start_execution(&emulator, &machine, "only", "{}").await;

        if refused {
            // The state that would have gone past the bound did not hand its work over, so
            // the execution fails with the language's own runtime error naming what was not
            // run — rather than suspending at work this emulator cannot hold.
            let ended = reported_as(&emulator, case, &execution, "FAILED").await;
            assert_eq!(
                ended.get("error").and_then(Value::as_str),
                Some("States.Runtime"),
                "case {case:?}: expected the bound to fail the execution, got {ended:?}"
            );
            let cause = ended
                .get("cause")
                .and_then(Value::as_str)
                .unwrap_or_default();
            assert!(
                cause.contains("already waiting at") && cause.contains("nothing was run for it"),
                "case {case:?}: expected the cause to say the work was not handed over, got \
                 {cause:?}"
            );
            continue;
        }
        // Inside the bound every branch handed its work over: the activity holds one task per
        // branch, each claimable on its own, and the execution waits at all of them.
        let expected = per_fan * 2;
        let mut tokens: Vec<String> = Vec::new();
        for claim in 0..expected {
            let worker = format!("worker-{claim}");
            let (token, _input) = claimed(&emulator, case, &activity, Some(&worker)).await;
            assert!(
                !tokens.contains(&token),
                "case {case:?}: expected claim {claim} to be handed a task of its own, got the \
                 token {token:?} twice"
            );
            tokens.push(token);
        }
        let waiting = describe_execution(&emulator, &execution).await;
        assert_eq!(
            waiting.get("status").and_then(Value::as_str),
            Some("RUNNING"),
            "case {case:?}: expected the execution to wait at its {expected} tasks, got \
             {waiting:?}"
        );
        assert_eq!(
            tokens.len(),
            expected,
            "case {case:?}: expected one task per branch, got {}",
            tokens.len()
        );
    }
}
