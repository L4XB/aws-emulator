// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the window a DISTRIBUTED Map Run reports while the clock carries
//! its execution through the items it is working on, driven over this service's own wire
//! protocol (`awsJson1_0`, `POST /` with `X-Amz-Target: AWSStepFunctions.<Operation>`)
//! through the production `MultiServiceRouter`.
//!
//! ONE rule, asserted over a table: **a Map Run's `startDate` is "the date when the Map
//! Run started" — the instant its `Map` state was entered — so it is the same instant on
//! every read of that run: while the run is still working its items, when an
//! `UpdateMapRun` changes what it works under, and once the entry that finds its items
//! done has carried the execution past the state. The window a client reads off the record
//! (`startDate` .. `stopDate`) therefore covers the work the run's items really did.**
//!
//! The rows differ along what the rule generalises over: how many items the run works on at
//! once (one at a time under a declared limit, and every item at once for a state that
//! declares none), and whether a caller RETUNES the run while it is working (the documented
//! no-limit `0`, which releases the items the old limit was holding back). The lifted row
//! is the one the Map Run scheduler's own rule covers — a raised limit starts the items the
//! run had not begun, after which the run and the execution around it reach the status its
//! items produced with every item counted succeeded (see
//! `map_run_raised_limit_releases_items`).
//!
//! Nothing here asserts on how fast the host runs: every wait is for a CONDITION (the Map
//! Run appearing, the items it holds back, the run leaving `RUNNING`) under a generous
//! deadline, and the only span asserted on is one the SERVICE reports — the window between
//! the two instants the record itself carries, which is bounded from below only.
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
/// this long before it succeeds, so a run working one item at a time spends one of these
/// per item.
const ITEM_SECONDS: u64 = 3;

/// How many items every row fans out over.
const ITEMS: i64 = 3;

/// What `DescribeMapRun` reports as the `maxConcurrency` of a run whose `Map` state
/// declares none: the largest value the modelled integer carries, which is how an
/// unlimited run reports "no limit" (`reported_max_concurrency` in this service's state).
const NO_LIMIT_REPORTED: i64 = i32::MAX as i64;

/// A state machine whose one state is a DISTRIBUTED `Map` over the items the execution's
/// own input carries, admitting `concurrency` of them at a time (every one of them where
/// the state declares no limit), each item's own child workflow execution waiting
/// [`ITEM_SECONDS`] before it succeeds.
fn definition(concurrency: Option<i64>) -> String {
    let mut state = json!({
        "Type": "Map",
        "Label": "Spread",
        "ItemsPath": "$.regions",
        "ItemProcessor": {
            "ProcessorConfig": { "Mode": "DISTRIBUTED", "ExecutionType": "STANDARD" },
            "StartAt": "Linger",
            "States": { "Linger": { "Type": "Wait", "Seconds": ITEM_SECONDS, "End": true } },
        },
        "End": true,
    });
    if let Some(concurrency) = concurrency {
        state
            .as_object_mut()
            .expect("the state is an object")
            .insert("MaxConcurrency".to_string(), json!(concurrency));
    }
    json!({ "StartAt": "Spread", "States": { "Spread": state } }).to_string()
}

/// The input every row starts its execution with: the items the `Map` state reads through
/// its `ItemsPath`.
fn execution_input() -> String {
    json!({
        "regions": (0..ITEMS)
            .map(|index| Value::String(format!("region-{index}")))
            .collect::<Vec<Value>>(),
    })
    .to_string()
}

/// The ARN of the one Map Run `execution_arn` started, looked for again until it is listed.
async fn map_run_of(emulator: &Emulator, case: &str, execution_arn: &str) -> String {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let listed = emulator
            .ok("ListMapRuns", &json!({ "executionArn": execution_arn }))
            .await;
        let runs = listed
            .get("mapRuns")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if let Some(run) = runs.first() {
            assert_eq!(
                runs.len(),
                1,
                "case {case:?}: expected the one Map Run the state started, got {runs:?}"
            );
            return string(run, "mapRunArn");
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the Map Run of {execution_arn}, got {listed:?}"
        );
        tokio::time::sleep(POLL).await;
    }
}

async fn describe_map_run(emulator: &Emulator, map_run_arn: &str) -> Value {
    emulator
        .ok("DescribeMapRun", &json!({ "mapRunArn": map_run_arn }))
        .await
}

/// The number member `member` of a described Map Run, which the model makes required.
fn number(case: &str, described: &Value, member: &str) -> f64 {
    described
        .get(member)
        .and_then(Value::as_f64)
        .unwrap_or_else(|| panic!("case {case:?}: expected a number '{member}' in {described:?}"))
}

/// The `(pending, running, succeeded, failed, total)` item counts a described Map Run
/// reports.
fn counts(case: &str, described: &Value) -> (i64, i64, i64, i64, i64) {
    let read = |member: &str| {
        described
            .pointer(&format!("/itemCounts/{member}"))
            .and_then(Value::as_i64)
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected an itemCounts.{member} in {described:?}")
            })
    };
    (
        read("pending"),
        read("running"),
        read("succeeded"),
        read("failed"),
        read("total"),
    )
}

/// Whether two instants the service reported are the SAME instant: the records carry
/// epoch seconds with millisecond resolution, so two reads of one stored instant differ by
/// nothing a client can see.
fn same_instant(left: f64, right: f64) -> bool {
    (left - right).abs() < 0.002
}

