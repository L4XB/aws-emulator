// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what an `UpdateMapRun` that RAISES a Map Run's `maxConcurrency`
//! does to the items that run was holding back, driven over this service's own wire
//! protocol (`awsJson1_0`, `POST /` with `X-Amz-Target: AWSStepFunctions.<Operation>`)
//! through the production `MultiServiceRouter`.
//!
//! ONE rule, asserted over a table: **`maxConcurrency` is "the maximum number of child
//! workflow executions that can be specified to run in parallel for the Map Run at the
//! same time", so the limit the record carries NOW is what bounds the items in flight: one
//! a caller raises admits the items the run had not started, each still with its own work
//! ahead of it, and the execution around the run reaches its outcome once they finish —
//! while a limit a caller LOWERS starts nothing and stops nothing.**
//!
//! The rows differ along what the rule generalises over: the limit the update names (the
//! documented "no limit" of `0`, and a figure above what the state declared), where the
//! state reads its items from (the array the definition carries, and the one the
//! execution's own input carries), and HOW FAR THROUGH the run the update arrives (at
//! once, with every item but the first still waiting its turn, and once the run has
//! already counted an item, so what the raise releases is what is left behind the item
//! that took its place).
//!
//! Nothing here asserts on how fast the host runs: every wait is for a CONDITION (the
//! items the run reports in flight, the execution leaving `RUNNING`) under a generous
//! deadline.
//!
//! The harness (`Emulator`, `create_machine`, `start_execution`, `settled_execution`,
//! `string`) is the one `state_machine_lifecycle` builds; `tests/all/main.rs` picks this
//! file up, so it is reached through `crate::state_machine_lifecycle`.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::state_machine_lifecycle::{
    create_machine, settled_execution, start_execution, string, Emulator,
};

/// How often a condition is looked at again, and how long it is waited for at all.
const POLL: Duration = Duration::from_millis(25);
/// See [`POLL`]: generous, because what is waited for is the CONDITION.
const DEADLINE: Duration = Duration::from_secs(60);

/// How long the work of ONE item takes, in seconds: each child workflow execution waits
/// this long, so a run working on one item at a time takes one of these per item and a run
/// with no limit takes one in all.
const ITEM_SECONDS: u64 = 3;

/// How many items every row fans out over.
const ITEMS: i64 = 3;

/// Where one row's `Map` state reads the items it fans out over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Source {
    /// The array the definition itself carries (`Items`).
    Declared,
    /// The array the execution's own input carries, which the state reads through
    /// `ItemsPath`.
    FromInput,
}

/// A state machine whose one state is a DISTRIBUTED `Map` over [`ITEMS`] items, admitting
/// `concurrency` of them at a time, each item's own child workflow execution waiting
/// [`ITEM_SECONDS`] before it succeeds.
fn definition(concurrency: i64, source: Source) -> String {
    let mut state = json!({
        "Type": "Map",
        "Label": "Fan",
        "MaxConcurrency": concurrency,
        "ItemProcessor": {
            "ProcessorConfig": { "Mode": "DISTRIBUTED", "ExecutionType": "STANDARD" },
            "StartAt": "Work",
            "States": {
                "Work": { "Type": "Wait", "Seconds": ITEM_SECONDS, "Next": "Done" },
                "Done": { "Type": "Pass", "End": true },
            },
        },
        "End": true,
    });
    let members = state.as_object_mut().expect("the state is an object");
    match source {
        Source::Declared => {
            let items: Vec<Value> = (0..ITEMS).map(|id| json!({ "id": id })).collect();
            members.insert("Items".to_string(), Value::Array(items));
        }
        Source::FromInput => {
            members.insert("ItemsPath".to_string(), json!("$.regions"));
        }
    }
    json!({ "StartAt": "Fan", "States": { "Fan": state } }).to_string()
}

/// The execution input a row starts with: the items themselves for a state that reads them
/// through `ItemsPath`, and nothing for one whose definition carries them.
fn execution_input(source: Source) -> String {
    match source {
        Source::Declared => "{}".to_string(),
        Source::FromInput => json!({
            "regions": (0..ITEMS)
                .map(|index| Value::String(format!("region-{index}")))
                .collect::<Vec<Value>>(),
        })
        .to_string(),
    }
}

/// The ARN of the one Map Run `execution_arn` started.
async fn map_run_of(emulator: &Emulator, case: &str, execution_arn: &str) -> String {
    let listed = emulator
        .ok("ListMapRuns", &json!({ "executionArn": execution_arn }))
        .await;
    let runs = listed
        .get("mapRuns")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: expected a mapRuns list in {listed:?}"));
    assert_eq!(
        runs.len(),
        1,
        "case {case:?}: expected the one Map Run the state started, got {runs:?}"
    );
    string(&runs[0], "mapRunArn")
}

async fn describe_map_run(emulator: &Emulator, map_run_arn: &str) -> Value {
    emulator
        .ok("DescribeMapRun", &json!({ "mapRunArn": map_run_arn }))
        .await
}

