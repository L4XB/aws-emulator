// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a driving of rules the OWNING crates each pin over wider tables,
//! kept because `automod` declares one module per `.rs` file under `tests/all/` and this target
//! refuses a file it cannot declare.
//!
//! What it held: what a Step Functions `Task` state whose work is a LAMBDA FUNCTION does, read in
//! the `AWS/Lambda` series CloudWatch answers for that function — a real invocation made as the
//! state machine's execution role, metered as one `Invocations` datapoint; a task the role may not
//! make refused before the request goes anywhere, with the function's series left untouched; and
//! the `Resource` form (the function's own ARN, the optimized integration, the AWS SDK
//! integration) changing none of it.
//!
//! Who holds those rules now, each in the crate that owns them:
//!
//! * that the invocation happens, acting as the execution role, and is counted per function, is
//!   Step Functions' own
//!   `services/service-com-amazonaws-sfn-awsstepfunctions/tests/all/lambda_task_function_metrics.rs`
//!   (the `AWS/States` families of an invocation a task really took, over the outcomes, the
//!   invocation counts and both `Resource` forms) with
//!   `tests/all/execution_role_assumption.rs` for the session the call is made under;
//! * that a task the documents in force do not allow is NOT made, and how the execution then
//!   settles, are that same crate's `tests/all/denied_lambda_task_integration_patterns.rs`,
//!   `tests/all/denied_lambda_task_settles_either_workflow_type.rs`,
//!   `tests/all/denied_task_settles_the_execution.rs` and
//!   `tests/all/denied_invoke_history_verdict.rs`, each over a wider table of `Resource` forms and
//!   grant shapes than this file carried;
//! * that Lambda meters every invocation it admits as one `Invocations` datapoint of that
//!   function's own series, whatever surface started it, is Lambda's own
//!   `services/service-com-amazonaws-lambda-awsgirapiservice/tests/all/invocation_count_series.rs`,
//!   with `tests/all/invocation_outcome_series.rs` for how the run closed;
//! * and the invocation and the metering read in ONE process from the same run — the one thing
//!   retiring this file gave up — are Step Functions' own
//!   `services/service-com-amazonaws-sfn-awsstepfunctions/tests/all/lambda_task_invocation_series.rs`,
//!   which mounts the four services this file mounted on one shared engine in that crate's own
//!   test target instead of in this one.
//!
//! Why it is empty: this crate's one integration-test target links every service crate of the
//! workspace and every suite of this directory, and the x86-64 release refuses to link a binary
//! whose code reaches further than the limit the merge gate measures — a binary that does not link
//! blocks every release. A driving of rules the owning crates already pin over wider tables is
//! where that reach is bought most cheaply. It asserts nothing, on purpose; the next change able to
//! delete a path should remove this file.