/// Look at the Map Run again until `settled` holds for its item counts, failing with what
/// it last answered once [`DEADLINE`] has passed. Every read on the way is checked against
/// `started`: the instant the run reports having started at never moves.
async fn counted_until(
    emulator: &Emulator,
    case: &str,
    map_run_arn: &str,
    started: f64,
    wanted: &str,
    settled: impl Fn((i64, i64, i64, i64, i64)) -> bool,
) -> Value {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let described = describe_map_run(emulator, map_run_arn).await;
        let reading = number(case, &described, "startDate");
        assert!(
            same_instant(reading, started),
            "case {case:?}: expected the Map Run to keep the instant {started} it started \
             at, got {reading} in {described:?}"
        );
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

/// Look at the Map Run again until it has left `RUNNING`, checking the instant it started
/// at on every read as [`counted_until`] does.
async fn ended_map_run(emulator: &Emulator, case: &str, map_run_arn: &str, started: f64) -> Value {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let described = describe_map_run(emulator, map_run_arn).await;
        let reading = number(case, &described, "startDate");
        assert!(
            same_instant(reading, started),
            "case {case:?}: expected the Map Run to keep the instant {started} it started \
             at, got {reading} in {described:?}"
        );
        if described.get("status").and_then(Value::as_str) != Some("RUNNING") {
            return described;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the Map Run to stop running, got {described:?}"
        );
        tokio::time::sleep(POLL).await;
    }
}

/// RULE: the instant a Map Run reports having started at is the instant its `Map` state was
/// entered, on every read of the run — while it works its items, across an `UpdateMapRun`
/// that retunes it, and once the clock has carried the execution past the state — so the
/// window the record reports covers the work its items did.
#[tokio::test]
async fn a_map_run_keeps_the_instant_its_state_was_entered() {
    let emulator = Emulator::new();

    // (case, the limit the state declares, the limit an UpdateMapRun lifts it to,
    //  the limit the ended run must report)
    let rows: [(&str, Option<i64>, Option<i64>, i64); 3] = [
        (
            "one item at a time, left at the limit its state declared",
            Some(1),
            None,
            1,
        ),
        (
            "one item at a time, lifted to the documented no limit",
            Some(1),
            Some(0),
            0,
        ),
        (
            "every item at once, a state that declares no limit",
            None,
            None,
            NO_LIMIT_REPORTED,
        ),
    ];

    for (index, (case, declared, lifted, reported)) in rows.into_iter().enumerate() {
        let machine = create_machine(
            &emulator,
            &format!("map-run-window-{index}"),
            &definition(declared),
        )
        .await;
        let execution = start_execution(&emulator, &machine, "only", &execution_input()).await;
        let map_run = map_run_of(&emulator, case, &execution).await;

        // What the run reports the first time a client reads it: still RUNNING, because its
        // items have the work their own iterations do still ahead of them.
        let first = describe_map_run(&emulator, &map_run).await;
        let started = number(case, &first, "startDate");
        assert_eq!(
            first.get("status").and_then(Value::as_str),
            Some("RUNNING"),
            "case {case:?}: expected the run to be working its items, got {first:?}"
        );

        if let Some(lifted) = lifted {
            // The limit the state declared is holding items back, which is what the raise
            // releases: one item is in flight and the others are waiting their turn.
            counted_until(
                &emulator,
                case,
                &map_run,
                started,
                "one item in flight under the declared limit",
                |(pending, running, _, _, _)| running == 1 && pending == ITEMS - 1,
            )
            .await;
            emulator
                .ok(
                    "UpdateMapRun",
                    &json!({ "mapRunArn": &map_run, "maxConcurrency": lifted }),
                )
                .await;
            // And the items it was holding are in flight NOW: nothing is left pending, each
            // of them being worked on or already counted.
            counted_until(
                &emulator,
                case,
                &map_run,
                started,
                "no item left pending once the limit was raised",
                |(pending, running, succeeded, _, _)| pending == 0 && running + succeeded == ITEMS,
            )
            .await;
        }

        let ended = ended_map_run(&emulator, case, &map_run, started).await;
        assert_eq!(
            ended.get("status").and_then(Value::as_str),
            Some("SUCCEEDED"),
            "case {case:?}: expected the run to succeed, got {ended:?}"
        );
        assert_eq!(
            counts(case, &ended),
            (0, 0, ITEMS, 0, ITEMS),
            "case {case:?}: expected every item counted succeeded, got {ended:?}"
        );
        assert_eq!(
            ended.get("maxConcurrency").and_then(Value::as_i64),
            Some(reported),
            "case {case:?}: expected the limit the run worked under, got {ended:?}"
        );

        // The window the record reports is the work its items did: it starts where the
        // state was entered — the instant the first read already carried — and ends no
        // earlier than one child workflow execution's own hold after it.
        let ended_started = number(case, &ended, "startDate");
        let stopped = number(case, &ended, "stopDate");
        assert!(
            same_instant(ended_started, started),
            "case {case:?}: expected the ended run to keep the instant {started} it started \
             at, got {ended_started} in {ended:?}"
        );
        assert!(
            stopped - ended_started >= ITEM_SECONDS as f64,
            "case {case:?}: expected a window covering at least one child hold of \
             {ITEM_SECONDS}s, got {} in {ended:?}",
            stopped - ended_started
        );

        let settled = settled_execution(&emulator, case, &execution).await;
        assert_eq!(
            settled.get("status").and_then(Value::as_str),
            Some("SUCCEEDED"),
            "case {case:?}: expected the execution around the run to succeed, got {settled:?}"
        );
    }
}