/// The `(pending, running, succeeded)` item counts a described Map Run reports.
fn counts(case: &str, described: &Value) -> (i64, i64, i64) {
    let read = |member: &str| {
        described
            .pointer(&format!("/itemCounts/{member}"))
            .and_then(Value::as_i64)
            .unwrap_or_else(|| panic!("case {case:?}: expected an itemCounts.{member} in {described:?}"))
    };
    (read("pending"), read("running"), read("succeeded"))
}

/// Look at the Map Run again until `settled` holds for its item counts, and report what it
/// answered then — or fail with what it last answered once [`DEADLINE`] has passed.
async fn counted_until(
    emulator: &Emulator,
    case: &str,
    map_run_arn: &str,
    wanted: &str,
    settled: impl Fn((i64, i64, i64)) -> bool,
) -> Value {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let described = describe_map_run(emulator, map_run_arn).await;
        if settled(counts(case, &described)) {
            return described;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {wanted}, got {described:?}"
        );
        tokio::time::sleep(POLL).await;
    }
}

/// RULE: an `UpdateMapRun` that raises `maxConcurrency` admits the items the Map Run was
/// holding back, so the run works on all of them at once and the execution around it
/// reaches its outcome over the work they still had to do — rather than one item at a time
/// under the limit the `Map` state declared.
#[tokio::test]
async fn a_raised_limit_starts_the_items_the_map_run_was_holding_back() {
    let emulator = Emulator::new();

    // (case, the limit the state declares, the limit the update names, where the items are
    //  read from, how many items the run must have COUNTED before the update arrives)
    let rows: [(&str, i64, i64, Source, i64); 3] = [
        (
            "one at a time, raised to the documented no limit",
            1,
            0,
            Source::Declared,
            0,
        ),
        (
            "one at a time, raised above the item count",
            1,
            ITEMS + 1,
            Source::Declared,
            0,
        ),
        // The raise that arrives WHILE the run is working through its items: one of them
        // has already been counted and the next is in flight, so what the new limit
        // releases is every item still queued behind that one.
        (
            "items read from the input, raised once an item has been counted",
            1,
            0,
            Source::FromInput,
            1,
        ),
    ];

    for (index, (case, declared, raised, source, counted)) in rows.into_iter().enumerate() {
        let machine = create_machine(
            &emulator,
            &format!("raised-limit-{index}"),
            &definition(declared, source),
        )
        .await;
        let execution =
            start_execution(&emulator, &machine, "only", &execution_input(source)).await;
        let map_run = map_run_of(&emulator, case, &execution).await;

        // Under the limit the state declared the run works on ONE item and holds the rest:
        // what the raise has to release is whatever it is still holding when the update
        // arrives, which for a row that lets the run count an item first is the items
        // behind the one that took its place.
        let described = counted_until(
            &emulator,
            case,
            &map_run,
            "one item in flight under the declared limit with this row's items counted",
            |(pending, running, succeeded)| {
                succeeded == counted && running == 1 && pending == ITEMS - 1 - counted
            },
        )
        .await;
        assert_eq!(
            counts(case, &described),
            (ITEMS - 1 - counted, 1, counted),
            "case {case:?}: expected one item in flight under the declared limit, got \
             {described:?}"
        );

        emulator
            .ok(
                "UpdateMapRun",
                &json!({ "mapRunArn": &map_run, "maxConcurrency": raised }),
            )
            .await;
        let described = describe_map_run(&emulator, &map_run).await;
        assert_eq!(
            described.get("maxConcurrency").and_then(Value::as_i64),
            Some(raised),
            "case {case:?}: expected the limit the request named, got {described:?}"
        );

        // The items it was holding back are in flight NOW: the run has nothing left
        // PENDING, because the raised limit admits every item it had not started, and each
        // of them is either being worked on or already counted.
        counted_until(
            &emulator,
            case,
            &map_run,
            "no item left pending, every one of them in flight or counted",
            |(pending, running, succeeded)| pending == 0 && running + succeeded == ITEMS,
        )
        .await;

        // And each of them finishes over the work it still had to do, so the run reaches
        // the status its items produced and the execution around it ends. The status
        // follows the items: a run whose last item has just been counted reports it once
        // the run itself has stopped running, so what is waited for is that status.
        let deadline = Instant::now() + DEADLINE;
        let described = loop {
            let described = describe_map_run(&emulator, &map_run).await;
            if described.get("status").and_then(Value::as_str) != Some("RUNNING") {
                break described;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: expected the Map Run to stop running, got {described:?}"
            );
            tokio::time::sleep(POLL).await;
        };
        assert_eq!(
            described.get("status").and_then(Value::as_str),
            Some("SUCCEEDED"),
            "case {case:?}: expected the Map Run to succeed, got {described:?}"
        );
        assert_eq!(
            counts(case, &described),
            (0, 0, ITEMS),
            "case {case:?}: expected every item succeeded, got {described:?}"
        );
        assert_eq!(
            described.get("maxConcurrency").and_then(Value::as_i64),
            Some(raised),
            "case {case:?}: expected the raised limit to stand on the ended run, got \
             {described:?}"
        );
        let settled = settled_execution(&emulator, case, &execution).await;
        assert_eq!(
            settled.get("status").and_then(Value::as_str),
            Some("SUCCEEDED"),
            "case {case:?}: expected the execution to succeed, got {settled:?}"
        );
    }
}
