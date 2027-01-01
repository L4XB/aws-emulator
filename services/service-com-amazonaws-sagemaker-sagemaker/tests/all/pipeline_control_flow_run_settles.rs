// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for the `Executing` window of a run whose steps were all performed
//! within the start call: `StartPipelineExecution` followed by `DescribePipelineExecution`
//! and `ListPipelineExecutions`.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`,
//! `awsJson1_1`) through the same `MultiServiceRouter` the production router uses, so what
//! these tests exercise is what a real SDK client gets.
//!
//! The rule under test: the run a start answered for is IN FLIGHT — reported in
//! `PipelineExecutionStatus`' non-terminal `Executing` member by the read that follows the
//! start — and the CLOCK moves it to the terminal status its steps decided. That holds
//! however little a run has left to account for: even a run every step of which was performed
//! within the start call itself (a condition step's comparison over the values the definition
//! names, a fail step's message, and the steps of a branch the conditions sent control away
//! from, which were not to run at all) is first observed `Executing`, because a window of
//! zero width would make the non-terminal status, and everything a caller may ask of a run
//! in it, unreachable through the API.
//!
//! The rows span what the rule generalises over: the outcome the conditions come to, the
//! branch control went to, the kind of step performed, and whether a parameter the start
//! assigned decides the comparison. What the terminal status then IS — `Succeeded` for a run
//! whose reached steps all succeeded, the modelled failure state with a reason otherwise — is
//! asserted here too, and the side of the rule where a run holds work nothing here performs
//! is asserted in `pipeline_run_outstanding_work`, whose fixtures this suite shares.

use std::time::Instant;

use serde_json::{json, Value};

use super::inference_deployment_lifecycle::{str_field, Emulator};
use super::pipeline_run_outstanding_work::{
    definition_of, described, fail_step, gate, job_step, parameter_reference, run_of, summary_of,
    EXECUTING, POLL_SPACING, SETTLE_DEADLINE,
};

/// RULE: a run whose steps were all performed within the start call is reported `Executing`
/// on the read that follows the start, and the clock then moves it to the terminal status
/// those steps decided — with the reason a run that did not succeed says why in, stable
/// across later reads, and reported the same way by the listing.
#[tokio::test]
async fn a_started_run_is_executing_before_the_clock_settles_it() {
    let emulator = Emulator::new();
    let shard = json!([{ "Name": "ShardCount", "Type": "Integer", "DefaultValue": 7 }]);
    let assigned = json!([{ "Name": "ShardCount", "Value": "7" }]);

    // Rows differ along the outcome the conditions come to, the branch control went to, the
    // kind of step the taken branch holds, whether the comparison reads a parameter the
    // start assigned or the definition's own default, and whether a branch the run did NOT
    // take holds work nothing here performs.
    let cases: Vec<(&str, Value, Value, Value, &str, bool)> = vec![
        (
            "literals that are not equal, both branches empty",
            json!([]),
            json!([gate("LiteralGate", json!(4), json!(5), json!([]), json!([]))]),
            json!([]),
            "Succeeded",
            false,
        ),
        (
            "literals that are equal, both branches empty",
            json!([]),
            json!([gate("LiteralGate", json!(1), json!(1), json!([]), json!([]))]),
            json!([]),
            "Succeeded",
            false,
        ),
        (
            "a parameter the start assigned decides the comparison",
            shard.clone(),
            json!([gate(
                "ShardGate",
                parameter_reference("ShardCount"),
                json!(7),
                json!([]),
                json!([]),
            )]),
            assigned,
            "Succeeded",
            false,
        ),
        (
            "a parameter left at the definition's default decides the comparison",
            shard,
            json!([gate(
                "DefaultGate",
                parameter_reference("ShardCount"),
                json!(7),
                json!([]),
                json!([]),
            )]),
            json!([]),
            "Succeeded",
            false,
        ),
        (
            "the branch control went to holds a fail step",
            json!([]),
            json!([gate(
                "FailingGate",
                json!(1),
                json!(1),
                json!([fail_step("StopHere", "the gate sent control here")]),
                json!([]),
            )]),
            json!([]),
            "Failed",
            true,
        ),
        (
            "a fail step declared beside the pipeline's own steps",
            json!([]),
            json!([fail_step("StopAtOnce", "nothing further to run")]),
            json!([]),
            "Failed",
            true,
        ),
        (
            "the branch control went AWAY from holds work nothing performs",
            json!([]),
            json!([gate(
                "SkippingGate",
                json!(4),
                json!(5),
                json!([job_step("NeverReached")]),
                json!([]),
            )]),
            json!([]),
            "Succeeded",
            false,
        ),
    ];

    for (index, (case, parameters, steps, assignments, expected, says_why)) in
        cases.into_iter().enumerate()
    {
        let name = format!("settled{index}");
        let definition = definition_of(parameters, steps);
        let arn = run_of(&emulator, &name, &definition, assignments).await;

        // The read that FOLLOWS the start: the run it answered for is in flight, whatever
        // its steps left behind.
        let first = described(&emulator, &arn).await;
        assert_eq!(
            str_field(&first, "PipelineExecutionStatus"),
            EXECUTING,
            "case {case:?}: expected {EXECUTING} on the read that follows the start, got \
             {first}"
        );

        // Wait for the CONDITION — the run left `Executing` — rather than for a span.
        let deadline = Instant::now() + SETTLE_DEADLINE;
        let settled = loop {
            let reading = described(&emulator, &arn).await;
            if str_field(&reading, "PipelineExecutionStatus") != EXECUTING {
                break reading;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: the run never left {EXECUTING}, last read {reading}"
            );
            tokio::time::sleep(POLL_SPACING).await;
        };
        assert_eq!(
            str_field(&settled, "PipelineExecutionStatus"),
            expected,
            "case {case:?}: expected {expected} once the clock moved the run, got {settled}"
        );
        let reason = settled
            .get("FailureReason")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        assert_eq!(
            !reason.is_empty(),
            says_why,
            "case {case:?}: a run that did not succeed says why and one that succeeded \
             reports no reason, got {settled}"
        );

        // A read changes nothing a later caller sees: the record is the same again.
        let again = described(&emulator, &arn).await;
        assert_eq!(
            again, settled,
            "case {case:?}: the terminal record is stable across reads, got {again}"
        );

        // And the listing reports the run exactly as the reader does.
        let summary = summary_of(&emulator, &name, &arn).await;
        assert_eq!(
            str_field(&summary, "PipelineExecutionStatus"),
            expected,
            "case {case:?}: the listing reports the status the reader does, got {summary}"
        );
    }
}
