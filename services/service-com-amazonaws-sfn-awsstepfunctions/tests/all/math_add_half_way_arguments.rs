// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for how `States.MathAdd` reads the arguments it adds, driven through
//! `StartExecution` and read back through `DescribeExecution` over this service's own wire
//! protocol (`awsJson1_0`, `POST /` with `X-Amz-Target: AWSStepFunctions.<Operation>`)
//! through the production `MultiServiceRouter`.
//!
//! ONE rule: **`States.MathAdd(value1, value2)` "returns the sum of two numbers" as a whole
//! number — each argument is read as the integer NEAREST it, and an argument exactly HALF
//! WAY between two integers is read as the HIGHER of them, whichever side of zero it falls
//! on.** So `-1.5` is read as `-1` and `1.5` as `2`, and the sum is the whole number those
//! readings make.
//!
//! The rows span what the rule generalises over: which side of zero the fraction falls on,
//! whether it is exactly half way or short of it or past it, which of the two arguments
//! carries it, and whether the figures are written in the definition or read out of the
//! execution's input.
//!
//! The harness (`Emulator`, `create_machine`, `start_execution`, `describe_execution`,
//! `string`) is `state_machine_lifecycle`'s; `tests/all/main.rs` declares every suite of
//! this target, so it is reached through `crate::state_machine_lifecycle`.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::state_machine_lifecycle::{
    create_machine, describe_execution, start_execution, string, Emulator,
};

/// How long a row waits for an execution to reach a terminal status, and how often it
/// looks: generous, because what it waits for is the emulator's own settle delay.
const TERMINAL_DEADLINE: Duration = Duration::from_secs(120);
const LOOK: Duration = Duration::from_millis(25);

/// Where a row's arguments are written in the definition before its own text is put there,
/// so a row states them EXACTLY as a definition writes them.
const ARGUMENTS: &str = "<<arguments>>";

/// A one-state definition whose `Pass` state adds `arguments` under the key `out`.
fn definition(arguments: &str) -> String {
    let written = json!({
        "StartAt": "A",
        "States": {
            "A": {
                "Type": "Pass",
                "Parameters": { "out.$": format!("States.MathAdd({ARGUMENTS})") },
                "End": true,
            },
        },
    })
    .to_string();
    written.replace(ARGUMENTS, arguments)
}

/// Poll `execution` until it reports a status other than `RUNNING`.
async fn settled(emulator: &Emulator, case: &str, execution: &str) -> Value {
    let deadline = Instant::now() + TERMINAL_DEADLINE;
    loop {
        let described = describe_execution(emulator, execution).await;
        if string(&described, "status") != "RUNNING" {
            return described;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the execution to reach a terminal status, got {described:?}"
        );
        tokio::time::sleep(LOOK).await;
    }
}

/// Each argument of `States.MathAdd` is read as the integer nearest it, with a half-way
/// figure read as the higher of the two.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn math_add_reads_a_half_way_argument_as_the_higher_integer() {
    // (case, the arguments as the definition writes them, the input, the sum)
    let rows: [(&str, &str, Value, i64); 10] = [
        ("a negative half-way argument", "-1.5, 1", json!({}), 0),
        ("a positive half-way argument", "1.5, 1", json!({}), 3),
        ("a negative half-way argument alone", "-0.5, 0", json!({}), 0),
        ("a positive half-way argument alone", "0.5, 0", json!({}), 1),
        ("both arguments half way", "-2.5, 2.5", json!({}), 1),
        ("a fraction short of half way, below zero", "-1.4, 0", json!({}), -1),
        ("a fraction past half way, below zero", "-1.6, 0", json!({}), -2),
        ("a fraction short of half way, above zero", "1.4, 0", json!({}), 1),
        ("a fraction past half way, above zero", "1.6, 0", json!({}), 2),
        // The figures are the execution's own data rather than the definition's.
        ("half-way figures read out of the input", "$.a, $.b", json!({ "a": -3.5, "b": 1.5 }), -1),
    ];

    let emulator = Emulator::new();
    let mut started = Vec::with_capacity(rows.len());
    for (index, (_, arguments, input, _)) in rows.iter().enumerate() {
        let machine = create_machine(
            &emulator,
            &format!("math-add-{index}"),
            &definition(arguments),
        )
        .await;
        started.push(start_execution(&emulator, &machine, "only", &input.to_string()).await);
    }

    for ((case, arguments, _, sum), execution) in rows.iter().zip(started) {
        let described = settled(&emulator, case, &execution).await;
        assert_eq!(
            string(&described, "status"),
            "SUCCEEDED",
            "case {case:?}: expected {arguments} to be added, got {described:?}"
        );
        let output: Value = serde_json::from_str(&string(&described, "output"))
            .unwrap_or_else(|_| panic!("case {case:?}: expected a JSON output in {described:?}"));
        assert_eq!(
            output.get("out"),
            Some(&json!(sum)),
            "case {case:?}: expected the whole number {sum}, got {output}"
        );
        // And it is a whole number rather than a fraction of one.
        assert!(
            output.get("out").is_some_and(Value::is_i64),
            "case {case:?}: expected a whole number, got {output}"
        );
    }
}
